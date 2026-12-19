//! `POST /api/v1/projects/{project}/releases/{version}/deploys`: an API token with
//! `releases:write` records a deploy. The route writes the same rows as the ingest `deploy` item
//! (`tests/ingest/deploys.rs`), so resolve by commit and the suspect commits read it the same way.

mod github_support;
mod support;

use app::integrations::github::http::FakeAnswer;
use app::jobs::scan_release_commits::{self, ScanReleaseCommits};
use app::models::{Deploy, Project, ProjectId, Release, Role, User};
use app::services::{api_tokens, instance_status, short_ids};
use github_support::*;
use laravel::db::{self, col};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::{NewIssue, create_issue, other_project, project_workspace, status_of, workspace};

const SHA: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
const DEPLOY_ID: &str = "5d6e7f80-9a1b-4c2d-8e3f-4a5b6c7d8e9f";

async fn token(user: &User, abilities: &[&str]) -> String {
    let abilities: Vec<String> = abilities.iter().map(|ability| (*ability).to_owned()).collect();

    api_tokens::create_token(user, "ci", &abilities, None)
        .await
        .expect("the database answers")
        .expect("the token request is valid")
        .plain_text
}

fn url(project: &Project, version: &str) -> String {
    format!("/api/v1/projects/{}/releases/{version}/deploys", project.id)
}

async fn deploys_of(project_id: ProjectId) -> laravel::Result<Vec<Deploy>> {
    Deploy::query()
        .filter(Deploy::project_id.eq(project_id))
        .order_by(Deploy::id.asc())
        .get()
        .await
}

async fn release_of(project_id: ProjectId, version: &str) -> laravel::Result<Option<Release>> {
    Release::query()
        .filter(Release::project_id.eq(project_id) & Release::version.eq(version))
        .first()
        .await
}

/// The keys of the `errors` object of a 422 answer.
fn error_keys(body: &Value) -> Vec<String> {
    body["errors"]
        .as_object()
        .map(|errors| errors.keys().cloned().collect())
        .unwrap_or_default()
}

#[laravel::test]
async fn a_deploy_with_each_field_answers_201_and_creates_the_release(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let token = token(&user, &["releases:write"]).await;

    let body = app
        .post(url(&project, "shop@2.4.0"))
        .token(&token)
        .json(json!({
            "id": DEPLOY_ID.to_uppercase(),
            "environment": "production",
            "commit": { "sha": SHA.to_uppercase(), "repository": "acme/shop" },
            "name": "forge #123",
            "url": "https://forge.example.com/deployments/123",
            "started_at": "2026-12-11T09:58:00Z",
            "finished_at": "2026-12-11T09:59:30Z",
        }))
        .await
        .assert_status(201)
        .assert_header("mothtrap-version", &instance_status::version())
        .assert_json_path("data.client_id", DEPLOY_ID)
        .assert_json_path("data.release", "shop@2.4.0")
        .assert_json_path("data.environment", "production")
        .assert_json_path("data.commit.sha", SHA)
        .assert_json_path("data.commit.repository", "acme/shop")
        .assert_json_path("data.commit.url", Value::Null)
        .assert_json_path("data.name", "forge #123")
        .assert_json_path("data.url", "https://forge.example.com/deployments/123")
        .assert_json_path("data.started_at", "2026-12-11T09:58:00Z")
        .assert_json_path("data.finished_at", "2026-12-11T09:59:30Z")
        .assert_json_path("data.deployed_at", "2026-12-11T09:59:30Z")
        .json();

    let deploys = deploys_of(project.id).await?;
    assert_eq!(deploys.len(), 1);
    assert_eq!(body["data"]["id"], deploys[0].id);
    assert_eq!(deploys[0].client_id.to_string(), DEPLOY_ID);
    // The release gets the commit and the time of its first deploy, as for an ingest deploy.
    let release = release_of(project.id, "shop@2.4.0").await?.expect("the new release");
    assert_eq!(deploys[0].release_id, release.id);
    assert_eq!(release.commit_sha.as_deref(), Some(SHA));
    assert_eq!(release.commit_repository.as_deref(), Some("acme/shop"));
    let source: Option<String> = db::table("releases")
        .filter(col("id").eq(release.id))
        .value("commit_source")
        .await?;
    assert_eq!(source.as_deref(), Some("deploy"));
    let released: Option<String> = db::table("releases")
        .filter(col("id").eq(release.id))
        .value("released_at")
        .await?;
    assert!(released.is_some_and(|at| at.starts_with("2026-12-11")));
    app.assert_database_has(
        "environments",
        json!({ "project_id": project.id, "name": "production" }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn a_replay_with_the_same_id_answers_200_and_writes_no_second_row(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let token = token(&user, &["releases:write"]).await;
    let body = json!({ "id": DEPLOY_ID, "environment": "production", "commit": { "sha": SHA } });

    let first: Value = app
        .post(url(&project, "1.0.0"))
        .token(&token)
        .json(body.clone())
        .await
        .assert_status(201)
        .json();
    let replay: Value = app
        .post(url(&project, "1.0.0"))
        .token(&token)
        .json(body)
        .await
        .assert_ok()
        .assert_header("mothtrap-version", &instance_status::version())
        .json();

    assert_eq!(replay["data"], first["data"]);
    assert_eq!(deploys_of(project.id).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn with_no_id_each_request_records_a_new_deploy(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let token = token(&user, &["releases:write"]).await;

    for _ in 0..2 {
        app.post(url(&project, "1.0.0"))
            .token(&token)
            .json(json!({ "environment": "staging" }))
            .await
            .assert_status(201)
            .assert_json_path("data.commit", Value::Null)
            .assert_json_path("data.name", Value::Null);
    }

    let deploys = deploys_of(project.id).await?;
    assert_eq!(deploys.len(), 2);
    assert_ne!(deploys[0].client_id, deploys[1].client_id);

    Ok(())
}

#[laravel::test]
async fn a_deploy_of_an_existing_release_uses_its_row(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let release = create!(Release {
        project_id: project.id,
        version: "1.0.0".to_owned(),
    })
    .await?;
    let token = token(&user, &["releases:write"]).await;

    app.post(url(&project, "1.0.0"))
        .token(&token)
        .json(json!({ "environment": "production" }))
        .await
        .assert_status(201);

    assert_eq!(deploys_of(project.id).await?[0].release_id, release.id);
    app.assert_database_count("releases", 1).await;

    Ok(())
}

#[laravel::test]
async fn the_version_of_the_path_is_url_decoded(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let token = token(&user, &["releases:write"]).await;

    // `+` stays a plus sign in a path. `%2F` is a slash and `%40` is `@`.
    for (path, version) in [
        ("1.0.0+build.7", "1.0.0+build.7"),
        ("shop%401.0.0%2Bbuild%2F7", "shop@1.0.0+build/7"),
        ("release%20candidate", "release candidate"),
    ] {
        app.post(url(&project, path))
            .token(&token)
            .json(json!({ "environment": "production" }))
            .await
            .assert_status(201)
            .assert_json_path("data.release", version);
        assert!(release_of(project.id, version).await?.is_some(), "{version}");
    }

    Ok(())
}

#[laravel::test]
async fn each_rule_of_the_ingest_deploy_answers_422(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let token = token(&user, &["releases:write"]).await;
    let long_version = "v".repeat(201);

    for (version, body, field) in [
        ("1.0.0", json!({}), "environment"),
        ("1.0.0", json!({ "environment": "" }), "environment"),
        ("1.0.0", json!({ "environment": "e".repeat(65) }), "environment"),
        (
            "1.0.0",
            json!({ "environment": "production", "commit": { "repository": "acme/shop" } }),
            "commit.sha",
        ),
        (
            "1.0.0",
            json!({ "environment": "production", "commit": { "sha": "HEAD" } }),
            "commit.sha",
        ),
        (
            "1.0.0",
            json!({ "environment": "production", "commit": { "sha": "a1b2c3" } }),
            "commit.sha",
        ),
        (
            "1.0.0",
            json!({ "environment": "production", "commit": { "sha": format!("{SHA}0") } }),
            "commit.sha",
        ),
        (
            "1.0.0",
            json!({ "environment": "production", "commit": { "sha": SHA, "repository": "acme" } }),
            "commit.repository",
        ),
        (
            "1.0.0",
            json!({
                "environment": "production",
                "commit": { "sha": SHA, "repository": "https://github.com/acme/shop" },
            }),
            "commit.repository",
        ),
        (
            "1.0.0",
            json!({ "environment": "production", "name": "n".repeat(201) }),
            "name",
        ),
        (
            "1.0.0",
            json!({ "environment": "production", "url": "javascript:alert(1)" }),
            "url",
        ),
        (
            "1.0.0",
            json!({ "environment": "production", "url": format!("https://example.com/{}", "a".repeat(2048)) }),
            "url",
        ),
        (
            "1.0.0",
            json!({ "environment": "production", "started_at": "yesterday" }),
            "started_at",
        ),
        (
            "1.0.0",
            json!({ "environment": "production", "finished_at": "2026-13-45T99:00:00Z" }),
            "finished_at",
        ),
        (
            "1.0.0",
            json!({ "environment": "production", "id": "not-a-uuid" }),
            "id",
        ),
        (long_version.as_str(), json!({ "environment": "production" }), "version"),
        // A value of the wrong JSON type fails on its own field.
        ("1.0.0", json!({ "environment": 5 }), "environment"),
        ("1.0.0", json!({ "environment": "production", "commit": SHA }), "commit"),
        ("1.0.0", json!({ "environment": "production", "id": 5 }), "id"),
    ] {
        let answer = app.post(url(&project, version)).token(&token).json(body.clone()).await;
        answer.assert_status(422);
        let errors = answer.json();
        assert_eq!(error_keys(&errors), [field], "{body} {errors}");
        assert!(errors["message"].is_string(), "{errors}");
    }

    assert!(deploys_of(project.id).await?.is_empty());
    app.assert_database_count("releases", 0).await;

    Ok(())
}

#[laravel::test]
async fn a_token_without_releases_write_gets_403(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Owner).await?;

    for ability in ["releases:read", "issues:write", "projects:write"] {
        let token = token(&user, &[ability]).await;
        app.post(url(&project, "1.0.0"))
            .token(&token)
            .json(json!({ "environment": "production" }))
            .await
            .assert_status(403)
            .assert_header("mothtrap-version", &instance_status::version());
    }

    assert!(deploys_of(project.id).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_project_of_another_organization_answers_404(app: Application) -> laravel::Result<()> {
    let (user, _, _) = project_workspace(Role::Owner).await?;
    let other = other_project().await?;
    let token = token(&user, &["releases:write"]).await;

    app.post(url(&other, "1.0.0"))
        .token(&token)
        .json(json!({ "environment": "production" }))
        .await
        .assert_not_found();
    app.post("/api/v1/projects/999999/releases/1.0.0/deploys")
        .token(&token)
        .json(json!({ "environment": "production" }))
        .await
        .assert_not_found();

    assert!(deploys_of(other.id).await?.is_empty());
    assert!(release_of(other.id, "1.0.0").await?.is_none());

    Ok(())
}

#[laravel::test]
async fn a_request_with_no_token_gets_401(app: Application) -> laravel::Result<()> {
    let (_, _, project) = project_workspace(Role::Owner).await?;

    app.post(url(&project, "1.0.0"))
        .json(json!({ "environment": "production" }))
        .await
        .assert_status(401);

    Ok(())
}

#[laravel::test]
async fn two_api_deploys_feed_resolve_by_commit_as_ingest_deploys_do(app: Application) -> laravel::Result<()> {
    const P_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const C_SHA: &str = "cccccccccccccccccccccccccccccccccccccccc";
    const FIX_SHA: &str = "1111111111111111111111111111111111111111";

    let queue = queue::fake();
    let http = fake_github(&app);
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let installation = installation(&github_app().await?, &organization).await?;
    linked_repository(&project, Some(&installation)).await?;
    http.on("POST", &token_path(), token_answer("ghs_scan"));
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let token = token(&admin, &["releases:write"]).await;

    for (version, sha) in [("shop@1.0", P_SHA), ("shop@1.1", C_SHA)] {
        app.post(url(&project, version))
            .token(&token)
            .json(json!({ "environment": "production", "commit": { "sha": sha, "repository": "acme/shop" } }))
            .await
            .assert_status(201);
    }
    let c = deploys_of(project.id).await?.pop().expect("the deploy C");

    // The schedule finds the new deploys with a commit, as it finds the deploys of the ingest.
    assert_eq!(scan_release_commits::queue_new().await?, 2);
    queue.assert_pushed_where::<ScanReleaseCommits>(|job| job.deploy_id == c.id);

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
                    "html_url": format!("https://github.com/acme/shop/commit/{FIX_SHA}"),
                    "commit": {
                        "message": format!("Fix the refund\n\nFixes {}", short_ids::format(issue)),
                        "author": { "name": "Ada", "email": "ada@example.com", "date": "2026-12-15T10:00:00Z" },
                    },
                    "author": { "login": "ada" },
                }],
                "files": [],
            }),
        ),
    );
    app.job(ScanReleaseCommits { deploy_id: c.id }).await.assert_succeeded();

    assert_eq!(status_of(issue).await?, "resolved");
    let resolved_in: Option<String> = db::table("issues")
        .filter(col("id").eq(issue))
        .value("resolved_in_release")
        .await?;
    assert_eq!(resolved_in.as_deref(), Some("shop@1.1"));

    Ok(())
}
