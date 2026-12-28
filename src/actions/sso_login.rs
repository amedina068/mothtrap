//! Decides who can log in with the identity provider, and makes or links the user.
//!
//! The rules run in this order:
//!
//! 1. The identity is known: its user logs in.
//! 2. A user has the same email: the identity links to that user. The provider and Mothtrap must
//!    both have verified the email, and the user must have no identity of this issuer. A member can
//!    change the email to the address of another person, so an email that Mothtrap did not verify
//!    proves nothing.
//! 3. A pending invitation has the email: the person gets an account with its role.
//! 4. The domain of the email is in `OIDC_ALLOWED_DOMAINS`: the person gets an account as a member.
//! 5. Else nobody logs in. With a public client, each account of the provider can come here.

use laravel::db;
use laravel::hash::{self, Password, PasswordHash};
use laravel::model::create;

use crate::actions::invitations::{self, HashedJoiner};
use crate::config::sso::Sso;
use crate::models::{Organization, OrganizationInvitation, OrganizationUser, Role, User, UserIdentity};
use crate::services::sso::{Failure, claims};
use crate::services::two_factor::random_alphanumeric;
use crate::support::{names, transaction};

/// The person at the provider, after the checks of the ID token.
#[derive(Debug, Clone)]
pub struct Person {
    pub issuer: String,
    pub subject: String,
    /// The email in small letters. `None` when the provider did not verify it.
    pub email: Option<String>,
    pub name: Option<String>,
}

impl Person {
    /// Reads the person from checked claims.
    pub fn from_claims(claims: &serde_json::Value) -> Self {
        let text = |name: &str| claims[name].as_str().unwrap_or_default().to_owned();
        let issuer = text("iss");

        Self {
            email: claims::verified_email(claims, &issuer),
            name: Some(names::clean(&text("name"))).filter(|name| !name.is_empty()),
            subject: text("sub"),
            issuer,
        }
    }

    /// The name of a new account: the name at the provider, else the part before the `@`.
    fn account_name(&self, email: &str) -> String {
        let name = self
            .name
            .clone()
            .unwrap_or_else(|| email.split('@').next().unwrap_or(email).to_owned());

        name.chars().take(255).collect()
    }
}

/// The result of a login.
#[derive(Debug, Clone)]
pub enum Entry {
    User(Box<User>),
    /// A new user from an invitation, and the name of the organization.
    Joined(Box<User>, String),
    Refused(Failure),
}

/// Finds, links or makes the user of a login. `invitation` is the invitation whose page the person
/// came from. It comes first when the person has more than one.
pub async fn enter(person: &Person, invitation: Option<i64>) -> laravel::Result<Entry> {
    match enter_once(person, invitation).await {
        // Another request made the same user or the same identity. Now this request finds it.
        Err(error) if db::is_unique_violation(&error) => enter_once(person, invitation).await,
        result => result,
    }
}

async fn enter_once(person: &Person, invitation: Option<i64>) -> laravel::Result<Entry> {
    if let Some(user) = known(person).await? {
        return Ok(Entry::User(Box::new(user)));
    }
    let Some(email) = person.email.clone() else {
        return Ok(Entry::Refused(Failure::Unverified));
    };

    // bcrypt runs before the transaction, so the transaction does not hold its locks for the hash.
    let password = if with_email(&email).await?.is_empty() && has_access(&email).await? {
        Some(unknown_password().await?)
    } else {
        None
    };

    transaction::write(async move |_| {
        let users = User::query()
            .filter(db::raw!("lower(email) = {email}"))
            .order_by(User::id.asc())
            .limit(2)
            .lock_for_update()
            .get()
            .await?;

        match (users.as_slice(), password) {
            ([user], _) => link(person, user).await,
            ([], Some(password)) => make(person, &email, &password, invitation).await,
            ([], None) => Ok(Entry::Refused(Failure::NoAccess)),
            // Old data can hold one email two times, with other capital letters.
            _ => Ok(Entry::Refused(Failure::NotLinked)),
        }
    })
    .await
}

/// Whether the person is the logged-in `user`. A user who has no identity of the issuer gets it
/// here, with the rules of a login. Another person changes nothing.
pub async fn confirm(person: &Person, user: &User) -> laravel::Result<Result<(), Failure>> {
    if let Some(identity) = UserIdentity::find_by_subject(&person.issuer, &person.subject).await? {
        return Ok(if identity.user_id == user.id {
            Ok(())
        } else {
            Err(Failure::OtherIdentity)
        });
    }

    let Some(email) = person.email.clone() else {
        return Ok(Err(Failure::Unverified));
    };

    let user_id = user.id;

    transaction::write(async move |_| {
        let user = User::query()
            .filter(User::id.eq(user_id))
            .lock_for_update()
            .first()
            .await?;
        let Some(user) = user.filter(|user| user.email.eq_ignore_ascii_case(&email)) else {
            return Ok(Err(Failure::OtherIdentity));
        };

        Ok(match link(person, &user).await? {
            Entry::Refused(failure) if user.email_verified_at.is_none() => Err(failure),
            // The user has another identity of this provider.
            Entry::Refused(_) => Err(Failure::OtherIdentity),
            _ => Ok(()),
        })
    })
    .await
}

/// The user of a known identity. The login needs no email.
async fn known(person: &Person) -> laravel::Result<Option<User>> {
    let Some(identity) = UserIdentity::find_by_subject(&person.issuer, &person.subject).await? else {
        return Ok(None);
    };

    UserIdentity::query()
        .filter(UserIdentity::id.eq(identity.id))
        .update()
        .last_login_at(laravel::now())
        .await?;

    User::find(identity.user_id).await
}

/// Links the identity to a user with the same email. The caller holds the lock of the user row, so
/// the user cannot change the email at the same time.
async fn link(person: &Person, user: &User) -> laravel::Result<Entry> {
    if user.email_verified_at.is_none() || UserIdentity::exists_for(user.id, &person.issuer).await? {
        return Ok(Entry::Refused(Failure::NotLinked));
    }

    add_identity(person, user).await?;

    Ok(Entry::User(Box::new(user.clone())))
}

/// Makes the user from an invitation, or as a member when the domain is allowed.
async fn make(
    person: &Person,
    email: &str,
    password: &PasswordHash,
    invitation: Option<i64>,
) -> laravel::Result<Entry> {
    let mut invited = pending_invitations(email).await?;
    // The invitation of the page comes first, then the newest one.
    invited.sort_by_key(|found| (Some(found.id) != invitation, std::cmp::Reverse(found.id)));

    if let Some(found) = invited.first() {
        let joiner = HashedJoiner::New {
            name: person.account_name(email),
            password: password.clone(),
        };

        if let Some(user) = invitations::accept_locked(found.id, joiner).await? {
            let organization = Organization::find_or_fail(found.organization_id).await?;
            add_identity(person, &user).await?;

            return Ok(Entry::Joined(Box::new(user), organization.name));
        }
    }

    let Some(organization) = home_organization().await?.filter(|_| domain_is_allowed(email)) else {
        return Ok(Entry::Refused(Failure::NoAccess));
    };

    let user = create!(User {
        name: person.account_name(email),
        email,
        password,
        email_verified_at: laravel::now(),
    })
    .await?;
    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role: Role::Member,
    })
    .await?;
    add_identity(person, &user).await?;

    Ok(Entry::User(Box::new(user)))
}

async fn add_identity(person: &Person, user: &User) -> laravel::Result<()> {
    create!(UserIdentity {
        user_id: user.id,
        issuer: &person.issuer,
        subject: &person.subject,
        last_login_at: laravel::now(),
    })
    .await?;

    tracing::info!(
        user_id = user.id.get(),
        "A user got an identity of the identity provider."
    );

    Ok(())
}

async fn with_email(email: &str) -> laravel::Result<Vec<User>> {
    User::query()
        .filter(db::raw!("lower(email) = {email}"))
        .limit(1)
        .get()
        .await
}

/// Whether a person with no account can get one.
async fn has_access(email: &str) -> laravel::Result<bool> {
    Ok(domain_is_allowed(email) || !pending_invitations(email).await?.is_empty())
}

async fn pending_invitations(email: &str) -> laravel::Result<Vec<OrganizationInvitation>> {
    let mut found = OrganizationInvitation::query()
        .filter(db::raw!("lower(email) = {email}"))
        .filter(OrganizationInvitation::accepted_at.is_null())
        .get()
        .await?;
    found.retain(OrganizationInvitation::is_pending);

    Ok(found)
}

/// The first organization of the instance. In practice an instance has one.
pub async fn home_organization() -> laravel::Result<Option<Organization>> {
    Organization::query().order_by(Organization::id.asc()).first().await
}

/// Compares the full domain. `evil-example.com` and `sub.example.com` are not `example.com`.
fn domain_is_allowed(email: &str) -> bool {
    let domains = laravel::config().section::<Sso>().domains();

    email
        .rsplit_once('@')
        .is_some_and(|(_, domain)| domains.iter().any(|allowed| allowed == domain))
}

/// A password that no person knows, as `install` makes it. The `users` table keeps its `password`
/// column with no null value, so the session guard and each password form work with no other case.
async fn unknown_password() -> laravel::Result<PasswordHash> {
    hash::make(&Password::from(random_alphanumeric(40)?)).await
}
