//! The client keys of a project: the Sentry DSN keys and the Rollbar access tokens. The ingest
//! reloads the keys within 5 seconds of a change.
//!
//! The page always masks a `post_server_item` token, also for an owner. The full value shows one
//! time, in the `server_token` flash of the create, rotate or reveal action.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{Sometimes, ValidatesRequest};
use serde::Serialize;
use serde_json::json;

use crate::actions::project_keys::{self, KeyChanges, NewKey};
use crate::http::toast_success;
use crate::models::{KeyKind, KeyScope, ProjectKey, User};
use crate::services::{project_access, project_urls};
use crate::support::utc;

#[laravel::input]
pub struct StoreKey {
    #[validate(required, max_length(100))]
    pub name: String,
    #[validate(required)]
    pub kind: KeyKind,
    #[validate(required_if(kind, "rollbar"))]
    pub scope: Option<KeyScope>,
    #[validate(min_value(1), max_value(1_000_000))]
    pub rate_limit_per_minute: Option<i32>,
}

impl ValidatesRequest for StoreKey {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        project_access::authorize_request(request, project_access::MANAGE).await
    }
}

/// A change of the name, the rate limit, or the active flag. A missing field keeps its value.
#[laravel::input]
pub struct UpdateKey {
    #[validate(required, max_length(100))]
    pub name: Sometimes<String>,
    #[validate(required)]
    pub is_active: Sometimes<bool>,
    #[validate(min_value(1), max_value(1_000_000))]
    pub rate_limit_per_minute: Sometimes<Option<i32>>,
}

impl ValidatesRequest for UpdateKey {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        project_access::authorize_request(request, project_access::MANAGE).await
    }
}

/// The fields of a key that the page shows. A server token is masked.
#[derive(Debug, Serialize)]
struct KeyRow {
    id: i64,
    name: String,
    kind: KeyKind,
    public_key: String,
    masked: bool,
    scope: Option<KeyScope>,
    is_active: bool,
    rate_limit_per_minute: Option<i32>,
    last_used_at: Option<String>,
    created_at: Option<String>,
    dsn: Option<String>,
}

impl From<ProjectKey> for KeyRow {
    fn from(key: ProjectKey) -> Self {
        Self {
            public_key: key.visible_public_key(),
            masked: key.is_server_token(),
            dsn: (key.kind == KeyKind::Sentry).then(|| project_urls::dsn(&key.public_key, key.project_id)),
            id: key.id,
            name: key.name,
            kind: key.kind,
            scope: key.scope,
            is_active: key.is_active,
            rate_limit_per_minute: key.rate_limit_per_minute,
            last_used_at: utc::iso_opt(key.last_used_at),
            created_at: utc::iso_opt(key.created_at),
        }
    }
}

/// `GET /projects/{project}/keys`.
pub async fn index(Authenticated(user): Authenticated<User>, Params(project_id): Params<i64>) -> laravel::Result<Page> {
    let (project, role) = project_access::find(&user, project_id).await?;

    let keys: Vec<KeyRow> = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id))
        .order_by(ProjectKey::kind.asc())
        .order_by(ProjectKey::id.asc())
        .get()
        .await?
        .into_iter()
        .map(KeyRow::from)
        .collect();

    Ok(inertia::render(
        "projects/Keys",
        props! {
            project => json!({ "id": project.id, "name": project.name }),
            keys,
            rollbar => project_urls::rollbar(),
            scopes => [KeyScope::PostServerItem, KeyScope::PostClientItem],
            can => json!({ "manage": role >= project_access::MANAGE }),
        },
    ))
}

/// `POST /projects/{project}/keys`.
pub async fn store(Params(project_id): Params<i64>, Valid(form): Valid<StoreKey>) -> laravel::Result<Redirect> {
    let key = project_keys::create_key(
        project_id,
        NewKey {
            name: form.name,
            kind: form.kind,
            scope: form.scope,
            rate_limit_per_minute: form.rate_limit_per_minute,
        },
    )
    .await?;

    flash_server_token(&key)?;
    toast_success("Key created.")?;

    Ok(Redirect::back())
}

/// `PATCH /projects/{project}/keys/{key}`: changes the name or the rate limit, or turns the key on
/// or off.
pub async fn update(
    Params((project_id, key_id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateKey>,
) -> laravel::Result<Redirect> {
    let mut key = find_key(project_id, key_id).await?;
    let message = match form.is_active {
        Sometimes::Present(false) => "Key disabled. The ingest refuses it within 5 seconds.",
        Sometimes::Present(true) => "Key enabled.",
        Sometimes::Missing => "Key saved.",
    };

    project_keys::update_key(
        &mut key,
        KeyChanges {
            name: form.name,
            is_active: form.is_active,
            rate_limit_per_minute: form.rate_limit_per_minute,
        },
    )
    .await?;

    toast_success(message)?;

    Ok(Redirect::back())
}

/// `POST /projects/{project}/keys/{key}/rotate`: gives the key a new value.
pub async fn rotate(
    Authenticated(user): Authenticated<User>,
    Params((project_id, key_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let mut key = managed_key(&user, project_id, key_id).await?;

    project_keys::rotate_key(&mut key).await?;
    flash_server_token(&key)?;
    toast_success("Key rotated. Update the SDKs that use the old value.")?;

    Ok(Redirect::back())
}

/// `POST /projects/{project}/keys/{key}/reveal`: shows an existing server token one time, with no
/// rotate. The route needs a recent password confirmation.
pub async fn reveal(
    Authenticated(user): Authenticated<User>,
    Params((project_id, key_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let key = managed_key(&user, project_id, key_id).await?;

    if !key.is_server_token() {
        laravel::abort!(StatusCode::NOT_FOUND);
    }

    flash_server_token(&key)?;

    Ok(Redirect::back())
}

/// A key of the project, after the check that the user can manage the keys.
async fn managed_key(user: &User, project_id: i64, key_id: i64) -> laravel::Result<ProjectKey> {
    let (project, _) = project_access::find(user, project_id).await?;
    project_access::require(user, &project, project_access::MANAGE).await?;

    find_key(project.id, key_id).await
}

/// A key of another project answers 404.
async fn find_key(project_id: i64, key_id: i64) -> laravel::Result<ProjectKey> {
    ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project_id) & ProjectKey::id.eq(key_id))
        .first()
        .await?
        .or_abort(StatusCode::NOT_FOUND)
}

/// Shows a server token one time. The DSN and a browser token show on the page, so they need no
/// flash.
fn flash_server_token(key: &ProjectKey) -> laravel::Result<()> {
    if key.is_server_token() {
        inertia::flash(
            "server_token",
            json!({ "id": key.id, "name": key.name, "value": key.public_key.as_str() }),
        )?;
    }

    Ok(())
}
