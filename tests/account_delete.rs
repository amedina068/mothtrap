//! `DELETE /settings/profile`. Ports the route parts of
//! `tests/Feature/Settings/LastOwnerAccountDeleteTest.php` and the delete tests of
//! `ProfileUpdateTest.php`. `tests/last_owner.rs` tests the rule itself.

use app::models::{Organization, OrganizationUser, Role, User};
use laravel::model::create;
use laravel::testing::prelude::*;

async fn workspace(role: Role) -> laravel::Result<(User, Organization)> {
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await?;
    let user = member_of(&organization, role).await?;

    Ok((user, organization))
}

async fn member_of(organization: &Organization, role: Role) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role
    })
    .await?;

    Ok(user)
}

#[laravel::test]
async fn a_user_can_delete_the_account(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.delete("/settings/profile")
        .acting_as(&user)
        .form([("password", "password")])
        .await
        .assert_valid(&[])
        .assert_redirect_to("/")
        .assert_guest();

    assert!(User::find(user.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn the_correct_password_must_be_provided_to_delete_the_account(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.delete("/settings/profile")
        .acting_as(&user)
        .from("/settings/profile")
        .form([("password", "wrong-password")])
        .await
        .assert_invalid_messages(&[("password", "The password is incorrect.")])
        .assert_redirect_to("/settings/profile");

    assert!(User::find(user.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn the_last_owner_with_other_members_cannot_delete_the_account(app: Application) -> laravel::Result<()> {
    let (owner, organization) = workspace(Role::Owner).await?;
    member_of(&organization, Role::Member).await?;

    app.delete("/settings/profile")
        .acting_as(&owner)
        .from("/settings/profile")
        .form([("password", "password")])
        .await
        .assert_redirect_to("/settings/profile")
        .assert_invalid_messages(&[(
            "password",
            "You are the last owner of Acme. Make another member an owner first.",
        )]);

    assert!(User::find(owner.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn an_owner_can_delete_the_account_when_another_owner_stays(app: Application) -> laravel::Result<()> {
    let (owner, organization) = workspace(Role::Owner).await?;
    member_of(&organization, Role::Owner).await?;

    app.delete("/settings/profile")
        .acting_as(&owner)
        .form([("password", "password")])
        .await
        .assert_valid(&[])
        .assert_redirect_to("/")
        .assert_guest();

    assert!(User::find(owner.id).await?.is_none());
    assert!(Organization::find(organization.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn the_only_instance_owner_cannot_delete_the_account(app: Application) -> laravel::Result<()> {
    let owner = create!(User::factory() { is_owner: true }).await?;

    app.delete("/settings/profile")
        .acting_as(&owner)
        .from("/settings/profile")
        .form([("password", "password")])
        .await
        .assert_invalid_messages(&[(
            "password",
            "You are the only owner of this rustybar instance. Make another user an instance owner first.",
        )]);

    Ok(())
}

#[laravel::test]
async fn the_delete_needs_a_verified_email(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;

    app.delete("/settings/profile")
        .acting_as(&user)
        .form([("password", "password")])
        .await
        .assert_redirect_to("/email/verify");

    assert!(User::find(user.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn the_members_page_needs_a_verified_email(app: Application) -> laravel::Result<()> {
    let (user, _) = workspace(Role::Member).await?;
    let unverified = create!(User::factory() { email_verified_at: None::<laravel::time::Timestamp> }).await?;

    app.get("/members").acting_as(&user).await.assert_ok();
    app.get("/members")
        .acting_as(&unverified)
        .await
        .assert_redirect_to("/email/verify");

    Ok(())
}
