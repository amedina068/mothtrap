//! The keys page and the key actions. Ports `ProjectPagesTest` (keys), `ServerTokenVisibilityTest`
//! (keys page) and `PagePropsSecretsTest` (server token flash and reveal) of the PHP app.

mod support;

use app::actions::project_keys::{create_mothtrap_keys, digest};
use app::models::{KeyKind, KeyScope, ProjectId, ProjectKey, Role};
use app::services::password_confirmation::CONFIRMED_AT as PASSWORD_CONFIRMED_AT;
use app::services::server_key_in_browser::{self, BrowserUse};
use laravel::model::create;
use laravel::testing::prelude::*;
use support::{key, member_of, other_project, project_workspace};

async fn fresh(key: &ProjectKey) -> laravel::Result<ProjectKey> {
    Ok(ProjectKey::find(key.id).await?.expect("the key exists"))
}

fn keys_url(project_id: ProjectId) -> String {
    format!("/projects/{project_id}/keys")
}

#[laravel::test]
async fn the_keys_page_and_the_key_actions(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Admin).await?;
    let sentry = key(&project, "Default", KeyKind::Sentry, None).await?;
    let keys = keys_url(project.id);

    app.get(&keys)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("projects/Keys")
        .equals("project", json!({ "id": project.id, "name": "Checkout" }))
        .equals(
            "keys.0.dsn",
            format!("http://{}@localhost/{}", sentry.public_key.as_str(), project.id),
        )
        .equals("keys.0.public_key", sentry.public_key.as_str())
        .equals("keys.0.masked", false)
        .equals("keys.0.scope", json!(null))
        .equals("keys.0.is_active", true)
        .equals(
            "rollbar",
            json!({ "endpoint": "http://localhost/api/1/", "item_url": "http://localhost/api/1/item/" }),
        )
        .equals("scopes", json!(["post_server_item", "post_client_item"]))
        .missing("rollbarEndpoint")
        .equals("can.manage", true);

    app.post(&keys)
        .acting_as(&user)
        .from(&keys)
        .form([
            ("name", "Browser"),
            ("kind", "rollbar"),
            ("scope", "post_client_item"),
            ("rate_limit_per_minute", "100"),
        ])
        .await
        .assert_redirect_to(&keys)
        .assert_valid(&["name", "kind", "scope", "rate_limit_per_minute"]);

    let browser = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id) & ProjectKey::name.eq("Browser"))
        .first()
        .await?
        .expect("the browser token exists");
    assert_eq!(browser.scope, Some(KeyScope::PostClientItem));
    assert_eq!(browser.rate_limit_per_minute, Some(100));

    let key_url = format!("{keys}/{}", sentry.id);

    app.patch(&key_url)
        .acting_as(&user)
        .from(&keys)
        .json(json!({ "is_active": false }))
        .header("x-inertia", "true")
        .await
        .assert_redirect_to(&keys);
    assert!(!fresh(&sentry).await?.is_active);

    app.patch(&key_url)
        .acting_as(&user)
        .from(&keys)
        .json(json!({ "rate_limit_per_minute": 50 }))
        .header("x-inertia", "true")
        .await
        .assert_redirect_to(&keys);
    let changed = fresh(&sentry).await?;
    assert_eq!(changed.rate_limit_per_minute, Some(50));
    assert!(!changed.is_active, "a missing field keeps its value");

    app.post(format!("{key_url}/rotate"))
        .acting_as(&user)
        .from(&keys)
        .await
        .assert_redirect_to(&keys);
    let rotated = fresh(&sentry).await?.public_key;
    assert_ne!(rotated, sentry.public_key);
    assert_eq!(rotated.len(), 32);
    assert!(
        rotated
            .chars()
            .all(|character| matches!(character, '0'..='9' | 'a'..='f'))
    );

    Ok(())
}

#[laravel::test]
async fn an_edit_renames_a_key_and_clears_its_limit(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Owner).await?;
    let sentry = key(&project, "Default", KeyKind::Sentry, None).await?;
    let key_url = format!("{}/{}", keys_url(project.id), sentry.id);

    app.patch(&key_url)
        .acting_as(&user)
        .json(json!({ "rate_limit_per_minute": 20 }))
        .header("x-inertia", "true")
        .await
        .assert_redirect();

    app.patch(&key_url)
        .acting_as(&user)
        .json(json!({ "name": "  Web app  ", "rate_limit_per_minute": null }))
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", json!({ "type": "success", "message": "Key saved." }));

    let changed = fresh(&sentry).await?;
    assert_eq!(changed.name, "Web app");
    assert_eq!(changed.rate_limit_per_minute, None);
    assert!(changed.is_active);

    Ok(())
}

#[laravel::test]
async fn a_revoke_and_an_enable_say_what_changed(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Admin).await?;
    let sentry = key(&project, "Default", KeyKind::Sentry, None).await?;
    let key_url = format!("{}/{}", keys_url(project.id), sentry.id);

    for (active, message) in [
        (false, "Key disabled. The ingest refuses it within 5 seconds."),
        (true, "Key enabled."),
    ] {
        app.patch(&key_url)
            .acting_as(&user)
            .json(json!({ "is_active": active }))
            .follow_redirects()
            .await
            .assert_inertia()
            .flash("toast", json!({ "type": "success", "message": message }));

        assert_eq!(fresh(&sentry).await?.is_active, active);
    }

    Ok(())
}

#[laravel::test]
async fn the_key_forms_refuse_bad_values(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Owner).await?;
    let sentry = key(&project, "Default", KeyKind::Sentry, None).await?;
    let keys = keys_url(project.id);

    // A Rollbar token needs a scope.
    app.post(&keys)
        .acting_as(&user)
        .from(&keys)
        .form([("name", "T"), ("kind", "rollbar")])
        .await
        .assert_invalid(&["scope"]);

    app.post(&keys)
        .acting_as(&user)
        .from(&keys)
        .form([("name", ""), ("kind", "other"), ("rate_limit_per_minute", "0")])
        .await
        .assert_invalid(&["name", "kind", "rate_limit_per_minute"]);

    app.post(&keys)
        .acting_as(&user)
        .from(&keys)
        .form([("name", "x".repeat(101))])
        .await
        .assert_invalid(&["name"]);

    app.patch(format!("{keys}/{}", sentry.id))
        .acting_as(&user)
        .from(&keys)
        .json(json!({ "name": "", "rate_limit_per_minute": 1_000_001 }))
        .header("x-inertia", "true")
        .await
        .assert_invalid(&["name", "rate_limit_per_minute"]);

    assert_eq!(ProjectKey::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_sentry_key_gets_no_scope(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Owner).await?;

    app.post(keys_url(project.id))
        .acting_as(&user)
        .form([
            ("name", "Second DSN"),
            ("kind", "sentry"),
            ("scope", "post_server_item"),
        ])
        .await
        .assert_redirect()
        .assert_session_missing("errors");

    let created = ProjectKey::query().first().await?.expect("the key exists");
    assert_eq!(created.kind, KeyKind::Sentry);
    assert_eq!(created.scope, None);
    assert_eq!(created.rate_limit_per_minute, None);

    Ok(())
}

/// An owner of one organization cannot write the keys of a project of another organization. Each
/// write answers 404, the same as for a project that does not exist, and changes nothing.
#[laravel::test]
async fn a_key_write_on_a_project_of_another_organization_answers_404(app: Application) -> laravel::Result<()> {
    let (user, _, _) = project_workspace(Role::Owner).await?;
    let foreign = other_project().await?;
    let foreign_key = key(&foreign, "Default", KeyKind::Sentry, None).await?;
    let base = format!("{}/{}", keys_url(foreign.id), foreign_key.id);

    app.post(keys_url(foreign.id))
        .acting_as(&user)
        .form([("name", "Mine"), ("kind", "sentry")])
        .await
        .assert_not_found();
    app.patch(&base)
        .acting_as(&user)
        .json(json!({ "name": "Taken", "is_active": false }))
        .await
        .assert_not_found();
    app.post(format!("{base}/rotate"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.post(format!("{base}/reveal"))
        .acting_as(&user)
        .with_session(json!({ PASSWORD_CONFIRMED_AT: laravel::now().timestamp().as_second() }))
        .await
        .assert_not_found();

    let unchanged = fresh(&foreign_key).await?;
    assert_eq!(unchanged.name, "Default");
    assert!(unchanged.is_active);
    assert_eq!(unchanged.public_key.as_str(), foreign_key.public_key.as_str());
    assert_eq!(ProjectKey::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_key_of_another_project_answers_404(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = project_workspace(Role::Owner).await?;
    let sibling = create!(app::models::Project::factory() {
        organization_id: organization.id,
        name: "Sibling",
        slug: "sibling",
    })
    .await?;
    let other = key(&sibling, "Default", KeyKind::Sentry, None).await?;
    let base = format!("{}/{}", keys_url(project.id), other.id);

    app.post(format!("{base}/rotate"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.patch(&base)
        .acting_as(&user)
        .json(json!({ "name": "Taken" }))
        .await
        .assert_not_found();
    app.post(format!("{base}/reveal"))
        .acting_as(&user)
        .with_session(json!({ PASSWORD_CONFIRMED_AT: laravel::now().timestamp().as_second() }))
        .await
        .assert_not_found();
    app.post(format!("/projects/{}/keys/abc/rotate", project.id))
        .acting_as(&user)
        .await
        .assert_not_found();

    assert_eq!(fresh(&other).await?.name, "Default");

    Ok(())
}

#[laravel::test]
async fn a_member_reads_the_keys_but_cannot_change_them(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let sentry = key(&project, "Default", KeyKind::Sentry, None).await?;
    let keys = keys_url(project.id);

    app.get(&keys)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can.manage", false);

    app.post(format!("{keys}/{}/rotate", sentry.id))
        .acting_as(&user)
        .await
        .assert_forbidden();
    app.patch(format!("{keys}/{}", sentry.id))
        .acting_as(&user)
        .json(json!({ "is_active": false }))
        .await
        .assert_forbidden();
    // The role check runs before the validation, so a bad body also gets 403.
    app.post(&keys)
        .acting_as(&user)
        .form([("name", "")])
        .await
        .assert_forbidden();

    let unchanged = fresh(&sentry).await?;
    assert_eq!(unchanged.public_key, sentry.public_key);
    assert!(unchanged.is_active);

    Ok(())
}

#[laravel::test]
async fn the_keys_page_masks_only_the_server_token_for_each_role(app: Application) -> laravel::Result<()> {
    let (_, organization, project) = project_workspace(Role::Owner).await?;
    key(&project, "Default", KeyKind::Sentry, None).await?;
    let server = key(&project, "Server", KeyKind::Rollbar, Some(KeyScope::PostServerItem)).await?;
    let client = key(&project, "Browser", KeyKind::Rollbar, Some(KeyScope::PostClientItem)).await?;
    let masked = format!("{}{}", &server.public_key[..4], "•".repeat(28));

    for role in [Role::Member, Role::Admin, Role::Owner] {
        let user = member_of(&organization, role).await?;
        let response = app.get(keys_url(project.id)).acting_as(&user).await;

        // Rollbar sorts before Sentry, then the order of creation.
        response
            .assert_inertia()
            .equals("keys.0.name", "Server")
            .equals("keys.0.public_key", &masked)
            .equals("keys.0.masked", true)
            .equals("keys.0.dsn", json!(null))
            .equals("keys.1.public_key", client.public_key.as_str())
            .equals("keys.1.masked", false)
            .equals("keys.2.kind", "sentry");
        assert!(!response.text().contains(server.public_key.as_str()), "{role:?} page");
    }

    Ok(())
}

#[laravel::test]
async fn a_new_or_rotated_server_token_shows_one_time(app: Application) -> laravel::Result<()> {
    let (admin, _, project) = project_workspace(Role::Admin).await?;
    let sentry = key(&project, "Default", KeyKind::Sentry, None).await?;
    let server = key(&project, "Server", KeyKind::Rollbar, Some(KeyScope::PostServerItem)).await?;
    let keys = keys_url(project.id);

    let rotated = app
        .post(format!("{keys}/{}/rotate", server.id))
        .acting_as(&admin)
        .from(&keys)
        .await;
    rotated.assert_redirect_to(&keys);
    let token = fresh(&server).await?.public_key.to_string();

    app.get(&keys)
        .acting_as(&admin)
        .with_cookies_from(&rotated)
        .await
        .assert_inertia()
        .flash(
            "server_token",
            json!({ "id": server.id, "name": "Server", "value": token }),
        )
        .flash("toast.type", "success");

    let next = app.get(&keys).acting_as(&admin).with_cookies_from(&rotated).await;
    next.assert_inertia().missing_flash("server_token");
    assert!(!next.text().contains(&token));

    // A DSN key and a browser token are public, and show on the page.
    app.post(&keys)
        .acting_as(&admin)
        .form([
            ("name", "Browser 2"),
            ("kind", "rollbar"),
            ("scope", "post_client_item"),
        ])
        .follow_redirects()
        .await
        .assert_inertia()
        .missing_flash("server_token")
        .flash("toast", json!({ "type": "success", "message": "Key created." }));
    app.post(format!("{keys}/{}/rotate", sentry.id))
        .acting_as(&admin)
        .follow_redirects()
        .await
        .assert_inertia()
        .missing_flash("server_token");

    let created = app
        .post(&keys)
        .acting_as(&admin)
        .form([("name", "Worker"), ("kind", "rollbar"), ("scope", "post_server_item")])
        .follow_redirects()
        .await;
    let worker = ProjectKey::query()
        .filter(ProjectKey::name.eq("Worker"))
        .first()
        .await?
        .expect("the worker token exists");
    created
        .assert_inertia()
        .flash("server_token.value", worker.public_key.as_str());

    Ok(())
}

#[laravel::test]
async fn an_admin_reveals_the_server_token_after_a_password_confirmation(app: Application) -> laravel::Result<()> {
    let (admin, organization, project) = project_workspace(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;
    let sentry = key(&project, "Default", KeyKind::Sentry, None).await?;
    let server = key(&project, "Server", KeyKind::Rollbar, Some(KeyScope::PostServerItem)).await?;
    let keys = keys_url(project.id);
    let reveal = format!("{keys}/{}/reveal", server.id);
    let confirmed = json!({ PASSWORD_CONFIRMED_AT: laravel::now().timestamp().as_second() });

    app.post(&reveal)
        .acting_as(&admin)
        .from(&keys)
        .await
        .assert_redirect_to("/user/confirm-password")
        .assert_session_has("url.intended", keys.as_str());

    // An old confirmation does not count.
    let expired = laravel::now().timestamp().as_second() - 10_801;
    app.post(&reveal)
        .acting_as(&admin)
        .with_session(json!({ PASSWORD_CONFIRMED_AT: expired }))
        .await
        .assert_redirect_to("/user/confirm-password");

    app.post(&reveal)
        .acting_as(&member)
        .with_session(confirmed.clone())
        .from(&keys)
        .await
        .assert_forbidden();

    let revealed = app
        .post(&reveal)
        .acting_as(&admin)
        .with_session(confirmed.clone())
        .from(&keys)
        .await;
    revealed.assert_redirect_to(&keys);
    assert_eq!(
        fresh(&server).await?.public_key,
        server.public_key,
        "a reveal does not rotate the key"
    );

    app.get(&keys)
        .acting_as(&admin)
        .with_cookies_from(&revealed)
        .await
        .assert_inertia()
        .flash(
            "server_token",
            json!({ "id": server.id, "name": "Server", "value": server.public_key.as_str() }),
        )
        .missing_flash("toast");

    // A DSN key is public, so it has nothing to reveal.
    app.post(format!("{keys}/{}/reveal", sentry.id))
        .acting_as(&admin)
        .with_session(confirmed)
        .await
        .assert_not_found();

    Ok(())
}

/// A Rollbar server token is a secret, so the debug output of a key (a log line, a panic message)
/// must not show its value.
#[laravel::test]
async fn the_debug_output_of_a_key_hides_the_value(_app: Application) -> laravel::Result<()> {
    let (_, _, project) = project_workspace(Role::Owner).await?;
    let server = key(&project, "Server", KeyKind::Rollbar, Some(KeyScope::PostServerItem)).await?;
    let loaded = fresh(&server).await?;

    for output in [format!("{server:?}"), format!("{loaded:?}")] {
        assert!(!output.contains(server.public_key.as_str()), "{output}");
        assert!(output.contains("KeyValue([redacted])"), "{output}");
    }

    Ok(())
}

/// The Mothtrap keys of the project: the server key, its full value, and the browser key.
async fn mothtrap_keys(project_id: ProjectId) -> laravel::Result<(ProjectKey, String, ProjectKey)> {
    let created = create_mothtrap_keys(project_id).await?;
    let browser = ProjectKey::query()
        .filter(
            ProjectKey::project_id.eq(project_id)
                & ProjectKey::kind.eq(KeyKind::Rustybar)
                & ProjectKey::scope.eq(KeyScope::Browser),
        )
        .first()
        .await?
        .expect("the browser key");
    assert_eq!(created.key.scope, Some(KeyScope::Server));

    Ok((created.key, created.value.to_string(), browser))
}

/// The hint of a server key on the pages: `mts_`, 28 dots and the last 4 characters of the key.
fn hint(server_key: &str) -> String {
    format!("mts_{}{}", "•".repeat(28), &server_key[32..])
}

#[laravel::test]
async fn the_database_holds_only_the_digest_of_a_server_key(_app: Application) -> laravel::Result<()> {
    let (_, _, project) = project_workspace(Role::Owner).await?;
    let (server, value, browser) = mothtrap_keys(project.id).await?;

    assert!(value.starts_with("mts_") && value.len() == 36);
    assert_eq!(Some(server.public_key.clone()), digest(&value));
    assert_ne!(server.public_key.as_str(), value);
    // A browser key is public, so it stays in clear text.
    assert!(browser.public_key.starts_with("mtp_") && browser.public_key.len() == 36);

    Ok(())
}

#[laravel::test]
async fn the_keys_page_shows_the_hint_of_the_server_key_and_the_browser_key(app: Application) -> laravel::Result<()> {
    let (_, organization, project) = project_workspace(Role::Owner).await?;
    let (server, value, browser) = mothtrap_keys(project.id).await?;
    key(&project, "Default", KeyKind::Sentry, None).await?;

    for role in [Role::Member, Role::Admin, Role::Owner] {
        let user = member_of(&organization, role).await?;
        let response = app.get(keys_url(project.id)).acting_as(&user).await;

        // The Mothtrap keys sort after the Rollbar tokens and before the Sentry keys.
        response
            .assert_inertia()
            .equals("mothtrap", json!({ "url": "http://localhost" }))
            .equals("keys.0.name", "Server key")
            .equals("keys.0.kind", "rustybar")
            .equals("keys.0.scope", "server")
            .equals("keys.0.public_key", hint(&value))
            .equals("keys.0.masked", true)
            .equals("keys.0.dsn", json!(null))
            .equals("keys.0.is_active", true)
            .equals("keys.0.rate_limit_per_minute", json!(null))
            .equals("keys.1.name", "Browser key")
            .equals("keys.1.scope", "browser")
            .equals("keys.1.public_key", browser.public_key.as_str())
            .equals("keys.1.masked", false)
            .equals("keys.2.kind", "sentry");
        assert!(!response.text().contains(&value), "{role:?} page");
        assert!(!response.text().contains(server.public_key.as_str()), "{role:?} page");
    }

    Ok(())
}

#[laravel::test]
async fn the_keys_page_shows_when_a_browser_page_sent_the_server_key(app: Application) -> laravel::Result<()> {
    let (admin, _, project) = project_workspace(Role::Admin).await?;
    let (server, _, browser) = mothtrap_keys(project.id).await?;
    let keys = keys_url(project.id);

    app.get(&keys)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("keys.0.browser_used_at", json!(null))
        .equals("keys.1.browser_used_at", json!(null));

    // The ingest wrote the last `server_key_in_browser` refusal of the server key.
    let refusal = |key: &ProjectKey| BrowserUse {
        key: key.public_key.as_str().to_owned(),
        at: 1_797_069_600,
    };
    server_key_in_browser::put(server.id, &refusal(&server)).await?;
    // A record of a browser key never shows: only a server key is a secret.
    server_key_in_browser::put(browser.id, &refusal(&browser)).await?;

    let page = app.get(&keys).acting_as(&admin).await;
    page.assert_inertia()
        .equals("keys.0.scope", "server")
        .equals("keys.0.browser_used_at", "2026-12-12T10:00:00Z")
        .equals("keys.1.browser_used_at", json!(null));
    // The page never gets the stored digest of the key.
    assert!(!page.text().contains(server.public_key.as_str()));

    // A rotate gives the key a new value, so the warning goes.
    app.post(format!("{keys}/{}/rotate", server.id))
        .acting_as(&admin)
        .from(&keys)
        .await
        .assert_redirect_to(&keys);
    app.get(&keys)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("keys.0.browser_used_at", json!(null));

    Ok(())
}

#[laravel::test]
async fn a_rotated_server_key_shows_one_time_and_keeps_its_prefix(app: Application) -> laravel::Result<()> {
    let (admin, _, project) = project_workspace(Role::Admin).await?;
    let (server, value, browser) = mothtrap_keys(project.id).await?;
    let keys = keys_url(project.id);

    let rotated = app
        .post(format!("{keys}/{}/rotate", server.id))
        .acting_as(&admin)
        .from(&keys)
        .await;
    rotated.assert_redirect_to(&keys);

    let page = app.get(&keys).acting_as(&admin).with_cookies_from(&rotated).await;
    let inertia = page.assert_inertia();
    inertia
        .flash("server_token.id", server.id)
        .flash("server_token.name", "Server key");
    let new_value = inertia.page().flash["server_token"]["value"]
        .as_str()
        .expect("the flash has the new key")
        .to_owned();
    assert!(new_value.starts_with("mts_") && new_value.len() == 36);
    assert_ne!(new_value, value);
    // The database holds the digest of the new key, and the page shows its hint.
    let stored = fresh(&server).await?.public_key;
    assert_eq!(Some(stored.clone()), digest(&new_value));
    inertia.equals("keys.0.public_key", hint(&new_value));

    // The next page has no flash, and no copy of the key.
    let next = app.get(&keys).acting_as(&admin).with_cookies_from(&page).await;
    next.assert_inertia().missing_flash("server_token");
    assert!(!next.text().contains(&new_value));
    assert!(!next.text().contains(stored.as_str()));

    // A browser key is public, so a rotate shows it on the page with no flash.
    app.post(format!("{keys}/{}/rotate", browser.id))
        .acting_as(&admin)
        .follow_redirects()
        .await
        .assert_inertia()
        .missing_flash("server_token");
    let new_browser = fresh(&browser).await?.public_key;
    assert_ne!(new_browser, browser.public_key);
    assert!(new_browser.starts_with("mtp_") && new_browser.len() == 36);

    Ok(())
}

#[laravel::test]
async fn a_server_key_has_no_reveal_and_an_admin_disables_and_limits_it(app: Application) -> laravel::Result<()> {
    let (admin, _, project) = project_workspace(Role::Admin).await?;
    let (server, _, browser) = mothtrap_keys(project.id).await?;
    let keys = keys_url(project.id);
    let confirmed = json!({ PASSWORD_CONFIRMED_AT: laravel::now().timestamp().as_second() });

    // The database holds only the digest of a server key, so nobody can see it again. A
    // browser key is public, so it has nothing to reveal.
    for key in [&server, &browser] {
        app.post(format!("{keys}/{}/reveal", key.id))
            .acting_as(&admin)
            .with_session(confirmed.clone())
            .await
            .assert_not_found();
    }

    let key_url = format!("{keys}/{}", server.id);
    app.patch(&key_url)
        .acting_as(&admin)
        .from(&keys)
        .json(json!({ "is_active": false, "rate_limit_per_minute": 100 }))
        .header("x-inertia", "true")
        .await
        .assert_redirect_to(&keys);
    let changed = fresh(&server).await?;
    assert!(!changed.is_active);
    assert_eq!(changed.rate_limit_per_minute, Some(100));
    assert_eq!(changed.public_key, server.public_key);

    Ok(())
}

#[laravel::test]
async fn the_form_adds_only_a_sentry_key_or_a_rollbar_token(app: Application) -> laravel::Result<()> {
    let (admin, _, project) = project_workspace(Role::Owner).await?;
    let keys = keys_url(project.id);

    app.post(&keys)
        .acting_as(&admin)
        .from(&keys)
        .form([("name", "Second"), ("kind", "rustybar"), ("scope", "server")])
        .await
        .assert_redirect_to(&keys)
        .assert_invalid(&["kind", "scope"]);
    app.post(&keys)
        .acting_as(&admin)
        .from(&keys)
        .form([("name", "Token"), ("kind", "rollbar"), ("scope", "browser")])
        .await
        .assert_redirect_to(&keys)
        .assert_invalid(&["scope"])
        .assert_valid(&["kind"]);
    assert_eq!(
        ProjectKey::query()
            .filter(ProjectKey::project_id.eq(project.id))
            .count()
            .await?,
        0
    );

    Ok(())
}

// ---- The allowed origins of a browser key ----

/// The stored list of allowed origins of a key, or `None`.
async fn stored_origins(key: &ProjectKey) -> laravel::Result<Option<Vec<String>>> {
    Ok(fresh(key).await?.allowed_origins_list())
}

#[laravel::test]
async fn a_browser_key_saves_its_allowed_origins(app: Application) -> laravel::Result<()> {
    let (admin, _, project) = project_workspace(Role::Admin).await?;
    let (_, _, browser) = mothtrap_keys(project.id).await?;
    let keys = keys_url(project.id);
    let key_url = format!("{keys}/{}", browser.id);

    app.patch(&key_url)
        .acting_as(&admin)
        .from(&keys)
        .json(json!({
            "allowed_origins": [
                " HTTPS://App.Example.com/ ",
                "https://*.example.com",
                "http://localhost:5173",
                "https://app.example.com:443",
                "",
            ]
        }))
        .header("x-inertia", "true")
        .await
        .assert_redirect_to(&keys)
        .assert_session_missing("errors");

    // Lowercase, no trailing slash, no default port, no empty entry and no duplicate.
    let saved = vec![
        "https://app.example.com".to_owned(),
        "https://*.example.com".to_owned(),
        "http://localhost:5173".to_owned(),
    ];
    assert_eq!(stored_origins(&browser).await?, Some(saved.clone()));
    assert_eq!(
        fresh(&browser).await?.public_key,
        browser.public_key,
        "the key keeps its value"
    );

    // The keys come oldest first: the server key, then the browser key.
    app.get(&keys)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("keys.1.id", browser.id)
        .equals("keys.1.allowed_origins", json!(saved))
        .equals("keys.0.allowed_origins", json!(null));

    // An empty list clears the list, and so does null.
    for clear in [json!([]), json!(null)] {
        app.patch(&key_url)
            .acting_as(&admin)
            .json(json!({ "allowed_origins": ["https://app.example.com"] }))
            .header("x-inertia", "true")
            .await
            .assert_redirect();
        app.patch(&key_url)
            .acting_as(&admin)
            .json(json!({ "allowed_origins": clear }))
            .header("x-inertia", "true")
            .await
            .assert_redirect()
            .assert_session_missing("errors");
        assert_eq!(stored_origins(&browser).await?, None, "{clear}");
    }

    // A change of the name keeps the list.
    app.patch(&key_url)
        .acting_as(&admin)
        .json(json!({ "allowed_origins": ["https://app.example.com"] }))
        .header("x-inertia", "true")
        .await
        .assert_redirect();
    app.patch(&key_url)
        .acting_as(&admin)
        .json(json!({ "name": "Shop front end" }))
        .header("x-inertia", "true")
        .await
        .assert_redirect();
    assert_eq!(
        stored_origins(&browser).await?,
        Some(vec!["https://app.example.com".to_owned()])
    );

    Ok(())
}

#[laravel::test]
async fn only_a_browser_key_can_have_allowed_origins(app: Application) -> laravel::Result<()> {
    let (owner, _, project) = project_workspace(Role::Owner).await?;
    let (server, _, _) = mothtrap_keys(project.id).await?;
    let sentry = key(&project, "Default", KeyKind::Sentry, None).await?;
    let rollbar = key(&project, "Token", KeyKind::Rollbar, Some(KeyScope::PostClientItem)).await?;
    let keys = keys_url(project.id);

    for other in [&server, &sentry, &rollbar] {
        app.patch(format!("{keys}/{}", other.id))
            .acting_as(&owner)
            .from(&keys)
            .json(json!({ "allowed_origins": ["https://app.example.com"] }))
            .header("x-inertia", "true")
            .await
            .assert_invalid(&["allowed_origins"]);
        assert_eq!(stored_origins(other).await?, None);
    }

    // An empty list changes nothing, so a server key accepts it.
    app.patch(format!("{keys}/{}", server.id))
        .acting_as(&owner)
        .json(json!({ "allowed_origins": [] }))
        .header("x-inertia", "true")
        .await
        .assert_redirect()
        .assert_session_missing("errors");

    Ok(())
}

#[laravel::test]
async fn bad_allowed_origins_are_refused(app: Application) -> laravel::Result<()> {
    let (owner, _, project) = project_workspace(Role::Owner).await?;
    let (_, _, browser) = mothtrap_keys(project.id).await?;
    let keys = keys_url(project.id);
    let key_url = format!("{keys}/{}", browser.id);

    let bad = [
        "example.com",
        "ftp://example.com",
        "http://example.com",
        "https://example.com/path",
        "https://example.com/?a=1",
        "https://example.com#top",
        "https://user@example.com",
        "https://example.com:0",
        "https://example.com:99999",
        "https://exa mple.com",
        "https://-example.com",
        "https://bücher.example",
        "https://[::1]",
        "*",
        "https://*",
        "https://*.com",
        "https://*.*.example.com",
        "https://shop.*.example.com",
        "http://*.localhost",
        "null",
    ];
    for entry in bad {
        app.patch(&key_url)
            .acting_as(&owner)
            .from(&keys)
            .json(json!({ "allowed_origins": [entry] }))
            .header("x-inertia", "true")
            .await
            .assert_invalid(&["allowed_origins"]);
    }

    // At most 20 entries.
    let many: Vec<String> = (0..21).map(|n| format!("https://app{n}.example.com")).collect();
    app.patch(&key_url)
        .acting_as(&owner)
        .from(&keys)
        .json(json!({ "allowed_origins": many }))
        .header("x-inertia", "true")
        .await
        .assert_invalid(&["allowed_origins"]);

    assert_eq!(stored_origins(&browser).await?, None);

    Ok(())
}

#[laravel::test]
async fn allowed_origins_on_a_key_of_another_organization_answer_404(app: Application) -> laravel::Result<()> {
    let (owner, _, _) = project_workspace(Role::Owner).await?;
    let foreign = other_project().await?;
    let (_, _, browser) = mothtrap_keys(foreign.id).await?;

    app.patch(format!("{}/{}", keys_url(foreign.id), browser.id))
        .acting_as(&owner)
        .json(json!({ "allowed_origins": ["https://evil.example"] }))
        .await
        .assert_not_found();
    assert_eq!(stored_origins(&browser).await?, None);

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_change_the_allowed_origins(app: Application) -> laravel::Result<()> {
    let (member, _, project) = project_workspace(Role::Member).await?;
    let (_, _, browser) = mothtrap_keys(project.id).await?;

    app.patch(format!("{}/{}", keys_url(project.id), browser.id))
        .acting_as(&member)
        .json(json!({ "allowed_origins": ["https://app.example.com"] }))
        .await
        .assert_forbidden();
    assert_eq!(stored_origins(&browser).await?, None);

    Ok(())
}
