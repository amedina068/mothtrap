//! The first-run page of a project. Ports `FirstEventPageTest` and
//! `ServerTokenVisibilityTest::test_the_first_run_page_never_holds_the_server_token` of the PHP
//! app. The test `APP_URL` is `http://localhost`, not `http://localhost:8080`.

mod support;

use app::actions::create_project::create_project;
use app::models::{KeyKind, KeyScope, Organization, OrganizationUser, Project, ProjectKey, Role, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use support::{event, issue, key, member_of, other_project, project_workspace, utc};

/// A project made by `create_project`, and its owner. The project also has a Sentry key and a
/// Rollbar token of v0.8.0 and older. The page does not show them.
async fn new_project() -> laravel::Result<(User, Project, Organization)> {
    let (owner, organization, _) = project_workspace(Role::Owner).await?;
    let project = create_project(&organization, "Backend", Some("laravel")).await?;
    key(&project, "Default", KeyKind::Sentry, None).await?;
    key(
        &project,
        "Browser token",
        KeyKind::Rollbar,
        Some(KeyScope::PostClientItem),
    )
    .await?;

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

/// The code of each step of a snippet of the page.
fn snippet(groups: Option<&serde_json::Value>, id: &str) -> String {
    let snippets = groups
        .and_then(|groups| groups[0]["snippets"].as_array())
        .expect("snippets");
    let snippet = snippets
        .iter()
        .find(|snippet| snippet["id"] == id)
        .expect("the snippet");

    snippet["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .filter_map(|step| step["code"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[laravel::test]
async fn the_page_shows_the_mothtrap_values_and_the_snippets(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    let old_keys = [
        keys(&project, KeyKind::Sentry, None).await?.remove(0),
        keys(&project, KeyKind::Rollbar, None).await?.remove(0),
    ];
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
        .equals(
            "project",
            json!({ "id": project.id, "name": "Backend", "platform": "laravel" }),
        )
        .equals("connection.mothtrap.url", "http://localhost")
        .equals("connection.mothtrap.browser_key", browser.public_key.as_str())
        .missing("connection.dsn")
        .missing("connection.rollbar")
        .missing("client_token")
        .equals("can.manageKeys", true)
        .has_count("snippets.groups", 1)
        .equals("snippets.groups.0.id", "mothtrap")
        .equals("firstEvent", json!(null));

    let browser_key = browser.public_key.as_str();
    for (id, needle) in [
        (
            "laravel",
            "MOTHTRAP_URL=http://localhost\nMOTHTRAP_KEY=mts_...".to_owned(),
        ),
        ("node", "MOTHTRAP_URL=http://localhost\nMOTHTRAP_KEY=mts_...".to_owned()),
        ("vue", format!("key: '{browser_key}'")),
        ("vue-inertia", format!("key: '{browser_key}'")),
        ("react", format!("key: '{browser_key}'")),
        ("browser", format!("key: '{browser_key}'")),
    ] {
        let code = snippet(page.prop("snippets.groups"), id);
        assert!(code.contains(&needle), "{id}: {code}");
    }
    let test_event = page.prop("snippets.test_event.code");
    assert!(contains(test_event, "'http://localhost/api/ingest/v1/batch'"));
    assert!(contains(test_event, "-H 'Authorization: Bearer mts_...'"));
    let text = app.get(url(&project)).acting_as(&owner).await.text();
    for old in &old_keys {
        assert!(!text.contains(old.public_key.as_str()), "the page shows an old key");
    }

    Ok(())
}

#[laravel::test]
async fn the_page_reports_the_first_event(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    let issue_id = issue(&project, "RuntimeException: Mothtrap test event", None).await?;
    let later = issue(&project, "A later issue", None).await?;
    event(&project, later, None, utc(2026, 12, 12, 9)).await?;
    event(&project, issue_id, None, utc(2026, 12, 11, 10)).await?;

    app.get(url(&project)).acting_as(&owner).await.assert_inertia().equals(
        "firstEvent",
        json!({
            "issue_id": issue_id,
            "issue_url": format!("http://localhost/projects/{}/issues/{issue_id}", project.id),
            "title": "RuntimeException: Mothtrap test event",
            "received_at": "2026-12-11T10:00:00Z",
        }),
    );

    Ok(())
}

/// The retention deletes the old events, and the issues stay. The page must not say that it waits.
#[laravel::test]
async fn the_page_reports_the_first_issue_when_no_event_is_left(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    let issue_id = issue(&project, "RuntimeException: Mothtrap test event", None).await?;
    issue(&project, "A later issue", None).await?;

    app.get(url(&project))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("firstEvent.issue_id", issue_id)
        .equals("firstEvent.title", "RuntimeException: Mothtrap test event")
        .has("firstEvent.received_at");

    Ok(())
}

/// The menu hides the setup guide of a project that has an issue.
#[laravel::test]
async fn the_workspace_says_if_the_project_has_an_issue(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    let other = create_project(&Organization::query().first().await?.expect("one"), "Other", None).await?;

    let has_issues = async || -> laravel::Result<serde_json::Value> {
        let page = app.get(url(&project)).acting_as(&owner).await.assert_inertia();
        Ok(page.prop("workspace.project.has_issues").cloned().unwrap_or_default())
    };
    issue(&other, "An issue of another project", None).await?;
    assert_eq!(has_issues().await?, json!(false));
    issue(&project, "RuntimeException", None).await?;
    assert_eq!(has_issues().await?, json!(true));

    Ok(())
}

#[laravel::test]
async fn a_partial_reload_returns_only_the_first_event(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    let issue_id = issue(&project, "RuntimeException: Mothtrap test event", None).await?;
    event(&project, issue_id, None, utc(2026, 12, 11, 10)).await?;

    app.get(url(&project))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .reload_only(&["firstEvent"])
        .await
        .equals("firstEvent.title", "RuntimeException: Mothtrap test event")
        .missing("snippets")
        .missing("connection");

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
async fn the_first_run_page_never_holds_the_server_token(app: Application) -> laravel::Result<()> {
    let (_, project, organization) = new_project().await?;
    let server_key = keys(&project, KeyKind::Rustybar, Some(KeyScope::Server))
        .await?
        .remove(0);

    for role in [Role::Owner, Role::Admin, Role::Member] {
        let user = member_of(&organization, role).await?;
        let response = app.get(url(&project)).acting_as(&user).await;

        response.assert_ok();
        assert!(
            !response.text().contains(server_key.public_key.as_str()),
            "{role:?} page"
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_new_project_with_only_rustybar_keys_gets_the_mothtrap_values(app: Application) -> laravel::Result<()> {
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

    page.equals("connection.mothtrap.url", "http://localhost")
        .equals("connection.mothtrap.browser_key", browser.public_key.as_str())
        .missing("connection.dsn")
        .equals("snippets.groups.0.id", "mothtrap");
    assert!(
        snippet(page.prop("snippets.groups"), "browser").contains(&format!("key: '{}',", browser.public_key.as_str()))
    );

    Ok(())
}

#[laravel::test]
async fn a_project_with_no_active_browser_key_gets_a_placeholder(app: Application) -> laravel::Result<()> {
    let (owner, project, _) = new_project().await?;
    delete_keys(&project, KeyKind::Rustybar, Some(KeyScope::Browser)).await?;

    let page = app.get(url(&project)).acting_as(&owner).await.assert_inertia();

    page.equals("connection.mothtrap.browser_key", json!(null));
    assert!(snippet(page.prop("snippets.groups"), "browser").contains("key: 'mtp_...',"));

    Ok(())
}
