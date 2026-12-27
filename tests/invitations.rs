use std::sync::{Arc, Mutex};

use app::actions::create_project::create_project;
use app::actions::invitations::{self, Joiner, NOT_VALID};
use app::models::{Organization, OrganizationInvitation, OrganizationUser, Role, User};
use app::services::app_url;
use laravel::db;
use laravel::hash::Password;
use laravel::model::create;
use laravel::testing::prelude::*;

const OTHER_EMAIL: &str = "This invitation is for another email address. Log out, then open the link again.";

async fn organization(name: &str) -> laravel::Result<Organization> {
    let organization = create!(Organization {
        name,
        slug: name.to_lowercase(),
    })
    .await?;
    create_project(&organization, "Checkout", None).await?;

    Ok(organization)
}

/// The organization "Acme" with an owner.
async fn workspace() -> laravel::Result<(User, Organization)> {
    let organization = organization("Acme").await?;
    let owner = User::factory().create().await?;
    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: owner.id,
        role: Role::Owner,
    })
    .await?;

    Ok((owner, organization))
}

async fn invitation(
    organization: &Organization,
    token: &str,
    email: &str,
    role: Role,
) -> laravel::Result<OrganizationInvitation> {
    create!(OrganizationInvitation {
        organization_id: organization.id,
        email,
        role,
        token_hash: OrganizationInvitation::hash_token(token),
        expires_at: laravel::now().plus(7.days()),
    })
    .await
}

/// The page asks for the password one time, so there is no `password_confirmation`.
const NEW_ACCOUNT: [(&str, &str); 2] = [("name", " Dev Example "), ("password", "a-long-password")];

/// An app with the password rule of production. The test database refuses `APP_ENV=production`.
fn production_password_app() -> Application {
    app::testing::configure()
        .with_services(|app| {
            app.instance(app::services::password_rules::rule(true));
        })
        .create()
}

/// The rule has no part for capital letters, numbers or symbols. `tests/common_passwords.rs` has the
/// rule for common passwords.
#[laravel::test(app = production_password_app)]
async fn a_production_password_needs_only_12_characters(app: Application) -> laravel::Result<()> {
    let (_, organization) = workspace().await?;
    invitation(&organization, "the-token", "dev@example.com", Role::Member).await?;

    app.post("/invitations/the-token")
        .form([("name", "Dev Example"), ("password", "elevenchars")])
        .await
        .assert_invalid_messages(&[("password", "The password field must be at least 12 characters.")])
        .assert_guest();

    app.post("/invitations/the-token")
        .form([("name", "Dev Example"), ("password", "twelve chars")])
        .await
        .assert_valid(&[])
        .assert_redirect_to("/projects");

    Ok(())
}

#[laravel::test]
async fn a_guest_accepts_an_invitation_with_a_new_account(app: Application) -> laravel::Result<()> {
    let (_, organization) = workspace().await?;
    let pending = invitation(&organization, "the-token", "dev@example.com", Role::Admin).await?;

    app.get("/invitations/the-token")
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/AcceptInvitation")
        .equals("mode", "new")
        .equals("passwordRules", "minlength: 1;")
        .equals("passwordHint", json!(null))
        .equals(
            "invitation",
            json!({
                "email": "dev@example.com",
                "role": "admin",
                "organization": "Acme",
                "expires_at": pending.expires_at.format("%Y-%m-%dT%H:%M:%SZ"),
            }),
        )
        .missing("token");

    let accepted = app.post("/invitations/the-token").form(NEW_ACCOUNT).await;
    accepted.assert_redirect_to("/projects");

    let user = User::query().filter(User::email.eq("dev@example.com")).sole().await?;
    accepted.assert_authenticated_as(&user);
    assert_eq!(user.name, "Dev Example");
    assert!(user.email_verified_at.is_some());
    assert!(!user.is_owner);
    assert_eq!(
        OrganizationUser::role_of(organization.id, user.id).await?,
        Some(Role::Admin)
    );
    assert!(
        OrganizationInvitation::find_or_fail(pending.id)
            .await?
            .accepted_at
            .is_some()
    );

    app.get("/projects")
        .with_cookies_from(&accepted)
        .await
        .assert_inertia()
        .flash("toast", json!({ "type": "success", "message": "You joined Acme." }));

    // The link works one time.
    app.get("/invitations/the-token")
        .await
        .assert_inertia()
        .equals("invitation", json!(null));
    app.post("/invitations/the-token")
        .form(NEW_ACCOUNT)
        .await
        .assert_invalid_messages(&[("token", NOT_VALID)]);
    app.assert_database_count("users", 2).await;

    Ok(())
}

#[laravel::test]
async fn a_new_account_needs_a_name_and_a_password(app: Application) -> laravel::Result<()> {
    let (_, organization) = workspace().await?;
    let pending = invitation(&organization, "the-token", "dev@example.com", Role::Member).await?;

    app.post("/invitations/the-token")
        .form([("name", ""), ("password", "")])
        .await
        .assert_invalid(&["name", "password"])
        .assert_guest();

    assert!(
        OrganizationInvitation::find_or_fail(pending.id)
            .await?
            .accepted_at
            .is_none()
    );
    app.assert_database_count("users", 1).await;

    Ok(())
}

/// The accept page holds the token in its URL. An encrypted history entry keeps the page out of
/// the plain `history.state` of the browser.
#[laravel::test]
async fn the_accept_page_encrypts_its_history_entry(app: Application) -> laravel::Result<()> {
    let (_, organization) = workspace().await?;
    invitation(&organization, "history-token", "dev@example.com", Role::Member).await?;

    let page = app.get("/invitations/history-token").await.assert_ok().assert_inertia();
    assert!(page.page().encrypt_history);

    let used = app.get("/invitations/no-such-token").await.assert_ok().assert_inertia();
    assert!(used.page().encrypt_history);

    Ok(())
}

/// Two requests with one link at the same time: the second request reads the link before the
/// first request marks it as used. The second request must get a token error, not a second
/// account or a server error.
#[laravel::test]
async fn a_link_that_another_request_used_first_gives_a_token_error(_app: Application) -> laravel::Result<()> {
    let (_, organization) = workspace().await?;
    let read_first = invitation(&organization, "race-token", "dev@example.com", Role::Member).await?;
    assert!(read_first.is_pending());

    OrganizationInvitation::query()
        .filter(OrganizationInvitation::id.eq(read_first.id))
        .update()
        .accepted_at(laravel::now())
        .await?;

    let error = invitations::accept(
        read_first.id,
        Joiner::New {
            name: "Dev Example".to_owned(),
            password: Password::from("a-long-password"),
        },
    )
    .await
    .expect_err("A used link must not make an account.");

    assert!(error.to_string().contains(NOT_VALID), "{error}");
    assert!(!User::query().filter(User::email.eq("dev@example.com")).exists().await?);
    assert_eq!(
        OrganizationUser::query()
            .filter(OrganizationUser::organization_id.eq(organization.id))
            .count()
            .await?,
        1
    );

    Ok(())
}

#[laravel::test]
async fn an_expired_or_wrong_link_does_not_work(app: Application) -> laravel::Result<()> {
    let (_, organization) = workspace().await?;
    create!(OrganizationInvitation {
        organization_id: organization.id,
        email: "dev@example.com",
        token_hash: OrganizationInvitation::hash_token("old-token"),
        expires_at: laravel::now().minus(1.minute()),
    })
    .await?;

    app.get("/invitations/old-token")
        .await
        .assert_inertia()
        .equals("invitation", json!(null))
        .missing("mode");
    app.get("/invitations/no-such-token")
        .await
        .assert_inertia()
        .equals("invitation", json!(null));
    app.post("/invitations/old-token")
        .form(NEW_ACCOUNT)
        .await
        .assert_invalid_messages(&[("token", NOT_VALID)]);
    app.post("/invitations/no-such-token")
        .form(NEW_ACCOUNT)
        .await
        .assert_invalid(&["token"]);

    app.assert_database_count("users", 1).await;

    Ok(())
}

#[laravel::test]
async fn a_logged_in_user_with_the_email_joins_with_one_click(app: Application) -> laravel::Result<()> {
    let (_, organization) = workspace().await?;
    let user = create!(User {
        name: "Dev",
        email: "dev@example.com",
        password: "password",
    })
    .await?;
    invitation(&organization, "join-token", "DEV@example.com", Role::Member).await?;

    app.get("/invitations/join-token")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("mode", "join");
    app.post("/invitations/join-token")
        .acting_as(&user)
        .await
        .assert_redirect_to("/projects");

    assert_eq!(
        OrganizationUser::role_of(organization.id, user.id).await?,
        Some(Role::Member)
    );

    Ok(())
}

#[laravel::test]
async fn another_logged_in_user_cannot_use_the_link(app: Application) -> laravel::Result<()> {
    let (owner, organization) = workspace().await?;
    let pending = invitation(&organization, "someone-token", "dev@example.com", Role::Admin).await?;

    app.get("/invitations/someone-token")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("mode", "other");
    app.post("/invitations/someone-token")
        .acting_as(&owner)
        .await
        .assert_invalid_messages(&[("token", OTHER_EMAIL)]);

    assert_eq!(
        OrganizationUser::role_of(organization.id, owner.id).await?,
        Some(Role::Owner)
    );
    assert!(
        OrganizationInvitation::find_or_fail(pending.id)
            .await?
            .accepted_at
            .is_none()
    );

    Ok(())
}

#[laravel::test]
async fn a_guest_with_an_account_logs_in_first(app: Application) -> laravel::Result<()> {
    let (_, organization) = workspace().await?;
    let user = create!(User {
        name: "Dev",
        email: "dev@example.com",
        password: "password",
    })
    .await?;
    let pending = invitation(&organization, "login-token", "dev@example.com", Role::Member).await?;

    app.get("/invitations/login-token")
        .await
        .assert_inertia()
        .equals("mode", "login");

    let redirect = app.post("/invitations/login-token").form(NEW_ACCOUNT).await;
    redirect
        .assert_redirect_to("/login")
        .assert_guest()
        .assert_session_has("url.intended", "http://localhost/invitations/login-token");

    assert!(
        OrganizationInvitation::find_or_fail(pending.id)
            .await?
            .accepted_at
            .is_none()
    );
    assert_eq!(OrganizationUser::role_of(organization.id, user.id).await?, None);

    // After the login, the user comes back to the link.
    app.post("/login")
        .with_cookies_from(&redirect)
        .form([("email", "dev@example.com"), ("password", "password")])
        .await
        .assert_redirect_to("http://localhost/invitations/login-token");

    Ok(())
}

#[laravel::test]
async fn the_invitation_routes_allow_20_requests_a_minute(app: Application) -> laravel::Result<()> {
    for _ in 0..20 {
        app.get("/invitations/no-such-token").await.assert_ok();
    }

    app.get("/invitations/no-such-token").await.assert_status(429);
    app.post("/invitations/no-such-token")
        .form(NEW_ACCOUNT)
        .await
        .assert_status(429);

    Ok(())
}

#[laravel::test]
fn the_invitation_link_is_the_route_of_the_page_on_app_url(_app: Application) -> laravel::Result<()> {
    let token = OrganizationInvitation::new_token();
    let route = laravel::url::route!(app::http::handlers::invitations::show, token.as_str())?;

    assert_eq!(app_url::invitation(&token), app_url::to(&route));
    assert!(app_url::invitation(&token).starts_with("http://localhost/invitations/"));

    Ok(())
}

#[laravel::test]
async fn is_member_ignores_the_case_of_the_email(app: Application) -> laravel::Result<()> {
    let (owner, organization) = workspace().await?;
    let other = organization_with_no_members().await?;

    assert!(invitations::is_member(organization.id, &owner.email.to_lowercase()).await?);
    assert!(!invitations::is_member(organization.id, "nobody@example.com").await?);
    assert!(!invitations::is_member(other.id, &owner.email.to_lowercase()).await?);
    let _ = app;

    Ok(())
}

async fn organization_with_no_members() -> laravel::Result<Organization> {
    organization("Other").await
}

/// Two invitations of one email at the same time must leave one pending invitation. The invite
/// locks the organization row before it deletes the old invitation. SQLite has no row locks, so
/// the test checks the order of the queries. On Postgres, it also checks FOR UPDATE.
#[laravel::test]
async fn the_invite_locks_the_organization_before_it_replaces_the_invitation(_app: Application) -> laravel::Result<()> {
    let (owner, organization) = workspace().await?;

    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&log);
    db::listen(move |query| sink.lock().unwrap().push(query.sql.to_lowercase().replace('`', "\"")));

    invitations::invite(organization.id, "new@example.com", Role::Member, Some(owner.id)).await?;

    let queries = log.lock().unwrap().clone();
    let position = |pattern: &dyn Fn(&str) -> bool| queries.iter().position(|sql| pattern(sql));
    let transaction = position(&|sql| sql.starts_with("savepoint") || sql.starts_with("begin"));
    let lock = position(&|sql| sql.starts_with("select") && sql.contains("from \"organizations\""));
    let delete = position(&|sql| sql.starts_with("delete from \"organization_invitations\""));

    let (Some(transaction), Some(lock), Some(delete)) = (transaction, lock, delete) else {
        panic!("Missing transaction, lock or delete in {queries:#?}");
    };
    assert!(transaction < lock, "{queries:#?}");
    assert!(lock < delete, "{queries:#?}");

    if std::env::var("TEST_DATABASE_URL").is_ok_and(|url| url.starts_with("postgres")) {
        assert!(queries[lock].contains("for update"), "{}", queries[lock]);
    }

    Ok(())
}

/// The link of a new invitation holds the token, so the debug output must not show it.
#[laravel::test]
async fn the_debug_output_of_a_new_invitation_hides_the_link(_app: Application) -> laravel::Result<()> {
    let (owner, organization) = workspace().await?;

    let new = invitations::invite(organization.id, "new@example.com", Role::Member, Some(owner.id)).await?;
    let output = format!("{new:?}");

    assert!(!output.contains(&new.url), "{output}");
    assert!(output.contains("[redacted]"), "{output}");

    Ok(())
}
