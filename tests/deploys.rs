//! The deploys of a release (slice S11): the release page and the REST API list. The ingest
//! tests of the deploy item are in `tests/ingest/deploys.rs`. The MCP tool test is in
//! `tests/mcp/product.rs`.

mod support;

use app::models::{Deploy, ProjectId, ProjectRepository, Release, Role, User};
use app::services::api_tokens;
use laravel::model::create;
use laravel::str::Uuid;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use support::{other_project, project_workspace};

const SHA: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
const OTHER_SHA: &str = "0123456789abcdef0123456789abcdef01234567";

async fn release(project_id: ProjectId, version: &str) -> laravel::Result<Release> {
    create!(Release {
        project_id: project_id,
        version: version.to_owned(),
    })
    .await
}

async fn deploy(
    release: &Release,
    environment: &str,
    at: &str,
    sha: Option<&str>,
    repository: Option<&str>,
) -> laravel::Result<Deploy> {
    create!(Deploy {
        project_id: release.project_id,
        release_id: release.id,
        client_id: Uuid::new_v4(),
        environment: environment.to_owned(),
        commit_sha: sha.map(str::to_owned),
        commit_repository: repository.map(str::to_owned),
        name: Some("forge #12".to_owned()),
        url: Some("https://forge.example.com/deployments/12".to_owned()),
        deployed_at: at.parse::<Timestamp>().expect("a time"),
    })
    .await
}

async fn link(project_id: ProjectId) -> laravel::Result<ProjectRepository> {
    create!(ProjectRepository {
        project_id: project_id,
        owner: "acme".to_owned(),
        name: "shop".to_owned(),
    })
    .await
}

async fn token(user: &User, abilities: &[&str]) -> String {
    let abilities: Vec<String> = abilities.iter().map(|ability| (*ability).to_owned()).collect();

    api_tokens::create_token(user, "agent", &abilities, None)
        .await
        .expect("the database answers")
        .expect("the token request is valid")
        .plain_text
}

#[laravel::test]
async fn the_release_page_shows_the_deploys_newest_first_with_the_commit_links(
    app: Application,
) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    link(project.id).await?;
    let shop = release(project.id, "shop@2.4.0").await?;
    deploy(&shop, "staging", "2026-12-15T09:00:00Z", Some(SHA), Some("acme/shop")).await?;
    deploy(&shop, "production", "2026-12-16T10:00:00Z", Some(SHA), None).await?;
    // A deploy that names another repository gets no commit link.
    deploy(
        &shop,
        "canary",
        "2026-12-14T08:00:00Z",
        Some(OTHER_SHA),
        Some("acme/other"),
    )
    .await?;

    app.get(format!("/projects/{}/releases/{}", project.id, shop.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("releases/Show")
        .equals("project", json!({ "id": project.id, "name": "Checkout" }))
        .equals("release.version", "shop@2.4.0")
        .has_count("deploys.data", 3)
        .equals("deploys.data.0.environment", "production")
        .equals("deploys.data.0.deployed_at", "2026-12-16T10:00:00Z")
        .equals("deploys.data.0.commit.sha", SHA)
        .equals(
            "deploys.data.0.commit.url",
            format!("https://github.com/acme/shop/commit/{SHA}"),
        )
        .equals("deploys.data.0.name", "forge #12")
        .equals("deploys.data.0.url", "https://forge.example.com/deployments/12")
        .equals("deploys.data.1.environment", "staging")
        .equals("deploys.data.2.environment", "canary")
        .equals("deploys.data.2.commit.repository", "acme/other")
        .equals("deploys.data.2.commit.url", json!(null))
        .equals("deploys.meta.total", 3);

    Ok(())
}

#[laravel::test]
async fn with_no_repository_link_a_deploy_commit_has_no_link(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let shop = release(project.id, "shop@2.4.0").await?;
    deploy(
        &shop,
        "production",
        "2026-12-16T10:00:00Z",
        Some(SHA),
        Some("acme/shop"),
    )
    .await?;

    app.get(format!("/projects/{}/releases/{}", project.id, shop.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("deploys.data.0.commit.sha", SHA)
        .equals("deploys.data.0.commit.url", json!(null));

    Ok(())
}

#[laravel::test]
async fn a_release_of_another_project_or_organization_answers_404(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Owner).await?;
    let other = other_project().await?;
    let foreign = release(other.id, "1.0.0").await?;

    app.get(format!("/projects/{}/releases/{}", project.id, foreign.id))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.get(format!("/projects/{}/releases/{}", other.id, foreign.id))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.get(format!("/projects/{}/releases/abc", project.id))
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_releases_page_shows_the_last_deploy_of_each_release(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let shop = release(project.id, "shop@2.4.0").await?;
    release(project.id, "shop@2.5.0").await?;
    deploy(&shop, "staging", "2026-12-15T09:00:00Z", None, None).await?;
    deploy(&shop, "production", "2026-12-16T10:00:00Z", None, None).await?;

    app.get(format!("/projects/{}/releases", project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("releases.data.0.version", "shop@2.5.0")
        .equals("releases.data.0.last_deploy", json!(null))
        .equals("releases.data.1.id", shop.id)
        .equals(
            "releases.data.1.last_deploy",
            json!({ "environment": "production", "deployed_at": "2026-12-16T10:00:00Z" }),
        );

    Ok(())
}

#[laravel::test]
async fn the_api_lists_the_deploys_of_a_release(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    link(project.id).await?;
    let shop = release(project.id, "shop@2.4.0").await?;
    let first = deploy(&shop, "staging", "2026-12-15T09:00:00Z", None, None).await?;
    deploy(
        &shop,
        "production",
        "2026-12-16T10:00:00Z",
        Some(SHA),
        Some("acme/shop"),
    )
    .await?;
    let token = token(&user, &["releases:read"]).await;
    let url = format!("/api/v1/projects/{}/releases/{}/deploys", project.id, shop.id);

    let page = app.get(format!("{url}?per_page=1")).token(&token).await;
    page.assert_ok()
        .assert_json_path("data.0.environment", "production")
        .assert_json_path("data.0.release", "shop@2.4.0")
        .assert_json_path("data.0.commit.sha", SHA)
        .assert_json_path("data.0.commit.repository", "acme/shop")
        .assert_json_path(
            "data.0.commit.url",
            format!("https://github.com/acme/shop/commit/{SHA}"),
        )
        .assert_json_path("data.0.deployed_at", "2026-12-16T10:00:00Z")
        .assert_json_path("data.0.started_at", Value::Null);
    let body: Value = page.json();
    let cursor = body["meta"]["next_cursor"].as_str().expect("a next page").to_owned();

    app.get(format!("{url}?per_page=1&cursor={cursor}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.0.client_id", first.client_id.to_string())
        .assert_json_path("data.0.commit", Value::Null)
        .assert_json_path("meta.next_cursor", Value::Null);

    Ok(())
}

#[laravel::test]
async fn the_api_list_needs_releases_read_and_hides_other_projects(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let shop = release(project.id, "shop@2.4.0").await?;
    let other = other_project().await?;
    let foreign = release(other.id, "1.0.0").await?;
    let read = token(&user, &["releases:read"]).await;
    let issues = token(&user, &["issues:read"]).await;

    app.get(format!("/api/v1/projects/{}/releases/{}/deploys", project.id, shop.id))
        .token(&issues)
        .await
        .assert_status(403);
    app.get(format!(
        "/api/v1/projects/{}/releases/{}/deploys",
        project.id, foreign.id
    ))
    .token(&read)
    .await
    .assert_not_found();
    app.get(format!("/api/v1/projects/{}/releases/{}/deploys", other.id, foreign.id))
        .token(&read)
        .await
        .assert_not_found();
    app.get(format!(
        "/api/v1/projects/{}/releases/{}/deploys?cursor=bad",
        project.id, shop.id
    ))
    .token(&read)
    .await
    .assert_status(422);

    Ok(())
}
