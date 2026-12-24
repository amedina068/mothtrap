//! `/api/v1/projects/{project}/discarded-groups`: the groups whose events the ingest discards, and
//! the stop of a discard. `DELETE /api/v1/issues/{issue}?discard=true` adds a group.

use laravel::prelude::*;
use serde::Deserialize;

use super::bad_cursor;
use super::projects::PageQuery;
use crate::actions::discarded_groups;
use crate::http::access::{ApiProject, ApiProjectManager};
use crate::queries;
use crate::services::page;

/// The groups of the project, the newest discard first. Each member can read the list.
pub async fn index(ApiProject { member, .. }: ApiProject, Query(query): Query<PageQuery>) -> laravel::Result<Response> {
    let page = queries::discarded_groups::keyset(
        member.project.id,
        page::per_page(query.per_page.as_deref()),
        query.cursor.as_deref(),
    )
    .await?
    .map_err(|_| bad_cursor())?;
    let rows = queries::discarded_groups::fields(&page.items).await?;

    Ok(Json(page.into_page(rows)).into_response())
}

/// The `{group}` of the route.
#[derive(Deserialize)]
pub struct GroupParam {
    group: i64,
}

/// Stops the discard. The next event of the group makes a new issue.
pub async fn destroy(
    ApiProjectManager(ApiProject { token, member }): ApiProjectManager,
    Params(GroupParam { group }): Params<GroupParam>,
) -> laravel::Result<Response> {
    discarded_groups::stop(&member.project, group, &token.user).await?;

    Ok(StatusCode::NO_CONTENT.into_response())
}
