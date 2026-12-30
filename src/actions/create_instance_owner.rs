//! Creates the owner of a self-hosted instance, the first organization and the first project. The
//! owner gets a verified email and the owner role in the organization. When the server sends email,
//! the alerts of the first project go to the owner.

use laravel::cache;
use laravel::hash::{self, Password, PasswordHash};
use laravel::model::create;
use laravel::prelude::*;

use crate::actions::create_project::create_project_with_keys;
use crate::actions::notification_channels::create_channel;
use crate::actions::project_keys::CreatedKey;
use crate::alerts::senders::{ChannelType, ConfigInput};
use crate::models::{Organization, OrganizationUser, Role, User};
use crate::services::{instance_setup, mail_health};
use crate::support::{names, transaction};

pub const DEFAULT_ORGANIZATION: &str = "My organization";

pub const DEFAULT_PROJECT: &str = "My first project";

/// The validated input of a new owner.
#[derive(Debug, Clone)]
pub struct NewOwner {
    pub name: String,
    pub email: String,
    pub password: Password,
    pub organization: Option<String>,
    pub project: Option<String>,
}

/// The new owner and the server key of the first project. The server key shows one time.
#[derive(Debug, Clone)]
pub struct FirstOwner {
    pub user: User,
    pub server_key: CreatedKey,
}

/// Creates the owner only when the instance has no user yet. Two requests can pass the first
/// check at the same time. The lock and the second check inside the transaction make sure that
/// only one owner gets created. Returns `None` when a user already exists.
///
/// On SQLite, the queue worker and the scheduler of a new container write at the same time as
/// `install`. A transaction that read before such a write cannot write, so the
/// transaction runs again, up to 3 times.
pub async fn create_first_owner(owner: NewOwner) -> laravel::Result<Option<FirstOwner>> {
    // The login form makes the email lowercase, and the database compares the exact text.
    let owner = NewOwner {
        email: owner.email.to_lowercase(),
        ..owner
    };
    // bcrypt runs before the lock and the transaction, so they are not held during the hash.
    let password = hash::make(&owner.password).await?;

    // The lock future holds the whole transaction, so it goes on the heap.
    Box::pin(
        cache::lock("mothtrap:instance-setup", 30.seconds())?
            .block(10.seconds())
            .get(async move || {
                transaction::write(async move |_| {
                    if !instance_setup::is_needed().await? {
                        return Ok(None);
                    }

                    Box::pin(create_owner(&owner, &password)).await.map(Some)
                })
                .await
            }),
    )
    .await
}

async fn create_owner(owner: &NewOwner, password: &PasswordHash) -> laravel::Result<FirstOwner> {
    let organization_name = name_or(owner.organization.as_deref(), DEFAULT_ORGANIZATION);
    let project_name = name_or(owner.project.as_deref(), DEFAULT_PROJECT);

    let user = create!(User {
        name: &owner.name,
        email: &owner.email,
        password,
        is_owner: true,
        email_verified_at: laravel::now(),
    })
    .await?;

    let organization = create!(Organization {
        slug: unique_organization_slug(&organization_name).await?,
        name: organization_name,
    })
    .await?;

    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role: Role::Owner,
    })
    .await?;

    let project = create_project_with_keys(&organization, &project_name, None).await?;

    if mail_health::sends() {
        let input = ConfigInput {
            address: Some(owner.email.clone()),
            ..ConfigInput::default()
        };
        create_channel(organization.id, ChannelType::Email, &owner.email, &input, None).await?;
    }

    Ok(FirstOwner {
        user,
        server_key: project.server_key,
    })
}

/// The name on one line, or the default when it has no visible character.
fn name_or(name: Option<&str>, default: &str) -> String {
    name.map(names::clean)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

/// A slug from the name that no other organization uses.
async fn unique_organization_slug(name: &str) -> laravel::Result<String> {
    let base = Some(name.ascii().slug())
        .filter(|slug| !slug.is_empty())
        .unwrap_or_else(|| "organization".to_owned());
    let mut slug = base.clone();

    for suffix in 2.. {
        if !Organization::query()
            .filter(Organization::slug.eq(&slug))
            .exists()
            .await?
        {
            break;
        }

        slug = format!("{base}-{suffix}");
    }

    Ok(slug)
}
