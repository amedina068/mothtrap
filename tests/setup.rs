use app::actions::project_keys;
use app::models::{
    AlertRule, AlertRuleChannel, KeyScope, NotificationChannel, Organization, OrganizationUser, Project, ProjectKey,
    Role, User,
};
use app::services::instance_setup;
use laravel::testing::prelude::*;

fn owner_form(token: &str) -> Vec<(&'static str, String)> {
    vec![
        ("token", token.to_owned()),
        ("name", "Ada Owner".to_owned()),
        ("email", "Ada@Example.com".to_owned()),
        ("password", "correct horse".to_owned()),
        ("password_confirmation", "correct horse".to_owned()),
        ("organization", "Acme".to_owned()),
        ("project", "Backend".to_owned()),
    ]
}

#[laravel::test]
async fn the_entry_pages_go_to_setup_while_no_user_exists(app: Application) {
    app.get("/").await.assert_redirect_to("/setup");
    app.get("/login").await.assert_redirect_to("/setup");
    app.get("/register").await.assert_redirect_to("/setup");
}

#[laravel::test]
async fn the_page_without_a_token_shows_where_to_find_the_url(app: Application) {
    app.get("/setup")
        .await
        .assert_ok()
        .assert_header("cache-control", "no-store, private")
        .assert_inertia()
        .component("auth/Setup")
        .equals("tokenIsValid", false)
        .equals("tokenWasWrong", false)
        // `docker exec` needs no folder, so it is correct for `docker run`, `install.sh` and each Compose
        // file. `tests/docker_files.rs` checks the name of their container.
        .equals(
            "setupUrlCommands",
            json!([
                { "label": "Docker or Docker Compose", "command": "docker exec mothtrap mothtrap setup-url" },
                { "label": "Without Docker", "command": "mothtrap setup-url" },
            ]),
        )
        .missing("defaults")
        .equals("passwordHint", json!(null))
        .missing("token");
}

fn with_a_container_name() -> Application {
    app::testing::configure()
        .with_env("MOTHTRAP_CONTAINER", "errors")
        .create()
}

#[laravel::test(app = with_a_container_name)]
async fn the_command_of_the_setup_url_has_the_name_of_the_container(app: Application) {
    app.get("/setup")
        .await
        .assert_inertia()
        .equals("setupUrlCommands.0.command", "docker exec errors mothtrap setup-url");
}

#[laravel::test]
async fn a_valid_token_moves_from_the_url_to_the_session(app: Application) -> laravel::Result<()> {
    let token = instance_setup::token()?;

    let response = app.get(format!("/setup?token={token}")).await;
    response
        .assert_redirect_to("/setup")
        .assert_session_has("setup_token", token.as_str());

    app.get("/setup")
        .with_cookies_from(&response)
        .await
        .assert_inertia()
        .equals("tokenIsValid", true)
        .missing("token");

    Ok(())
}

#[laravel::test]
async fn a_wrong_token_flashes_a_notice(app: Application) {
    app.get("/setup?token=wrong")
        .follow_redirects()
        .await
        .assert_inertia()
        .equals("tokenIsValid", false)
        .equals("tokenWasWrong", true);
}

#[laravel::test]
async fn the_form_creates_the_owner_the_organization_and_the_project(app: Application) -> laravel::Result<()> {
    let token = instance_setup::token()?;

    let response = app.post("/setup").form(owner_form(&token)).await;
    response
        .assert_header("cache-control", "no-store, private")
        .assert_session_missing("setup_token");

    let owner = User::query()
        .filter(User::email.eq("ada@example.com"))
        .first()
        .await?
        .expect("the owner exists");
    assert!(owner.is_owner);
    assert!(owner.email_verified_at.is_some());

    let organization = Organization::query()
        .filter(Organization::slug.eq("acme"))
        .first()
        .await?
        .expect("the organization exists");
    let membership = OrganizationUser::query()
        .filter(OrganizationUser::user_id.eq(owner.id))
        .first()
        .await?
        .expect("the membership exists");
    assert_eq!(membership.organization_id, organization.id);
    assert_eq!(membership.role, Role::Owner);

    let project = Project::query()
        .filter(Project::organization_id.eq(organization.id))
        .first()
        .await?
        .expect("the project exists");
    assert_eq!(project.name, "Backend");
    // The first-run page of the first project shows the keys and the SDK snippets.
    response.assert_redirect_to(format!("/projects/{}/first-event", project.id));
    assert_eq!(project.slug, "backend");
    assert_eq!(project.rate_limit_per_minute, Some(1000));
    assert_eq!(project.issue_limit_per_minute, Some(100));
    assert_eq!(
        ProjectKey::query()
            .filter(ProjectKey::project_id.eq(project.id))
            .count()
            .await?,
        2
    );
    assert_eq!(
        AlertRule::query()
            .filter(AlertRule::project_id.eq(project.id))
            .count()
            .await?,
        2
    );
    // The mail of this server goes to the log, so no channel says that the email works.
    assert!(!NotificationChannel::query().exists().await?);

    // The first-run page shows the new server key one time. The database holds its digest.
    let owner = User::query().first().await?.expect("the owner");
    let first_run = app
        .get(format!("/projects/{}/first-event", project.id))
        .acting_as(&owner)
        .with_cookies_from(&response)
        .await;
    let inertia = first_run.assert_inertia();
    let value = inertia.page().flash["server_token"]["value"]
        .as_str()
        .expect("the flash has the server key")
        .to_owned();
    let server = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id) & ProjectKey::scope.eq(KeyScope::Server))
        .first()
        .await?
        .expect("the server key");
    assert_eq!(Some(server.public_key), project_keys::digest(&value));

    Ok(())
}

/// The page asks for a name, an email and a password. The other values have defaults.
#[laravel::test]
async fn three_fields_are_enough(app: Application) -> laravel::Result<()> {
    let token = instance_setup::token()?;
    let form: Vec<_> = owner_form(&token)
        .into_iter()
        .filter(|(key, _)| ["token", "name", "email", "password"].contains(key))
        // A name with no visible character is the same as no name.
        .chain([("organization", "\u{202E}\n".to_owned())])
        .collect();

    app.post("/setup").form(form).await.assert_redirect();

    let organization = Organization::query().first().await?.expect("the organization");
    let project = Project::query().first().await?.expect("the project");
    assert_eq!(organization.name, "My organization");
    assert_eq!(project.name, "My first project");
    assert_eq!(project.platform, None);

    Ok(())
}

#[laravel::test]
async fn the_form_logs_the_owner_in(app: Application) -> laravel::Result<()> {
    let token = instance_setup::token()?;

    let response = app.post("/setup").form(owner_form(&token)).await;
    let owner = User::query()
        .filter(User::email.eq("ada@example.com"))
        .first()
        .await?
        .expect("the owner exists");

    app.get("/projects")
        .with_cookies_from(&response)
        .await
        .assert_ok()
        .assert_authenticated_as(&owner);

    Ok(())
}

#[laravel::test]
async fn the_form_uses_the_token_in_the_session(app: Application) -> laravel::Result<()> {
    let token = instance_setup::token()?;
    let form: Vec<_> = owner_form("").into_iter().filter(|(key, _)| *key != "token").collect();

    app.post("/setup")
        .with_session(json!({ "setup_token": token }))
        .form(form)
        .await
        .assert_redirect();

    assert!(User::query().exists().await?);

    Ok(())
}

#[laravel::test]
async fn the_form_refuses_a_wrong_token(app: Application) -> laravel::Result<()> {
    app.post("/setup")
        .from("/setup")
        .form(owner_form("wrong"))
        .await
        .assert_invalid(&["token"]);

    assert!(!User::query().exists().await?);

    Ok(())
}

#[laravel::test]
async fn the_form_with_no_token_anywhere_is_refused(app: Application) -> laravel::Result<()> {
    let form: Vec<_> = owner_form("").into_iter().filter(|(key, _)| *key != "token").collect();

    app.post("/setup")
        .from("/setup")
        .form(form)
        .await
        .assert_invalid(&["token"]);

    assert!(!User::query().exists().await?);

    Ok(())
}

#[laravel::test]
async fn the_page_closes_after_the_setup(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let token = instance_setup::token()?;

    app.get("/setup")
        .await
        .assert_redirect_to("/login")
        .assert_header("cache-control", "no-store, private")
        .assert_session_has("status", "This instance is already set up. Log in with your account.");
    app.post("/setup").form(owner_form(&token)).await.assert_not_found();
    app.get("/register").await.assert_not_found();

    Ok(())
}

fn mail_app() -> Application {
    app::testing::configure_with_mail().create()
}

/// The server sends email, so the owner gets the alerts of the first project with no other step.
#[laravel::test(app = mail_app)]
async fn the_owner_gets_an_email_channel_when_the_server_sends_mail(app: Application) -> laravel::Result<()> {
    let token = instance_setup::token()?;

    app.post("/setup").form(owner_form(&token)).await.assert_redirect();

    let channels = NotificationChannel::query().get().await?;
    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].channel_type, "email");
    assert_eq!(channels[0].name, "ada@example.com");
    assert_eq!(*channels[0].config, json!({ "address": "ada@example.com" }));
    for rule in AlertRule::query().get().await? {
        let linked = AlertRuleChannel::query()
            .filter(AlertRuleChannel::alert_rule_id.eq(rule.id))
            .pluck(AlertRuleChannel::notification_channel_id)
            .await?;
        assert_eq!(linked, [channels[0].id], "{}", rule.name);
    }

    Ok(())
}
