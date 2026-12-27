//! The issue search of a project. The filters come from the query string of the issue list:
//!
//! - `status`: `unresolved` (the default), `resolved`, `muted`, or `all`.
//! - `level`: one level or a list of levels.
//! - `environment`, `release`: the issues with at least one event in this environment or release.
//!   The filters read the pair tables `issue_environments` and `issue_releases`, not the events.
//! - `tag`: `key:value`, or a list of at most 3. The issues with at least one event that has the
//!   tag. The key ends at the first colon. A list must match all of its tags. `browser`, `os` and
//!   `device` also match the names that the ingest read from the user agent.
//! - `user`: the id, the username or the email of a user of the app. The username and the email do
//!   not depend on the case.
//! - `url`: the start of the path of the request, or a full URL. The search does not read the domain
//!   or the query, and a number or a UUID in the path matches each one (`ingest_core::search::path`).
//! - `assignee`: `me`, `none`, or the id of a member.
//! - `seen`: `1h`, `24h`, `7d` or `14d`. The issues with an event in this time before now.
//! - `from`, `to`: the issues with an event in this range, in UTC, to the hour. A date with no time
//!   is the full day. `seen` cannot go with them.
//! - `query`: text in the title or the culprit. The case does not matter. A short id of an issue
//!   of the project, for example `MOTH-48213`, also matches that issue.
//! - `sort`: `last_seen` (the default), `first_seen`, `events`, or `users`. Always descending.
//!
//! An empty value is no filter. A bad value is an `InvalidFilter` that names the filter.
//!
//! **The index.** `user` and `url` read `issue_terms`, which has the distinct values of each issue.
//! The job `IndexOldEvents` adds the values of the events from before an upgrade. Until it ends,
//! `user` also reads `events.user_id`, and `url` finds only the newer events.
//!
//! `tag` reads `issue_terms` on SQLite, after the job ends, and `event_tags` on Postgres. SQLite
//! needed tens of seconds to test the tags of the events of a large project. Postgres does not, and
//! it reads a tag of many issues faster from `event_tags`.

use std::collections::BTreeMap;

use ingest_core::search;
use laravel::db::{self, Builder, Condition, Driver, IntoExpr, col};
use laravel::time::{Timestamp, civil};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::ingest::store::{PATH, TAG_PREFIX, USER};
use crate::models::{Issue, Level, ProjectId, UserId};
use crate::services::short_ids;
use crate::support::event_payload::CLIENT_KEYS;
use crate::support::{like, utc};

pub const MAX_TAGS: usize = 3;
pub const MAX_TAG_KEY: usize = 64;
pub const MAX_TAG_VALUE: usize = 200;
const MAX_ENVIRONMENT: usize = 64;
const MAX_RELEASE: usize = 200;
const MAX_QUERY: usize = 200;
const MAX_USER: usize = 200;
const MAX_URL: usize = 2000;
const MAX_TIME: usize = 40;

/// The most issues that a term lists by id. With more matches, the database reads the issues in the
/// order of the list and tests each one, so it stops at the end of the page.
const LISTED_ISSUES: usize = 1000;
const LISTED_ISSUES_AND_ONE: i64 = LISTED_ISSUES as i64 + 1;

/// The parameters of a query string in the PHP form: `key=value` is text, and `key[]=value` or
/// `key[0]=value` is a list. A repeated text key keeps the last value.
#[derive(Debug, Default, Clone)]
pub struct QueryParams(BTreeMap<String, Param>);

#[derive(Debug, Clone, PartialEq)]
pub enum Param {
    Text(String),
    /// The items of a list. `None` is an item that is itself a list, for example `tag[0][]=a`.
    List(Vec<Option<String>>),
}

impl QueryParams {
    pub fn parse(query: Option<&str>) -> Self {
        let mut params: BTreeMap<String, Param> = BTreeMap::new();

        for (key, value) in form_urlencoded::parse(query.unwrap_or("").as_bytes()) {
            let Some(bracket) = key.find('[') else {
                params.insert(key.into_owned(), Param::Text(value.into_owned()));
                continue;
            };
            let name = key[..bracket].to_owned();
            let nested = key[bracket..].matches('[').count() > 1;
            let item = (!nested).then(|| value.into_owned());

            match params.get_mut(&name) {
                Some(Param::List(items)) => items.push(item),
                _ => {
                    params.insert(name, Param::List(vec![item]));
                }
            }
        }

        Self(params)
    }

    /// The first parameter that is not one of `known`.
    pub fn unknown(&self, known: &[&str]) -> Option<&str> {
        self.0.keys().map(String::as_str).find(|key| !known.contains(key))
    }

    pub fn get(&self, key: &str) -> Option<&Param> {
        self.0.get(key)
    }

    /// The query string of the parameters, in the order of the names.
    pub fn to_query(&self) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());

        for (key, param) in &self.0 {
            match param {
                Param::Text(text) => {
                    query.append_pair(key, text);
                }
                Param::List(items) => {
                    for item in items.iter().flatten() {
                        query.append_pair(&format!("{key}[]"), item);
                    }
                }
            }
        }

        query.finish()
    }

    /// Removes the bad value of the filter `name`. Of a list of tags, the good ones stay.
    fn remove_bad(&mut self, name: &str) -> bool {
        if name == "tag"
            && let Some(Param::List(items)) = self.0.get_mut(name)
        {
            let mut good: Vec<Option<String>> = Vec::new();

            for item in items.iter() {
                if good.len() < MAX_TAGS
                    && !good.contains(item)
                    && tag_filters(Some(&Param::List(vec![item.clone()]))).is_ok()
                {
                    good.push(item.clone());
                }
            }

            if good.len() < items.len() {
                *items = good;
                return true;
            }
        }

        self.0.remove(name).is_some()
    }

    /// The trimmed text of a text parameter, or `None` when it is blank, missing or a list.
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Param::Text(text)) => Some(text.trim()).filter(|text| !text.is_empty()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusFilter {
    #[default]
    Unresolved,
    Resolved,
    Muted,
    All,
}

impl StatusFilter {
    pub const VALUES: [&str; 4] = ["unresolved", "resolved", "muted", "all"];

    /// The values of `issues.status` that the filter shows.
    fn statuses(self) -> &'static [&'static str] {
        match self {
            Self::All => &Self::VALUES[..Self::All as usize],
            one => std::slice::from_ref(&Self::VALUES[one as usize]),
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "unresolved" => Some(Self::Unresolved),
            "resolved" => Some(Self::Resolved),
            "muted" => Some(Self::Muted),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        Self::VALUES[self as usize]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    LastSeen,
    FirstSeen,
    Events,
    Users,
}

impl Sort {
    pub const VALUES: [&str; 4] = ["last_seen", "first_seen", "events", "users"];

    fn parse(value: &str) -> Option<Self> {
        match value {
            "last_seen" => Some(Self::LastSeen),
            "first_seen" => Some(Self::FirstSeen),
            "events" => Some(Self::Events),
            "users" => Some(Self::Users),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        Self::VALUES[self as usize]
    }

    /// The column of the sort. An allow-list, so no input reaches the SQL as a name.
    fn column(self) -> &'static str {
        match self {
            Self::LastSeen => "issues.last_seen",
            Self::FirstSeen => "issues.first_seen",
            Self::Events => "issues.times_seen",
            Self::Users => "issues.users_seen",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Assignee {
    /// The person who searches. `IssueFilters::for_viewer` changes it to a member.
    Me,
    Nobody,
    Member(i64),
}

impl Assignee {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "me" => Some(Self::Me),
            "none" => Some(Self::Nobody),
            id => id.parse().ok().filter(|id| *id > 0).map(Self::Member),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Seen {
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "14d")]
    TwoWeeks,
}

impl Seen {
    pub const VALUES: [&str; 4] = ["1h", "24h", "7d", "14d"];

    fn parse(value: &str) -> Option<Self> {
        match value {
            "1h" => Some(Self::Hour),
            "24h" => Some(Self::Day),
            "7d" => Some(Self::Week),
            "14d" => Some(Self::TwoWeeks),
            _ => None,
        }
    }

    fn seconds(self) -> i64 {
        match self {
            Self::Hour => 3600,
            Self::Day => 86_400,
            Self::Week => 7 * 86_400,
            Self::TwoWeeks => 14 * 86_400,
        }
    }
}

/// A filter value that the search refuses. `filter` names the query key.
#[derive(Debug, Clone, PartialEq)]
pub struct InvalidFilter {
    pub filter: &'static str,
    pub message: String,
}

impl InvalidFilter {
    fn new(filter: &'static str, message: impl Into<String>) -> Self {
        Self {
            filter,
            message: message.into(),
        }
    }

    fn one_of(filter: &'static str, values: &[&str]) -> Self {
        Self::new(filter, format!("The {filter} must be one of: {}.", values.join(", ")))
    }
}

/// The query parameters of the issue list of the REST API: the filters, and the cursor of the page.
pub const API_PARAMETERS: [&str; 15] = [
    "status",
    "level",
    "environment",
    "release",
    "tag",
    "query",
    "user",
    "url",
    "assignee",
    "seen",
    "from",
    "to",
    "sort",
    "per_page",
    "cursor",
];

/// The checked filters of the issue list.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct IssueFilters {
    pub status: StatusFilter,
    pub levels: Vec<Level>,
    pub environment: Option<String>,
    pub release: Option<String>,
    pub tags: Vec<(String, String)>,
    pub query: Option<String>,
    /// The text as the person wrote it.
    pub user: Option<String>,
    /// The path of `url`, as `issue_terms` has it.
    pub path: Option<String>,
    pub assignee: Option<Assignee>,
    pub seen: Option<Seen>,
    /// The start of the range, in UTC.
    #[serde(skip)]
    pub from: Option<civil::DateTime>,
    /// The end of the range, in UTC.
    #[serde(skip)]
    pub to: Option<civil::DateTime>,
    pub sort: Sort,
}

impl IssueFilters {
    /// Checks the filters in the order of the PHP rules, so the first error names the same filter.
    pub fn from_params(params: &QueryParams) -> Result<Self, InvalidFilter> {
        let status = match params.get("status") {
            None => StatusFilter::default(),
            Some(Param::Text(text)) if text.trim().is_empty() => StatusFilter::default(),
            Some(Param::Text(text)) => StatusFilter::parse(text.trim())
                .ok_or_else(|| InvalidFilter::one_of("status", &StatusFilter::VALUES))?,
            Some(Param::List(_)) => return Err(InvalidFilter::one_of("status", &StatusFilter::VALUES)),
        };

        let levels = levels(params.get("level"))?;
        let environment = text_filter(params, "environment", MAX_ENVIRONMENT)?;
        let release = text_filter(params, "release", MAX_RELEASE)?;
        let tags = tag_filters(params.get("tag"))?;
        let query = text_filter(params, "query", MAX_QUERY)?;
        let user = text_filter(params, "user", MAX_USER)?;
        let path = match text_filter(params, "url", MAX_URL)? {
            Some(url) => Some(
                search::path(&url)
                    .ok_or_else(|| InvalidFilter::new("url", "The url must have a path, for example /checkout."))?,
            ),
            None => None,
        };
        let assignee = match text_filter(params, "assignee", MAX_TIME)? {
            Some(value) => Some(Assignee::parse(&value).ok_or_else(|| {
                InvalidFilter::new("assignee", "The assignee must be me, none or the id of a member.")
            })?),
            None => None,
        };
        let seen = match text_filter(params, "seen", MAX_TIME)? {
            Some(value) => Some(Seen::parse(&value).ok_or_else(|| InvalidFilter::one_of("seen", &Seen::VALUES))?),
            None => None,
        };
        let from = time_filter(params, "from", civil::Time::midnight())?;
        let to = time_filter(params, "to", civil::time(23, 59, 59, 0))?;

        if seen.is_some() && (from.is_some() || to.is_some()) {
            return Err(InvalidFilter::new("seen", "The seen filter cannot go with from or to."));
        }

        if let (Some(from), Some(to)) = (from, to)
            && from > to
        {
            return Err(InvalidFilter::new(
                "to",
                "The to time must not be before the from time.",
            ));
        }

        let sort = match params.get("sort") {
            None => Sort::default(),
            Some(Param::Text(text)) if text.trim().is_empty() => Sort::default(),
            Some(Param::Text(text)) => {
                Sort::parse(text.trim()).ok_or_else(|| InvalidFilter::one_of("sort", &Sort::VALUES))?
            }
            Some(Param::List(_)) => return Err(InvalidFilter::one_of("sort", &Sort::VALUES)),
        };

        Ok(Self {
            status,
            levels,
            environment,
            release,
            tags,
            query,
            user,
            path,
            assignee,
            seen,
            from,
            to,
            sort,
        })
    }

    /// The filters of the dashboard: a filter with a bad value is left out, so it does not remove
    /// the others. Returns the filters, the parameters that stay, and the names of the ones left out.
    pub fn from_page_params(params: &QueryParams) -> (Self, QueryParams, Vec<&'static str>) {
        let mut kept = params.clone();
        let mut bad = Vec::new();

        loop {
            match Self::from_params(&kept) {
                Ok(filters) => return (filters, kept, bad),
                Err(error) if kept.remove_bad(error.filter) => bad.push(error.filter),
                // Each error names a parameter, so this arm only ends the loop.
                Err(error) => return (Self::default(), QueryParams::default(), vec![error.filter]),
            }
        }
    }

    /// The filters of one person: `assignee=me` is this member.
    #[must_use]
    pub fn for_viewer(mut self, viewer: UserId) -> Self {
        if self.assignee == Some(Assignee::Me) {
            self.assignee = Some(Assignee::Member(viewer.into()));
        }

        self
    }

    /// The `filters` prop of the issue list: the values as the URL has them.
    pub fn page_prop(&self, params: &QueryParams) -> Value {
        let text = |key: &str| params.text(key).unwrap_or("").to_owned();

        json!({
            "status": self.status.as_str(),
            "level": text("level"),
            "environment": text("environment"),
            "release": text("release"),
            "tag": self.tags.iter().map(|(key, value)| format!("{key}:{value}")).collect::<Vec<_>>(),
            "query": text("query"),
            "user": text("user"),
            "url": text("url"),
            // What the search of `url` compares, so the page can show it.
            "url_path": self.path.clone().unwrap_or_default(),
            "assignee": text("assignee"),
            "seen": text("seen"),
            "from": text("from"),
            "to": text("to"),
            "sort": self.sort.as_str(),
        })
    }

    /// A key for the cache of the total. The sort does not change the total, and the same tags in
    /// another order share one key.
    pub fn count_key(&self) -> String {
        let mut tags = self.tags.clone();
        tags.sort();
        let identity = json!([
            self.status,
            self.levels,
            self.environment,
            self.release,
            tags,
            self.query,
            self.user,
            self.path,
            self.assignee,
            self.seen,
            self.from.map(|time| time.to_string()),
            self.to.map(|time| time.to_string())
        ]);

        hex::encode(&Sha256::digest(identity.to_string().as_bytes())[..16])
    }
}

/// The percent of the old events that the search has, while the job `IndexOldEvents` adds them.
/// `None` when the filters read none of those values, or the job ended.
pub async fn indexing_percent(filters: &IssueFilters) -> laravel::Result<Option<i64>> {
    if filters.user.is_none() && filters.path.is_none() && filters.tags.is_empty() {
        return Ok(None);
    }

    let position = db::query!(
        "SELECT first_event_id, end_event_id, before_event_id FROM search_backfill WHERE finished_at IS NULL"
    )
    .select_as::<(i64, i64, i64)>()
    .await?;

    Ok(position
        .first()
        .map(|&(first, end, before)| (end - before).saturating_mul(100) / (end - first).max(1)))
}

/// The issues of the project that match the filters, with no order and no columns. A deleted issue
/// matches nothing.
pub async fn search(project_id: ProjectId, filters: &IssueFilters) -> laravel::Result<Builder> {
    let lookups = Lookups::of(&[project_id], filters).await?;
    let few = lookups.are_few(filters) && db::default_connection()?.driver() == Driver::Sqlite;
    let id = project_id.get();
    let query = if few {
        db::table("issues").filter(db::raw!("+issues.project_id = {id}"))
    } else {
        db::table("issues").filter(col("issues.project_id").eq(project_id))
    };

    // The index (project_id, status, last_seen) answers both filters, so a count reads no issue row.
    let status = filters.status.as_str();
    let query = if filters.status == StatusFilter::All {
        query.filter(col("issues.status").ne(Issue::DELETED_STATUS))
    } else if few {
        query.filter(db::raw!("+issues.status = {status}"))
    } else {
        query.filter(col("issues.status").eq(status))
    };

    Ok(matching(query, filters, &lookups, |table| pairs_of(table, project_id)))
}

/// True when the page of one project joins one query for each status, as `search_projects` does.
///
/// The index `(project_id, status, last_seen)` has the order of the page only inside one status. One
/// query with `status <> 'deleted'` reads and sorts each issue of the project. The other sorts, a
/// text search and the issues of one person read all their issues, and one query does that faster.
pub fn reads_by_status(filters: &IssueFilters) -> bool {
    filters.status == StatusFilter::All
        && filters.sort == Sort::LastSeen
        && filters.query.is_none()
        && !matches!(filters.assignee, Some(Assignee::Member(_)))
}

/// One page of the issues of the project in the order of the sort, with the `columns`.
pub async fn page<const N: usize>(
    project_id: ProjectId,
    filters: &IssueFilters,
    columns: [&'static str; N],
    limit: u64,
    offset: u64,
) -> laravel::Result<Builder> {
    if !reads_by_status(filters) {
        let query = search(project_id, filters).await?.select(columns);

        return Ok(ordered(query, filters.sort).limit(limit).offset(offset));
    }

    let branches = search_projects(&[project_id], filters)
        .await?
        .into_iter()
        .map(|query| ordered(query.select(columns), filters.sort).limit(offset + limit));
    // The union has no table name, so its order has the names of the row.
    let sort = filters.sort.column().trim_start_matches("issues.");

    Ok(db::union_all(branches)
        .order_by(col(sort).desc())
        .order_by(col("id").desc())
        .limit(limit)
        .offset(offset))
}

/// The most queries that one page joins on Postgres. Postgres needs about 0.12 ms to plan each one,
/// also when the projects have few issues. The time of one `IN` query grows with the number of
/// issues. With 200,000 issues, 150 queries and one `IN` query need about the same time (18 to 24 ms).
/// With 1,000,000 issues, 150 queries need 32 ms, and one `IN` query needs 394 ms.
pub const MAX_BRANCHES: usize = 150;

/// The queries of one page of the issues of many projects, for `Keyset::paginate_all`. The index
/// `(project_id, status, last_seen)` has the order of the page only inside one project and one status.
///
/// SQLite reads the projects one after the other, and it stops in each project at the first issue
/// that is too old for the page. So the page has one query for each status. With two or more statuses
/// in one query, SQLite can read each issue of the projects.
///
/// Postgres does not stop early. So the page has one query for each project and status. A text search
/// and the other sorts must read each issue, and one query then reads them faster. One query is also
/// faster for a rare value and for the issues of one person: many queries read the same issues again.
pub async fn search_projects(project_ids: &[ProjectId], filters: &IssueFilters) -> laravel::Result<Vec<Builder>> {
    let statuses = filters.status.statuses();
    let lookups = Lookups::of(project_ids, filters).await?;

    if db::default_connection()?.driver() != Driver::Postgres {
        let few = lookups.are_few(filters) && !project_ids.is_empty();
        let ids: &Vec<i64> = &project_ids.iter().map(|id| id.get()).collect();

        return Ok(statuses
            .iter()
            .map(|&status| {
                let query = if few {
                    db::table("issues")
                        .filter(db::raw!("+issues.project_id IN ({...ids})"))
                        .filter(db::raw!("+issues.status = {status}"))
                } else {
                    db::table("issues")
                        .filter(col("issues.project_id").is_in(project_ids))
                        .filter(col("issues.status").eq(status))
                };

                // SQLite makes a join of an `exists` with no limit, and it then does not stop early.
                matching(query, filters, &lookups, |table| {
                    pairs_of(table, col("issues.project_id")).limit(1)
                })
            })
            .collect());
    }

    let ordered_by_index = filters.sort == Sort::LastSeen && filters.query.is_none() && !lookups.are_few(filters);

    if ordered_by_index && project_ids.len() * statuses.len() <= MAX_BRANCHES {
        return Ok(project_ids
            .iter()
            .flat_map(|project_id| {
                let lookups = &lookups;

                statuses.iter().map(move |status| {
                    let query = db::table("issues")
                        .filter(col("issues.project_id").eq(*project_id))
                        .filter(col("issues.status").eq(*status));

                    matching(query, filters, lookups, |table| pairs_of(table, *project_id))
                })
            })
            .collect());
    }

    let query = db::table("issues")
        .filter(col("issues.project_id").is_in(project_ids))
        .filter(col("issues.status").is_in(statuses.iter().copied()));

    Ok(vec![matching(query, filters, &lookups, |table| {
        pairs_of(table, col("issues.project_id"))
    })])
}

/// The rows of a pair table, for example `issue_environments`, for the issue of the outer query.
fn pairs_of(table: &str, project_id: impl IntoExpr) -> Builder {
    db::table(table)
        .filter(col(format!("{table}.issue_id")).eq(col("issues.id")))
        .filter(col(format!("{table}.project_id")).eq(project_id))
}

/// Adds the filters after the project and the status. `pairs` gives the rows of a pair table for the
/// issue.
fn matching(mut query: Builder, filters: &IssueFilters, lookups: &Lookups, pairs: impl Fn(&str) -> Builder) -> Builder {
    if !filters.levels.is_empty() {
        query = query.filter(col("issues.level").is_in(&filters.levels));
    }

    // One probe of the pair index (project_id, value, issue_id) for each issue, not a read of the
    // events. Do not change it to `in`: on SQLite a common value then sorts every match.
    for (table, column, value) in [
        ("issue_environments", "environment", &filters.environment),
        ("issue_releases", "release", &filters.release),
    ] {
        if let Some(value) = value {
            query = query.filter(db::exists(
                pairs(table).filter(col(format!("{table}.{column}")).eq(value.as_str())),
            ));
        }
    }

    // The unary plus keeps SQLite from the index of the assignee for "nobody": most issues have none.
    match filters.assignee {
        // `for_viewer` changes `me`. With no viewer, it matches nothing.
        Some(Assignee::Me) => query = query.filter(db::raw!("1 = 0")),
        Some(Assignee::Nobody) => query = query.filter(db::raw!("+issues.assigned_user_id IS NULL")),
        Some(Assignee::Member(member)) => query = query.filter(col("issues.assigned_user_id").eq(member)),
        None => {}
    }

    if let Some(since) = lookups.since {
        query = query.filter(db::raw!("issues.last_seen >= {since}"));
    }

    query = in_range(query, filters.from, filters.to);

    for condition in [&lookups.user, &lookups.path].into_iter().flatten() {
        query = query.filter(condition.clone());
    }

    // An exact match, so % and _ are text. The names from the user agent are in `issue_clients`, not
    // in the tags.
    for ((key, value), term) in filters.tags.iter().zip(&lookups.tags) {
        let has = |table: &str| {
            db::exists(
                pairs(table)
                    .filter(col(format!("{table}.key")).eq(key.as_str()))
                    .filter(col(format!("{table}.value")).eq(value.as_str())),
            )
        };
        // Until the old events are in `issue_terms`, the events have the tags.
        let tag = term.clone().unwrap_or_else(|| has("event_tags"));
        query = query.filter(if CLIENT_KEYS.contains(&key.as_str()) {
            has("issue_clients") | tag
        } else {
            tag
        });
    }

    if let Some(text) = &filters.query {
        let pattern = like::contains(text);
        let mut matches = db::raw!("lower(issues.title) like {pattern} escape '!'")
            | db::raw!("lower(issues.culprit) like {pattern} escape '!'");

        // The project filter above stays, so the short id of another project matches nothing.
        if let Some(id) = short_ids::parse(text) {
            matches |= col("issues.id").eq(id);
        }

        query = query.filter(matches);
    }

    query
}

/// The issues with an event between `from` and `to`. An open range needs only the first or the last
/// event of the issue. A closed one reads the hours of the issues that started before it and ended
/// after it.
fn in_range(mut query: Builder, from: Option<civil::DateTime>, to: Option<civil::DateTime>) -> Builder {
    if let Some(from) = from {
        query = query.filter(db::raw!("issues.last_seen >= {from}"));
    }

    if let Some(to) = to {
        query = query.filter(db::raw!("issues.first_seen <= {to}"));
    }

    if let (Some(from), Some(to)) = (from, to) {
        let hour = from.date().at(from.hour(), 0, 0, 0);
        query = query.filter(db::raw!(
            "(issues.first_seen >= {from} OR issues.last_seen <= {to} OR EXISTS (SELECT 1 FROM \
             issue_hourly_counts hours WHERE hours.issue_id = issues.id AND hours.hour >= {hour} \
             AND hours.hour <= {to}))"
        ));
    }

    query
}

/// The values that the conditions of one search need. `search` and `search_projects` read them one
/// time for all their queries.
struct Lookups {
    /// The oldest `last_seen` of `seen`.
    since: Option<civil::DateTime>,
    user: Option<Condition>,
    path: Option<Condition>,
    /// The condition of `issue_terms` for each tag filter. `None` when the filter reads
    /// `event_tags`: on Postgres, and on SQLite until the old events are in `issue_terms`.
    tags: Vec<Option<Condition>>,
    /// True when one filter lists its issues by id, so no more than `LISTED_ISSUES` can match.
    few: bool,
}

impl Lookups {
    async fn of(project_ids: &[ProjectId], filters: &IssueFilters) -> laravel::Result<Self> {
        let since = match filters.seen {
            Some(seen) => Some(utc::civil(Timestamp::from_second(
                laravel::now().timestamp().as_second() - seen.seconds(),
            )?)),
            None => None,
        };
        let mut lookups = Self {
            since,
            user: None,
            path: None,
            tags: vec![None; filters.tags.len()],
            few: false,
        };

        if filters.user.is_none() && filters.path.is_none() && filters.tags.is_empty() {
            return Ok(lookups);
        }

        let indexed = db::query!("SELECT 1 FROM search_backfill WHERE finished_at IS NULL")
            .select_one()
            .await?
            .is_none();
        let terms = Terms {
            projects: project_ids.iter().map(|id| id.get()).collect(),
            sqlite: db::default_connection()?.driver() == Driver::Sqlite,
        };

        if let Some(user) = &filters.user {
            let lower = user.to_lowercase();
            let (mut matches, listed) = terms.equals(USER.to_owned(), user, &lower).await?;
            // The ids of the events are a second list, and it has no limit.
            lookups.few |= listed && indexed;
            let projects = &terms.projects;

            if !indexed && !projects.is_empty() {
                matches |= Condition::from(db::raw!(
                    "issues.id IN (SELECT issue_id FROM events WHERE project_id IN ({...projects}) AND user_id = {user})"
                ));
            }

            lookups.user = Some(matches);
        }

        if let Some(path) = &filters.path {
            let (matches, listed) = terms.starts_with(PATH, path).await?;
            lookups.few |= listed;
            lookups.path = Some(matches);
        }

        if indexed && terms.sqlite {
            for ((key, value), tag) in filters.tags.iter().zip(&mut lookups.tags) {
                let (matches, listed) = terms.equals(format!("{TAG_PREFIX}{key}"), value, value).await?;
                // A client name also matches the rows of `issue_clients`.
                lookups.few |= listed && !CLIENT_KEYS.contains(&key.as_str());
                *tag = Some(matches);
            }
        }

        Ok(lookups)
    }

    /// True when the search has few issues: the ids of a rare value, or the issues of one person.
    ///
    /// With no statistics, SQLite prefers each index of `project_id` to them. So its queries have a
    /// unary plus before the project and the status, which keeps those indexes out.
    fn are_few(&self, filters: &IssueFilters) -> bool {
        self.few || matches!(filters.assignee, Some(Assignee::Member(_)))
    }
}

/// The reads of `issue_terms` in the projects.
struct Terms {
    projects: Vec<i64>,
    sqlite: bool,
}

impl Terms {
    /// The issues with the value `first` or `second`.
    async fn equals(&self, kind: String, first: &str, second: &str) -> laravel::Result<(Condition, bool)> {
        let projects = &self.projects;

        if projects.is_empty() {
            return Ok((db::raw!("1 = 0").into(), true));
        }

        // One value has one row for each issue, so the read needs no `DISTINCT` and stops at the
        // limit. With `DISTINCT`, Postgres first reads all the rows of a common value.
        let mut values = vec![first];
        let ids = if first == second {
            db::query!(
                "SELECT issue_id FROM issue_terms WHERE project_id IN ({...projects}) AND kind = {kind} \
                 AND value = {first} LIMIT {LISTED_ISSUES_AND_ONE}"
            )
            .select_as::<i64>()
            .await?
        } else {
            values.push(second);
            db::query!(
                "SELECT DISTINCT issue_id FROM issue_terms WHERE project_id IN ({...projects}) AND kind = {kind} \
                 AND value IN ({first}, {second}) LIMIT {LISTED_ISSUES_AND_ONE}"
            )
            .select_as::<i64>()
            .await?
        };

        if let Some(listed) = listed(ids) {
            return Ok((listed, true));
        }

        let matches = if self.sqlite {
            db::raw!(
                "+issues.id IN (SELECT issue_id FROM issue_terms WHERE project_id IN ({...projects}) \
                 AND kind = {kind} AND value IN ({...values}))"
            )
            .into()
        } else {
            db::raw!(
                "issues.id IN (SELECT issue_id FROM issue_terms WHERE project_id IN ({...projects}) \
                 AND kind = {kind} AND value IN ({...values}))"
            )
            .into()
        };

        Ok((matches, false))
    }

    /// The issues with a value that starts with `start`. The index gives it as one range.
    async fn starts_with(&self, kind: &'static str, start: &str) -> laravel::Result<(Condition, bool)> {
        let projects = &self.projects;

        if projects.is_empty() {
            return Ok((db::raw!("1 = 0").into(), true));
        }

        let end = format!("{start}{}", char::MAX);
        let ids = db::query!(
            "SELECT DISTINCT issue_id FROM issue_terms WHERE project_id IN ({...projects}) AND kind = {kind} \
             AND value >= {start} AND value < {end} LIMIT {LISTED_ISSUES_AND_ONE}"
        )
        .select_as::<i64>()
        .await?;

        if let Some(listed) = listed(ids) {
            return Ok((listed, true));
        }

        let matches = if self.sqlite {
            db::raw!(
                "+issues.id IN (SELECT issue_id FROM issue_terms WHERE project_id IN ({...projects}) \
                 AND kind = {kind} AND value >= {start} AND value < {end})"
            )
            .into()
        } else {
            db::raw!(
                "issues.id IN (SELECT issue_id FROM issue_terms WHERE project_id IN ({...projects}) \
                 AND kind = {kind} AND value >= {start} AND value < {end})"
            )
            .into()
        };

        Ok((matches, false))
    }
}

/// The condition on these issues, or `None` for more than `LISTED_ISSUES`.
fn listed(ids: Vec<i64>) -> Option<Condition> {
    if ids.is_empty() {
        return Some(db::raw!("1 = 0").into());
    }

    (ids.len() <= LISTED_ISSUES).then(|| col("issues.id").is_in(ids))
}

/// The search in the order of the list: the sort column descending, then the id descending.
pub fn ordered(query: Builder, sort: Sort) -> Builder {
    query
        .order_by(col(sort.column()).desc())
        .order_by(col("issues.id").desc())
}

fn levels(param: Option<&Param>) -> Result<Vec<Level>, InvalidFilter> {
    let items: Vec<Option<String>> = match param {
        None => return Ok(Vec::new()),
        Some(Param::Text(text)) if text.trim().is_empty() => return Ok(Vec::new()),
        Some(Param::Text(text)) => vec![Some(text.clone())],
        Some(Param::List(items)) => items.clone(),
    };
    let names = Level::ALL.map(Level::as_str);
    let invalid = || InvalidFilter::one_of("level", &names);
    let mut levels = Vec::new();

    for item in items {
        let item = item.ok_or_else(invalid)?;

        if item.trim().is_empty() {
            continue;
        }

        let level = Level::parse(item.trim()).ok_or_else(invalid)?;

        if !levels.contains(&level) {
            levels.push(level);
        }
    }

    Ok(levels)
}

fn text_filter(params: &QueryParams, filter: &'static str, max: usize) -> Result<Option<String>, InvalidFilter> {
    match params.get(filter) {
        None => Ok(None),
        Some(Param::List(_)) => Err(InvalidFilter::new(
            filter,
            format!("The {filter} field must be a string."),
        )),
        Some(Param::Text(text)) => {
            let text = text.trim();

            if text.chars().count() > max {
                return Err(InvalidFilter::new(
                    filter,
                    format!("The {filter} field must not be greater than {max} characters."),
                ));
            }

            Ok(Some(text.to_owned()).filter(|text| !text.is_empty()))
        }
    }
}

/// The tag filters, at most 3, with no repeats, in the order of the input.
fn tag_filters(param: Option<&Param>) -> Result<Vec<(String, String)>, InvalidFilter> {
    let items: Vec<Option<String>> = match param {
        None => return Ok(Vec::new()),
        Some(Param::Text(text)) => vec![Some(text.clone())],
        Some(Param::List(items)) => items.clone(),
    };
    let items: Vec<Option<String>> = items
        .into_iter()
        .filter(|item| item.as_ref().is_none_or(|text| !text.trim().is_empty()))
        .collect();

    if items.len() > MAX_TAGS {
        return Err(InvalidFilter::new(
            "tag",
            format!("The tag field must not have more than {MAX_TAGS} items."),
        ));
    }

    let mut tags = Vec::new();

    for item in items {
        let item = item.ok_or_else(|| InvalidFilter::new("tag", "The tag field must be a string."))?;
        let tag = parse_tag(&item).map_err(|message| InvalidFilter::new("tag", message))?;

        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }

    Ok(tags)
}

/// A time of `from` or `to` in UTC: RFC 3339, `2026-12-01T10:00`, or a date. A date gets the time
/// `of_date`.
fn time_filter(
    params: &QueryParams,
    filter: &'static str,
    of_date: civil::Time,
) -> Result<Option<civil::DateTime>, InvalidFilter> {
    let Some(text) = text_filter(params, filter, MAX_TIME)? else {
        return Ok(None);
    };
    let time = if let Ok(date) = text.parse::<civil::Date>()
        && text.len() == 10
    {
        Some(date.to_datetime(of_date))
    } else if let Ok(instant) = text.parse::<Timestamp>() {
        Some(utc::civil(instant))
    } else {
        text.parse::<civil::DateTime>().ok()
    };

    time.map(Some).ok_or_else(|| {
        InvalidFilter::new(
            filter,
            format!("The {filter} must be a time in UTC, for example 2026-12-01T10:00."),
        )
    })
}

/// Splits `key:value` at the first colon and trims both parts.
fn parse_tag(tag: &str) -> Result<(String, String), String> {
    let Some((key, value)) = tag.split_once(':') else {
        return Err("A tag filter must be key:value.".to_owned());
    };
    let (key, value) = (key.trim(), value.trim());

    if key.is_empty() || value.is_empty() {
        Err("A tag filter must be key:value.".to_owned())
    } else if key.chars().count() > MAX_TAG_KEY {
        Err(format!("A tag key must have at most {MAX_TAG_KEY} characters."))
    } else if value.chars().count() > MAX_TAG_VALUE {
        Err(format!("A tag value must have at most {MAX_TAG_VALUE} characters."))
    } else {
        Ok((key.to_owned(), value.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filters(query: &str) -> Result<IssueFilters, InvalidFilter> {
        IssueFilters::from_params(&QueryParams::parse(Some(query)))
    }

    #[test]
    fn the_query_string_reads_text_and_lists() {
        let params = QueryParams::parse(Some("level=error&tag[]=a:1&tag[1]=b:2&tag=&status=muted&status=all"));

        assert_eq!(params.text("status"), Some("all"));
        assert_eq!(params.get("tag"), Some(&Param::Text(String::new())));
        assert_eq!(
            QueryParams::parse(Some("tag[]=a:1&tag[1]=b:2")).get("tag"),
            Some(&Param::List(vec![Some("a:1".into()), Some("b:2".into())]))
        );
    }

    #[test]
    fn empty_values_are_no_filter() {
        assert_eq!(
            filters("status=&level=&environment=%20&tag[]=&query=&sort=").unwrap(),
            IssueFilters::default()
        );
    }

    #[test]
    fn the_first_bad_filter_is_named() {
        assert_eq!(filters("status=closed&sort=nope").unwrap_err().filter, "status");
        assert_eq!(filters("level[]=error&level[]=loud").unwrap_err().filter, "level");
        assert_eq!(filters("status[]=all").unwrap_err().filter, "status");
        assert_eq!(filters("sort=price").unwrap_err().filter, "sort");
        assert_eq!(
            filters(&format!("environment={}", "e".repeat(65))).unwrap_err().filter,
            "environment"
        );
        assert_eq!(
            filters(&format!("release={}", "r".repeat(201))).unwrap_err().filter,
            "release"
        );
        assert_eq!(
            filters(&format!("query={}", "q".repeat(201))).unwrap_err().filter,
            "query"
        );
        assert!(filters(&format!("environment={}", "e".repeat(64))).is_ok());
    }

    #[test]
    fn the_tag_filters() {
        let parsed = filters("tag[]=%20os%20:%20Linux%20&tag[]=url:https://a.example/x&tag[]=os:Linux").unwrap();
        assert_eq!(
            parsed.tags,
            vec![
                ("os".into(), "Linux".into()),
                ("url".into(), "https://a.example/x".into())
            ]
        );

        for bad in [
            "tag=os",
            "tag=:Linux",
            "tag=os:",
            "tag[]=a:1&tag[]=b:2&tag[]=c:3&tag[]=d:4",
            "tag[0][]=a:1",
        ] {
            assert_eq!(filters(bad).unwrap_err().filter, "tag", "{bad}");
        }

        assert_eq!(
            filters(&format!("tag={}:v", "k".repeat(65))).unwrap_err().message,
            "A tag key must have at most 64 characters."
        );
    }

    #[test]
    fn the_count_key_ignores_the_sort_and_the_tag_order() {
        let first = filters("tag[]=a:1&tag[]=b:2&sort=events").unwrap();
        let second = filters("tag[]=b:2&tag[]=a:1").unwrap();

        assert_eq!(first.count_key(), second.count_key());
        assert_ne!(first.count_key(), filters("query=x").unwrap().count_key());
    }
}
