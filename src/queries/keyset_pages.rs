//! The keyset pages that the REST API and the product MCP tools share, so both read a list in the
//! same order with the same signed cursors.

use laravel::db::{self, FromRow, col};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{Deploy, Issue, IssueId, Level, OrganizationId, Project, ProjectId, Release, SourceMap};
use crate::queries::issue_search::{self, IssueFilters, Sort};
use crate::services::page::{BadCursor, CursorPage, CursorValue, Keyset, Order};

/// The issues of the projects that match the filters, in the order of the sort, newest first. A list
/// of one project and a list of many projects have the same order and the same cursors.
pub async fn issues(
    project_ids: &[ProjectId],
    filters: &IssueFilters,
    per_page: u64,
    cursor: Option<&str>,
) -> laravel::Result<Result<CursorPage<Issue>, BadCursor>> {
    let queries = match project_ids {
        [project_id] if !issue_search::reads_by_status(filters) => {
            vec![issue_search::search(*project_id, filters).await?]
        }
        many => issue_search::search_projects(many, filters).await?,
    };
    let queries = queries.into_iter().map(|query| query.select(["issues.*"])).collect();
    let first = match filters.sort {
        Sort::LastSeen => Order::time("issues.last_seen", "last_seen", true),
        Sort::FirstSeen => Order::time("issues.first_seen", "first_seen", true),
        Sort::Events => Order::integer("issues.times_seen", "times_seen", true),
        Sort::Users => Order::integer("issues.users_seen", "users_seen", true),
    };
    let sort = filters.sort;

    Keyset::new([first, Order::integer("issues.id", "id", true)])
        .paginate_all::<Issue>(queries, per_page, cursor, move |issue| {
            let first = match sort {
                Sort::LastSeen => CursorValue::time(issue.last_seen),
                Sort::FirstSeen => CursorValue::time(issue.first_seen),
                Sort::Events => CursorValue::Integer(issue.times_seen),
                Sort::Users => CursorValue::Integer(i64::from(issue.users_seen)),
            };

            vec![first, CursorValue::Integer(issue.id.get())]
        })
        .await
}

/// The live projects of the organizations, by name, then id.
pub async fn projects(
    organization_ids: Vec<OrganizationId>,
    per_page: u64,
    cursor: Option<&str>,
) -> laravel::Result<Result<CursorPage<Project>, BadCursor>> {
    let builder = db::table("projects")
        .select(["projects.*"])
        .filter(col("projects.organization_id").is_in(organization_ids))
        .filter(col("projects.deleted_at").is_null());

    Keyset::new([
        Order::text("projects.name", "name", false),
        Order::integer("projects.id", "id", false),
    ])
    .paginate::<Project>(builder, per_page, cursor, |project| {
        vec![
            CursorValue::Text(project.name.clone()),
            CursorValue::Integer(project.id.get()),
        ]
    })
    .await
}

/// The releases of the project, newest first.
pub async fn releases(
    project_id: ProjectId,
    per_page: u64,
    cursor: Option<&str>,
) -> laravel::Result<Result<CursorPage<Release>, BadCursor>> {
    let builder = db::table("releases")
        .select(["releases.*"])
        .filter(col("releases.project_id").eq(project_id));

    Keyset::new([Order::integer("releases.id", "id", true)])
        .paginate::<Release>(builder, per_page, cursor, |release| {
            vec![CursorValue::Integer(release.id)]
        })
        .await
}

/// The deploys of a release, newest first.
pub async fn deploys(
    project_id: ProjectId,
    release_id: i64,
    per_page: u64,
    cursor: Option<&str>,
) -> laravel::Result<Result<CursorPage<Deploy>, BadCursor>> {
    let builder = db::table("deploys")
        .select(["deploys.*"])
        .filter(col("deploys.project_id").eq(project_id))
        .filter(col("deploys.release_id").eq(release_id));

    Keyset::new([
        Order::time("deploys.deployed_at", "deployed_at", true),
        Order::integer("deploys.id", "id", true),
    ])
    .paginate::<Deploy>(builder, per_page, cursor, |deploy| {
        vec![CursorValue::time(deploy.deployed_at), CursorValue::Integer(deploy.id)]
    })
    .await
}

/// The source maps of one list.
#[derive(Debug, Clone, Copy)]
pub enum MapsOf {
    Release(i64),
    /// The maps of the project with no release.
    NoRelease(ProjectId),
}

/// The source maps of the list, by name, then id.
pub async fn source_maps(
    maps: MapsOf,
    per_page: u64,
    cursor: Option<&str>,
) -> laravel::Result<Result<CursorPage<SourceMap>, BadCursor>> {
    let builder = db::table("source_maps").select(["source_maps.*"]).filter(match maps {
        MapsOf::Release(id) => col("source_maps.release_id").eq(id),
        MapsOf::NoRelease(id) => col("source_maps.project_id").eq(id) & col("source_maps.release_id").is_null(),
    });

    Keyset::new([
        Order::text("source_maps.name", "name", false),
        Order::integer("source_maps.id", "id", false),
    ])
    .paginate::<SourceMap>(builder, per_page, cursor, |map| {
        vec![CursorValue::Text(map.name.clone()), CursorValue::Integer(map.id)]
    })
    .await
}

/// One event of an event list: the columns with no payload.
#[derive(Debug, Clone, FromRow)]
pub struct EventRow {
    pub id: i64,
    pub event_id: Uuid,
    pub issue_id: IssueId,
    pub received_at: Timestamp,
    pub occurred_at: Option<Timestamp>,
    pub environment: Option<String>,
    pub release: Option<String>,
    pub level: Level,
    pub platform: Option<String>,
    pub user_id: Option<String>,
    pub payload_size: i32,
}

const EVENT_COLUMNS: [&str; 11] = [
    "id",
    "event_id",
    "issue_id",
    "received_at",
    "occurred_at",
    "environment",
    "release",
    "level",
    "platform",
    "user_id",
    "payload_size",
];

/// The events of the issue by receive time, newest first, as the REST API and the MCP
/// `list-events` tool list them. The (`issue_id`, `received_at`) index serves this order. `None`
/// is no filter.
pub async fn issue_events(
    issue_id: IssueId,
    environment: Option<&str>,
    release: Option<&str>,
    per_page: u64,
    cursor: Option<&str>,
) -> laravel::Result<Result<CursorPage<EventRow>, BadCursor>> {
    let mut builder = db::table("events")
        .select(EVENT_COLUMNS)
        .filter(col("issue_id").eq(issue_id));

    if let Some(environment) = environment {
        builder = builder.filter(col("environment").eq(environment));
    }

    if let Some(release) = release {
        builder = builder.filter(col("release").eq(release));
    }

    Keyset::new([
        Order::time("received_at", "received_at", true),
        Order::integer("id", "id", true),
    ])
    .paginate::<EventRow>(builder, per_page, cursor, |event| {
        vec![CursorValue::time(event.received_at), CursorValue::Integer(event.id)]
    })
    .await
}
