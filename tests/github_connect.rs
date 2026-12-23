//! The GitHub App connection of slice G3 (`.council/github-integration/PLAN.md`, section 10): the
//! Integrations page, the manifest flow, the install step and the repository picker. Each GitHub
//! call goes to the fake client.

mod github_support;
mod support;

use app::integrations::github::http::FakeAnswer;
use app::models::{GithubApp, GithubInstallation, ProjectRepository, Role, User};
use github_support::*;
use laravel::db;
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::{member_of, workspace};

fn public_app() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "https://errors.example.com")
        .create()
}

async fn instance_owner(role: Role) -> laravel::Result<(User, app::models::Organization, app::models::Project)> {
    let (mut user, organization, project) = workspace(role).await?;
    update!(user { is_owner: true }).await?;

    Ok((user, organization, project))
}

fn app_form(extra: &Value) -> Value {
    let mut form = json!({
        "account_type": "user",
        "organization": null,
        "host": null,
        "name": "Mothtrap errors.example.com",
        "public": false,
    });
    form.as_object_mut()
        .expect("an object")
        .extend(extra.as_object().cloned().unwrap_or_default());

    form
}

/// The value of the `state` parameter of a URL.
fn state_of(url: &str) -> String {
    url.split("state=")
        .nth(1)
        .expect("a state")
        .split('&')
        .next()
        .unwrap()
        .to_owned()
}

fn location(response: &TestResponse) -> String {
    response
        .header("x-inertia-location")
        .or_else(|| response.header("location"))
        .expect("a location")
        .to_owned()
}

#[laravel::test]
async fn only_the_instance_owner_can_create_the_app(app: Application) -> laravel::Result<()> {
    let (owner, organization, _) = instance_owner(Role::Owner).await?;
    let admin = member_of(&organization, Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;

    app.get("/integrations")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .component("integrations/Index")
        .equals("can.create_app", true)
        .equals("can.connect", true)
        .equals("github.apps", json!([]));
    app.get("/integrations")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("can.create_app", false)
        .equals("can.connect", true);
    app.get("/integrations")
        .acting_as(&member)
        .await
        .assert_inertia()
        .equals("can.create_app", false)
        .equals("can.connect", false);

    for user in [&admin, &member] {
        app.post("/integrations/github/app")
            .acting_as(user)
            .json(app_form(&json!({})))
            .await
            .assert_forbidden();
        app.get("/integrations/github/app/callback?code=abc&state=x")
            .acting_as(user)
            .await
            .assert_forbidden();
    }

    Ok(())
}

#[laravel::test(app = public_app)]
async fn the_manifest_form_has_the_urls_of_app_url_and_the_permissions(app: Application) -> laravel::Result<()> {
    let (owner, _, _) = instance_owner(Role::Owner).await?;

    let stored = app
        .post("/integrations/github/app")
        .acting_as(&owner)
        .json(app_form(
            &json!({ "account_type": "organization", "organization": "acme", "public": true }),
        ))
        .await;
    stored.assert_redirect_to("/integrations/github/app/create");

    let response = app
        .get("/integrations/github/app/create")
        .acting_as(&owner)
        .with_cookies_from(&stored)
        .await;
    // The page posts the manifest to GitHub, so its CSP allows that form action.
    let csp = response
        .header("content-security-policy")
        .unwrap_or_default()
        .to_owned();
    assert!(
        csp.contains("form-action 'self' https://errors.example.com https://github.com;"),
        "{csp}"
    );
    let page = response.assert_ok().assert_inertia();
    page.component("integrations/GithubManifest")
        .equals("details.reachable", true);
    let action = page
        .prop("action")
        .and_then(Value::as_str)
        .expect("an action")
        .to_owned();
    assert!(
        action.starts_with("https://github.com/organizations/acme/settings/apps/new?state="),
        "{action}"
    );
    let manifest: Value =
        serde_json::from_str(page.prop("manifest").and_then(Value::as_str).expect("a manifest")).expect("JSON");

    assert_eq!(manifest["name"], "Mothtrap errors.example.com");
    assert_eq!(manifest["url"], "https://errors.example.com");
    assert_eq!(
        manifest["hook_attributes"],
        json!({ "url": "https://errors.example.com/api/integrations/github/webhook", "active": true })
    );
    assert_eq!(
        manifest["redirect_url"],
        "https://errors.example.com/integrations/github/app/callback"
    );
    assert_eq!(
        manifest["setup_url"],
        "https://errors.example.com/integrations/github/setup"
    );
    assert_eq!(
        manifest["callback_urls"],
        json!(["https://errors.example.com/integrations/github/setup"])
    );
    assert_eq!(manifest["request_oauth_on_install"], true);
    assert_eq!(manifest["setup_on_update"], true);
    assert_eq!(manifest["public"], true);
    assert_eq!(
        manifest["default_permissions"],
        json!({ "metadata": "read", "contents": "read", "issues": "write", "pull_requests": "read" })
    );
    assert_eq!(
        manifest["default_events"],
        json!(["push", "pull_request", "repository"])
    );

    Ok(())
}

/// The browser reads the CSP only when it loads a document. An Inertia visit keeps the old
/// document, whose CSP has no GitHub host, so the browser blocks the form.
#[laravel::test(app = public_app)]
async fn an_inertia_visit_of_the_manifest_page_loads_a_new_document(app: Application) -> laravel::Result<()> {
    let (owner, _, _) = instance_owner(Role::Owner).await?;
    let stored = app
        .post("/integrations/github/app")
        .acting_as(&owner)
        .header("x-inertia", "true")
        .json(app_form(&json!({})))
        .await;
    stored.assert_redirect_to("/integrations/github/app/create");

    // With another asset version, the framework answers 409 for each page. So send the same one.
    let version = app
        .get("/integrations")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .page()
        .version
        .clone();
    let visit = app
        .get("/integrations/github/app/create")
        .acting_as(&owner)
        .header("x-inertia", "true")
        .header("x-inertia-version", &version)
        .with_cookies_from(&stored)
        .await;
    visit
        .assert_status(409)
        .assert_header("x-inertia-location", "/integrations/github/app/create")
        .assert_header_missing("x-inertia");
    assert_eq!(visit.text(), "");

    // The new document has the host in its CSP, and the state of the setup still works.
    let page = app
        .get("/integrations/github/app/create")
        .acting_as(&owner)
        .with_cookies_from(&stored)
        .await;
    page.assert_ok();
    let csp = page.header("content-security-policy").unwrap_or_default();
    assert!(
        csp.contains("form-action 'self' https://errors.example.com https://github.com;"),
        "{csp}"
    );

    // Each other page keeps the strict CSP and stays an Inertia visit.
    let index = app
        .get("/integrations")
        .acting_as(&owner)
        .header("x-inertia", "true")
        .header("x-inertia-version", &version)
        .await;
    let csp = index.header("content-security-policy").unwrap_or_default();
    assert!(csp.contains("form-action 'self' https://errors.example.com;"), "{csp}");
    index.assert_ok();

    Ok(())
}

/// A GitHub Enterprise Server host goes into the CSP of the page too.
#[laravel::test(app = public_app)]
async fn an_enterprise_host_is_in_the_csp_of_the_manifest_page(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    http.dns("github.corp.example", &["10.1.2.3"]);
    let (owner, _, _) = instance_owner(Role::Owner).await?;
    let stored = app
        .post("/integrations/github/app")
        .acting_as(&owner)
        .json(app_form(&json!({ "host": "github.corp.example" })))
        .await;
    let page = app
        .get("/integrations/github/app/create")
        .acting_as(&owner)
        .with_cookies_from(&stored)
        .await;
    let csp = page.header("content-security-policy").unwrap_or_default();
    assert!(
        csp.contains("form-action 'self' https://errors.example.com https://github.corp.example;"),
        "{csp}"
    );

    Ok(())
}

#[laravel::test(app = public_app)]
async fn the_manifest_page_explains_the_app_and_expires(app: Application) -> laravel::Result<()> {
    let (owner, _, _) = instance_owner(Role::Owner).await?;
    let stored = app
        .post("/integrations/github/app")
        .acting_as(&owner)
        .json(app_form(&json!({})))
        .await;
    let page = app
        .get("/integrations/github/app/create")
        .acting_as(&owner)
        .with_cookies_from(&stored)
        .await
        .assert_inertia();
    page.equals("details.return_url", "https://errors.example.com")
        .equals("permissions.2.name", "Issues")
        .equals("permissions.2.access", "write");
    let expires_in = page.prop("expires_in").and_then(Value::as_i64).unwrap();
    assert!((590..=600).contains(&expires_in), "{expires_in}");

    // An expired setup says so. It does not only go back to the list.
    app.travel(11.minutes());
    app.get("/integrations/github/app/create")
        .acting_as(&owner)
        .with_cookies_from(&stored)
        .await
        .assert_redirect_to("/integrations")
        .assert_session_has(
            "inertia.flash_data.github_notice.title",
            json!("The setup of the GitHub App expired."),
        );

    Ok(())
}

/// The page names the next step: the install, then the first project with no picked repository.
#[laravel::test]
async fn the_page_counts_the_projects_with_a_picked_repository(app: Application) -> laravel::Result<()> {
    let github = github_app().await?;
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let (_, other, other_project) = workspace(Role::Owner).await?;
    let progress = async || app.get("/integrations").acting_as(&admin).await.assert_inertia();

    progress()
        .await
        .equals("github.projects.total", 1)
        .equals("github.projects.linked", 0)
        .equals("github.projects.next.name", project.name.as_str());

    // A typed repository has no installation. The link of another organization does not count.
    let mut link = linked_repository(&project, None).await?;
    let other_installation = installation_with_id(&github, &other, 888).await?;
    linked_repository(&other_project, Some(&other_installation)).await?;
    progress().await.equals("github.projects.linked", 0);

    let mut installation = installation(&github, &organization).await?;
    update!(link {
        github_installation_id: Some(installation.id)
    })
    .await?;
    progress()
        .await
        .equals("github.projects.linked", 1)
        .equals("github.projects.next", json!(null));

    // The webhook changes only the installation, not the link.
    let now = laravel::now().timestamp();
    update!(installation {
        suspended_at: Some(now)
    })
    .await?;
    progress()
        .await
        .equals("github.projects.linked", 0)
        .equals("github.projects.next.name", project.name.as_str());
    update!(installation {
        suspended_at: None::<laravel::time::Timestamp>,
        removed_at: Some(now)
    })
    .await?;
    progress().await.equals("github.projects.linked", 0);

    // A new install does not repair a link that points to the removed installation.
    let again = installation_with_id(&github, &organization, 999).await?;
    progress()
        .await
        .equals("github.installations.1.state", "active")
        .equals("github.projects.linked", 0)
        .equals("github.projects.next.name", project.name.as_str());
    update!(link {
        github_installation_id: Some(again.id)
    })
    .await?;
    progress().await.equals("github.projects.linked", 1);

    // The other conditions of the features that read the repository.
    update!(link {
        web_url: "https://github.corp.example"
    })
    .await?;
    progress().await.equals("github.projects.linked", 0);
    update!(link {
        web_url: "https://github.com",
        github_repository_id: None::<i64>
    })
    .await?;
    progress().await.equals("github.projects.linked", 0);
    update!(link {
        github_repository_id: Some(REPOSITORY_ID),
        access_lost_at: Some(now)
    })
    .await?;
    progress().await.equals("github.projects.linked", 0);

    Ok(())
}

#[laravel::test]
async fn with_a_localhost_app_url_the_hook_is_inactive(app: Application) -> laravel::Result<()> {
    let (owner, _, _) = instance_owner(Role::Owner).await?;

    app.get("/integrations")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("github.reachable", false);

    let stored = app
        .post("/integrations/github/app")
        .acting_as(&owner)
        .json(app_form(&json!({})))
        .await;
    let page = app
        .get("/integrations/github/app/create")
        .acting_as(&owner)
        .with_cookies_from(&stored)
        .await
        .assert_inertia();

    page.equals("details.reachable", false);
    let manifest: Value = serde_json::from_str(page.prop("manifest").and_then(Value::as_str).unwrap()).unwrap();
    assert_eq!(manifest["hook_attributes"]["active"], false);
    assert!(
        page.prop("action")
            .and_then(Value::as_str)
            .unwrap()
            .starts_with("https://github.com/settings/apps/new?state=")
    );

    Ok(())
}

#[laravel::test]
async fn a_metadata_host_is_refused_for_github_enterprise(app: Application) -> laravel::Result<()> {
    let _http = fake_github(&app);
    let (owner, _, _) = instance_owner(Role::Owner).await?;

    app.post("/integrations/github/app")
        .acting_as(&owner)
        .json(app_form(&json!({ "host": "169.254.169.254" })))
        .await
        .assert_invalid(&["host"]);
    app.post("/integrations/github/app")
        .acting_as(&owner)
        .json(app_form(&json!({ "account_type": "organization", "organization": "" })))
        .await
        .assert_invalid(&["organization"]);

    Ok(())
}

/// The owner starts the manifest flow, and gets the state of the GitHub form.
async fn start_manifest(app: &Application, owner: &User) -> (TestResponse, String) {
    let stored = app
        .post("/integrations/github/app")
        .acting_as(owner)
        .json(app_form(&json!({})))
        .await;
    let page = app
        .get("/integrations/github/app/create")
        .acting_as(owner)
        .with_cookies_from(&stored)
        .await
        .assert_inertia();
    let state = state_of(page.prop("action").and_then(Value::as_str).unwrap());

    (stored, state)
}

fn conversion() -> FakeAnswer {
    FakeAnswer::json(
        201,
        &json!({
            "id": APP_ID,
            "slug": "mothtrap-localhost",
            "name": "Mothtrap localhost",
            "client_id": "Iv23liTestClient",
            "client_secret": CLIENT_SECRET,
            "webhook_secret": WEBHOOK_SECRET,
            "pem": private_key(),
            "owner": { "login": "acme", "type": "Organization" },
            "html_url": "https://github.com/apps/mothtrap-localhost",
        }),
    )
}

#[laravel::test]
async fn a_wrong_an_expired_or_a_used_state_saves_nothing(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    http.on("POST", "/app-manifests/abc123/conversions", conversion());
    let (owner, _, _) = instance_owner(Role::Owner).await?;

    let (session, _) = start_manifest(&app, &owner).await;
    app.get("/integrations/github/app/callback?code=abc123&state=wrong")
        .acting_as(&owner)
        .with_cookies_from(&session)
        .await
        .assert_redirect_to("/integrations");
    assert_eq!(GithubApp::query().count().await?, 0);

    // A wrong state also ends the pending state.
    let (session, state) = start_manifest(&app, &owner).await;
    app.travel(11.minutes());
    app.get(format!("/integrations/github/app/callback?code=abc123&state={state}"))
        .acting_as(&owner)
        .with_cookies_from(&session)
        .await
        .assert_redirect_to("/integrations")
        .assert_session_has(
            "inertia.flash_data.github_notice.title",
            json!("The setup of the GitHub App expired or is not valid."),
        );
    assert_eq!(GithubApp::query().count().await?, 0);
    app.travel_back();

    let (session, state) = start_manifest(&app, &owner).await;
    let url = format!("/integrations/github/app/callback?code=abc123&state={state}");
    let first = app.get(&url).acting_as(&owner).with_cookies_from(&session).await;
    first.assert_redirect_to("/integrations");
    assert_eq!(GithubApp::query().count().await?, 1);
    GithubApp::query().delete().await?;
    app.get(&url)
        .acting_as(&owner)
        .with_cookies_from(&first)
        .await
        .assert_redirect_to("/integrations");
    assert_eq!(GithubApp::query().count().await?, 0, "a used state saves nothing");
    assert_eq!(http.sent_to("/app-manifests/abc123/conversions").len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_good_state_and_a_conversion_save_the_app_with_no_secret_in_a_prop(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    http.on("POST", "/app-manifests/abc123/conversions", conversion());
    let (owner, _, _) = instance_owner(Role::Owner).await?;
    let (session, state) = start_manifest(&app, &owner).await;

    let callback = app
        .get(format!("/integrations/github/app/callback?code=abc123&state={state}"))
        .acting_as(&owner)
        .with_cookies_from(&session)
        .await;
    callback.assert_redirect_to("/integrations");

    let github = GithubApp::query().first().await?.expect("the app is saved");
    assert_eq!((github.app_id, github.slug.as_str()), (APP_ID, "mothtrap-localhost"));
    assert_eq!(github.owner_login, "acme");
    assert_eq!(github.created_by_user_id, Some(owner.id));
    assert_eq!(github.read_credentials().unwrap().webhook_secret, WEBHOOK_SECRET);
    let raw: String = db::table("github_apps").value("credentials").await?.unwrap();
    assert!(!raw.contains("PRIVATE KEY"));
    assert!(!raw.contains(CLIENT_SECRET));

    let page = app.get("/integrations").acting_as(&owner).await;
    page.assert_ok();
    let body = page.text();
    for secret in ["PRIVATE KEY", CLIENT_SECRET, WEBHOOK_SECRET] {
        assert!(!body.contains(secret), "a prop holds {secret}");
    }
    page.assert_inertia()
        .equals("github.apps.0.slug", "mothtrap-localhost")
        .equals("github.apps.0.readable", true)
        .equals("github.apps.0.html_url", "https://github.com/apps/mothtrap-localhost");

    Ok(())
}

/// The admin starts the install step, and gets the state of the GitHub install page.
async fn start_install(app: &Application, admin: &User) -> (TestResponse, String) {
    let response = app
        .get("/integrations/github/installations/create")
        .acting_as(admin)
        .await;
    let url = location(&response);
    assert!(
        url.starts_with("https://github.com/apps/mothtrap-localhost/installations/new?state="),
        "{url}"
    );
    let state = state_of(&url);

    (response, state)
}

fn user_installations(ids: &[i64]) -> FakeAnswer {
    let installations: Vec<Value> = ids
        .iter()
        .map(|id| {
            json!({
                "id": id,
                "app_id": APP_ID,
                "account": { "login": "acme", "type": "Organization" },
                "repository_selection": "selected",
            })
        })
        .collect();

    FakeAnswer::json(
        200,
        &json!({ "total_count": ids.len(), "installations": installations }),
    )
}

#[laravel::test]
async fn the_install_step_links_an_installation_that_the_github_user_can_see(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let github = github_app().await?;
    let (admin, organization, _) = workspace(Role::Admin).await?;
    http.on(
        "POST",
        "/login/oauth/access_token",
        FakeAnswer::json(200, &json!({ "access_token": "ghu_user", "token_type": "bearer" })),
    )
    .on(
        "GET",
        "/user/installations",
        user_installations(&[111, INSTALLATION_ID]),
    );

    let (session, state) = start_install(&app, &admin).await;
    app.get(format!(
        "/integrations/github/setup?installation_id={INSTALLATION_ID}&setup_action=install&code=oauth123&state={state}"
    ))
    .acting_as(&admin)
    .with_cookies_from(&session)
    .await
    .assert_redirect_to("/integrations");

    let installation = GithubInstallation::query()
        .first()
        .await?
        .expect("the installation is linked");
    assert_eq!(installation.organization_id, organization.id);
    assert_eq!(installation.github_app_id, github.id);
    assert_eq!(installation.installation_id, INSTALLATION_ID);
    assert_eq!(installation.account_login, "acme");

    let exchange = http.sent_to("/login/oauth/access_token");
    assert_eq!(exchange[0].json()["code"], "oauth123");
    assert_eq!(exchange[0].json()["client_secret"], CLIENT_SECRET);
    assert_eq!(exchange[0].header("accept"), Some("application/json"));
    assert_eq!(
        http.sent_to("/user/installations")[0].header("authorization"),
        Some("Bearer ghu_user")
    );

    app.get("/integrations")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("github.installations.0.account_login", "acme")
        .equals("github.installations.0.state", "active");

    Ok(())
}

#[laravel::test]
async fn a_forged_or_foreign_installation_is_refused(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let github = github_app().await?;
    let (admin, _, _) = workspace(Role::Admin).await?;
    http.on(
        "POST",
        "/login/oauth/access_token",
        FakeAnswer::json(200, &json!({ "access_token": "ghu_user" })),
    )
    .on("GET", "/user/installations", user_installations(&[111]));

    // The list of the GitHub user does not hold the id.
    let (session, state) = start_install(&app, &admin).await;
    app.get(format!(
        "/integrations/github/setup?installation_id={INSTALLATION_ID}&setup_action=install&code=c1&state={state}"
    ))
    .acting_as(&admin)
    .with_cookies_from(&session)
    .await
    .assert_redirect_to("/integrations")
    .assert_session_has(
        "inertia.flash_data.github_notice.title",
        json!("GitHub did not list this installation for your GitHub account."),
    )
    .assert_session_has(
        "inertia.flash_data.github_notice.detail",
        json!("Log in to GitHub with the account that installed the app. Then select Connect GitHub again. If GitHub shows no Install button, the app is already installed on that account. If no other Mothtrap organization uses it, open its settings on GitHub, select Uninstall, then select Connect GitHub again."),
    );
    assert_eq!(GithubInstallation::query().count().await?, 0);

    // GitHub does not give the list.
    http.on("GET", "/user/installations", FakeAnswer::json(500, &json!({})));
    let (session, state) = start_install(&app, &admin).await;
    app.get(format!(
        "/integrations/github/setup?installation_id={INSTALLATION_ID}&setup_action=install&code=c1&state={state}"
    ))
    .acting_as(&admin)
    .with_cookies_from(&session)
    .await
    .assert_session_has(
        "inertia.flash_data.github_notice.title",
        json!("GitHub did not confirm the installation."),
    )
    .assert_session_has(
        "inertia.flash_data.github_notice.detail",
        json!("GitHub answered with the status 500. Select Connect GitHub to try again. If GitHub shows no Install button, the app is already installed on that account. If no other Mothtrap organization uses it, open its settings on GitHub, select Uninstall, then select Connect GitHub again."),
    );
    assert_eq!(GithubInstallation::query().count().await?, 0);

    // Another organization of the instance claimed the installation.
    let (_, other, _) = workspace(Role::Owner).await?;
    installation(&github, &other).await?;
    http.on("GET", "/user/installations", user_installations(&[INSTALLATION_ID]));
    let (session, state) = start_install(&app, &admin).await;
    app.get(format!(
        "/integrations/github/setup?installation_id={INSTALLATION_ID}&setup_action=install&code=c2&state={state}"
    ))
    .acting_as(&admin)
    .with_cookies_from(&session)
    .await
    .assert_session_has(
        "inertia.flash_data.github_notice.title",
        json!("This GitHub installation belongs to another organization."),
    );
    assert_eq!(GithubInstallation::query().count().await?, 1);

    // With no state, GitHub is not called.
    let calls = http.sent().len();
    app.get(format!(
        "/integrations/github/setup?installation_id={INSTALLATION_ID}&code=c3"
    ))
    .acting_as(&admin)
    .await
    .assert_redirect_to("/integrations");
    assert_eq!(http.sent().len(), calls);

    Ok(())
}

/// GitHub sends the browser back with no installation when an owner must approve the app, and with
/// an error when the person does not authorize it.
#[laravel::test]
async fn an_approval_request_and_a_cancel_say_what_to_do(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    github_app().await?;
    let (admin, _, _) = workspace(Role::Admin).await?;
    let title = "inertia.flash_data.github_notice.title";
    let detail = "inertia.flash_data.github_notice.detail";
    // GitHub installs the app before it asks for the authorization, so each of these stops can
    // leave an app that is installed and that Mothtrap does not know.
    let if_installed = "If GitHub shows no Install button, the app is already installed on that account. If no other Mothtrap organization uses it, open its settings on GitHub, select Uninstall, then select Connect GitHub again.";

    app.get("/integrations/github/setup?setup_action=request&code=c1")
        .acting_as(&admin)
        .await
        .assert_redirect_to("/integrations")
        .assert_session_has(
            title,
            json!("An owner of the GitHub organization must approve the app."),
        )
        .assert_session_has(
            detail,
            json!(format!("GitHub sent the request to the owners. An approval on GitHub does not connect Mothtrap. Ask an owner of the GitHub organization to log in to Mothtrap as an admin of this organization and select Connect GitHub. {if_installed}")),
        );

    app.get("/integrations/github/setup?installation_id=777&code=c1&state=old")
        .acting_as(&admin)
        .await
        .assert_redirect_to("/integrations")
        .assert_session_has(
            detail,
            json!(format!("The step expired, or it did not start on this page. Select Connect GitHub and finish within 10 minutes. {if_installed}")),
        );

    let (session, state) = start_install(&app, &admin).await;
    app.get(format!("/integrations/github/setup?state={state}"))
        .acting_as(&admin)
        .with_cookies_from(&session)
        .await
        .assert_redirect_to("/integrations")
        .assert_session_has(
            detail,
            json!(format!(
                "Select Connect GitHub, select the repositories, then authorize the app. {if_installed}"
            )),
        );

    let (session, state) = start_install(&app, &admin).await;
    app.get(format!(
        "/integrations/github/setup?error=access_denied&error_description=x&state={state}"
    ))
    .acting_as(&admin)
    .with_cookies_from(&session)
    .await
    .assert_redirect_to("/integrations")
    .assert_session_has(title, json!("You did not authorize the app on GitHub."))
    .assert_session_has(
        detail,
        json!(format!("Mothtrap needs the authorization one time, to make sure that the installation is yours. Select Connect GitHub, then authorize the app. {if_installed}")),
    );

    assert_eq!(GithubInstallation::query().count().await?, 0);
    assert!(http.sent().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_connect_or_remove_an_installation(app: Application) -> laravel::Result<()> {
    let github = github_app().await?;
    let (_, organization, _) = workspace(Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;
    let installation = installation(&github, &organization).await?;
    let (outsider, _, _) = workspace(Role::Owner).await?;
    let url = format!("/integrations/github/installations/{}", installation.id);

    app.get("/integrations/github/installations/create")
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.get("/integrations/github/setup?installation_id=1&code=x&state=y")
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.delete(&url).acting_as(&member).await.assert_forbidden();
    app.delete(&url).acting_as(&outsider).await.assert_not_found();
    app.delete(format!("/integrations/github/app/{}", github.id))
        .acting_as(&outsider)
        .await
        .assert_forbidden();
    assert_eq!(GithubInstallation::query().count().await?, 1);

    let admin = member_of(&organization, Role::Admin).await?;
    app.delete(&url)
        .acting_as(&admin)
        .header("x-inertia", "true")
        .await
        .assert_redirect();
    assert_eq!(GithubInstallation::query().count().await?, 0);

    Ok(())
}

fn repositories_answer() -> FakeAnswer {
    FakeAnswer::json(
        200,
        &json!({
            "total_count": 2,
            "repositories": [
                { "id": REPOSITORY_ID, "name": "shop", "full_name": "acme/shop", "owner": { "login": "acme" }, "private": true, "default_branch": "trunk" },
                { "id": 9002, "name": "docs", "full_name": "acme/docs", "owner": { "login": "acme" }, "private": false, "default_branch": "main" },
            ],
        }),
    )
}

#[laravel::test]
async fn the_picker_lists_the_repositories_and_saves_the_repository_id(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let github = github_app().await?;
    let (admin, organization, project) = workspace(Role::Admin).await?;
    installation(&github, &organization).await?;
    let installation = GithubInstallation::query().first().await?.unwrap();
    http.on("POST", &token_path(), token_answer("ghs_picker"))
        .on("GET", "/installation/repositories", repositories_answer())
        .on(
            "GET",
            &format!("/repositories/{REPOSITORY_ID}"),
            FakeAnswer::json(
                200,
                &json!({ "id": REPOSITORY_ID, "name": "shop", "full_name": "acme/shop", "owner": { "login": "acme" } }),
            ),
        );
    let settings = format!("/projects/{}/settings", project.id);

    let page = app.get(&settings).acting_as(&admin).await.assert_inertia();
    page.missing("github").deferred("github", &["github"]);
    page.load_deferred_groups(&["github"])
        .await
        .equals("github.installations.0.account_login", "acme")
        .equals("github.installations.0.repositories.0.full_name", "acme/shop")
        .equals("github.installations.0.repositories.0.default_branch", "trunk")
        .equals("github.installations.0.repositories.1.id", 9002)
        .equals("github.installations.0.error", json!(null));
    assert_eq!(
        http.sent_to(&token_path())[0].json(),
        json!({ "permissions": { "metadata": "read" } })
    );

    // A typed name that is not the repository of the id: GitHub gives the name.
    app.put(format!("/projects/{}/repository", project.id))
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({
            "owner": "someone",
            "name": "else",
            "default_branch": "trunk",
            "strip_prefixes": [],
            "github_installation_id": installation.id,
            "github_repository_id": REPOSITORY_ID,
        }))
        .await
        .assert_redirect();

    let link = ProjectRepository::query().first().await?.expect("the link is saved");
    assert_eq!((link.owner.as_str(), link.name.as_str()), ("acme", "shop"));
    assert_eq!(link.github_repository_id, Some(REPOSITORY_ID));
    assert_eq!(link.github_installation_id, Some(installation.id));
    assert_eq!(link.default_branch, "trunk");
    let scoped = http.sent_to(&token_path());
    assert_eq!(
        scoped.last().unwrap().json(),
        json!({ "permissions": { "metadata": "read" }, "repository_ids": [REPOSITORY_ID] })
    );

    // A member gets no repository list.
    let member = member_of(&organization, Role::Member).await?;
    app.get(&settings)
        .acting_as(&member)
        .await
        .assert_inertia()
        .load_deferred_groups(&["github"])
        .await
        .equals("github", json!(null));

    Ok(())
}

#[laravel::test]
async fn the_picker_refuses_an_installation_of_another_organization(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let github = github_app().await?;
    let (admin, _, project) = workspace(Role::Admin).await?;
    let (_, other, _) = workspace(Role::Owner).await?;
    let foreign = installation(&github, &other).await?;

    app.put(format!("/projects/{}/repository", project.id))
        .acting_as(&admin)
        .json(json!({
            "owner": "acme",
            "name": "shop",
            "default_branch": "main",
            "strip_prefixes": [],
            "github_installation_id": foreign.id,
            "github_repository_id": REPOSITORY_ID,
        }))
        .await
        .assert_invalid(&["github_repository_id"]);
    assert!(http.sent().is_empty());
    assert_eq!(ProjectRepository::query().count().await?, 0);

    // With no installation, the typed link works as before and has no repository id.
    app.put(format!("/projects/{}/repository", project.id))
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "owner": "acme", "name": "shop", "default_branch": "main", "strip_prefixes": [] }))
        .await
        .assert_redirect();
    let link = ProjectRepository::query().first().await?.unwrap();
    assert_eq!(link.github_repository_id, None);

    Ok(())
}
