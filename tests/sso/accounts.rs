//! What single sign-on changes for an account: the delete, the email, the commands of the operator,
//! and two logins at the same time.

use app::actions::device_authorizations::{self, Poll};
use app::actions::sso_login::{self, Entry, Person};
use app::models::{Issue, Organization, OrganizationUser, PersonalAccessToken, Project, Role, User, UserIdentity};
use app::services::{api_tokens, two_factor};
use laravel::auth::RememberToken;
use laravel::testing::prelude::*;
use serde_json::Value;

use crate::provider::{
    EMAIL, ISSUER, Provider, failure, identity, invite, member, on, organization, person, with, with_domain,
};
use crate::support;

const CONFIRMED_AT: &str = "auth.password_confirmed_at";
const TAKEN: &str = "The email has already been taken.";

fn confirmed() -> Value {
    json!({ CONFIRMED_AT: laravel::now().timestamp().as_second() })
}

async fn unverify(user: &User) -> laravel::Result<()> {
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .email_verified_at(None::<laravel::time::Timestamp>)
        .await?;

    Ok(())
}

async fn make_instance_owner(user: &User) -> laravel::Result<User> {
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .is_owner(true)
        .await?;

    User::find_or_fail(user.id).await
}

async fn run(app: &Application, arguments: &[&str]) -> (u8, Value) {
    let result = app.command_args(arguments.iter().copied().chain(["--json"])).await;

    (result.exit_code(), serde_json::from_str(result.output()).unwrap())
}

/// An admin removed the person. With a delete and a new login, the person would be a member again,
/// because the domain is allowed.
#[laravel::test(app = with_domain)]
async fn a_removed_member_does_not_come_back_with_a_delete(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    provider.log_in(&app, &json!({})).await.assert_redirect_to("/dashboard");
    let user = User::query().first().await?.unwrap();
    let membership = OrganizationUser::query().filter(OrganizationUser::user_id.eq(user.id));
    membership.delete().await?;

    let refused = app
        .delete("/settings/profile")
        .acting_as(&user)
        .from("/settings/profile")
        .with_session(confirmed())
        .await;
    refused.assert_redirect_to("/settings/profile");
    refused.assert_invalid_messages(&[(
        "password",
        "You are not a member of the organization, so you cannot delete this account. The account has no access to any project.",
    )]);
    assert!(User::find(user.id).await?.is_some());

    provider.log_in(&app, &json!({})).await.assert_authenticated_as(&user);
    assert_eq!(OrganizationUser::role_of(organization.id, user.id).await?, None);

    Ok(())
}

/// The allowed domain gives a place in the first organization. So a member of only another
/// organization has the same way back.
#[laravel::test(app = with_domain)]
async fn a_member_of_another_organization_does_not_come_back_with_a_delete(app: Application) -> laravel::Result<()> {
    organization().await?;
    let other = laravel::model::create!(Organization {
        name: "Other",
        slug: "other"
    })
    .await?;
    let user = member(&other, EMAIL, Role::Member).await?;

    app.delete("/settings/profile")
        .acting_as(&user)
        .from("/settings/profile")
        .with_session(confirmed())
        .await
        .assert_invalid_messages(&[(
            "password",
            "You are not a member of the organization, so you cannot delete this account.",
        )]);
    assert!(User::find(user.id).await?.is_some());

    Ok(())
}

#[laravel::test(app = on)]
async fn only_the_instance_owner_changes_the_email(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let user = member(&organization, "Ada@Example.com", Role::Admin).await?;
    let change = async |user: &User, name: &str, email: &str| {
        app.patch("/settings/profile")
            .acting_as(user)
            .from("/settings/profile")
            .with_session(confirmed())
            .form([("name", name), ("email", email)])
            .await
    };

    app.get("/settings/profile")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("canChangeEmail", false);
    change(&user, "Ada", "new@example.com").await.assert_invalid(&["email"]);
    assert_eq!(User::find_or_fail(user.id).await?.email, "Ada@Example.com");

    // The name stays editable, also when the stored email has a capital letter.
    change(&user, "Ada Lovelace", "ada@example.com").await.assert_valid(&[]);
    let found = User::find_or_fail(user.id).await?;
    assert_eq!(
        (found.name.as_str(), found.email.as_str()),
        ("Ada Lovelace", "Ada@Example.com")
    );
    assert!(found.email_verified_at.is_some());

    let owner = make_instance_owner(&user).await?;
    app.get("/settings/profile")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("canChangeEmail", true);
    change(&owner, "Ada", "new@example.com").await.assert_valid(&[]);
    assert_eq!(User::find_or_fail(owner.id).await?.email, "new@example.com");

    Ok(())
}

#[laravel::test]
async fn a_used_email_is_refused_in_each_case(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;
    member(&organization, "Taken@Example.com", Role::Member).await?;

    app.patch("/settings/profile")
        .acting_as(&user)
        .from("/settings/profile")
        .form([
            ("name", "Ada"),
            ("email", "taken@example.com"),
            ("password", "secret-password"),
        ])
        .await
        .assert_invalid_messages(&[("email", TAKEN)]);

    Ok(())
}

/// The two tabs of one person. Both requests see no identity, and then one waits for the other.
#[laravel::test(app = with_domain)]
async fn two_first_logins_of_one_person_both_work(_app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;

    let ada = Person::from_claims(&person("nonce"));
    let new = Person {
        subject: "new-1".to_owned(),
        email: Some("new@example.com".to_owned()),
        ..ada.clone()
    };

    for (person, users) in [(&ada, 1), (&new, 2)] {
        let (first, second) = tokio::join!(sso_login::enter(person, None), sso_login::enter(person, None));
        for entry in [first?, second?] {
            assert!(matches!(entry, Entry::User(_)), "{entry:?}");
        }
        assert_eq!(User::query().count().await?, users);
        assert_eq!(UserIdentity::query().count().await?, users);
    }
    assert!(UserIdentity::exists_for(user.id, ISSUER).await?);

    Ok(())
}

/// The request saw no identity, and the identity of the same person came before its lock.
#[laravel::test(app = on)]
async fn the_link_accepts_only_the_identity_of_the_same_person(_app: Application) -> laravel::Result<()> {
    let user = member(&organization().await?, EMAIL, Role::Member).await?;
    identity(&user, "ada-1").await?;
    let ada = Person::from_claims(&person("nonce"));
    let eve = Person {
        subject: "eve-2".to_owned(),
        ..ada.clone()
    };

    assert!(matches!(sso_login::link(&ada, &user).await?, Entry::User(_)));
    assert!(matches!(sso_login::link(&eve, &user).await?, Entry::Refused(_)));
    assert_eq!(UserIdentity::query().count().await?, 1);

    Ok(())
}

/// The provider gave the person a new subject, and Mothtrap did not verify the email.
#[laravel::test(app = on)]
async fn the_command_lets_a_person_link_again(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let user = member(&organization().await?, "Ada@Example.com", Role::Admin).await?;
    identity(&user, "old-subject").await?;
    unverify(&user).await?;
    failure(&app, &provider.log_in(&app, &json!({})).await).await;

    let (code, json) = run(&app, &["user:sso", "ada@example.com"]).await;
    assert_eq!(code, 0, "{json}");
    assert_eq!(json["command"], "user:sso");
    let organization_id = Organization::query().first_or_fail().await?.id;
    let created_at = app::support::utc::iso8601(user.created_at.unwrap());
    assert_eq!(
        json["data"],
        json!({
            "user": {
                "id": user.id,
                "name": user.name,
                "email": "Ada@Example.com",
                "organizations": [{ "id": organization_id, "name": "Acme", "slug": "acme", "role": "admin" }],
                "created_at": created_at,
            },
            "issuer": ISSUER,
            "identity_removed": true,
            "email_changed": false,
            "sessions_ended": true,
            "tokens_ended": 0,
            "tokens_kept": 0,
            "password_kept": false,
            "two_factor_ended": false,
            "two_factor_kept": false,
            "warning": null,
        })
    );

    provider.log_in(&app, &json!({})).await.assert_authenticated_as(&user);
    assert!(UserIdentity::find_by_subject(ISSUER, "ada-1").await?.is_some());
    assert!(UserIdentity::find_by_subject(ISSUER, "old-subject").await?.is_none());

    Ok(())
}

/// The email in Mothtrap is not the email at the provider.
#[laravel::test(app = on)]
async fn the_command_changes_the_email(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    let user = member(&organization, "a.lovelace@example.com", Role::Member).await?;
    member(&organization, "Taken@Example.com", Role::Member).await?;
    unverify(&user).await?;

    for (email, error) in [("taken@example.com", "email_in_use"), ("ada", "invalid_email")] {
        let (code, json) = run(
            &app,
            &["user:sso", "a.lovelace@example.com", &format!("--email={email}")],
        )
        .await;
        assert_ne!(code, 0);
        assert_eq!(json["errors"][0]["code"], error);
        let same = User::find_or_fail(user.id).await?;
        assert_eq!(same.email, "a.lovelace@example.com");
        assert!(same.email_verified_at.is_none());
    }

    let (code, json) = run(&app, &["user:sso", "a.lovelace@example.com", "--email=Ada@Example.com"]).await;
    assert_eq!(code, 0, "{json}");
    assert_eq!(json["data"]["user"]["email"], EMAIL);
    assert_eq!(json["data"]["identity_removed"], false);
    assert_eq!(json["data"]["email_changed"], true);

    provider.log_in(&app, &json!({})).await.assert_authenticated_as(&user);

    Ok(())
}

async fn token_of(user: &User) -> laravel::Result<String> {
    let abilities = ["issues:read".to_owned()];
    let created = api_tokens::create_token(user, "ci", &abilities, None).await?;

    Ok(created.expect("the token request is valid").plain_text)
}

/// With single sign-on off, Eve put the email of Ada in her profile and did not verify it. Then the
/// operator runs the command for Ada. Ada gets the account, so Eve must have no way in.
#[laravel::test(app = on)]
async fn the_command_ends_the_access_of_the_person_who_took_an_email(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let user = member(&organization().await?, "eve@example.com", Role::Member).await?;
    let as_eve = json!({ "sub": "eve-1", "email": "eve@example.com", "name": "Eve" });
    let eve = provider.log_in(&app, &as_eve).await;
    eve.assert_authenticated_as(&user);
    let token = token_of(&user).await?;
    let device = device_authorizations::start(Some("cli"), None)
        .await?
        .expect("a device login");
    assert!(device_authorizations::approve(&device.authorization, &user, None).await?);
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .email(EMAIL)
        .email_verified_at(None::<laravel::time::Timestamp>)
        .remember_token(Some(RememberToken::from("the-token-of-eve")))
        .await?;
    app.get("/settings/profile").with_cookies_from(&eve).await.assert_ok();

    let text = app.command_args(["user:sso", EMAIL]).await;
    let shown = format!("{}{}", text.output(), text.error_output());
    for part in [user.name.as_str(), "Acme (member)", "1 API token", "ended"] {
        assert!(shown.contains(part), "{part}: {shown}");
    }

    app.get("/settings/profile")
        .with_cookies_from(&eve)
        .await
        .assert_redirect_to("/login");
    assert!(api_tokens::authenticate(&token).await?.is_none());
    assert!(matches!(
        device_authorizations::poll(&device.device_code).await?,
        Poll::Denied
    ));
    let found = User::find_or_fail(user.id).await?;
    assert!(found.remember_token.is_none());
    assert!(!laravel::hash::check("secret-password", found.password.as_str()).await);
    assert!(!UserIdentity::exists_for(user.id, ISSUER).await?);

    // Eve at the provider is another person now, and Ada gets the account.
    failure(&app, &provider.log_in(&app, &as_eve).await).await;
    provider.log_in(&app, &json!({})).await.assert_authenticated_as(&user);

    Ok(())
}

const SECRET: &str = "JBSWY3DPEHPK3PXP";

async fn turn_on_two_factor(user: &User) -> laravel::Result<()> {
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .two_factor_secret(Some(two_factor::encrypt(SECRET)?))
        .two_factor_recovery_codes(Some(two_factor::encrypt_recovery_codes(&[
            "aaaaaaaaaa-aaaaaaaaaa".to_owned()
        ])?))
        .two_factor_confirmed_at(Some(laravel::now()))
        .await?;

    Ok(())
}

fn with_file_sessions() -> Application {
    with(&[("SESSION_DRIVER", "file")])
}

/// Eve turned on two-factor authentication, and one of her sessions waits for the code. That session
/// has no hash of the password, so only the removal of the secret stops it.
async fn a_session_that_waits_for_the_code_ends(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let user = member(&organization().await?, "eve@example.com", Role::Member).await?;
    turn_on_two_factor(&user).await?;
    let as_eve = json!({ "sub": "eve-1", "email": "eve@example.com", "name": "Eve" });
    let eve = provider.log_in(&app, &as_eve).await;
    eve.assert_redirect_to("/two-factor-challenge").assert_guest();
    app.get("/two-factor-challenge")
        .with_cookies_from(&eve)
        .await
        .assert_ok();
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .email(EMAIL)
        .email_verified_at(None::<laravel::time::Timestamp>)
        .await?;

    let (code, json) = run(&app, &["user:sso", EMAIL]).await;
    assert_eq!(code, 0, "{json}");

    let totp = two_factor::code_at(SECRET, two_factor::current_step()).expect("a valid secret");
    for (field, value) in [("code", totp.as_str()), ("recovery_code", "aaaaaaaaaa-aaaaaaaaaa")] {
        app.post("/two-factor-challenge")
            .with_cookies_from(&eve)
            .form([(field, value)])
            .await
            .assert_redirect_to("/login")
            .assert_guest();
    }

    // Ada needs no code.
    provider.log_in(&app, &json!({})).await.assert_authenticated_as(&user);

    assert_eq!(json["data"]["two_factor_ended"], true);
    assert_eq!(json["data"]["two_factor_kept"], false);
    assert_eq!(json["data"]["password_kept"], false);
    assert_eq!(json["data"]["warning"], Value::Null);

    Ok(())
}

#[laravel::test(app = on)]
async fn the_command_ends_a_waiting_session_in_memory(app: Application) -> laravel::Result<()> {
    a_session_that_waits_for_the_code_ends(app).await
}

/// The image uses the file driver.
#[laravel::test(app = with_file_sessions)]
async fn the_command_ends_a_waiting_session_in_a_file(app: Application) -> laravel::Result<()> {
    a_session_that_waits_for_the_code_ends(app).await
}

#[laravel::test(app = on)]
async fn the_command_says_what_the_instance_owner_keeps(app: Application) -> laravel::Result<()> {
    let user = member(&organization().await?, EMAIL, Role::Owner).await?;
    let user = make_instance_owner(&user).await?;
    turn_on_two_factor(&user).await?;
    let repair = "mothtrap user:password ada@example.com --reset-two-factor";

    unverify(&user).await?;
    let (code, json) = run(&app, &["user:sso", EMAIL]).await;
    assert_eq!(code, 0, "{json}");
    assert_eq!(json["data"]["two_factor_ended"], false);
    assert_eq!(json["data"]["two_factor_kept"], true);
    assert_eq!(json["data"]["password_kept"], true);
    let warning = json["data"]["warning"].as_str().unwrap_or_default();
    assert!(warning.contains(repair), "{json}");

    unverify(&user).await?;
    let text = app.command_args(["user:sso", EMAIL]).await;
    let shown = format!("{}{}", text.output(), text.error_output());
    for part in [
        "The password and two-factor authentication of this instance owner stay",
        "A person who knows the password can still log in",
        "Then open the link that it prints, and set a new password.",
        repair,
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    assert!(
        User::find_or_fail(user.id)
            .await?
            .has_enabled_two_factor_authentication()
    );

    Ok(())
}

/// The owner keeps the password for an emergency, and the open sessions still end.
#[laravel::test(app = on)]
async fn the_command_keeps_the_password_of_the_instance_owner(app: Application) -> laravel::Result<()> {
    let user = member(&organization().await?, EMAIL, Role::Owner).await?;
    let user = make_instance_owner(&user).await?;
    unverify(&user).await?;
    let log_in = async || {
        app.post("/login")
            .form([("email", EMAIL), ("password", "secret-password")])
            .await
    };
    let session = log_in().await;
    session.assert_authenticated_as(&user);
    let token = token_of(&user).await?;

    let (code, json) = run(&app, &["user:sso", EMAIL]).await;
    assert_eq!(code, 0, "{json}");
    assert_eq!(json["data"]["sessions_ended"], true);
    assert_eq!(json["data"]["tokens_ended"], 1);

    app.get("/settings/profile")
        .with_cookies_from(&session)
        .await
        .assert_redirect_to("/login");
    assert!(api_tokens::authenticate(&token).await?.is_none());
    log_in().await.assert_authenticated_as(&user);

    Ok(())
}

/// The cookie of "Remember me" ends with the sessions. The command leaves no token in the row, and the
/// next login makes a new one.
#[laravel::test(app = on)]
async fn the_command_ends_remember_me_of_the_instance_owner(app: Application) -> laravel::Result<()> {
    const COOKIE: &str = "remember_web";
    let user = member(&organization().await?, EMAIL, Role::Owner).await?;
    let user = make_instance_owner(&user).await?;
    unverify(&user).await?;
    let remembered = async || {
        let response = app
            .post("/login")
            .form([("email", EMAIL), ("password", "secret-password"), ("remember", "on")])
            .await;
        response.assert_authenticated_as(&user);

        response.cookie(COOKIE).expect("the remember cookie")
    };
    // A request with no session, as after the end of the session.
    let open = async |cookie: &str| app.get("/settings/profile").cookie(COOKIE, cookie).await;

    let old = remembered().await;
    open(&old).await.assert_ok();

    let (code, json) = run(&app, &["user:sso", EMAIL]).await;
    assert_eq!(code, 0, "{json}");
    let found = User::find_or_fail(user.id).await?;
    assert!(found.remember_token.is_none());
    assert!(
        found.password.as_str().starts_with("$2b$"),
        "the text of the hash changed"
    );
    open(&old).await.assert_redirect_to("/login");

    let new = remembered().await;
    open(&new).await.assert_ok();
    open(&old).await.assert_redirect_to("/login");

    Ok(())
}

/// Mothtrap verified the email before, so the account belongs to this person.
#[laravel::test(app = on)]
async fn the_command_keeps_the_access_of_a_verified_account(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let user = member(&organization().await?, EMAIL, Role::Member).await?;
    let session = provider.log_in(&app, &json!({})).await;
    let token = token_of(&user).await?;
    turn_on_two_factor(&user).await?;

    let (code, json) = run(&app, &["user:sso", EMAIL, "--email=new@example.com"]).await;
    assert_eq!(code, 0, "{json}");
    assert_eq!(json["data"]["sessions_ended"], false);
    assert_eq!(json["data"]["tokens_ended"], 0);
    assert_eq!(json["data"]["tokens_kept"], 1);
    assert_eq!(json["data"]["password_kept"], true);
    assert_eq!(json["data"]["two_factor_ended"], false);
    assert_eq!(json["data"]["two_factor_kept"], true);
    assert_eq!(json["data"]["warning"], Value::Null);

    app.get("/settings/profile")
        .with_cookies_from(&session)
        .await
        .assert_ok();
    assert!(api_tokens::authenticate(&token).await?.is_some());

    Ok(())
}

/// The email in Mothtrap was another one, and the allowed domain made a second, empty account at the
/// first login. These are the steps of `docs/sso.md`.
#[laravel::test(app = with_domain)]
async fn the_commands_repair_a_person_with_two_accounts(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    let owner = member(&organization, "owner@example.com", Role::Owner).await?;
    let old = member(&organization, "old@example.com", Role::Admin).await?;
    let project = laravel::model::create!(Project::factory() {
        organization_id: organization.id,
        name: "Checkout",
        slug: "checkout",
    })
    .await?;
    let issue = support::issue(&project, "TypeError", None).await?;
    Issue::query()
        .filter(Issue::id.eq(issue))
        .update()
        .assigned_user_id(Some(old.id))
        .await?;
    let page = format!("/projects/{}/issues", project.id);

    provider.log_in(&app, &json!({})).await.assert_redirect_to("/dashboard");
    let second = User::query().filter(User::email.eq(EMAIL)).first().await?.unwrap();
    assert_ne!(second.id, old.id);

    // The command of the operator says the way out.
    let repair = ["user:sso", "old@example.com", "--email=ada@example.com"];
    let (code, json) = run(&app, &repair).await;
    assert_eq!((code, &json["errors"][0]["code"]), (3, &json!("email_in_use")));
    let fix = json["errors"][0]["fix"].as_str().unwrap();
    for part in [
        "mothtrap user:sso ada@example.com --email=",
        "Members page",
        "docs/sso.md",
    ] {
        assert!(fix.contains(part), "{fix}");
    }

    let (code, json) = run(&app, &["user:sso", EMAIL, "--email=unused@example.com"]).await;
    assert_eq!((code, &json["data"]["identity_removed"]), (0, &json!(true)));
    let (code, json) = run(&app, &repair).await;
    assert_eq!(code, 0, "{json}");
    app.delete(format!("/members/{}", second.id))
        .acting_as(&owner)
        .from("/members")
        .await
        .assert_redirect_to("/members");

    let entered = provider.log_in(&app, &json!({})).await;
    entered.assert_authenticated_as(&old);
    app.get(&page)
        .with_cookies_from(&entered)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("issues.data.0.title", "TypeError")
        .equals("issues.data.0.assignee.name", old.name.clone());
    assert_eq!(
        OrganizationUser::role_of(organization.id, old.id).await?,
        Some(Role::Admin)
    );

    assert!(!UserIdentity::exists_for(second.id, ISSUER).await?);
    assert_eq!(OrganizationUser::role_of(organization.id, second.id).await?, None);
    app.get(&page).acting_as(&second).await.assert_not_found();
    assert_eq!(User::query().count().await?, 3);

    Ok(())
}

#[laravel::test(app = on)]
async fn the_command_keeps_the_identity_of_another_provider(app: Application) -> laravel::Result<()> {
    let user = member(&organization().await?, EMAIL, Role::Member).await?;
    laravel::model::create!(UserIdentity {
        user_id: user.id,
        issuer: "https://old.example.com",
        subject: "ada-0",
    })
    .await?;

    let (_, json) = run(&app, &["user:sso", EMAIL]).await;
    assert_eq!(json["data"]["identity_removed"], false);
    assert_eq!(UserIdentity::query().count().await?, 1);

    let (code, json) = run(&app, &["user:sso", "nobody@example.com"]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "user_not_found");

    Ok(())
}

#[laravel::test]
async fn the_command_needs_single_sign_on(app: Application) -> laravel::Result<()> {
    let user = member(&organization().await?, EMAIL, Role::Member).await?;
    unverify(&user).await?;

    let (code, json) = run(&app, &["user:sso", EMAIL]).await;

    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "single_sign_on_off");
    assert!(User::find_or_fail(user.id).await?.email_verified_at.is_none());

    Ok(())
}

/// A person who lost the device still needs a way in, and the provider gives the login.
#[laravel::test(app = on)]
async fn the_reset_of_two_factor_works_with_no_link(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let user = member(&organization().await?, EMAIL, Role::Member).await?;
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .two_factor_secret(Some("secret".to_owned()))
        .two_factor_confirmed_at(Some(laravel::now()))
        .await?;

    let (code, json) = run(&app, &["user:password", EMAIL]).await;
    assert_eq!(code, 2);
    assert_eq!(json["errors"][0]["code"], "single_sign_on");
    assert!(User::find_or_fail(user.id).await?.two_factor_confirmed_at.is_some());

    let (code, json) = run(&app, &["user:password", EMAIL, "--reset-two-factor"]).await;
    assert_eq!(code, 0, "{json}");
    assert_eq!(json["data"]["reset_url"], Value::Null);
    assert_eq!(json["data"]["expires_in_minutes"], Value::Null);
    assert_eq!(json["data"]["two_factor_reset"], true);

    let text = app.command_args(["user:password", EMAIL, "--reset-two-factor"]).await;
    let shown = format!("{}{}", text.output(), text.error_output());
    assert!(shown.contains("Two-factor authentication is off"), "{shown}");
    assert!(shown.contains("no password link"), "{shown}");

    provider.log_in(&app, &json!({})).await.assert_authenticated_as(&user);

    Ok(())
}

/// The first login of a member who was here before single sign-on.
#[laravel::test(app = on)]
async fn the_first_link_keeps_the_tokens(app: Application) -> laravel::Result<()> {
    let provider = Provider::start();
    let organization = organization().await?;
    let user = member(&organization, EMAIL, Role::Member).await?;
    token_of(&user).await?;
    invite(&organization, "token", "other@example.com", Role::Member).await?;

    provider.log_in(&app, &json!({})).await.assert_authenticated_as(&user);

    assert_eq!(PersonalAccessToken::query().count().await?, 1);

    Ok(())
}
