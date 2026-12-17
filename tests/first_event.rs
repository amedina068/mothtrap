//! The first-run page of a project. Ports `FirstEventPageTest` and
//! `ServerTokenVisibilityTest::test_the_first_run_page_never_holds_the_server_token` of the PHP
//! app. The test `APP_URL` is `http://localhost`, not `http://localhost:8080`.

mod support;

use app::actions::create_project::create_project;
use app::actions::project_keys;
use app::models::{KeyKind, KeyScope, Organization, OrganizationUser, Project, ProjectKey, Role, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use support::{event, issue, member_of, other_project, project_workspace, utc};

/// A project made by `create_project` with the legacy keys too, and its owner. The page shows the
/// rustybar snippets first, and the Sentry and Rollbar snippets under the group `legacy`.
async fn new_project() -> laravel::Result<(User, Project, Organization)> {
    let (owner, organization, _) = project_workspace(Role::Owner).await?;
    let project = create_project(&organization, "Backend", Some("laravel")).await?;
    project_keys::create_legacy_keys(project.id).await?;

    Ok((owner, project, organization))
}

/// The keys of the project of one kind. `scope: None` takes every scope.
async fn keys(project: &Project, kind: KeyKind, scope: Option<KeyScope>) -> laravel::Result<Vec<ProjectKey>> {
    let mut keys = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id) & ProjectKey::kind.eq(kind))
        .get()
        .await?;
    keys.retain(|key| scope.is_none() || key.scope == scope);

    Ok(keys)
}

async fn delete_keys(project: &Project, kind: KeyKind, scope: Option<KeyScope>) -> laravel::Result<()> {
    for key in keys(project, kind, scope).await? {
        key.delete().await?;
    }

    Ok(())
}

fn url(project: &Project) -> String {
    format!("/projects/{}/first-event", project.id)
}

fn contains(code: Option<&serde_json::Value>, needle: &str) -> bool {
    code.and_then(serde_json::Value::as_str)
        .is_some_and(|code| code.contains(needle))
}

#[laravel::test]
async fn the_page_shows_the_dsn_the_browser_token_and_the_snippets(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    let sentry = keys(&project, KeyKind::Sentry, None).await?.remove(0);
    let client = keys(&project, KeyKind::Rollbar, Some(KeyScope::PostClientItem))
        .await?
        .remove(0);
    let dsn = format!("http://{}@localhost/{}", sentry.public_key.as_str(), project.id);
    let browser = keys(&project, KeyKind::Rustybar, Some(KeyScope::Browser))
        .await?
        .remove(0);

    let page = app
        .get(url(&project))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();

    page.component("projects/FirstEvent")
        .equals("project", json!({ "id": project.id, "name": "Backend" }))
        .equals("connection.rustybar.url", "http://localhost")
        .equals("connection.rustybar.browser_key", browser.public_key.as_str())
        .equals("connection.dsn", &dsn)
        .missing("connection.rollbar.access_token")
        .missing("connection.rollbar.access_token_masked")
        .equals("connection.rollbar.endpoint", "http://localhost/api/1/")
        .equals("connection.rollbar.item_url", "http://localhost/api/1/item/")
        .equals("client_token", client.public_key.as_str())
        .equals("can.manageKeys", true)
        .has_count("snippets.groups", 2)
        .equals("snippets.groups.0.id", "rustybar")
        .equals(
            "snippets.groups.0.snippets.0.steps.1.code",
            "RUSTYBAR_URL=http://localhost\nRUSTYBAR_KEY=rbs_...",
        )
        .equals("snippets.groups.1.id", "legacy")
        .has_count("snippets.groups.1.snippets", 0)
        .equals("snippets.groups.1.groups.0.id", "sentry")
        .equals(
            "snippets.groups.1.groups.0.snippets.0.steps.1.code",
            format!("SENTRY_LARAVEL_DSN={dsn}"),
        )
        .equals("snippets.groups.1.groups.1.id", "rollbar")
        .equals(
            "snippets.groups.1.groups.1.snippets.0.steps.1.code",
            "ROLLBAR_TOKEN=<post_server_item token>\nROLLBAR_ENDPOINT=http://localhost/api/1/\nLOG_STACK=single,rollbar",
        )
        .equals("snippets.groups.1.groups.1.snippets.2.id", "rollbar-js")
        .equals("firstEvent", json!(null));

    for line in [
        "'endpoint' => env('ROLLBAR_ENDPOINT'),",
        "'person_fn' => 'Auth::user',",
        "'code_version' => env('APP_VERSION'),",
    ] {
        assert!(
            contains(page.prop("snippets.groups.1.groups.1.snippets.0.steps.2.code"), line),
            "{line}"
        );
    }
    assert!(contains(
        page.prop("snippets.groups.1.groups.1.snippets.2.steps.1.code"),
        &format!("accessToken: '{}'", client.public_key.as_str())
    ));
    assert!(contains(
        page.prop("snippets.groups.1.groups.1.snippets.3.steps.1.code"),
        "endpoint: 'http://localhost/api/1/item/',"
    ));
    assert!(contains(
        page.prop("snippets.groups.1.groups.1.snippets.4.steps.1.code"),
        "endpoint='http://localhost/api/1/',"
    ));
    for (index, needle) in [
        (2, format!("VITE_RUSTYBAR_BROWSER_KEY={}", browser.public_key.as_str())),
        (3, format!("key: \"{}\",", browser.public_key.as_str())),
    ] {
        assert!(
            contains(
                page.prop(&format!("snippets.groups.0.snippets.{index}.steps.1.code")),
                &needle
            ),
            "{needle}"
        );
    }
    let test_event = page.prop("snippets.test_event.code");
    assert!(contains(test_event, "'http://localhost/api/ingest/v1/batch'"));
    assert!(contains(test_event, "-H 'Authorization: Bearer rbs_...'"));

    Ok(())
}

#[laravel::test]
async fn an_old_project_without_a_browser_token_gets_a_placeholder_and_no_fallback(
    app: Application,
) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    delete_keys(&project, KeyKind::Rollbar, Some(KeyScope::PostClientItem)).await?;

    let page = app.get(url(&project)).acting_as(&owner).await.assert_inertia();

    page.equals("client_token", json!(null))
        .equals("snippets.groups.1.groups.1.snippets.2.id", "rollbar-js");
    assert!(contains(
        page.prop("snippets.groups.1.groups.1.snippets.2.steps.1.code"),
        "accessToken: '<post_client_item token>'"
    ));

    Ok(())
}

#[laravel::test]
async fn the_create_browser_token_button_adds_one_browser_token(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    delete_keys(&project, KeyKind::Rollbar, Some(KeyScope::PostClientItem)).await?;

    app.post(format!("/projects/{}/keys", project.id))
        .acting_as(&owner)
        .from(&url(&project))
        .form([
            ("name", "Browser token"),
            ("kind", "rollbar"),
            ("scope", "post_client_item"),
        ])
        .await
        .assert_redirect_to(url(&project));

    let client = keys(&project, KeyKind::Rollbar, Some(KeyScope::PostClientItem)).await?;
    assert_eq!(client.len(), 1);

    app.get(url(&project))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("client_token", client[0].public_key.as_str());

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_create_a_browser_token(app: Application) -> laravel::Result<()> {
    let (_, project, organization) = new_project().await?;
    delete_keys(&project, KeyKind::Rollbar, Some(KeyScope::PostClientItem)).await?;
    let member = member_of(&organization, Role::Member).await?;

    app.get(url(&project))
        .acting_as(&member)
        .await
        .assert_inertia()
        .equals("client_token", json!(null))
        .equals("can.manageKeys", false);

    app.post(format!("/projects/{}/keys", project.id))
        .acting_as(&member)
        .form([
            ("name", "Browser token"),
            ("kind", "rollbar"),
            ("scope", "post_client_item"),
        ])
        .await
        .assert_forbidden();

    assert!(
        keys(&project, KeyKind::Rollbar, Some(KeyScope::PostClientItem))
            .await?
            .is_empty()
    );

    Ok(())
}

#[laravel::test]
async fn the_page_reports_the_first_event(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    let issue_id = issue(&project, "RuntimeException: rustybar test event", None).await?;
    let later = issue(&project, "A later issue", None).await?;
    event(&project, later, None, utc(2026, 12, 12, 9)).await?;
    event(&project, issue_id, None, utc(2026, 12, 11, 10)).await?;

    app.get(url(&project)).acting_as(&owner).await.assert_inertia().equals(
        "firstEvent",
        json!({
            "issue_id": issue_id,
            "issue_url": format!("http://localhost/projects/{}/issues/{issue_id}", project.id),
            "title": "RuntimeException: rustybar test event",
            "received_at": "2026-12-11T10:00:00Z",
        }),
    );

    Ok(())
}

#[laravel::test]
async fn a_partial_reload_returns_only_the_first_event(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    let issue_id = issue(&project, "RuntimeException: rustybar test event", None).await?;
    event(&project, issue_id, None, utc(2026, 12, 11, 10)).await?;

    app.get(url(&project))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .reload_only(&["firstEvent"])
        .await
        .equals("firstEvent.title", "RuntimeException: rustybar test event")
        .missing("snippets")
        .missing("connection")
        .missing("client_token");

    Ok(())
}

#[laravel::test]
async fn a_guest_goes_to_the_login_page(app: Application) -> laravel::Result<()> {
    let (_, project, _) = new_project().await?;

    app.get(url(&project)).await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn a_user_of_another_organization_gets_404(app: Application) -> laravel::Result<()> {
    let (_, project, _) = new_project().await?;
    let other = other_project().await?;
    let stranger = User::factory().create().await?;
    create!(OrganizationUser {
        organization_id: other.organization_id,
        user_id: stranger.id,
        role: Role::Owner,
    })
    .await?;

    app.get(url(&project)).acting_as(&stranger).await.assert_not_found();
    app.get("/projects/abc/first-event")
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.get("/projects/999999/first-event")
        .acting_as(&stranger)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_member_of_the_organization_can_open_the_page(app: Application) -> laravel::Result<()> {
    let (_, project, organization) = new_project().await?;
    let member = member_of(&organization, Role::Member).await?;

    app.get(url(&project))
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("workspace.project.id", project.id);

    Ok(())
}

#[laravel::test]
async fn a_project_with_no_rollbar_token_still_shows_the_page(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    delete_keys(&project, KeyKind::Rollbar, None).await?;

    app.get(url(&project))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("connection.rollbar.item_url", "http://localhost/api/1/item/");

    Ok(())
}

#[laravel::test]
async fn the_first_run_page_never_holds_the_server_token(app: Application) -> laravel::Result<()> {
    let (_, project, organization) = new_project().await?;
    let server = keys(&project, KeyKind::Rollbar, Some(KeyScope::PostServerItem))
        .await?
        .remove(0);
    let server_key = keys(&project, KeyKind::Rustybar, Some(KeyScope::Server))
        .await?
        .remove(0);

    for role in [Role::Owner, Role::Admin, Role::Member] {
        let user = member_of(&organization, role).await?;
        let response = app.get(url(&project)).acting_as(&user).await;

        response.assert_ok();
        assert!(!response.text().contains(server.public_key.as_str()), "{role:?} page");
        assert!(
            !response.text().contains(server_key.public_key.as_str()),
            "{role:?} page"
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_new_project_with_only_rustybar_keys_gets_the_rustybar_values(app: Application) -> laravel::Result<()> {
    let (owner, organization, _) = project_workspace(Role::Owner).await?;
    let project = create_project(&organization, "Frontend", Some("javascript")).await?;
    let browser = keys(&project, KeyKind::Rustybar, Some(KeyScope::Browser))
        .await?
        .remove(0);

    let page = app
        .get(url(&project))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();

    page.equals("connection.rustybar.url", "http://localhost")
        .equals("connection.rustybar.browser_key", browser.public_key.as_str())
        .equals("connection.dsn", json!(null))
        .equals("client_token", json!(null))
        .equals("snippets.groups.0.id", "rustybar");
    assert!(contains(
        page.prop("snippets.groups.0.snippets.3.steps.1.code"),
        &format!("key: \"{}\",", browser.public_key.as_str())
    ));

    Ok(())
}

#[laravel::test]
async fn a_project_with_no_active_browser_key_gets_a_placeholder(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    delete_keys(&project, KeyKind::Rustybar, Some(KeyScope::Browser)).await?;

    let page = app.get(url(&project)).acting_as(&owner).await.assert_inertia();

    page.equals("connection.rustybar.browser_key", json!(null));
    assert!(contains(
        page.prop("snippets.groups.0.snippets.3.steps.1.code"),
        "key: \"rbp_...\","
    ));

    Ok(())
}
