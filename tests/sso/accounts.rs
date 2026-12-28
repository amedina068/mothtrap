//! What single sign-on changes for an account: the delete, the email, the commands of the operator,
//! and two logins at the same time.

use app::actions::sso_login::{self, Entry, Person};
use app::models::{OrganizationUser, PersonalAccessToken, Role, User, UserIdentity};
use laravel::testing::prelude::*;
use serde_json::Value;

use crate::provider::{
    EMAIL, ISSUER, Provider, failure, identity, invite, member, on, organization, person, with_domain,
};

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
    let errors = refused.session("errors").unwrap().to_string();
    assert!(errors.contains("person who installed Mothtrap"), "{errors}");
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
    let other = laravel::model::create!(app::models::Organization {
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
        .assert_invalid(&["password"]);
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
    assert_eq!(
        json["data"],
        json!({
            "user": { "id": user.id, "email": "Ada@Example.com" },
            "issuer": ISSUER,
            "identity_removed": true,
            "email_changed": false,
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
    let token = app::services::api_tokens::create_token(&user, "ci", &["issues:read".to_owned()], None).await?;
    assert!(token.is_ok());
    invite(&organization, "token", "other@example.com", Role::Member).await?;

    provider.log_in(&app, &json!({})).await.assert_authenticated_as(&user);

    assert_eq!(PersonalAccessToken::query().count().await?, 1);

    Ok(())
}
