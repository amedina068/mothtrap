//! Resolve by commit from deploys, slice G5 (`.council/github-integration/PLAN.md`, section 7, path
//! B): the schedule finds each new deploy with a commit, and the job `ScanReleaseCommits` reads the
//! commits between the previous deploy P and the deploy C with the GitHub compare call. A commit
//! message with a fix reference resolves the issue of the project in the release of the deploy.
//! Each GitHub call goes to the fake client.

mod github_support;
mod ingest_support;
mod support;

use app::integrations::github::http::{FakeAnswer, GithubHttp};
use app::jobs::ResolveIncident;
use app::jobs::scan_release_commits::{self, ScanReleaseCommits};
use app::models::{
    Deploy, IssueId, IssueStatus, Organization, OrganizationId, Project, ProjectId, Release, Role, User,
};
use app::services::short_ids;
use github_support::*;
use ingest_support::{TestApp, error_event, new_id, send_event};
use laravel::db::{self, col};
use laravel::model::create;
use laravel::queue;
use laravel::str::Uuid;
use laravel::testing::prelude::*;
use laravel::time::SignedDuration;
use serde_json::Value;
use support::{NewIssue, activity_types, create_issue, open_incident, status_of, workspace};

/// The commit of the previous deploy P.
const P_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// The commit of the new deploy C.
const C_SHA: &str = "cccccccccccccccccccccccccccccccccccccccc";
/// A commit between P and C.
const FIX_SHA: &str = "1111111111111111111111111111111111111111";
const OTHER_SHA: &str = "2222222222222222222222222222222222222222";

const P_RELEASE: &str = "shop@1.0";
const R_RELEASE: &str = "shop@1.1";

struct Setup {
    admin: User,
    organization: Organization,
    project: Project,
    http: std::sync::Arc<GithubHttp>,
}

/// An admin, a project with the link `acme/shop` and an active installation, and the fake client
/// with a token answer.
async fn linked(app: &Application) -> laravel::Result<Setup> {
    let http = fake_github(app);
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    linked_repository(&project, Some(&installation)).await?;
    http.on("POST", &token_path(), token_answer("ghs_scan"));

    Ok(Setup {
        admin,
        organization,
        project,
        http,
    })
}

async fn release(project_id: ProjectId, version: &str) -> laravel::Result<Release> {
    create!(Release {
        project_id,
        version: version.to_owned(),
    })
    .await
}

/// A deploy of the release to the environment, `minutes_ago` minutes before now. The server got it
/// now.
async fn deploy_in(
    release: &Release,
    environment: &str,
    sha: Option<&str>,
    repository: Option<&str>,
    minutes_ago: i64,
) -> laravel::Result<Deploy> {
    let now = laravel::now().timestamp();

    create!(Deploy {
        project_id: release.project_id,
        release_id: release.id,
        client_id: Uuid::new_v4(),
        environment: environment.to_owned(),
        commit_sha: sha.map(str::to_owned),
        commit_repository: repository.map(str::to_owned),
        deployed_at: now - SignedDuration::from_mins(minutes_ago),
        created_at: Some(now),
    })
    .await
}

/// The deploy P of `shop@1.0` one hour ago, and the deploy C of `shop@1.1` now, both to
/// production. Returns the deploy C.
async fn two_deploys(project_id: ProjectId) -> laravel::Result<Deploy> {
    let p = release(project_id, P_RELEASE).await?;
    let r = release(project_id, R_RELEASE).await?;
    deploy_in(&p, "production", Some(P_SHA), Some("acme/shop"), 60).await?;

    deploy_in(&r, "production", Some(C_SHA), Some("acme/shop"), 0).await
}

fn compare_path() -> String {
    format!("/repos/acme/shop/compare/{P_SHA}...{C_SHA}")
}

/// One commit of a compare answer. The author email must never reach a row or a page.
fn compare_commit(sha: &str, message: &str) -> Value {
    json!({
        "sha": sha,
        "html_url": format!("https://evil.example.com/{sha}"),
        "commit": {
            "message": message,
            "author": { "name": "Ada Lovelace", "email": "ada@example.com", "date": "2026-12-15T10:00:00Z" },
        },
        "author": { "login": "ada" },
    })
}

fn compare_body(status: &str, commits: &[Value], total: usize) -> Value {
    json!({
        "status": status,
        "ahead_by": total,
        "behind_by": 0,
        "total_commits": total,
        "commits": commits,
        "files": [],
    })
}

fn compare_answer(status: &str, commits: &[Value]) -> FakeAnswer {
    FakeAnswer::json(200, &compare_body(status, commits, commits.len()))
}

fn fixes(issue: IssueId) -> String {
    format!("Fix the refund\n\nFixes {}", short_ids::format(issue))
}

fn scan(deploy: &Deploy) -> ScanReleaseCommits {
    ScanReleaseCommits { deploy_id: deploy.id }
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

async fn scan_status(deploy: &Deploy) -> laravel::Result<Option<String>> {
    db::table("deploy_commit_scans")
        .filter(col("deploy_id").eq(deploy.id))
        .value::<String>("status")
        .await
}

async fn activity_data(issue: IssueId) -> laravel::Result<Vec<Option<Value>>> {
    db::table("issue_activity")
        .filter(col("issue_id").eq(issue))
        .order_by("id")
        .pluck("data")
        .await
}

async fn activity_users(issue: IssueId) -> laravel::Result<Vec<Option<i64>>> {
    db::table("issue_activity")
        .filter(col("issue_id").eq(issue))
        .order_by("id")
        .pluck("user_id")
        .await
}

async fn reference_count(issue: IssueId) -> laravel::Result<u64> {
    db::table("issue_commit_references")
        .filter(col("issue_id").eq(issue))
        .count()
        .await
}

#[laravel::test]
async fn a_fix_reference_between_two_deploys_resolves_the_issue_in_the_release_of_the_deploy(
    app: Application,
) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let issue = create_issue(setup.project.id, NewIssue::default()).await?;
    let deploy = two_deploys(setup.project.id).await?;
    setup.http.on(
        "GET",
        &compare_path(),
        compare_answer(
            "ahead",
            &[
                compare_commit(OTHER_SHA, "Move the controller"),
                compare_commit(FIX_SHA, &fixes(issue)),
            ],
        ),
    );

    app.job(scan(&deploy)).await.assert_succeeded();

    assert_eq!(
        issue_state(issue).await?,
        ("resolved".to_owned(), Some(R_RELEASE.to_owned()), false)
    );
    assert_eq!(activity_types(issue).await?, ["resolved_by_commit"]);
    assert_eq!(activity_users(issue).await?, [None]);
    let data = activity_data(issue).await?.remove(0).expect("the commit data");
    assert_eq!(data["release"], R_RELEASE);
    assert_eq!(data["sha"], FIX_SHA);
    assert_eq!(data["short_sha"], "1111111");
    assert_eq!(data["repository"], "acme/shop");
    assert_eq!(data["url"], format!("https://github.com/acme/shop/commit/{FIX_SHA}"));
    assert_eq!(data["message"], "Fix the refund");
    assert_eq!(data["author_login"], "ada");
    assert_eq!(data["source"], "deploy_scan");
    assert!(!data.to_string().contains("ada@example.com"));
    assert!(!data.to_string().contains("evil.example.com"));
    assert_eq!(scan_status(&deploy).await?.as_deref(), Some("done"));

    // The compare call reads P...C with a token for the one repository, `contents: read`.
    let sent = setup.http.sent_to(&compare_path());
    assert_eq!(sent.len(), 1);
    let query: Vec<(String, String)> = sent[0].url.query_pairs().into_owned().collect();
    assert!(query.contains(&("per_page".to_owned(), "100".to_owned())), "{query:?}");
    let token = &setup.http.sent_to(&token_path())[0];
    assert_eq!(token.json()["permissions"], json!({ "contents": "read" }));
    assert_eq!(token.json()["repository_ids"], json!([REPOSITORY_ID]));

    Ok(())
}

#[laravel::test]
async fn the_issue_page_shows_the_commit_and_the_activity_row(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let issue = create_issue(setup.project.id, NewIssue::default()).await?;
    let deploy = two_deploys(setup.project.id).await?;
    let message = format!("<img src=x onerror=alert(1)> fixes {}", short_ids::format(issue));
    setup.http.on(
        "GET",
        &compare_path(),
        compare_answer("ahead", &[compare_commit(FIX_SHA, &message)]),
    );

    app.job(scan(&deploy)).await.assert_succeeded();

    app.get(format!("/projects/{}/issues/{issue}", setup.project.id))
        .acting_as(&setup.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("issues/Show")
        .equals("fixedBy.0.sha", FIX_SHA)
        .equals("fixedBy.0.short_sha", "1111111")
        .equals("fixedBy.0.repository", "acme/shop")
        .equals(
            "fixedBy.0.url",
            format!("https://github.com/acme/shop/commit/{FIX_SHA}"),
        )
        .equals("fixedBy.0.message", message.as_str())
        .equals("fixedBy.0.author_login", "ada")
        .equals("fixedBy.0.source", "deploy_scan")
        .equals("fixedBy.0.release", R_RELEASE)
        .equals("activity.0.type", "resolved_by_commit")
        .equals("activity.0.user", Value::Null)
        .equals("activity.0.data.sha", FIX_SHA);

    Ok(())
}

#[laravel::test]
async fn an_issue_with_no_commit_reference_has_an_empty_fixed_by_list(app: Application) -> laravel::Result<()> {
    let (member, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    app.get(format!("/projects/{}/issues/{issue}", project.id))
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("fixedBy", json!([]));

    Ok(())
}

fn released(release: &str) -> Value {
    let mut event = error_event(&new_id(), "KeyError", "refund", 10);
    event["release"] = json!(release);
    event
}

#[laravel::test]
async fn after_the_resolve_an_event_of_r_reopens_the_issue_and_an_event_of_p_does_not(
    laravel: Application,
) -> laravel::Result<()> {
    let mut ingest = TestApp::new(&laravel).await;
    let http = fake_github(&laravel);
    http.on("POST", &token_path(), token_answer("ghs_scan"));
    let organization = Organization::find(OrganizationId::new(1))
        .await?
        .expect("the seed organization");
    let project = Project::find(ProjectId::new(1)).await?.expect("the seed project");
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    linked_repository(&project, Some(&installation)).await?;

    // The first event of P makes the issue and the release P. Then R is new.
    send_event(&ingest, &released(P_RELEASE)).await;
    ingest.process().await;
    let issue = IssueId::new(ingest.count("SELECT MIN(id) FROM issues").await);
    let p = Release::query()
        .filter(Release::project_id.eq(project.id) & Release::version.eq(P_RELEASE))
        .first()
        .await?
        .expect("the release P");
    let r = release(project.id, R_RELEASE).await?;
    deploy_in(&p, "production", Some(P_SHA), None, 60).await?;
    let deploy = deploy_in(&r, "production", Some(C_SHA), None, 0).await?;
    http.on(
        "GET",
        &compare_path(),
        compare_answer("ahead", &[compare_commit(FIX_SHA, &fixes(issue))]),
    );

    laravel.job(scan(&deploy)).await.assert_succeeded();
    assert_eq!(status_of(issue).await?, "resolved");

    // An event of the release of P: the old code. The issue stays resolved.
    send_event(&ingest, &released(P_RELEASE)).await;
    ingest.process().await;
    assert_eq!(status_of(issue).await?, "resolved");

    // An event of R, the release with the fix: a regression.
    send_event(&ingest, &released(R_RELEASE)).await;
    ingest.process().await;
    assert_eq!(status_of(issue).await?, "unresolved");
    assert_eq!(activity_types(issue).await?, ["resolved_by_commit", "regressed"]);

    Ok(())
}

#[laravel::test]
async fn a_reference_to_an_issue_of_another_project_or_organization_changes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    // A second project of the same organization.
    let sibling = app::actions::create_project::create_project(&setup.organization, "Admin", Some("laravel")).await?;
    let sibling_issue = create_issue(sibling.id, NewIssue::default()).await?;
    let (_, _, foreign) = workspace(Role::Owner).await?;
    let foreign_issue = create_issue(foreign.id, NewIssue::default()).await?;
    let deploy = two_deploys(setup.project.id).await?;
    let message = format!(
        "Fixes {}, {} and MOTH-999999999",
        short_ids::format(sibling_issue),
        short_ids::format(foreign_issue)
    );
    setup.http.on(
        "GET",
        &compare_path(),
        compare_answer("ahead", &[compare_commit(FIX_SHA, &message)]),
    );

    app.job(scan(&deploy)).await.assert_succeeded();

    for issue in [sibling_issue, foreign_issue] {
        assert_eq!(issue_state(issue).await?, ("unresolved".to_owned(), None, false));
        assert_eq!(activity_types(issue).await?, [] as [String; 0]);
        assert_eq!(reference_count(issue).await?, 0);
    }
    assert_eq!(scan_status(&deploy).await?.as_deref(), Some("done"));

    Ok(())
}

/// A compare status of `behind` or `diverged` is a rollback or a branch change.
async fn a_compare_status_changes_nothing(app: &Application, status: &str) -> laravel::Result<()> {
    let setup = linked(app).await?;
    let issue = create_issue(setup.project.id, NewIssue::default()).await?;
    let deploy = two_deploys(setup.project.id).await?;
    setup.http.on(
        "GET",
        &compare_path(),
        compare_answer(status, &[compare_commit(FIX_SHA, &fixes(issue))]),
    );

    app.job(scan(&deploy)).await.assert_succeeded();

    assert_eq!(status_of(issue).await?, "unresolved", "{status}");
    assert_eq!(activity_types(issue).await?, [] as [String; 0]);
    assert_eq!(reference_count(issue).await?, 0);
    assert_eq!(scan_status(&deploy).await?.as_deref(), Some("rollback"));

    Ok(())
}

#[laravel::test]
async fn a_compare_status_behind_changes_nothing(app: Application) -> laravel::Result<()> {
    a_compare_status_changes_nothing(&app, "behind").await
}

#[laravel::test]
async fn a_compare_status_diverged_changes_nothing(app: Application) -> laravel::Result<()> {
    a_compare_status_changes_nothing(&app, "diverged").await
}

#[laravel::test]
async fn a_user_choice_wins_over_a_commit(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let resolved = create_issue(
        setup.project.id,
        NewIssue {
            status: "resolved",
            ..NewIssue::default()
        },
    )
    .await?;
    let in_release = create_issue(
        setup.project.id,
        NewIssue {
            status: "resolved",
            resolved_in_release: Some("shop@0.9".to_owned()),
            ..NewIssue::default()
        },
    )
    .await?;
    let muted = create_issue(
        setup.project.id,
        NewIssue {
            status: "muted",
            ..NewIssue::default()
        },
    )
    .await?;
    let deploy = two_deploys(setup.project.id).await?;
    let message = format!(
        "Fixes {}, {}, {}",
        short_ids::format(resolved),
        short_ids::format(in_release),
        short_ids::format(muted)
    );
    setup.http.on(
        "GET",
        &compare_path(),
        compare_answer("ahead", &[compare_commit(FIX_SHA, &message)]),
    );

    app.job(scan(&deploy)).await.assert_succeeded();

    assert_eq!(issue_state(resolved).await?, ("resolved".to_owned(), None, false));
    assert_eq!(
        issue_state(in_release).await?,
        ("resolved".to_owned(), Some("shop@0.9".to_owned()), false)
    );
    assert_eq!(status_of(muted).await?, "muted");
    for issue in [resolved, in_release, muted] {
        assert_eq!(activity_types(issue).await?, [] as [String; 0]);
    }

    Ok(())
}

#[laravel::test]
async fn a_resolve_in_the_next_release_moves_to_the_exact_release(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let issue = create_issue(setup.project.id, NewIssue::default()).await?;
    db::table("issues")
        .filter(col("id").eq(issue))
        .update(db::values! {
            status: IssueStatus::Resolved.as_str(),
            resolved_in_release: P_RELEASE,
            resolved_in_next_release: true,
        })
        .await?;
    let deploy = two_deploys(setup.project.id).await?;
    setup.http.on(
        "GET",
        &compare_path(),
        compare_answer("ahead", &[compare_commit(FIX_SHA, &fixes(issue))]),
    );

    app.job(scan(&deploy)).await.assert_succeeded();

    assert_eq!(
        issue_state(issue).await?,
        ("resolved".to_owned(), Some(R_RELEASE.to_owned()), false)
    );
    assert_eq!(activity_types(issue).await?, ["resolved_by_commit"]);

    Ok(())
}

#[laravel::test]
async fn the_same_commit_in_two_deploys_writes_one_activity_row(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let issue = create_issue(setup.project.id, NewIssue::default()).await?;
    let project = setup.project.id;
    let p = release(project, P_RELEASE).await?;
    let r = release(project, R_RELEASE).await?;
    // The release goes to staging first, then to production. Both ranges hold the fix.
    deploy_in(&p, "staging", Some(P_SHA), None, 120).await?;
    deploy_in(&p, "production", Some(P_SHA), None, 90).await?;
    let staging = deploy_in(&r, "staging", Some(C_SHA), None, 30).await?;
    let production = deploy_in(&r, "production", Some(C_SHA), None, 0).await?;
    setup.http.on(
        "GET",
        &compare_path(),
        compare_answer("ahead", &[compare_commit(FIX_SHA, &fixes(issue))]),
    );

    app.job(scan(&staging)).await.assert_succeeded();
    // The issue comes back before the production deploy.
    db::table("issues")
        .filter(col("id").eq(issue))
        .update(db::values! { status: "unresolved", resolved_in_release: None::<String> })
        .await?;
    app.job(scan(&production)).await.assert_succeeded();
    // A second scan of the same deploy changes nothing either.
    app.job(scan(&production)).await.assert_succeeded();

    assert_eq!(activity_types(issue).await?, ["resolved_by_commit"]);
    assert_eq!(reference_count(issue).await?, 1);
    assert_eq!(status_of(issue).await?, "unresolved");

    Ok(())
}

#[laravel::test]
async fn the_first_deploy_of_an_environment_changes_nothing(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let issue = create_issue(setup.project.id, NewIssue::default()).await?;
    let r = release(setup.project.id, R_RELEASE).await?;
    let deploy = deploy_in(&r, "production", Some(C_SHA), None, 0).await?;

    app.job(scan(&deploy)).await.assert_succeeded();

    assert_eq!(status_of(issue).await?, "unresolved");
    assert_eq!(setup.http.sent_to(&compare_path()).len(), 0);
    assert_eq!(scan_status(&deploy).await?.as_deref(), Some("no_previous"));

    Ok(())
}

#[laravel::test]
async fn a_deploy_of_another_repository_changes_nothing(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let issue = create_issue(setup.project.id, NewIssue::default()).await?;
    let p = release(setup.project.id, P_RELEASE).await?;
    let r = release(setup.project.id, R_RELEASE).await?;
    deploy_in(&p, "production", Some(P_SHA), Some("acme/other"), 60).await?;
    let deploy = deploy_in(&r, "production", Some(C_SHA), Some("acme/other"), 0).await?;

    app.job(scan(&deploy)).await.assert_succeeded();

    assert_eq!(status_of(issue).await?, "unresolved");
    assert_eq!(setup.http.sent_to(&compare_path()).len(), 0);
    assert_eq!(scan_status(&deploy).await?.as_deref(), Some("repository_mismatch"));

    Ok(())
}

#[laravel::test]
async fn a_project_with_no_linked_repository_changes_nothing(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (_, _, project) = workspace(Role::Admin).await?;
    let deploy = two_deploys(project.id).await?;

    app.job(scan(&deploy)).await.assert_succeeded();

    assert_eq!(http.sent().len(), 0);
    assert_eq!(scan_status(&deploy).await?.as_deref(), Some("no_repository"));

    Ok(())
}

#[laravel::test]
async fn a_rate_limit_releases_the_job_until_the_reset(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let deploy = two_deploys(setup.project.id).await?;
    app.freeze_second();
    let reset = laravel::now().timestamp().as_second() + 120;
    setup.http.on(
        "GET",
        &compare_path(),
        FakeAnswer::json(403, &json!({ "message": "API rate limit exceeded" }))
            .header("x-ratelimit-remaining", "0")
            .header("x-ratelimit-reset", &reset.to_string()),
    );

    app.job(scan(&deploy)).await.assert_released_after(120.seconds());

    assert_eq!(db::table("failed_jobs").count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_compare_reads_the_next_pages_up_to_the_total(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let issue = create_issue(setup.project.id, NewIssue::default()).await?;
    let deploy = two_deploys(setup.project.id).await?;
    let first_page: Vec<Value> = (0..100)
        .map(|index| compare_commit(&format!("{index:040x}"), "Tidy the code"))
        .collect();
    setup
        .http
        .on(
            "GET",
            &compare_path(),
            FakeAnswer::json(200, &compare_body("ahead", &first_page, 101)),
        )
        .on(
            "GET",
            &compare_path(),
            FakeAnswer::json(
                200,
                &compare_body("ahead", &[compare_commit(FIX_SHA, &fixes(issue))], 101),
            ),
        );

    app.job(scan(&deploy)).await.assert_succeeded();

    let pages: Vec<String> = setup
        .http
        .sent_to(&compare_path())
        .iter()
        .filter_map(|request| {
            request
                .url
                .query_pairs()
                .find(|(name, _)| name == "page")
                .map(|(_, page)| page.into_owned())
        })
        .collect();
    assert_eq!(pages, ["1", "2"]);
    assert_eq!(status_of(issue).await?, "resolved");

    Ok(())
}

#[laravel::test]
async fn the_schedule_queues_one_scan_for_each_new_deploy_with_a_commit(_app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (_, _, project) = workspace(Role::Admin).await?;
    let p = release(project.id, P_RELEASE).await?;
    let r = release(project.id, R_RELEASE).await?;
    let with_commit = deploy_in(&r, "production", Some(C_SHA), None, 0).await?;
    deploy_in(&p, "staging", None, None, 0).await?;
    // The server got this deploy two days ago. It is too old to resolve anything.
    let two_days_ago = laravel::now().timestamp() - SignedDuration::from_hours(48);
    let old = create!(Deploy {
        project_id: project.id,
        release_id: p.id,
        client_id: Uuid::new_v4(),
        environment: "production".to_owned(),
        commit_sha: Some(P_SHA.to_owned()),
        deployed_at: two_days_ago,
        created_at: Some(two_days_ago),
    })
    .await?;

    assert_eq!(scan_release_commits::queue_new().await?, 1);
    assert_eq!(scan_release_commits::queue_new().await?, 0);

    queue.assert_pushed_times::<ScanReleaseCommits>(1);
    queue.assert_pushed_where::<ScanReleaseCommits>(|job| job.deploy_id == with_commit.id);
    assert_eq!(scan_status(&with_commit).await?.as_deref(), Some("queued"));
    assert_eq!(scan_status(&old).await?.as_deref(), Some("skipped"));

    Ok(())
}

#[laravel::test]
async fn a_fix_reference_closes_the_pagerduty_incident(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let issue = create_issue(setup.project.id, NewIssue::default()).await?;
    let key = open_incident(&setup.organization, issue).await?;
    let deploy = two_deploys(setup.project.id).await?;
    setup.http.on(
        "GET",
        &compare_path(),
        compare_answer("ahead", &[compare_commit(FIX_SHA, &fixes(issue))]),
    );
    let queue = queue::fake();

    app.job(scan(&deploy)).await.assert_succeeded();

    assert_eq!(status_of(issue).await?, "resolved");
    queue.assert_pushed_times::<ResolveIncident>(1);
    queue.assert_pushed_where::<ResolveIncident>(move |job| job.dedup_key == key);

    Ok(())
}
