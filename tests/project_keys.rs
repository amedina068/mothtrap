//! The keys page and the key actions. Ports `ProjectPagesTest` (keys), `ServerTokenVisibilityTest`
//! (keys page) and `PagePropsSecretsTest` (server token flash) of the PHP app. v0.9.0 removed the
//! form that added a Sentry key or a Rollbar token, and the Reveal of a Rollbar server token. The
//! rows of these keys stay in the table, but the page does not show them.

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
    let browser = key(&project, "Browser", KeyKind::Rustybar, Some(KeyScope::Browser)).await?;
    let keys = keys_url(project.id);

    app.get(&keys)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("projects/Keys")
        .equals("project", json!({ "id": project.id, "name": "Checkout" }))
        .equals("keys.0.public_key", browser.public_key.as_str())
        .equals("keys.0.masked", false)
        .equals("keys.0.scope", "browser")
        .equals("keys.0.is_active", true)
        .missing("keys.0.dsn")
        .missing("rollbar")
        .missing("scopes")
        .equals("can.manage", true);

    let key_url = format!("{keys}/{}", browser.id);

    app.patch(&key_url)
        .acting_as(&user)
        .from(&keys)
        .json(json!({ "is_active": false }))
        .header("x-inertia", "true")
        .await
        .assert_redirect_to(&keys);
    assert!(!fresh(&browser).await?.is_active);

    app.patch(&key_url)
        .acting_as(&user)
        .from(&keys)
        .json(json!({ "rate_limit_per_minute": 50 }))
        .header("x-inertia", "true")
        .await
        .assert_redirect_to(&keys);
    let changed = fresh(&browser).await?;
    assert_eq!(changed.rate_limit_per_minute, Some(50));
    assert!(!changed.is_active, "a missing field keeps its value");

    app.post(format!("{key_url}/rotate"))
        .acting_as(&user)
        .from(&keys)
        .await
        .assert_redirect_to(&keys);
    let rotated = fresh(&browser).await?.public_key;
    assert_ne!(rotated, browser.public_key);
    assert!(rotated.starts_with("mtp_") && rotated.len() == 36);

    Ok(())
}
#[laravel::test]
async fn an_edit_renames_a_key_and_clears_its_limit(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Owner).await?;
    let target = key(&project, "Default", KeyKind::Rustybar, Some(KeyScope::Browser)).await?;
    let key_url = format!("{}/{}", keys_url(project.id), target.id);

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

    let changed = fresh(&target).await?;
    assert_eq!(changed.name, "Web app");
    assert_eq!(changed.rate_limit_per_minute, None);
    assert!(changed.is_active);

    Ok(())
}

#[laravel::test]
async fn a_revoke_and_an_enable_say_what_changed(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Admin).await?;
    let target = key(&project, "Default", KeyKind::Rustybar, Some(KeyScope::Browser)).await?;
    let key_url = format!("{}/{}", keys_url(project.id), target.id);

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

        assert_eq!(fresh(&target).await?.is_active, active);
    }

    Ok(())
}

#[laravel::test]
async fn the_key_forms_refuse_bad_values(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Owner).await?;
    let browser = key(&project, "Default", KeyKind::Rustybar, Some(KeyScope::Browser)).await?;
    let keys = keys_url(project.id);

    app.patch(format!("{keys}/{}", browser.id))
        .acting_as(&user)
        .from(&keys)
        .json(json!({ "name": "", "rate_limit_per_minute": 1_000_001 }))
        .header("x-inertia", "true")
        .await
        .assert_invalid(&["name", "rate_limit_per_minute"]);
    app.patch(format!("{keys}/{}", browser.id))
        .acting_as(&user)
        .from(&keys)
        .json(json!({ "name": "x".repeat(101) }))
        .header("x-inertia", "true")
        .await
        .assert_invalid(&["name"]);

    assert_eq!(fresh(&browser).await?.name, "Default");
    assert_eq!(ProjectKey::query().count().await?, 1);

    Ok(())
}

/// `POST /projects/{project}/keys` makes only a Mothtrap server key, for each body.
#[laravel::test]
async fn a_new_key_is_always_a_mothtrap_server_key(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Owner).await?;

    app.post(keys_url(project.id))
        .acting_as(&user)
        .form([("name", "Second DSN"), ("kind", "sentry"), ("scope", "browser")])
        .await
        .assert_redirect();

    let keys = ProjectKey::query().get().await?;
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].name, "Server key");
    assert_eq!(keys[0].kind, KeyKind::Rustybar);
    assert_eq!(keys[0].scope, Some(KeyScope::Server));

    Ok(())
}

/// An owner of one organization cannot write the keys of a project of another organization. Each
/// write answers 404, the same as for a project that does not exist, and changes nothing.
#[laravel::test]
async fn a_key_write_on_a_project_of_another_organization_answers_404(app: Application) -> laravel::Result<()> {
    let (user, _, _) = project_workspace(Role::Owner).await?;
    let foreign = other_project().await?;
    let foreign_key = key(&foreign, "Default", KeyKind::Rustybar, Some(KeyScope::Browser)).await?;
    let base = format!("{}/{}", keys_url(foreign.id), foreign_key.id);
    app.patch(&base)
        .acting_as(&user)
        .json(json!({ "name": "Taken", "is_active": false }))
        .await
        .assert_not_found();
    app.post(format!("{base}/rotate"))
        .acting_as(&user)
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
    let other = key(&sibling, "Default", KeyKind::Rustybar, Some(KeyScope::Browser)).await?;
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
    app.post(format!("/projects/{}/keys/abc/rotate", project.id))
        .acting_as(&user)
        .await
        .assert_not_found();

    assert_eq!(fresh(&other).await?.name, "Default");

    Ok(())
}

/// The setup guide adds a server key when the first one is gone. The app with the old key keeps
/// its key.
#[laravel::test]
async fn a_new_server_key_does_not_stop_the_old_one(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Admin).await?;
    let old = key(&project, "Server key", KeyKind::Rustybar, Some(KeyScope::Server)).await?;
    let keys = keys_url(project.id);
    let guide = format!("/projects/{}/first-event", project.id);

    let response = app.post(&keys).acting_as(&user).from(&guide).await;
    response.assert_redirect_to(&guide);
    let page = app.get(&guide).acting_as(&user).with_cookies_from(&response).await;
    let inertia = page.assert_inertia();
    inertia.flash("server_token.project_id", project.id);
    inertia.flash("server_token.name", "Server key 2").flash(
        "toast",
        json!({ "type": "success", "message": "Server key 2 is ready. The other keys did not change." }),
    );
    let value = inertia.page().flash["server_token"]["value"]
        .as_str()
        .expect("the key")
        .to_owned();

    let new = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id) & ProjectKey::name.eq("Server key 2"))
        .first()
        .await?
        .expect("the new key");
    assert_eq!(Some(new.public_key), digest(&value));
    assert!(new.is_active);
    assert_eq!(new.scope, Some(KeyScope::Server));
    let unchanged = fresh(&old).await?;
    assert_eq!(unchanged.public_key, old.public_key);
    assert!(unchanged.is_active);

    // The next page has no key.
    let again = app.get(&guide).acting_as(&user).with_cookies_from(&page).await;
    assert!(!again.text().contains(&value));

    Ok(())
}

#[laravel::test]
async fn a_member_reads_the_keys_but_cannot_change_them(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let target = key(&project, "Default", KeyKind::Rustybar, Some(KeyScope::Browser)).await?;
    let keys = keys_url(project.id);

    app.get(&keys)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can.manage", false);

    app.post(format!("{keys}/{}/rotate", target.id))
        .acting_as(&user)
        .await
        .assert_forbidden();
    app.post(&keys).acting_as(&user).await.assert_forbidden();
    assert_eq!(ProjectKey::query().count().await?, 1);
    app.patch(format!("{keys}/{}", target.id))
        .acting_as(&user)
        .json(json!({ "is_active": false }))
        .await
        .assert_forbidden();
    // The role check runs before the validation, so a bad body also gets 403.
    app.patch(format!("{keys}/{}", target.id))
        .acting_as(&user)
        .json(json!({ "name": "" }))
        .await
        .assert_forbidden();

    let unchanged = fresh(&target).await?;
    assert_eq!(unchanged.public_key, target.public_key);
    assert!(unchanged.is_active);

    Ok(())
}

#[laravel::test]
async fn the_keys_page_shows_no_old_sentry_or_rollbar_key(app: Application) -> laravel::Result<()> {
    let (_, organization, project) = project_workspace(Role::Owner).await?;
    let old = [
        key(&project, "Default", KeyKind::Sentry, None).await?,
        key(&project, "Server", KeyKind::Rollbar, Some(KeyScope::PostServerItem)).await?,
        key(&project, "Browser", KeyKind::Rollbar, Some(KeyScope::PostClientItem)).await?,
    ];
    let (_, _, browser) = mothtrap_keys(project.id).await?;
    let admin = member_of(&organization, Role::Admin).await?;

    for role in [Role::Member, Role::Admin, Role::Owner] {
        let user = member_of(&organization, role).await?;
        let response = app.get(keys_url(project.id)).acting_as(&user).await;

        response
            .assert_inertia()
            .has_count("keys", 2)
            .equals("keys.1.public_key", browser.public_key.as_str());
        for key in &old {
            assert!(!response.text().contains(key.public_key.as_str()), "{role:?} page");
        }
    }

    // An old key answers 404 on each key route, and does not change.
    let keys = keys_url(project.id);
    for key in &old {
        app.patch(format!("{keys}/{}", key.id))
            .acting_as(&admin)
            .json(json!({ "is_active": false }))
            .await
            .assert_not_found();
        app.post(format!("{keys}/{}/rotate", key.id))
            .acting_as(&admin)
            .await
            .assert_not_found();
        let unchanged = fresh(key).await?;
        assert!(unchanged.is_active);
        assert_eq!(unchanged.public_key, key.public_key);
    }

    Ok(())
}
/// A key value can be a secret, so the debug output of a key (a log line, a panic message) must
/// not show its value.
#[laravel::test]
async fn the_debug_output_of_a_key_hides_the_value(_app: Application) -> laravel::Result<()> {
    let (_, _, project) = project_workspace(Role::Owner).await?;
    let server = key(&project, "Server", KeyKind::Rustybar, Some(KeyScope::Browser)).await?;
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

    for role in [Role::Member, Role::Admin, Role::Owner] {
        let user = member_of(&organization, role).await?;
        let response = app.get(keys_url(project.id)).acting_as(&user).await;

        response
            .assert_inertia()
            .equals("mothtrap", json!({ "url": "http://localhost" }))
            .equals("keys.0.name", "Server key")
            .equals("keys.0.kind", "rustybar")
            .equals("keys.0.scope", "server")
            .equals("keys.0.public_key", hint(&value))
            .equals("keys.0.masked", true)
            .missing("keys.0.dsn")
            .equals("keys.0.is_active", true)
            .equals("keys.0.rate_limit_per_minute", json!(null))
            .equals("keys.1.name", "Browser key")
            .equals("keys.1.scope", "browser")
            .equals("keys.1.public_key", browser.public_key.as_str())
            .equals("keys.1.masked", false)
            .has_count("keys", 2);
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
async fn an_admin_disables_and_limits_a_server_key(app: Application) -> laravel::Result<()> {
    let (admin, _, project) = project_workspace(Role::Admin).await?;
    let (server, _, browser) = mothtrap_keys(project.id).await?;
    let keys = keys_url(project.id);
    let confirmed = json!({ PASSWORD_CONFIRMED_AT: laravel::now().timestamp().as_second() });

    // v0.9.0 removed the Reveal route of the Rollbar server token.
    for key in [&server, &browser] {
        let answer = app
            .post(format!("{keys}/{}/reveal", key.id))
            .acting_as(&admin)
            .with_session(confirmed.clone())
            .await;
        assert!(!answer.status().is_success(), "{}", answer.status());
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
    let keys = keys_url(project.id);

    for other in [&server] {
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
