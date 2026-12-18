//! The client keys of a project: the Mothtrap server and browser keys, and the legacy Sentry DSN
//! keys and Rollbar access tokens. The ingest reloads the keys within 5 seconds of a change.
//!
//! The page always masks a Mothtrap server key and a `post_server_item` token, also for an owner.
//! The full value shows one time, in the `server_token` flash of the create or rotate action. A
//! `post_server_item` token can also show one more time with Reveal. A Mothtrap server key cannot:
//! the database holds only its digest.
//!
//! A server key that a browser page sent has `browser_used_at`: the time of the last
//! `server_key_in_browser` refusal of its current value (`services::server_key_in_browser`). The
//! page tells the user to rotate the key.
//!
//! The form adds only legacy keys. Each project has its Mothtrap keys from `create_project` or
//! from the v0.4.0 migration.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{Sometimes, invalid};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::actions::project_keys::{self, KeyChanges, NewKey, OriginsError};
use crate::http::access::ProjectManager;
use crate::http::toast_success;
use crate::models::{KeyKind, KeyScope, KeyValue, ProjectId, ProjectKey};
use crate::queries;
use crate::services::project_access::{self, ProjectMember};
use crate::services::project_urls;
use crate::services::server_key_in_browser;
use crate::support::utc;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreKey {
    #[validate(required, max_length(100))]
    pub name: String,
    #[validate(required, one_of("sentry", "rollbar"))]
    pub kind: KeyKind,
    #[validate(required_if(kind, "rollbar"), one_of("post_server_item", "post_client_item"))]
    pub scope: Option<KeyScope>,
    #[validate(min_value(1), max_value(1_000_000))]
    pub rate_limit_per_minute: Option<i32>,
}

/// A change of the name, the rate limit, or the active flag. A missing field keeps its value.
#[laravel::input]
#[validate(authenticated)]
pub struct UpdateKey {
    #[validate(required, max_length(100))]
    pub name: Sometimes<String>,
    #[validate(required)]
    pub is_active: Sometimes<bool>,
    #[validate(min_value(1), max_value(1_000_000))]
    pub rate_limit_per_minute: Sometimes<Option<i32>>,
    /// The allowed origins of a browser key. `update` checks each entry
    /// (`project_keys::check_allowed_origins`). The middleware turns an empty entry into null, and
    /// the check drops it.
    pub allowed_origins: Sometimes<Option<Vec<Option<String>>>>,
}

/// The `{key}` of the route. The route parses it before the access check, so a value that is not
/// a number answers 404 for each role.
#[derive(Deserialize)]
pub struct KeyParam {
    key: i64,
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
    /// The time of the last `server_key_in_browser` refusal of a server key. `None` for each
    /// other key.
    browser_used_at: Option<String>,
    /// The allowed origins of a browser key. An empty list allows each origin. `None` for each
    /// other key.
    allowed_origins: Option<Vec<String>>,
}

impl From<ProjectKey> for KeyRow {
    fn from(key: ProjectKey) -> Self {
        Self {
            public_key: key.visible_public_key(),
            masked: key.is_server_token(),
            dsn: (key.kind == KeyKind::Sentry).then(|| project_urls::dsn(&key.public_key, key.project_id)),
            allowed_origins: key
                .is_browser_key()
                .then(|| key.allowed_origins_list().unwrap_or_default()),
            id: key.id,
            name: key.name,
            kind: key.kind,
            scope: key.scope,
            is_active: key.is_active,
            rate_limit_per_minute: key.rate_limit_per_minute,
            last_used_at: utc::iso_opt(key.last_used_at),
            created_at: utc::iso_opt(key.created_at),
            browser_used_at: None,
        }
    }
}

/// `GET /projects/{project}/keys`.
pub async fn index(ProjectMember { project, role }: ProjectMember) -> laravel::Result<Page> {
    let mut keys = Vec::new();
    for key in queries::project_keys::for_project(project.id).await? {
        let browser_used_at = server_key_in_browser::last_use(&key).await;
        keys.push(KeyRow {
            browser_used_at,
            ..KeyRow::from(key)
        });
    }

    Ok(inertia::render(
        "projects/Keys",
        props! {
            project => json!({ "id": project.id, "name": project.name }),
            keys,
            rollbar => project_urls::rollbar(),
            mothtrap => json!({ "url": project_urls::mothtrap() }),
            scopes => [KeyScope::PostServerItem, KeyScope::PostClientItem],
            can => json!({ "manage": role >= project_access::MANAGE }),
        },
    ))
}

/// `POST /projects/{project}/keys`.
pub async fn store(manager: ProjectManager, Valid(form): Valid<StoreKey>) -> laravel::Result<Redirect> {
    let created = project_keys::create_key(
        manager.project.id,
        NewKey {
            name: form.name,
            kind: form.kind,
            scope: form.scope,
            rate_limit_per_minute: form.rate_limit_per_minute,
        },
    )
    .await?;

    flash_server_token(&created.key, &created.value)?;
    toast_success("Key created.")?;

    Ok(Redirect::back())
}

/// `PATCH /projects/{project}/keys/{key}`: changes the name or the rate limit, or turns the key on
/// or off.
pub async fn update(
    Params(KeyParam { key }): Params<KeyParam>,
    manager: ProjectManager,
    Valid(form): Valid<UpdateKey>,
) -> laravel::Result<Redirect> {
    let mut key = find_key(manager.project.id, key).await?;
    let allowed_origins = match form.allowed_origins {
        Sometimes::Present(origins) => Sometimes::Present(origins.map(|list| list.into_iter().flatten().collect())),
        Sometimes::Missing => Sometimes::Missing,
    };
    if let Sometimes::Present(origins) = &allowed_origins
        && let Err(OriginsError(message)) = project_keys::check_allowed_origins(&key, origins.as_deref())
    {
        invalid!(allowed_origins => message);
    }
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
            allowed_origins,
        },
    )
    .await?;

    toast_success(message)?;

    Ok(Redirect::back())
}

/// `POST /projects/{project}/keys/{key}/rotate`: gives the key a new value.
pub async fn rotate(Params(KeyParam { key }): Params<KeyParam>, manager: ProjectManager) -> laravel::Result<Redirect> {
    let mut key = find_key(manager.project.id, key).await?;

    let value = project_keys::rotate_key(&mut key).await?;
    flash_server_token(&key, &value)?;
    toast_success("Key rotated. Update the SDKs that use the old value.")?;

    Ok(Redirect::back())
}

/// `POST /projects/{project}/keys/{key}/reveal`: shows an existing `post_server_item` token one
/// time, with no rotate. The route needs a recent password confirmation. A Mothtrap server key
/// answers 404: the database holds only its digest.
pub async fn reveal(Params(KeyParam { key }): Params<KeyParam>, manager: ProjectManager) -> laravel::Result<Redirect> {
    let key = find_key(manager.project.id, key).await?;

    if !key.is_revealable() {
        laravel::abort!(StatusCode::NOT_FOUND);
    }

    flash_server_token(&key, &key.public_key)?;

    Ok(Redirect::back())
}

/// A key of another project answers 404.
async fn find_key(project_id: ProjectId, key_id: i64) -> laravel::Result<ProjectKey> {
    queries::project_keys::find(project_id, key_id)
        .await?
        .or_abort(StatusCode::NOT_FOUND)
}

/// Shows a server key or a server token one time. `value` is its full value. The DSN, a browser
/// key and a browser token show on the page, so they need no flash.
pub fn flash_server_token(key: &ProjectKey, value: &KeyValue) -> laravel::Result<()> {
    if key.is_server_token() {
        inertia::flash(
            "server_token",
            json!({ "id": key.id, "name": key.name, "value": value.as_str() }),
        )?;
    }

    Ok(())
}
