//! The issue search of a project. The filters come from the query string of the issue list:
//!
//! - `status`: `unresolved` (the default), `resolved`, `muted`, or `all`.
//! - `level`: one level or a list of levels.
//! - `environment`, `release`: the issues with at least one event in this environment or release.
//!   The filters read the pair tables `issue_environments` and `issue_releases`, not the events.
//! - `tag`: `key:value`, or a list of at most 3. The issues with at least one event that has the
//!   tag. The key ends at the first colon. A list must match all of its tags. `browser`, `os` and
//!   `device` also match the names that the ingest read from the user agent.
//! - `query`: text in the title or the culprit. The case does not matter. A short id of an issue
//!   of the project, for example `MOTH-48213`, also matches that issue.
//! - `sort`: `last_seen` (the default), `first_seen`, `events`, or `users`. Always descending.
//!
//! An empty value is no filter. A bad value is an `InvalidFilter` that names the filter.

use std::collections::BTreeMap;

use laravel::db::{self, Builder, Driver, IntoExpr, col};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::models::{Issue, Level, ProjectId};
use crate::services::short_ids;
use crate::support::event_payload::CLIENT_KEYS;
use crate::support::like;

pub const MAX_TAGS: usize = 3;
pub const MAX_TAG_KEY: usize = 64;
pub const MAX_TAG_VALUE: usize = 200;
const MAX_ENVIRONMENT: usize = 64;
const MAX_RELEASE: usize = 200;
const MAX_QUERY: usize = 200;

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

    pub fn get(&self, key: &str) -> Option<&Param> {
        self.0.get(key)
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

/// The checked filters of the issue list.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct IssueFilters {
    pub status: StatusFilter,
    pub levels: Vec<Level>,
    pub environment: Option<String>,
    pub release: Option<String>,
    pub tags: Vec<(String, String)>,
    pub query: Option<String>,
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
            sort,
        })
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
            self.query
        ]);

        hex::encode(&Sha256::digest(identity.to_string().as_bytes())[..16])
    }
}

/// The issues of the project that match the filters, with no order and no columns. A deleted issue
/// matches nothing.
pub fn search(project_id: ProjectId, filters: &IssueFilters) -> Builder {
    let query = db::table("issues").filter(col("issues.project_id").eq(project_id));

    // The index (project_id, status, last_seen) answers both filters, so a count reads no issue row.
    let query = if filters.status == StatusFilter::All {
        query.filter(col("issues.status").ne(Issue::DELETED_STATUS))
    } else {
        query.filter(col("issues.status").eq(filters.status.as_str()))
    };

    matching(query, filters, |table| pairs_of(table, project_id))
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
/// and the other sorts must read each issue, and one query then reads them faster.
pub fn search_projects(project_ids: &[ProjectId], filters: &IssueFilters) -> laravel::Result<Vec<Builder>> {
    let statuses = filters.status.statuses();

    if db::default_connection()?.driver() != Driver::Postgres {
        return Ok(statuses
            .iter()
            .map(|status| {
                let query = db::table("issues")
                    .filter(col("issues.project_id").is_in(project_ids))
                    .filter(col("issues.status").eq(*status));

                // SQLite makes a join of an `exists` with no limit, and it then does not stop early.
                matching(query, filters, |table| {
                    pairs_of(table, col("issues.project_id")).limit(1)
                })
            })
            .collect());
    }

    let ordered_by_index = filters.sort == Sort::LastSeen && filters.query.is_none();

    if ordered_by_index && project_ids.len() * statuses.len() <= MAX_BRANCHES {
        return Ok(project_ids
            .iter()
            .flat_map(|project_id| {
                statuses.iter().map(move |status| {
                    let query = db::table("issues")
                        .filter(col("issues.project_id").eq(*project_id))
                        .filter(col("issues.status").eq(*status));

                    matching(query, filters, |table| pairs_of(table, *project_id))
                })
            })
            .collect());
    }

    let query = db::table("issues")
        .filter(col("issues.project_id").is_in(project_ids))
        .filter(col("issues.status").is_in(statuses.iter().copied()));

    Ok(vec![matching(query, filters, |table| {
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
fn matching(mut query: Builder, filters: &IssueFilters, pairs: impl Fn(&str) -> Builder) -> Builder {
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

    // An exact match, so % and _ are text. The issue id binds the first column of the index
    // (issue_id, key, value). On Postgres, the project id binds the first column of
    // (project_id, key, value). SQLite has no such index.
    //
    // The names from the user agent are in `issue_clients`, not in the tags.
    for (key, value) in &filters.tags {
        let has = |table: &str| {
            db::exists(
                pairs(table)
                    .filter(col(format!("{table}.key")).eq(key.as_str()))
                    .filter(col(format!("{table}.value")).eq(value.as_str())),
            )
        };
        query = query.filter(if CLIENT_KEYS.contains(&key.as_str()) {
            has("issue_clients") | has("event_tags")
        } else {
            has("event_tags")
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
