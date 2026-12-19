//! Resolve by commit from webhooks, slice G6 (`.council/github-integration/PLAN.md`, section 7.3,
//! path A): a signed `push` to the default branch, or a merged pull request into the default
//! branch, with a fix reference resolves the issue "in the next release". A later deploy scan that
//! holds the same commit moves the issue to the exact release. No test calls GitHub: the webhook
//! deliveries are signed in the test, and the compare call goes to the fake client.

mod github_support;
mod support;

use app::integrations::github::http::FakeAnswer;
use app::jobs::scan_release_commits::ScanReleaseCommits;
use app::models::{Deploy, GithubApp, IssueId, Organization, Project, ProjectId, Release, Role, User};
use app::services::short_ids;
use github_support::*;
use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::str::Uuid;
use laravel::testing::prelude::*;
use laravel::time::SignedDuration;
use serde_json::Value;
use support::{NewIssue, activity_types, create_issue, status_of, workspace};

const FIX_SHA: &str = "1111111111111111111111111111111111111111";
const P_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const C_SHA: &str = "cccccccccccccccccccccccccccccccccccccccc";
const LAST_RELEASE: &str = "shop@1.0";
const R_RELEASE: &str = "shop@1.1";

struct Setup {
    admin: User,
    organization: Organization,
    project: Project,
    github: GithubApp,
}

/// An admin, a project with the link `acme/shop` (default branch `main`) and an active
/// installation.
async fn linked() -> laravel::Result<Setup> {
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    linked_repository(&project, Some(&installation)).await?;

    Ok(Setup {
        admin,
        organization,
        project,
        github,
    })
}

/// An unresolved issue of the project, with the last release `shop@1.0`.
async fn issue_with_release(project_id: ProjectId) -> laravel::Result<IssueId> {
    create_issue(
        project_id,
        NewIssue {
            last_release: Some(LAST_RELEASE.to_owned()),
            ..NewIssue::default()
        },
    )
    .await
}

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/github/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).expect("the fixture exists");

    serde_json::from_str(&text).expect("the fixture is JSON")
}

/// The `push` fixture with one commit and the message.
fn push(git_ref: &str, message: &str) -> Value {
    let mut payload = fixture("push");
    payload["ref"] = json!(git_ref);
    payload["commits"][0]["message"] = json!(message);
    payload["head_commit"]["message"] = json!(message);
    payload
}

/// The `pull_request` fixture with the action, the merge state, the base branch and the body.
fn pull_request(action: &str, merged: bool, base: &str, body: &str) -> Value {
    let mut payload = fixture("pull_request_closed");
    payload["action"] = json!(action);
    payload["pull_request"]["merged"] = json!(merged);
    payload["pull_request"]["base"]["ref"] = json!(base);
    payload["pull_request"]["body"] = json!(body);
    payload
}

fn fixes(issue: IssueId) -> String {
    format!("Fix the refund total\n\nfixes {}", short_ids::format(issue))
}

/// The status, `resolved_in_release` and `resolved_in_next_release` of the issue.
async fn issue_state(issue: IssueId) -> laravel::Result<(String, Option<String>, bool)> {
    let status = status_of(issue).await?;
    let release: Option<String> = db::table("issues")
        .filter(col("id").eq(issue))
        .value("resolved_in_release")
        .await?;
    let next: bool = db::table("issues")
        .filter(col("id").eq(issue))
        .value::<bool>("resolved_in_next_release")
        .await?
        .unwrap_or(false);

    Ok((status, release, next))
}

async fn activity_data(issue: IssueId) -> laravel::Result<Vec<Option<Value>>> {
    db::table("issue_activity")
        .filter(col("issue_id").eq(issue))
        .order_by("id")
        .pluck("data")
        .await
}

async fn reference_count(issue: IssueId) -> laravel::Result<u64> {
    db::table("issue_commit_references")
        .filter(col("issue_id").eq(issue))
        .count()
        .await
}

async fn delivery_result(delivery: &str) -> laravel::Result<Option<String>> {
    db::table("github_webhook_deliveries")
        .filter(col("delivery_id").eq(delivery))
        .value("result")
        .await
}

#[laravel::test]
async fn a_signed_push_to_the_default_branch_resolves_the_issue_in_the_next_release(
    app: Application,
) -> laravel::Result<()> {
    let setup = linked().await?;
    let issue = issue_with_release(setup.project.id).await?;

    let response = deliver(&app, "push", "d-push-1", &push("refs/heads/main", &fixes(issue))).await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert_eq!(delivery_result("d-push-1").await?.as_deref(), Some("queued"));
    assert_eq!(
        issue_state(issue).await?,
        ("resolved".to_owned(), Some(LAST_RELEASE.to_owned()), true)
    );
    assert_eq!(activity_types(issue).await?, ["resolved_by_commit"]);
    let data = activity_data(issue).await?.remove(0).expect("the commit data");
    assert_eq!(data["next_release"], true);
    assert_eq!(data["release"], LAST_RELEASE);
    assert_eq!(data["sha"], FIX_SHA);
    assert_eq!(data["repository"], "acme/shop");
    assert_eq!(data["url"], format!("https://github.com/acme/shop/commit/{FIX_SHA}"));
    assert_eq!(data["message"], "Fix the refund total");
    assert_eq!(data["author_login"], "ada");
    assert_eq!(data["source"], "push");
    assert!(!data.to_string().contains("ada@example.com"));
    assert!(!data.to_string().contains("evil.example.com"));

    app.get(format!("/projects/{}/issues/{issue}", setup.project.id))
        .acting_as(&setup.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("fixedBy.0.sha", FIX_SHA)
        .equals("fixedBy.0.source", "push")
        .equals("fixedBy.0.release", Value::Null)
        .equals("activity.0.type", "resolved_by_commit")
        .equals("activity.0.user", Value::Null);

    Ok(())
}

#[laravel::test]
async fn a_push_for_an_issue_with_no_release_only_writes_a_reference(app: Application) -> laravel::Result<()> {
    let setup = linked().await?;
    let issue = create_issue(
        setup.project.id,
        NewIssue {
            last_release: None,
            ..NewIssue::default()
        },
    )
    .await?;

    deliver(&app, "push", "d-push-2", &push("refs/heads/main", &fixes(issue)))
        .await
        .assert_status(StatusCode::ACCEPTED);

    assert_eq!(issue_state(issue).await?, ("unresolved".to_owned(), None, false));
    assert_eq!(activity_types(issue).await?, ["commit_referenced"]);
    let data = activity_data(issue).await?.remove(0).expect("the commit data");
    assert_eq!(data["sha"], FIX_SHA);
    assert_eq!(data["source"], "push");
    assert_eq!(reference_count(issue).await?, 1);

    // A second delivery of the same commit writes no second row.
    deliver(&app, "push", "d-push-3", &push("refs/heads/main", &fixes(issue))).await;
    assert_eq!(activity_types(issue).await?, ["commit_referenced"]);

    Ok(())
}

#[laravel::test]
async fn a_push_to_another_branch_changes_nothing(app: Application) -> laravel::Result<()> {
    let setup = linked().await?;
    let issue = issue_with_release(setup.project.id).await?;

    for (delivery, git_ref) in [("d-branch", "refs/heads/feature/refunds"), ("d-tag", "refs/tags/main")] {
        deliver(&app, "push", delivery, &push(git_ref, &fixes(issue)))
            .await
            .assert_status(StatusCode::ACCEPTED);
        assert_eq!(delivery_result(delivery).await?.as_deref(), Some("ignored"));
    }

    assert_eq!(status_of(issue).await?, "unresolved");
    assert_eq!(reference_count(issue).await?, 0);
    assert_eq!(activity_types(issue).await?, Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn a_merged_pull_request_into_the_default_branch_resolves_the_issue(app: Application) -> laravel::Result<()> {
    let setup = linked().await?;
    let issue = issue_with_release(setup.project.id).await?;
    let body = format!(
        "The refund total ignored the tax.\r\n\r\nFixes {}",
        short_ids::format(issue)
    );

    deliver(
        &app,
        "pull_request",
        "d-pr-1",
        &pull_request("closed", true, "main", &body),
    )
    .await
    .assert_status(StatusCode::ACCEPTED);

    assert_eq!(
        issue_state(issue).await?,
        ("resolved".to_owned(), Some(LAST_RELEASE.to_owned()), true)
    );
    let data = activity_data(issue).await?.remove(0).expect("the commit data");
    assert_eq!(data["source"], "pull_request");
    assert_eq!(data["pull_request_number"], 57);
    assert_eq!(data["sha"], FIX_SHA);
    assert_eq!(data["message"], "Fix the refund total");
    assert_eq!(data["author_login"], "ada");
    assert_eq!(data["url"], format!("https://github.com/acme/shop/commit/{FIX_SHA}"));

    Ok(())
}

#[laravel::test]
async fn a_pull_request_that_is_not_merged_into_the_default_branch_changes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let setup = linked().await?;
    let issue = issue_with_release(setup.project.id).await?;
    let body = format!("Fixes {}", short_ids::format(issue));

    for (delivery, payload) in [
        ("d-pr-closed", pull_request("closed", false, "main", &body)),
        ("d-pr-opened", pull_request("opened", false, "main", &body)),
        ("d-pr-other-base", pull_request("closed", true, "release/1.x", &body)),
    ] {
        deliver(&app, "pull_request", delivery, &payload)
            .await
            .assert_status(StatusCode::ACCEPTED);
        assert_eq!(delivery_result(delivery).await?.as_deref(), Some("ignored"));
    }

    assert_eq!(status_of(issue).await?, "unresolved");
    assert_eq!(reference_count(issue).await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_same_sha_from_the_push_and_the_pull_request_writes_one_activity_row(
    app: Application,
) -> laravel::Result<()> {
    let setup = linked().await?;
    let issue = issue_with_release(setup.project.id).await?;
    let body = format!("Fixes {}", short_ids::format(issue));

    deliver(&app, "push", "d-both-push", &push("refs/heads/main", &fixes(issue))).await;
    deliver(
        &app,
        "pull_request",
        "d-both-pr",
        &pull_request("closed", true, "main", &body),
    )
    .await;

    assert_eq!(activity_types(issue).await?, ["resolved_by_commit"]);
    assert_eq!(reference_count(issue).await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_user_choice_wins_over_a_webhook_commit(app: Application) -> laravel::Result<()> {
    let setup = linked().await?;
    let muted = create_issue(
        setup.project.id,
        NewIssue {
            status: "muted",
            last_release: Some(LAST_RELEASE.to_owned()),
            ..NewIssue::default()
        },
    )
    .await?;
    let resolved = create_issue(
        setup.project.id,
        NewIssue {
            status: "resolved",
            last_release: Some(LAST_RELEASE.to_owned()),
            ..NewIssue::default()
        },
    )
    .await?;
    let message = format!(
        "Fix two things\n\nFixes {}, {}",
        short_ids::format(muted),
        short_ids::format(resolved)
    );

    deliver(&app, "push", "d-kept", &push("refs/heads/main", &message)).await;

    assert_eq!(issue_state(muted).await?, ("muted".to_owned(), None, false));
    assert_eq!(issue_state(resolved).await?, ("resolved".to_owned(), None, false));
    assert_eq!(activity_types(muted).await?, Vec::<String>::new());
    assert_eq!(activity_types(resolved).await?, Vec::<String>::new());
    assert_eq!(reference_count(resolved).await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_commit_never_changes_an_issue_of_another_project_or_repository(app: Application) -> laravel::Result<()> {
    let setup = linked().await?;
    // A project of another organization with no link, and a project of the same organization
    // linked to another repository.
    let (_, _, foreign) = workspace(Role::Admin).await?;
    let foreign_issue = issue_with_release(foreign.id).await?;
    let other = app::actions::create_project::create_project(&setup.organization, "Worker", Some("laravel")).await?;
    let other_link = linked_repository(&other, None).await?;
    db::table("project_repositories")
        .filter(col("id").eq(other_link.id))
        .update(values! { github_repository_id: Some(REPOSITORY_ID + 1) })
        .await?;
    let other_issue = issue_with_release(other.id).await?;
    let message = format!(
        "Fix\n\nFixes {}, {}",
        short_ids::format(foreign_issue),
        short_ids::format(other_issue)
    );

    deliver(&app, "push", "d-cross", &push("refs/heads/main", &message)).await;

    // A push of another repository id changes nothing either.
    let own = issue_with_release(setup.project.id).await?;
    let mut elsewhere = push("refs/heads/main", &fixes(own));
    elsewhere["repository"]["id"] = json!(REPOSITORY_ID + 2);
    deliver(&app, "push", "d-elsewhere", &elsewhere).await;
    assert_eq!(delivery_result("d-elsewhere").await?.as_deref(), Some("ignored"));

    for issue in [foreign_issue, other_issue, own] {
        assert_eq!(status_of(issue).await?, "unresolved");
        assert_eq!(reference_count(issue).await?, 0);
    }

    Ok(())
}

#[laravel::test]
async fn an_unclaimed_installation_or_a_lost_repository_changes_nothing(app: Application) -> laravel::Result<()> {
    let setup = linked().await?;
    let issue = issue_with_release(setup.project.id).await?;
    let mut unclaimed = push("refs/heads/main", &fixes(issue));
    unclaimed["installation"]["id"] = json!(INSTALLATION_ID + 1);

    deliver(&app, "push", "d-unclaimed", &unclaimed)
        .await
        .assert_status(StatusCode::ACCEPTED);
    assert_eq!(delivery_result("d-unclaimed").await?.as_deref(), Some("unclaimed"));

    db::table("project_repositories")
        .filter(col("project_id").eq(setup.project.id))
        .update(values! { access_lost_at: Some(app::support::utc::now()) })
        .await?;
    deliver(&app, "push", "d-lost", &push("refs/heads/main", &fixes(issue))).await;

    assert_eq!(status_of(issue).await?, "unresolved");
    assert_eq!(reference_count(issue).await?, 0);

    Ok(())
}

async fn release(project_id: ProjectId, version: &str) -> laravel::Result<Release> {
    create!(Release {
        project_id,
        version: version.to_owned(),
    })
    .await
}

async fn deploy_in(release: &Release, sha: &str, minutes_ago: i64) -> laravel::Result<Deploy> {
    let now = laravel::now().timestamp();

    create!(Deploy {
        project_id: release.project_id,
        release_id: release.id,
        client_id: Uuid::new_v4(),
        environment: "production".to_owned(),
        commit_sha: Some(sha.to_owned()),
        commit_repository: Some("acme/shop".to_owned()),
        deployed_at: now - SignedDuration::from_mins(minutes_ago),
        created_at: Some(now),
    })
    .await
}

#[laravel::test]
async fn a_later_deploy_scan_with_the_commit_moves_the_issue_to_the_exact_release(
    app: Application,
) -> laravel::Result<()> {
    let setup = linked().await?;
    let http = fake_github(&app);
    http.on("POST", &token_path(), token_answer("ghs_scan"));
    let issue = issue_with_release(setup.project.id).await?;

    deliver(&app, "push", "d-move", &push("refs/heads/main", &fixes(issue))).await;
    assert_eq!(
        issue_state(issue).await?,
        ("resolved".to_owned(), Some(LAST_RELEASE.to_owned()), true)
    );

    let p = release(setup.project.id, LAST_RELEASE).await?;
    let r = release(setup.project.id, R_RELEASE).await?;
    deploy_in(&p, P_SHA, 60).await?;
    let deploy = deploy_in(&r, C_SHA, 0).await?;
    http.on(
        "GET",
        &format!("/repos/acme/shop/compare/{P_SHA}...{C_SHA}"),
        FakeAnswer::json(
            200,
            &json!({
                "status": "ahead",
                "ahead_by": 1,
                "behind_by": 0,
                "total_commits": 1,
                "commits": [{
                    "sha": FIX_SHA,
                    "commit": { "message": fixes(issue), "author": { "name": "Ada", "email": "ada@example.com" } },
                    "author": { "login": "ada" },
                }],
                "files": [],
            }),
        ),
    );

    app.job(ScanReleaseCommits { deploy_id: deploy.id })
        .await
        .assert_succeeded();

    assert_eq!(
        issue_state(issue).await?,
        ("resolved".to_owned(), Some(R_RELEASE.to_owned()), false)
    );
    assert_eq!(
        activity_types(issue).await?,
        ["resolved_by_commit", "resolved_by_commit"]
    );
    let data = activity_data(issue).await?.remove(1).expect("the commit data");
    assert_eq!(data["release"], R_RELEASE);
    assert_eq!(data.get("next_release"), None);
    assert_eq!(reference_count(issue).await?, 1);
    let release: Option<String> = db::table("issue_commit_references")
        .filter(col("issue_id").eq(issue))
        .value("release")
        .await?;
    assert_eq!(release.as_deref(), Some(R_RELEASE));

    // A second scan of the same commit changes nothing.
    app.job(ScanReleaseCommits { deploy_id: deploy.id })
        .await
        .assert_succeeded();
    assert_eq!(activity_types(issue).await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn the_settings_show_the_last_webhook_and_the_last_deploy_with_a_commit(app: Application) -> laravel::Result<()> {
    let setup = linked().await?;
    let settings = format!("/projects/{}/settings", setup.project.id);

    app.get(&settings)
        .acting_as(&setup.admin)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("repository.resolve.last_webhook_at", Value::Null)
        .equals("repository.resolve.last_deploy_at", Value::Null);

    deliver(&app, "ping", "d-ping", &json!({ "zen": "Design for failure." })).await;
    let r = release(setup.project.id, R_RELEASE).await?;
    let deploy = deploy_in(&r, C_SHA, 5).await?;
    db::table("deploy_commit_scans")
        .insert(values! {
            deploy_id: deploy.id,
            project_id: setup.project.id,
            status: "no_previous",
            detail: app::jobs::scan_release_commits::NO_PREVIOUS,
            created_at: app::support::utc::now(),
        })
        .await?;
    let github = setup.github.fresh().await?.expect("the app exists");
    let webhook_at = github.last_webhook_at.expect("the time of the webhook");

    let page = app
        .get(&settings)
        .acting_as(&setup.admin)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await;
    page.equals("repository.resolve.last_webhook_at", app::support::utc::iso(webhook_at))
        .equals(
            "repository.resolve.last_deploy_at",
            app::support::utc::iso(deploy.deployed_at),
        )
        .equals("repository.resolve.last_deploy_status", "no_previous")
        .equals(
            "repository.resolve.last_deploy_detail",
            app::jobs::scan_release_commits::NO_PREVIOUS,
        );

    // A project with no GitHub link has no resolve state.
    let (admin, _, plain) = workspace(Role::Admin).await?;
    app.get(format!("/projects/{}/settings", plain.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("repository.resolve", Value::Null);

    Ok(())
}
