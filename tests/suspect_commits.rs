//! The suspect commits of slice G4 (`.council/github-integration/PLAN.md`, section 6): the hook in
//! the alert dispatcher, the job `FindSuspectCommits`, the card of the issue page, the refresh
//! route and the `suspect_commits` field of the REST API and the MCP `get-issue` tool. Each GitHub
//! call goes to the fake client.

mod github_support;
mod support;

use app::alerts::dispatcher;
use app::integrations::github::http::{FakeAnswer, GithubHttp};
use app::jobs::find_suspect_commits::FindSuspectCommits;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::models::{
    AlertRule, AlertRuleChannel, Deploy, IssueId, IssueSignal, NotificationChannel, Organization, Project, Release,
    Role, SignalKind, User,
};
use app::services::api_tokens::{self, ISSUES_READ};
use app::services::suspect_commits;
use github_support::*;
use laravel::db::{self, col};
use laravel::model::{create, update};
use laravel::queue;
use laravel::str::Uuid;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use support::{NewIssue, create_event_in, create_issue, member_of, workspace};

/// The commit of the previous release P.
const P_SHORT: &str = "aaaa111";
/// The commit of the release C of the event.
const C_SHORT: &str = "cccc333";

const FIRST: &str = "1111111111111111111111111111111111111111";
const SECOND: &str = "2222222222222222222222222222222222222222";
const BLAMED: &str = "3333333333333333333333333333333333333333";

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
    http.on("POST", &token_path(), token_answer("ghs_suspects"));

    Ok(Setup {
        admin,
        organization,
        project,
        http,
    })
}

/// The releases P and C of the project, in this order.
async fn releases(project: &Project) -> laravel::Result<()> {
    create!(Release {
        project_id: project.id,
        version: format!("shop@1.0+{P_SHORT}"),
    })
    .await?;
    create!(Release {
        project_id: project.id,
        version: c_release(),
    })
    .await?;

    Ok(())
}

fn c_release() -> String {
    format!("shop@1.1+{C_SHORT}")
}

/// A payload with one exception. The frames are the oldest call first, as the SDKs send them.
fn payload(frames: Value) -> Value {
    let mut payload = json!({
        "platform": "php",
        "level": "error",
        "exception": { "values": [{ "type": "RuntimeException", "value": "No card", "stacktrace": {} }] },
    });
    payload["exception"]["values"][0]["stacktrace"]["frames"] = frames;

    payload
}

/// Two in-app frames: `CheckoutController.php` calls `Payments.php`, so `Payments.php` is the
/// newest frame.
fn checkout_frames() -> Value {
    json!([
        { "filename": "vendor/laravel/framework/src/Pipeline.php", "lineno": 10, "in_app": false },
        { "filename": "app/Http/Controllers/CheckoutController.php", "lineno": 21, "in_app": true },
        { "filename": "app/Services/Payments.php", "function": "charge", "lineno": 44, "in_app": true },
    ])
}

/// An issue of the project with one event of the release. Returns the issue id and the event id.
async fn issue_with_event(project: &Project, frames: Value, release: Option<&str>) -> laravel::Result<(IssueId, Uuid)> {
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let (_, event_id) = create_event_in(issue, payload(frames), Some("production"), release).await?;

    Ok((issue, Uuid::parse_str(&event_id).expect("a UUID")))
}

fn job(issue: IssueId, event: Uuid) -> FindSuspectCommits {
    FindSuspectCommits {
        issue_id: issue.get(),
        event_id: Some(event),
    }
}

/// One commit of the REST commit list.
fn rest_commit(sha: &str, message: &str, date: &str) -> Value {
    json!({
        "sha": sha,
        "html_url": format!("https://evil.example.com/{sha}"),
        "commit": {
            "message": message,
            "author": { "name": "Ada Lovelace", "email": "ada@example.com", "date": date },
            "committer": { "name": "GitHub", "email": "noreply@github.com", "date": date },
        },
        "author": { "login": "ada" },
    })
}

/// The GraphQL answer of a blame with one range over lines 1 to 100.
fn blame_answer(sha: &str) -> FakeAnswer {
    FakeAnswer::json(
        200,
        &json!({ "data": { "repository": { "object": { "blame": { "ranges": [
            {
                "startingLine": 1,
                "endingLine": 100,
                "commit": {
                    "oid": sha,
                    "messageHeadline": "Round the totals",
                    "committedDate": "2026-12-10T09:00:00Z",
                    "author": { "name": "Grace Hopper", "user": { "login": "grace" } },
                },
            },
        ] } } } } }),
    )
}

async fn lookup_status(issue: IssueId) -> laravel::Result<Option<String>> {
    db::table("issue_suspect_lookups")
        .filter(col("issue_id").eq(issue))
        .value::<String>("status")
        .await
}

async fn suspects_prop(app: &Application, user: &User, project: &Project, issue: IssueId) -> Value {
    let page = app
        .get(format!("/projects/{}/issues/{issue}", project.id))
        .acting_as(user)
        .await
        .assert_ok()
        .assert_inertia();
    page.missing("suspectCommits").deferred("suspects", &["suspectCommits"]);

    page.load_deferred_props()
        .await
        .prop("suspectCommits")
        .cloned()
        .expect("the prop exists")
}

async fn new_issue_signal(project: &Project, issue: IssueId, event: Uuid) -> laravel::Result<IssueSignal> {
    create!(IssueSignal {
        project_id: project.id,
        issue_id: issue,
        kind: SignalKind::NewIssue,
        event_id: Some(event),
        created_at: laravel::now().timestamp(),
    })
    .await
}

#[laravel::test]
async fn a_new_issue_of_a_linked_project_queues_one_job_also_with_no_matching_rule(
    app: Application,
) -> laravel::Result<()> {
    let queue = queue::fake();
    let setup = linked(&app).await?;
    // The default rule of a new project has no channel, so no rule matches the signal.
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;
    let signal = new_issue_signal(&setup.project, issue, event).await?;

    let result = dispatcher::run(500).await?;

    assert_eq!(result.notifications, 0);
    queue.assert_pushed_times::<FindSuspectCommits>(1);
    queue.assert_pushed_where::<FindSuspectCommits>(|job| job.issue_id == issue.get() && job.event_id == Some(event));
    queue.assert_not_pushed::<SendAlertNotification>();
    assert!(signal.fresh().await?.unwrap().processed_at.is_some());
    assert_eq!(lookup_status(issue).await?.as_deref(), Some("queued"));

    // A second pass reads no signal and queues nothing.
    dispatcher::run(500).await?;
    queue.assert_pushed_times::<FindSuspectCommits>(1);

    Ok(())
}

#[laravel::test]
async fn a_new_issue_with_a_matching_rule_queues_the_alert_and_the_job(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let setup = linked(&app).await?;
    let channel = create!(NotificationChannel {
        organization_id: setup.organization.id,
        channel_type: "email",
        name: "Email",
        config: json!({ "address": "oncall@example.com" }),
        is_active: true,
    })
    .await?;
    let rule = AlertRule::query()
        .filter(AlertRule::project_id.eq(setup.project.id))
        .first()
        .await?
        .expect("a new project has a rule");
    create!(AlertRuleChannel {
        alert_rule_id: rule.id,
        notification_channel_id: channel.id,
    })
    .await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;
    new_issue_signal(&setup.project, issue, event).await?;

    dispatcher::run(500).await?;

    queue.assert_pushed_times::<SendAlertNotification>(1);
    queue.assert_pushed_times::<FindSuspectCommits>(1);

    Ok(())
}

#[laravel::test]
async fn a_project_with_no_link_or_no_installation_queues_no_job(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (_, _, project) = workspace(Role::Admin).await?;
    let (issue, event) = issue_with_event(&project, checkout_frames(), Some(&c_release())).await?;
    new_issue_signal(&project, issue, event).await?;

    // A link with no installation: the code links work, the suspect commits do not.
    let (_, _, typed) = workspace(Role::Admin).await?;
    linked_repository(&typed, None).await?;
    let (typed_issue, typed_event) = issue_with_event(&typed, checkout_frames(), Some(&c_release())).await?;
    new_issue_signal(&typed, typed_issue, typed_event).await?;

    let result = dispatcher::run(500).await?;

    assert_eq!(result.signals, 2);
    queue.assert_not_pushed::<FindSuspectCommits>();
    assert_eq!(lookup_status(issue).await?, None);
    assert_eq!(lookup_status(typed_issue).await?, None);
    let _ = app;

    Ok(())
}

#[laravel::test]
async fn the_commit_that_changed_the_newest_frame_ranks_first(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    releases(&setup.project).await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;
    // The first call is for the newest frame (`Payments.php`), the second for the controller.
    setup
        .http
        .on(
            "GET",
            "/repos/acme/shop/commits",
            FakeAnswer::json(
                200,
                &json!([rest_commit(
                    FIRST,
                    "Charge the card twice\n\nThe body.",
                    "2026-12-15T10:00:00Z"
                )]),
            ),
        )
        .on(
            "GET",
            "/repos/acme/shop/commits",
            FakeAnswer::json(
                200,
                &json!([rest_commit(SECOND, "Move the controller", "2026-12-16T10:00:00Z")]),
            ),
        )
        .on("POST", "/graphql", blame_answer(BLAMED));

    app.job(job(issue, event)).await.assert_succeeded();

    assert_eq!(lookup_status(issue).await?.as_deref(), Some("found"));
    let shas: Vec<String> = db::table("issue_suspect_commits")
        .filter(col("issue_id").eq(issue))
        .order_by(col("rank").asc())
        .pluck("sha")
        .await?;
    assert_eq!(shas, [FIRST, SECOND, BLAMED]);

    // The commit list asks for the commit of C, the file and the date of P.
    let sent = setup.http.sent_to("/repos/acme/shop/commits");
    assert_eq!(sent.len(), 2);
    let query: Vec<(String, String)> = sent[0].url.query_pairs().into_owned().collect();
    assert!(query.contains(&("sha".to_owned(), C_SHORT.to_owned())), "{query:?}");
    assert!(query.contains(&("path".to_owned(), "app/Services/Payments.php".to_owned())));
    assert!(query.contains(&("per_page".to_owned(), "10".to_owned())));
    assert!(query.iter().any(|(name, _)| name == "since"));
    // The token has `contents: read` for the one repository.
    let token = &setup.http.sent_to(&token_path())[0];
    assert_eq!(token.json()["permissions"], json!({ "contents": "read" }));
    assert_eq!(token.json()["repository_ids"], json!([REPOSITORY_ID]));

    let card = suspects_prop(&app, &setup.admin, &setup.project, issue).await;
    assert_eq!(card["status"], "found");
    assert_eq!(card["commits"][0]["sha"], FIRST);
    assert_eq!(card["commits"][0]["short_sha"], "1111111");
    // The server builds the URL from the link. It never uses the `html_url` of GitHub.
    assert_eq!(
        card["commits"][0]["url"],
        format!("https://github.com/acme/shop/commit/{FIRST}")
    );
    assert_eq!(card["commits"][0]["message"], "Charge the card twice");
    assert_eq!(card["commits"][0]["author_name"], "Ada Lovelace");
    assert_eq!(card["commits"][0]["author_login"], "ada");
    assert_eq!(card["commits"][0]["file_path"], "app/Services/Payments.php");
    assert_eq!(card["commits"][0]["reasons"][0]["kind"], "release_diff");
    assert_eq!(card["commits"][0]["reasons"][0]["release"], c_release());
    assert_eq!(
        card["commits"][1]["file_path"],
        "app/Http/Controllers/CheckoutController.php"
    );
    assert_eq!(card["commits"][2]["reasons"][0]["kind"], "blame");
    assert_eq!(card["commits"][2]["reasons"][0]["line"], 44);
    // No email of a commit author is stored or shown.
    assert!(!card.to_string().contains("ada@example.com"));

    Ok(())
}

#[laravel::test]
async fn a_commit_from_the_diff_and_the_blame_keeps_both_reasons(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    releases(&setup.project).await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;
    setup
        .http
        .on(
            "GET",
            "/repos/acme/shop/commits",
            FakeAnswer::json(200, &json!([rest_commit(FIRST, "Charge", "2026-12-15T10:00:00Z")])),
        )
        .on("GET", "/repos/acme/shop/commits", FakeAnswer::json(200, &json!([])))
        .on("POST", "/graphql", blame_answer(FIRST));

    app.job(job(issue, event)).await.assert_succeeded();

    let card = suspects_prop(&app, &setup.admin, &setup.project, issue).await;
    assert_eq!(card["commits"].as_array().map(Vec::len), Some(1));
    let kinds: Vec<&str> = card["commits"][0]["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|reason| reason["kind"].as_str())
        .collect();
    assert_eq!(kinds, ["release_diff", "blame"]);

    Ok(())
}

/// A deploy of the release in the environment, at the time, with the commit.
async fn deploy(release: &Release, environment: &str, at: &str, sha: Option<&str>) -> laravel::Result<()> {
    create!(Deploy {
        project_id: release.project_id,
        release_id: release.id,
        client_id: Uuid::new_v4(),
        environment: environment.to_owned(),
        commit_sha: sha.map(str::to_owned),
        deployed_at: at.parse::<Timestamp>().expect("a time"),
    })
    .await?;

    Ok(())
}

#[laravel::test]
async fn the_previous_release_is_the_last_deploy_before_c_in_the_environment_of_the_event(
    app: Application,
) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let project = setup.project.id;
    let p = create!(Release {
        project_id: project,
        version: "shop@1.0".to_owned()
    })
    .await?;
    // A newer release that only went to staging. With no deploys, it would be P.
    let staging = create!(Release {
        project_id: project,
        version: format!("shop@1.05+{P_SHORT}")
    })
    .await?;
    let c = create!(Release {
        project_id: project,
        version: c_release()
    })
    .await?;
    deploy(&p, "production", "2026-12-14T08:00:00Z", Some(FIRST)).await?;
    deploy(&staging, "staging", "2026-12-15T08:00:00Z", None).await?;
    deploy(&c, "production", "2026-12-16T08:00:00Z", None).await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;
    setup
        .http
        .on("GET", "/repos/acme/shop/commits", FakeAnswer::json(200, &json!([])))
        .on("GET", "/repos/acme/shop/commits", FakeAnswer::json(200, &json!([])))
        .on("POST", "/graphql", blame_answer(BLAMED));

    app.job(job(issue, event)).await.assert_succeeded();

    // The commit list reads the commits after the production deploy of P, not after the staging
    // release.
    let sent = setup.http.sent_to("/repos/acme/shop/commits");
    assert_eq!(sent.len(), 2);
    let query: Vec<(String, String)> = sent[0].url.query_pairs().into_owned().collect();
    assert!(query.contains(&("sha".to_owned(), C_SHORT.to_owned())), "{query:?}");
    assert!(
        query.contains(&("since".to_owned(), "2026-12-14T08:00:00Z".to_owned())),
        "{query:?}"
    );

    Ok(())
}

#[laravel::test]
async fn with_no_deploy_of_the_environment_the_previous_release_is_the_older_release(
    app: Application,
) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    releases(&setup.project).await?;
    let c = Release::query()
        .filter(Release::version.eq(c_release()))
        .first()
        .await?
        .expect("the release C");
    // A deploy of another environment does not count.
    deploy(&c, "staging", "2026-12-16T08:00:00Z", None).await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;
    setup
        .http
        .on("GET", "/repos/acme/shop/commits", FakeAnswer::json(200, &json!([])))
        .on("GET", "/repos/acme/shop/commits", FakeAnswer::json(200, &json!([])))
        .on("POST", "/graphql", blame_answer(BLAMED));

    app.job(job(issue, event)).await.assert_succeeded();

    assert_eq!(setup.http.sent_to("/repos/acme/shop/commits").len(), 2);

    Ok(())
}

#[laravel::test]
async fn with_no_previous_release_the_blame_gives_one_commit(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    create!(Release {
        project_id: setup.project.id,
        version: c_release(),
    })
    .await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;
    setup.http.on("POST", "/graphql", blame_answer(BLAMED));

    app.job(job(issue, event)).await.assert_succeeded();

    assert!(setup.http.sent_to("/repos/acme/shop/commits").is_empty());
    let blame = &setup.http.sent_to("/graphql")[0];
    assert_eq!(blame.json()["variables"]["expression"], C_SHORT);
    assert_eq!(blame.json()["variables"]["path"], "app/Services/Payments.php");
    let card = suspects_prop(&app, &setup.admin, &setup.project, issue).await;
    assert_eq!(card["status"], "found");
    assert_eq!(card["commits"].as_array().map(Vec::len), Some(1));
    assert_eq!(card["commits"][0]["sha"], BLAMED);
    assert_eq!(card["commits"][0]["author_login"], "grace");
    assert_eq!(
        card["commits"][0]["reasons"],
        json!([{ "kind": "blame", "path": "app/Services/Payments.php", "line": 44, "release": null }])
    );

    Ok(())
}

#[laravel::test]
async fn github_enterprise_sends_the_blame_to_the_graphql_route_of_the_host(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    http.dns("github.acme.internal", &["10.0.0.5"]);
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let github = github_app_on("https://github.acme.internal", "https://github.acme.internal/api/v3").await?;
    let installation = installation(&github, &organization).await?;
    let mut link = linked_repository(&project, Some(&installation)).await?;
    update!(link {
        web_url: "https://github.acme.internal".to_owned()
    })
    .await?;
    http.on(
        "POST",
        &format!("/api/v3/app/installations/{INSTALLATION_ID}/access_tokens"),
        token_answer("ghs_enterprise"),
    )
    .on("POST", "/api/graphql", blame_answer(BLAMED));
    create!(Release {
        project_id: project.id,
        version: c_release(),
    })
    .await?;
    let (issue, event) = issue_with_event(&project, checkout_frames(), Some(&c_release())).await?;

    app.job(job(issue, event)).await.assert_succeeded();

    assert_eq!(http.sent_to("/api/graphql").len(), 1);
    assert!(http.sent_to("/api/v3/graphql").is_empty());
    let card = suspects_prop(&app, &admin, &project, issue).await;
    assert_eq!(
        card["commits"][0]["url"],
        format!("https://github.acme.internal/acme/shop/commit/{BLAMED}")
    );

    Ok(())
}

#[laravel::test]
async fn with_no_commit_the_state_is_no_commit_and_the_card_tells_why(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some("2026.12.18")).await?;

    app.job(job(issue, event)).await.assert_succeeded();

    assert_eq!(lookup_status(issue).await?.as_deref(), Some("no_commit"));
    assert!(setup.http.sent().is_empty(), "no GitHub call");
    let card = suspects_prop(&app, &setup.admin, &setup.project, issue).await;
    assert_eq!(card["status"], "no_commit");
    assert_eq!(
        card["message"],
        "Mothtrap cannot find the commit of release 2026.12.18. Send deploys with a commit, or use the commit SHA as the release name."
    );
    assert_eq!(card["commits"], json!([]));

    Ok(())
}

#[laravel::test]
async fn with_no_app_frame_in_the_repository_the_state_is_no_frames(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    releases(&setup.project).await?;
    let frames = json!([{ "filename": "vendor/laravel/framework/src/Pipeline.php", "lineno": 10, "in_app": false }]);
    let (issue, event) = issue_with_event(&setup.project, frames, Some(&c_release())).await?;

    app.job(job(issue, event)).await.assert_succeeded();

    assert_eq!(lookup_status(issue).await?.as_deref(), Some("no_frames"));
    let card = suspects_prop(&app, &setup.admin, &setup.project, issue).await;
    assert_eq!(
        card["message"],
        "No app frame of this issue maps to a file in the repository. Check the path prefixes in the project settings."
    );

    Ok(())
}

#[laravel::test]
async fn a_rate_limit_releases_the_job_until_the_reset(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    releases(&setup.project).await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;
    app.freeze_second();
    let reset = laravel::now().timestamp().as_second() + 120;
    setup.http.on(
        "GET",
        "/repos/acme/shop/commits",
        FakeAnswer::json(403, &json!({ "message": "API rate limit exceeded" }))
            .header("x-ratelimit-remaining", "0")
            .header("x-ratelimit-reset", &reset.to_string()),
    );
    suspect_commits::mark_queued(issue).await?;

    app.job(job(issue, event)).await.assert_released_after(120.seconds());

    assert_eq!(db::table("failed_jobs").count().await?, 0);
    assert_eq!(lookup_status(issue).await?.as_deref(), Some("queued"));
    let card = suspects_prop(&app, &setup.admin, &setup.project, issue).await;
    assert_eq!(card["message"], "Mothtrap looks for suspect commits.");

    Ok(())
}

#[laravel::test]
async fn two_issues_with_the_same_frame_share_the_github_answers(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    releases(&setup.project).await?;
    let frames = json!([{ "filename": "app/Services/Payments.php", "lineno": 44, "in_app": true }]);
    let (first, first_event) = issue_with_event(&setup.project, frames.clone(), Some(&c_release())).await?;
    let (second, second_event) = issue_with_event(&setup.project, frames, Some(&c_release())).await?;
    setup
        .http
        .on(
            "GET",
            "/repos/acme/shop/commits",
            FakeAnswer::json(200, &json!([rest_commit(FIRST, "Charge", "2026-12-15T10:00:00Z")])),
        )
        .on("POST", "/graphql", blame_answer(BLAMED));

    app.job(job(first, first_event)).await.assert_succeeded();
    app.job(job(second, second_event)).await.assert_succeeded();

    assert_eq!(setup.http.sent_to("/repos/acme/shop/commits").len(), 1);
    assert_eq!(setup.http.sent_to("/graphql").len(), 1);
    assert_eq!(lookup_status(second).await?.as_deref(), Some("found"));
    let shas: Vec<String> = db::table("issue_suspect_commits")
        .filter(col("issue_id").eq(second))
        .order_by(col("rank").asc())
        .pluck("sha")
        .await?;
    assert_eq!(shas, [FIRST, BLAMED]);

    Ok(())
}

#[laravel::test]
async fn the_101st_lookup_of_a_project_in_one_hour_is_skipped(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    releases(&setup.project).await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;

    for _ in 0..suspect_commits::LOOKUPS_PER_HOUR {
        assert!(suspect_commits::take_lookup(setup.project.id).await?);
    }

    app.job(job(issue, event)).await.assert_succeeded();

    assert_eq!(lookup_status(issue).await?.as_deref(), Some("skipped"));
    assert!(setup.http.sent().is_empty());

    // Another project has its own count.
    let (_, _, other) = workspace(Role::Admin).await?;
    assert!(suspect_commits::take_lookup(other.id).await?);

    Ok(())
}

#[laravel::test]
async fn the_card_shows_the_state_of_the_link(app: Application) -> laravel::Result<()> {
    let _http = fake_github(&app);
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;
    let (issue, _) = issue_with_event(&project, checkout_frames(), Some(&c_release())).await?;

    // No repository link: no card.
    assert_eq!(suspects_prop(&app, &admin, &project, issue).await, Value::Null);

    // A link with no installation: admins see how to connect GitHub, members see no card.
    let mut link = linked_repository(&project, None).await?;
    let card = suspects_prop(&app, &admin, &project, issue).await;
    assert_eq!(card["status"], "no_installation");
    assert_eq!(
        card["message"],
        "Connect GitHub on the Integrations page to see suspect commits."
    );
    assert_eq!(suspects_prop(&app, &member, &project, issue).await, Value::Null);

    // The installation lost the repository: each member sees why.
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    update!(link {
        github_installation_id: Some(installation.id),
        access_lost_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let card = suspects_prop(&app, &member, &project, issue).await;
    assert_eq!(card["status"], "no_access");
    assert_eq!(
        card["message"],
        "The GitHub App cannot read acme/shop. Add the repository to the installation on GitHub."
    );

    // An active link and no lookup yet.
    update!(link {
        access_lost_at: None::<Timestamp>
    })
    .await?;
    let card = suspects_prop(&app, &member, &project, issue).await;
    assert_eq!(card["status"], "unchecked");
    assert_eq!(card["can_refresh"], true);

    Ok(())
}

#[laravel::test]
async fn a_commit_message_is_stored_as_plain_text_with_its_first_line_only(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    create!(Release {
        project_id: setup.project.id,
        version: c_release(),
    })
    .await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;
    let long = "x".repeat(300);
    setup.http.on(
        "POST",
        "/graphql",
        FakeAnswer::json(
            200,
            &json!({ "data": { "repository": { "object": { "blame": { "ranges": [{
                "startingLine": 40,
                "endingLine": 50,
                "commit": {
                    "oid": BLAMED,
                    "messageHeadline": format!("<img src=x onerror=alert(1)>{long}"),
                    "committedDate": "2026-12-10T09:00:00Z",
                    "author": { "name": "<b>Eve</b>", "user": null },
                },
            }] } } } } }),
        ),
    );

    app.job(job(issue, event)).await.assert_succeeded();

    let card = suspects_prop(&app, &setup.admin, &setup.project, issue).await;
    let message = card["commits"][0]["message"].as_str().unwrap();
    assert!(message.starts_with("<img src=x onerror=alert(1)>"));
    assert_eq!(message.chars().count(), 200);
    assert_eq!(card["commits"][0]["author_name"], "<b>Eve</b>");
    assert_eq!(card["commits"][0]["author_login"], Value::Null);

    Ok(())
}

#[laravel::test]
async fn the_refresh_route_queues_the_job_again(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let setup = linked(&app).await?;
    let member = member_of(&setup.organization, Role::Member).await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;
    let url = format!("/projects/{}/issues/{issue}/suspects", setup.project.id);

    app.post(&url)
        .acting_as(&member)
        .header("x-inertia", "true")
        .await
        .assert_redirect();

    queue.assert_pushed_where::<FindSuspectCommits>(|job| job.issue_id == issue.get() && job.event_id == Some(event));
    assert_eq!(lookup_status(issue).await?.as_deref(), Some("queued"));

    // Five refreshes each minute for each user.
    for _ in 0..4 {
        app.post(&url)
            .acting_as(&member)
            .header("x-inertia", "true")
            .await
            .assert_redirect();
    }
    app.post(&url)
        .acting_as(&member)
        .header("x-inertia", "true")
        .await
        .assert_status(429);

    Ok(())
}

#[laravel::test]
async fn the_refresh_route_answers_404_to_another_organization(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let setup = linked(&app).await?;
    let (outsider, _, _) = workspace(Role::Owner).await?;
    let (issue, _) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;

    app.post(format!("/projects/{}/issues/{issue}/suspects", setup.project.id))
        .acting_as(&outsider)
        .header("x-inertia", "true")
        .await
        .assert_not_found();

    queue.assert_not_pushed::<FindSuspectCommits>();
    assert_eq!(lookup_status(issue).await?, None);

    Ok(())
}

#[laravel::test]
async fn the_api_and_mcp_issue_have_the_suspect_commits(app: Application) -> laravel::Result<()> {
    let setup = linked(&app).await?;
    create!(Release {
        project_id: setup.project.id,
        version: c_release(),
    })
    .await?;
    let (issue, event) = issue_with_event(&setup.project, checkout_frames(), Some(&c_release())).await?;
    setup.http.on("POST", "/graphql", blame_answer(BLAMED));
    app.job(job(issue, event)).await.assert_succeeded();
    let token = api_tokens::create_token(&setup.admin, "agent", &[ISSUES_READ.to_owned()], None)
        .await?
        .expect("a valid token request")
        .plain_text;

    app.get(format!("/api/v1/issues/{issue}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.suspect_commits.status", "found")
        .assert_json_path("data.suspect_commits.commits.0.sha", BLAMED)
        .assert_json_path("data.suspect_commits.commits.0.reasons.0.kind", "blame");

    let answer: Value = app
        .post("/mcp")
        .token(&token)
        .header("accept", "application/json, text/event-stream")
        .json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "get-issue", "arguments": { "issue_id": issue.get() } },
        }))
        .await
        .json();
    let text = answer["result"]["content"][0]["text"].as_str().expect("a tool text");
    let data: Value = serde_json::from_str(text).expect("the tool text is JSON");
    assert_eq!(
        data["untrusted_event_data"]["suspect_commits"]["commits"][0]["sha"],
        BLAMED
    );
    assert!(!text.contains("ghs_suspects"), "no token in an MCP answer");

    // An issue of a project with no link has `null`.
    let (other_admin, _, other) = workspace(Role::Admin).await?;
    let (other_issue, _) = issue_with_event(&other, checkout_frames(), None).await?;
    let other_token = api_tokens::create_token(&other_admin, "agent", &[ISSUES_READ.to_owned()], None)
        .await?
        .expect("a valid token request")
        .plain_text;
    app.get(format!("/api/v1/issues/{other_issue}"))
        .token(&other_token)
        .await
        .assert_ok()
        .assert_json_path("data.suspect_commits", Value::Null);

    Ok(())
}
