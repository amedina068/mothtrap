//! The account delete keeps the last owner of an organization and of the instance. The `account`
//! slice calls `delete_account` from `DELETE /settings/profile`, so these tests call the action.

use std::sync::{Arc, Mutex};

use app::actions::last_owner::{ONLY_INSTANCE_OWNER, delete_account};
use app::models::{Organization, OrganizationUser, Role, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::validation::InvalidInput;

const LAST_OWNER: &str = "You are the last owner of Acme. Make another member an owner first.";

const ONLY_MEMBER: &str = "You are the only member of Acme. Invite a member and make them an owner first.";

async fn workspace(role: Role) -> laravel::Result<(User, Organization)> {
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme",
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
        role,
    })
    .await?;

    Ok(user)
}

async fn instance_owner() -> laravel::Result<User> {
    let user = User::factory().create().await?;
    User::query()
        .filter(User::id.eq(user.id))
        .update()
        .is_owner(true)
        .await?;

    User::find_or_fail(user.id).await
}

/// The messages of the validation error on `password`.
fn password_errors(error: &laravel::Error) -> Vec<String> {
    let input = error
        .downcast_ref::<InvalidInput>()
        .unwrap_or_else(|| panic!("Not a validation error: {error}"));

    input.errors().get("password").cloned().unwrap_or_default()
}

async fn exists(user: &User) -> laravel::Result<bool> {
    Ok(User::find(user.id).await?.is_some())
}

#[laravel::test]
async fn the_last_owner_with_other_members_cannot_delete_the_account(_app: Application) -> laravel::Result<()> {
    let (owner, organization) = workspace(Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;
    member_of(&organization, Role::Admin).await?;

    let error = delete_account(&owner).await.expect_err("The last owner must stay.");

    assert_eq!(password_errors(&error), [LAST_OWNER]);
    assert!(exists(&owner).await?);
    assert_eq!(
        OrganizationUser::role_of(organization.id, owner.id).await?,
        Some(Role::Owner)
    );
    assert_eq!(
        OrganizationUser::role_of(organization.id, member.id).await?,
        Some(Role::Member)
    );

    Ok(())
}

#[laravel::test]
async fn the_last_owner_and_only_member_cannot_delete_the_account(_app: Application) -> laravel::Result<()> {
    let (owner, organization) = workspace(Role::Owner).await?;

    let error = delete_account(&owner).await.expect_err("The only member must stay.");

    assert_eq!(password_errors(&error), [ONLY_MEMBER]);
    assert!(exists(&owner).await?);
    assert!(Organization::find(organization.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn the_first_blocking_organization_by_name_gives_the_message(_app: Application) -> laravel::Result<()> {
    let (owner, acme) = workspace(Role::Owner).await?;
    member_of(&acme, Role::Owner).await?;
    let zeta = create!(Organization {
        name: "Zeta",
        slug: "zeta",
    })
    .await?;
    let beta = create!(Organization {
        name: "Beta",
        slug: "beta",
    })
    .await?;
    for organization in [&zeta, &beta] {
        create!(OrganizationUser {
            organization_id: organization.id,
            user_id: owner.id,
            role: Role::Owner,
        })
        .await?;
    }
    member_of(&beta, Role::Member).await?;

    let error = delete_account(&owner)
        .await
        .expect_err("Beta and Zeta must keep an owner.");

    assert_eq!(
        password_errors(&error),
        ["You are the last owner of Beta. Make another member an owner first."]
    );

    Ok(())
}

#[laravel::test]
async fn an_owner_can_delete_the_account_when_another_owner_stays(_app: Application) -> laravel::Result<()> {
    let (owner, organization) = workspace(Role::Owner).await?;
    let second = member_of(&organization, Role::Owner).await?;

    delete_account(&owner).await?;

    assert!(!exists(&owner).await?);
    assert!(Organization::find(organization.id).await?.is_some());
    let owners = OrganizationUser::query()
        .filter(OrganizationUser::organization_id.eq(organization.id) & OrganizationUser::role.eq(Role::Owner))
        .pluck(OrganizationUser::user_id)
        .await?;
    assert_eq!(owners, [second.id]);

    Ok(())
}

#[laravel::test]
async fn a_member_who_is_not_an_owner_can_delete_the_account(_app: Application) -> laravel::Result<()> {
    let (member, organization) = workspace(Role::Member).await?;
    member_of(&organization, Role::Owner).await?;

    delete_account(&member).await?;

    assert!(!exists(&member).await?);

    Ok(())
}

#[laravel::test]
async fn the_only_instance_owner_cannot_delete_the_account(_app: Application) -> laravel::Result<()> {
    let owner = instance_owner().await?;
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme",
    })
    .await?;
    for user in [&owner, &User::factory().create().await?] {
        create!(OrganizationUser {
            organization_id: organization.id,
            user_id: user.id,
            role: Role::Owner,
        })
        .await?;
    }

    let error = delete_account(&owner)
        .await
        .expect_err("The instance must keep an owner.");

    assert_eq!(password_errors(&error), [ONLY_INSTANCE_OWNER]);
    assert!(exists(&owner).await?);

    Ok(())
}

#[laravel::test]
async fn an_instance_owner_can_delete_the_account_when_another_instance_owner_stays(
    _app: Application,
) -> laravel::Result<()> {
    let owner = instance_owner().await?;
    instance_owner().await?;

    delete_account(&owner).await?;

    assert!(!exists(&owner).await?);

    Ok(())
}

/// Two owners who delete their accounts at the same time must not leave the organization with no
/// owner. The check and the delete run in one transaction that locks the organization row and the
/// instance owner rows first. SQLite has no row locks, so the test checks the order of the
/// queries. On Postgres, it also checks FOR UPDATE.
#[laravel::test]
async fn the_account_delete_locks_the_organization_and_the_instance_owners_before_the_delete(
    _app: Application,
) -> laravel::Result<()> {
    let (owner, organization) = workspace(Role::Owner).await?;
    member_of(&organization, Role::Owner).await?;

    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&log);
    db::listen(move |query| sink.lock().unwrap().push(query.sql.to_lowercase().replace('`', "\"")));

    delete_account(&owner).await?;

    let queries = log.lock().unwrap().clone();
    let position = |pattern: &dyn Fn(&str) -> bool| queries.iter().position(|sql| pattern(sql));
    let transaction = position(&|sql| sql.starts_with("savepoint") || sql.starts_with("begin"));
    let organization_lock =
        position(&|sql| sql.starts_with("select") && sql.contains("from \"organizations\"") && sql.contains(" in "));
    let owner_lock =
        position(&|sql| sql.starts_with("select") && sql.contains("from \"users\"") && sql.contains("is_owner"));
    let delete = position(&|sql| sql.starts_with("delete from \"users\""));

    let (Some(transaction), Some(organization_lock), Some(owner_lock), Some(delete)) =
        (transaction, organization_lock, owner_lock, delete)
    else {
        panic!("Missing transaction, lock or delete in {queries:#?}");
    };
    assert!(transaction < organization_lock, "{queries:#?}");
    assert!(organization_lock < owner_lock, "{queries:#?}");
    assert!(owner_lock < delete, "{queries:#?}");

    if std::env::var("TEST_DATABASE_URL").is_ok_and(|url| url.starts_with("postgres")) {
        assert!(
            queries[organization_lock].contains("for update"),
            "{}",
            queries[organization_lock]
        );
        assert!(queries[owner_lock].contains("for update"), "{}", queries[owner_lock]);
    }

    Ok(())
}
