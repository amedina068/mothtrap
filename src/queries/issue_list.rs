//! The reads of the issue list: one page of rows, the status counts, the filter options, the
//! assignee choices, the cached total and the fresh count of the live pill.
//!
//! A list query never selects `events.payload`, and the page offset has a cap, so a deep page
//! never scans the whole project.

use std::collections::HashMap;

use laravel::cache;
use laravel::db::{self, col};
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;
use serde_json::{Value, json};

use crate::ingest::store::USER;
use crate::models::{IssueId, IssueStatus, MuteCondition, OrganizationId, ProjectId, UserId};
use crate::queries::environments;
use crate::queries::issue_charts;
use crate::queries::issue_detail;
use crate::queries::issue_search::{self, IssueFilters, QueryParams, StatusFilter};
use crate::services::{platforms, short_ids};
use crate::support::utc;

/// The rows of one page.
pub const PER_PAGE: u64 = 50;

/// The deepest page. A larger page number shows this page, so the offset stays below 10,000 rows.
pub const MAX_PAGE: u64 = 200;

/// How long a total stays in the cache, in seconds.
pub const TOTAL_TTL: i64 = 30;

/// The fresh count stops here, and the page shows it as "100+".
pub const FRESH_LIMIT: u64 = 101;

/// The oldest `since` of the fresh count, in hours before now.
const FRESH_MAX_AGE_HOURS: i64 = 24;

#[derive(db::FromRow)]
struct IssueRow {
    id: IssueId,
    title: String,
    culprit: Option<String>,
    level: String,
    status: String,
    is_regression: bool,
    regressed_at: Option<Timestamp>,
    resolved_in_release: Option<String>,
    resolved_in_next_release: bool,
    muted_until: Option<Timestamp>,
    mute_condition: Option<MuteCondition>,
    mute_target: Option<i64>,
    times_seen: i64,
    times_sampled: i64,
    users_seen: i32,
    first_seen: Timestamp,
    last_seen: Timestamp,
    assigned_user_id: Option<UserId>,
}

/// An assignee choice. Only the members page shows an email.
#[derive(db::FromRow, Serialize, Debug, Clone)]
pub struct Member {
    pub id: UserId,
    pub name: String,
}

/// The page number of the `page` query value: 1 for a bad value, at most `MAX_PAGE`.
pub fn page_number(params: &QueryParams) -> u64 {
    params
        .text("page")
        .and_then(|page| page.parse::<u64>().ok())
        .filter(|page| *page >= 1)
        .map_or(1, |page| page.min(MAX_PAGE))
}

/// One page of rows in the page shape `{data, meta}`, with no total.
pub async fn rows(project_id: ProjectId, filters: &IssueFilters, page: u64) -> laravel::Result<Value> {
    let offset = (page - 1) * PER_PAGE;
    let columns = [
        "issues.id",
        "issues.title",
        "issues.culprit",
        "issues.level",
        "issues.status",
        "issues.is_regression",
        "issues.regressed_at",
        "issues.resolved_in_release",
        "issues.resolved_in_next_release",
        "issues.muted_until",
        "issues.mute_condition",
        "issues.mute_target",
        "issues.times_seen",
        "issues.times_sampled",
        "issues.users_seen",
        "issues.first_seen",
        "issues.last_seen",
        "issues.assigned_user_id",
    ];
    let mut rows: Vec<IssueRow> = issue_search::page(project_id, filters, columns, PER_PAGE + 1, offset)
        .await?
        .get()
        .await?;

    let has_more = rows.len() as u64 > PER_PAGE && page < MAX_PAGE;
    rows.truncate(PER_PAGE as usize);

    let ids: Vec<IssueId> = rows.iter().map(|row| row.id).collect();
    let mut sparklines = issue_charts::sparklines(&ids).await?;
    let assignees = names(rows.iter().filter_map(|row| row.assigned_user_id).collect()).await?;
    let regressions: Vec<IssueId> = rows
        .iter()
        .filter(|row| row.is_regression && row.status == IssueStatus::Unresolved.as_str())
        .map(|row| row.id)
        .collect();
    let mut releases = issue_detail::regression_releases(&regressions).await?;
    let count = rows.len() as u64;
    let notes = notes(project_id, filters, count == 0).await?;

    let data: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            let assignee = row
                .assigned_user_id
                .and_then(|id| assignees.get(&id).map(|name| json!({ "id": id, "name": name })));

            json!({
                "id": row.id,
                "short_id": short_ids::format(row.id),
                "title": row.title,
                "culprit": row.culprit,
                "level": row.level,
                "status": row.status,
                "is_regression": row.is_regression,
                "regressed_at": utc::iso_opt(row.regressed_at),
                "regressed_in_release": releases.remove(&row.id),
                "resolved_in_release": row.resolved_in_release,
                "resolved_in_next_release": row.resolved_in_next_release,
                "muted_until": utc::iso_opt(row.muted_until),
                "mute_condition": row.mute_condition,
                "mute_count": row.mute_target,
                "times_seen": row.times_seen,
                "times_sampled": row.times_sampled,
                "users_seen": row.users_seen,
                "first_seen": utc::iso(row.first_seen),
                "last_seen": utc::iso(row.last_seen),
                "assignee": assignee,
                "sparkline": sparklines.remove(&row.id).unwrap_or_default(),
            })
        })
        .collect();

    let mut shape = json!({
        "data": data,
        "meta": {
            "per_page": PER_PAGE,
            "total": null,
            "next_cursor": has_more.then(|| (page + 1).to_string()),
            "prev_cursor": (page > 1).then(|| (page - 1).to_string()),
            "from": (count > 0).then_some(offset + 1),
            "to": (count > 0).then_some(offset + count),
        },
    });
    for (name, value) in notes {
        shape["meta"][name] = value;
    }

    Ok(shape)
}

/// The facts that tell why the list has no issue or not all of them:
///
/// - `indexing`: the percent of the old events that `user`, `url` and `tag` can find, until the
///   job `IndexOldEvents` ends.
/// - `elsewhere`: for an empty list, the number of issues that match in another status.
/// - `user_setup`: for an empty list of a search by user, when no event of the project has a user:
///   the documentation that tells how to send it.
async fn notes(
    project_id: ProjectId,
    filters: &IssueFilters,
    is_empty: bool,
) -> laravel::Result<Vec<(&'static str, Value)>> {
    let mut notes = Vec::new();

    if let Some(percent) = issue_search::indexing_percent(filters).await? {
        notes.push(("indexing", json!(percent)));
    }

    if !is_empty {
        return Ok(notes);
    }

    let has_filters = IssueFilters {
        status: filters.status,
        sort: filters.sort,
        ..IssueFilters::default()
    } != *filters;

    if has_filters && filters.status != StatusFilter::All {
        let all = IssueFilters {
            status: StatusFilter::All,
            ..filters.clone()
        };
        let elsewhere = issue_search::search(project_id, &all).await?.count().await?;
        notes.push(("elsewhere", json!(elsewhere)));
    }

    if filters.user.is_some() {
        let has_user = db::query!("SELECT 1 FROM issue_terms WHERE project_id = {project_id} AND kind = {USER} LIMIT 1")
            .select_one()
            .await?
            .is_some()
            // While the job runs, an old event can have the only user.
            || db::query!("SELECT 1 FROM events WHERE project_id = {project_id} AND user_id IS NOT NULL LIMIT 1")
                .select_one()
                .await?
                .is_some();
        if !has_user {
            let platform = db::query!("SELECT platform FROM projects WHERE id = {project_id}")
                .scalar::<Option<String>>()
                .await?
                .flatten();
            notes.push(("user_setup", json!(platforms::user_docs(platform.as_deref()))));
        }
    }

    Ok(notes)
}

/// The number of issues of the project in each status. The count reads each issue of the
/// project, so it stays in the cache for `TOTAL_TTL` seconds, as the totals do. A state change
/// from the dashboard makes it old at once (`forget_totals`).
pub async fn status_counts(project_id: ProjectId) -> laravel::Result<Value> {
    let version: i64 = cache::get(&version_key(project_id)).await?.unwrap_or(0);
    let key = format!("project:{project_id}:issues:status-counts:{version}");
    let counts: HashMap<String, i64> = cache::remember(&key, TOTAL_TTL.seconds(), async move || {
        db::query!("SELECT status, COUNT(*) AS aggregate FROM issues WHERE project_id = {project_id} GROUP BY status")
            .select_as::<(String, i64)>()
            .await
            .map(|rows| rows.into_iter().collect::<HashMap<String, i64>>())
    })
    .await?;
    let count = |status: &str| counts.get(status).copied().unwrap_or(0);

    Ok(json!({
        "unresolved": count("unresolved"),
        "resolved": count("resolved"),
        "muted": count("muted"),
    }))
}

/// The members of the organization in name order: the assignee choices.
pub async fn members(organization_id: OrganizationId) -> laravel::Result<Vec<Member>> {
    db::table("users")
        .select(["users.id", "users.name"])
        .filter(db::exists(
            db::table("organization_user")
                .filter(col("organization_user.user_id").eq(col("users.id")))
                .filter(col("organization_user.organization_id").eq(organization_id)),
        ))
        .order_by("users.name")
        .order_by("users.id")
        .get()
        .await
}

/// The most environments in the filter. An SDK can send a new environment name with each event,
/// so a project can have many.
pub const ENVIRONMENT_CHOICES: u64 = 100;

/// The most releases in the filter.
pub const RELEASE_CHOICES: usize = 50;

/// The choices of the environment and release filters: the oldest 100 visible environments by name,
/// and 50 releases. An active value is always a choice, also a hidden environment or another release.
///
/// The browser key of a project is public, so a person can send a new environment or release with
/// each event. Such names are new, and they have no deploy and no source map. So the choices keep the
/// oldest environments, and the releases with a deploy or a source map.
pub async fn filter_options(project_id: ProjectId, filters: &IssueFilters) -> laravel::Result<Value> {
    let environments: Vec<String> = environments::visible_up_to(project_id, ENVIRONMENT_CHOICES)
        .await?
        .rows
        .into_iter()
        .map(|environment| environment.name)
        .collect();
    let releases = release_choices(project_id).await?;

    Ok(json!({
        "environments": with_active(environments, filters.environment.as_deref()),
        "releases": with_active(releases, filters.release.as_deref()),
    }))
}

/// The releases with a deploy or a source map, then the newest ones, `RELEASE_CHOICES` in all, the
/// newest first.
async fn release_choices(project_id: ProjectId) -> laravel::Result<Vec<String>> {
    let limit = RELEASE_CHOICES as i64;
    let mut choices: Vec<(i64, String)> = db::query!(
        "SELECT id, version FROM releases WHERE project_id = {project_id} AND id IN \
         (SELECT release_id FROM deploys WHERE project_id = {project_id} \
         UNION SELECT release_id FROM source_maps WHERE project_id = {project_id}) \
         ORDER BY id DESC LIMIT {limit}"
    )
    .select_as()
    .await?;
    let newest: Vec<(i64, String)> =
        db::query!("SELECT id, version FROM releases WHERE project_id = {project_id} ORDER BY id DESC LIMIT {limit}")
            .select_as()
            .await?;

    for release in newest {
        if choices.len() >= RELEASE_CHOICES {
            break;
        }

        if !choices.contains(&release) {
            choices.push(release);
        }
    }

    choices.sort_by_key(|(id, _)| std::cmp::Reverse(*id));

    Ok(choices.into_iter().map(|(_, version)| version).collect())
}

/// The count of the matching issues. On Postgres with 1M issues a text search count takes about
/// 400 ms, so each total stays in the cache for 30 seconds. A state change from the dashboard
/// makes the totals of its project old at once.
pub async fn total(project_id: ProjectId, filters: &IssueFilters) -> laravel::Result<u64> {
    let version: i64 = cache::get(&version_key(project_id)).await?.unwrap_or(0);
    let key = format!("project:{project_id}:issues:count:{version}:{}", filters.count_key());
    let filters = filters.clone();

    cache::remember(&key, TOTAL_TTL.seconds(), async move || {
        issue_search::search(project_id, &filters).await?.count().await
    })
    .await
}

/// Makes the cached totals of the project old. Call it after the commit of a state change.
pub async fn forget_totals(project_id: ProjectId) -> laravel::Result<()> {
    cache::increment_or_add(&version_key(project_id), 1, 30.days()).await?;

    Ok(())
}

/// The server time that the client sends back as `since`: one second before now. `last_seen` has
/// no fraction of a second, so an event in the same second as the page counts as fresh.
pub fn as_of() -> String {
    utc::iso(laravel::now().timestamp() - 1.second())
}

/// The count of the matching issues with an event after `since`, at most `FRESH_LIMIT`. A `since`
/// that is not in the format of `as_of` gives 0 and runs no query.
pub async fn fresh_count(project_id: ProjectId, filters: &IssueFilters, since: Option<&str>) -> laravel::Result<u64> {
    let Some(since) = since.and_then(utc::parse_iso) else {
        return Ok(0);
    };
    let now = laravel::now().timestamp();
    let oldest = now - FRESH_MAX_AGE_HOURS.hours();
    let since = utc::civil(since.clamp(oldest, now));
    let mut query = issue_search::search(project_id, filters).await?;

    // The search has no status filter for "all". A list lets the index (project_id, status,
    // last_seen) read one range for each status.
    if filters.status == StatusFilter::All {
        query = query.filter(col("issues.status").is_in(["unresolved", "resolved", "muted"]));
    }

    let rows: Vec<i64> = query
        .select(["issues.id"])
        .filter(col("issues.last_seen").gt(since))
        .limit(FRESH_LIMIT)
        .pluck("issues.id")
        .await?;

    Ok(rows.len() as u64)
}

fn version_key(project_id: ProjectId) -> String {
    format!("project:{project_id}:issues:version")
}

fn with_active(mut values: Vec<String>, active: Option<&str>) -> Vec<String> {
    if let Some(active) = active
        && !values.iter().any(|value| value == active)
    {
        values.push(active.to_owned());
    }

    values
}

/// The names of the users, by id.
async fn names(mut ids: Vec<UserId>) -> laravel::Result<HashMap<UserId, String>> {
    ids.sort_unstable();
    ids.dedup();

    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    let members: Vec<Member> = db::table("users")
        .select(["id", "name"])
        .filter(col("id").is_in(&ids))
        .get()
        .await?;

    Ok(members.into_iter().map(|member| (member.id, member.name)).collect())
}
