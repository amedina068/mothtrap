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
//!    A person who came from the page of an invitation for another email gets no account.
//! 5. Else nobody logs in. With a public client, each account of the provider can come here.

use laravel::auth::RememberToken;
use laravel::db;
use laravel::hash::{self, Password, PasswordHash};
use laravel::model::{create, update};

use crate::actions::invitations::{self, HashedJoiner};
use crate::actions::{device_authorizations, two_factor};
use crate::config::sso::Sso;
use crate::models::{Organization, OrganizationInvitation, OrganizationUser, Role, User, UserId, UserIdentity};
use crate::services::sso::{Failure, claims};
use crate::services::two_factor::random_alphanumeric;
use crate::services::{api_tokens, users};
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
    let entry = match enter_once(person, invitation).await {
        // Another request made the same user or the same identity. Now this request finds it.
        Err(error) if db::is_unique_violation(&error) => enter_once(person, invitation).await?,
        result => result?,
    };

    // A second tab waits for the lock of the invitation, and then the first tab used it.
    if matches!(entry, Entry::Refused(_))
        && let Some(user) = known(person).await?
    {
        return Ok(Entry::User(Box::new(user)));
    }

    Ok(entry)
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
            ([], None) => Ok(Entry::Refused(no_access(&email, invitation).await?)),
            // Old data can hold one email two times, with other capital letters.
            _ => Ok(Entry::Refused(Failure::TwoAccounts)),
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

    let user_id = user.id;

    transaction::write(async move |_| {
        let user = User::query()
            .filter(User::id.eq(user_id))
            .lock_for_update()
            .first()
            .await?;
        let Some(user) = user else {
            return Ok(Err(Failure::OtherIdentity));
        };

        if let Some(identity) = UserIdentity::of_user(user.id, &person.issuer).await? {
            return Ok(if identity.subject == person.subject {
                Ok(())
            } else {
                Err(Failure::OtherIdentity)
            });
        }

        match &person.email {
            None => Ok(Err(Failure::Unverified)),
            Some(email) if !user.email.eq_ignore_ascii_case(email) => Ok(Err(Failure::OtherEmail)),
            Some(_) => Ok(match link(person, &user).await? {
                Entry::Refused(failure) => Err(failure),
                _ => Ok(()),
            }),
        }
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
/// the user cannot change the email at the same time. A parallel login of the same person can come
/// first, for example from a second tab. Then the user has the identity already.
pub async fn link(person: &Person, user: &User) -> laravel::Result<Entry> {
    match UserIdentity::of_user(user.id, &person.issuer).await? {
        Some(identity) if identity.subject == person.subject => {}
        Some(_) => return Ok(Entry::Refused(Failure::NotLinked)),
        None if user.email_verified_at.is_none() => return Ok(Entry::Refused(Failure::EmailNotProven)),
        None => add_identity(person, user).await?,
    }

    Ok(Entry::User(Box::new(user.clone())))
}

/// What `user:sso` changed.
#[derive(Debug, Clone)]
pub struct Relinked {
    pub user: User,
    pub identity_removed: bool,
    pub email_changed: bool,
    pub access: Access,
}

/// What occurred with the sessions, the device logins and the API tokens of the user.
#[derive(Debug, Clone, Copy)]
pub enum Access {
    /// Mothtrap verified the email before.
    Kept { tokens: u64 },
    /// Mothtrap did not verify the email before. `two_factor` is true when two-factor
    /// authentication was on and is now off.
    Ended { tokens: u64, two_factor: bool },
}

/// Lets the next login of the person link to `user_id` again: the user loses the identity of the
/// issuer, and the email counts as verified. The operator knows the person, so no mail is
/// necessary. `None` when another user has the new email.
///
/// When Mothtrap did not verify the email before, another person can have the account: with single
/// sign-on off, a member can save the email of another person. So each way into the account ends.
pub async fn let_link_again(
    user_id: UserId,
    issuer: &str,
    new_email: Option<&str>,
) -> laravel::Result<Option<Relinked>> {
    let issuer = issuer.to_owned();
    let new_email = new_email.map(str::to_lowercase);
    // bcrypt runs before the transaction.
    let unknown = unknown_password().await?;

    transaction::write(async move |_| {
        let mut user = User::query()
            .filter(User::id.eq(user_id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let email = match &new_email {
            Some(email) if users::has_another_account(email, user_id).await? => return Ok(None),
            Some(email) if !user.email.eq_ignore_ascii_case(email) => email.clone(),
            _ => user.email.clone(),
        };
        let email_changed = email != user.email;
        let was_verified = user.email_verified_at.is_some();
        let verified_at = user
            .email_verified_at
            .filter(|_| !email_changed)
            .unwrap_or_else(|| laravel::now().timestamp());

        update!(user {
            email: email,
            email_verified_at: Some(verified_at),
        })
        .await?;
        let removed = UserIdentity::query()
            .filter(UserIdentity::user_id.eq(user_id) & UserIdentity::issuer.eq(&issuer))
            .delete()
            .await?;
        let access = if was_verified {
            Access::Kept {
                tokens: api_tokens::of_user(user_id).await?.len() as u64,
            }
        } else {
            end_access(&mut user, &unknown).await?
        };

        Ok(Some(Relinked {
            user,
            identity_removed: removed > 0,
            email_changed,
            access,
        }))
    })
    .await
}

/// Ends each session, remember cookie, API token and device login of the user. A session stops when
/// the stored hash of the password changes, with each session driver. An instance owner keeps the
/// password for an emergency, so only the text of the hash changes: `$2y$` and `$2b$` name the same
/// bcrypt.
///
/// Each other user also loses two-factor authentication. The wrong person can have turned it on, and a
/// session that waits for the code has no hash of the password that can stop it.
async fn end_access(user: &mut User, unknown: &PasswordHash) -> laravel::Result<Access> {
    let password = if user.is_owner {
        same_password(&user.password)
    } else {
        unknown.clone()
    };

    update!(user {
        password: password,
        remember_token: None::<RememberToken>,
    })
    .await?;
    let two_factor = !user.is_owner && user.has_enabled_two_factor_authentication();
    if !user.is_owner {
        two_factor::disable(user).await?;
    }
    device_authorizations::deny_all_of_user(user.id).await?;

    Ok(Access::Ended {
        tokens: api_tokens::revoke_all_of_user(user.id).await?,
        two_factor,
    })
}

/// Another text of the same bcrypt hash.
fn same_password(hash: &PasswordHash) -> PasswordHash {
    let text = hash.as_str();

    PasswordHash::from(match text.strip_prefix("$2y$") {
        Some(rest) => format!("$2b${rest}"),
        None => text.replacen("$2b$", "$2y$", 1).replacen("$2a$", "$2y$", 1),
    })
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

    // The person wants the role of the invitation. An account as a member is not the answer.
    if invitation_is_for_another(email, invitation).await? {
        return Ok(Entry::Refused(Failure::OtherInvitation));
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

async fn no_access(email: &str, invitation: Option<i64>) -> laravel::Result<Failure> {
    Ok(if invitation_is_for_another(email, invitation).await? {
        Failure::OtherInvitation
    } else {
        Failure::NoAccess
    })
}

/// Whether the person came from the page of an invitation with another email.
async fn invitation_is_for_another(email: &str, invitation: Option<i64>) -> laravel::Result<bool> {
    let Some(id) = invitation else {
        return Ok(false);
    };

    Ok(OrganizationInvitation::find(id)
        .await?
        .is_some_and(|found| !found.email.eq_ignore_ascii_case(email)))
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
