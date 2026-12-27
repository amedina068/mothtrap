//! The discarded groups of a project, for the pages and the REST API.

use std::collections::HashMap;

use laravel::db::{self, col};
use laravel::pagination::Paginator;
use serde::Serialize;
use serde_json::{Value, json};

use super::issue_detail;
use crate::models::{DiscardedGroup, ProjectId, User, UserId};
use crate::services::page::{self, BadCursor, CursorPage, CursorValue, Keyset, Order};
use crate::support::utc;

/// The number of the discarded groups of a project, and the number of their events.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Totals {
    pub groups: i64,
    pub events: i64,
}

/// `None` when the project has no discarded group.
pub async fn totals(project_id: ProjectId) -> laravel::Result<Option<Totals>> {
    let (groups, events): (i64, i64) = db::query!(
        "SELECT COUNT(*), CAST(COALESCE(SUM(events), 0) AS BIGINT) FROM discarded_groups \
         WHERE project_id = {project_id}"
    )
    .select_as::<(i64, i64)>()
    .await?
    .into_iter()
    .next()
    .unwrap_or_default();

    Ok((groups > 0).then_some(Totals { groups, events }))
}

/// One page of the groups of the project, the newest discard first.
pub async fn page(project_id: ProjectId) -> laravel::Result<Paginator<DiscardedGroup>> {
    DiscardedGroup::query()
        .filter(DiscardedGroup::project_id.eq(project_id))
        .order_by(DiscardedGroup::id.desc())
        .paginate(page::PER_PAGE)
        .await
}

/// The same list with a signed cursor.
pub async fn keyset(
    project_id: ProjectId,
    per_page: u64,
    cursor: Option<&str>,
) -> laravel::Result<Result<CursorPage<DiscardedGroup>, BadCursor>> {
    let builder = db::table("discarded_groups")
        .select(["discarded_groups.*"])
        .filter(col("discarded_groups.project_id").eq(project_id));

    Keyset::new([Order::integer("discarded_groups.id", "id", true)])
        .paginate::<DiscardedGroup>(builder, per_page, cursor, |group| vec![CursorValue::Integer(group.id)])
        .await
}

/// The fields of each group, in the order of `groups`. One query reads the names of the users.
pub async fn fields(groups: &[DiscardedGroup]) -> laravel::Result<Vec<Value>> {
    let ids: Vec<UserId> = groups.iter().filter_map(|group| group.discarded_by_user_id).collect();
    let users: HashMap<UserId, User> = issue_detail::users_by_id(ids).await?;

    Ok(groups
        .iter()
        .map(|group| {
            let user = group.discarded_by_user_id.and_then(|id| users.get(&id));

            json!({
                "id": group.id,
                "title": group.title,
                "culprit": group.culprit,
                "level": group.level,
                "events": group.events,
                "last_event_at": utc::iso_opt(group.last_event_at),
                "discarded_by": user.map(|user| json!({ "id": user.id, "name": user.name })),
                "discarded_at": utc::iso(group.created_at),
            })
        })
        .collect())
}
