//! The full view of an issue and one of its events for the issue page. The keys of the result:
//!
//! - `issue`: the columns of the issue and the assignee.
//! - `event`: the selected event (default: the latest event), or null when the issue has no
//!   stored event.
//! - `navigation`: the event ids of the older, newer, oldest and latest event.
//! - `exceptions`: the exception chain, the exception that the app raised last first. Each one has
//!   its frames, the most recent call first. The stack trace of a message is one entry with no type.
//! - `breadcrumbs`: the breadcrumbs, oldest first.
//! - `tags`: the top values of each tag in the newest events, for at most 100 keys. The summary reads
//!   at most 5,000 events and 50,000 tags.
//! - `omitted_tags`: the number of the other keys. Only when there are more than 100 keys.
//! - `user`, `request`, `contexts`: from the payload.
//! - `laravel`: the route, the queue job or the Artisan command of a Laravel event, or null.
//!
//! The values from the payload are the data that the SDK sent, so the page shows them as text.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use ingest_core::limits::MAX_TAGS;
use ingest_core::normalize::mothtrap::is_inline_script;
use laravel::db::{self, Driver, col};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::{Map, Value, json};

use crate::ingest::store::sql;
use crate::models::{
    ActivityKind, Event, Issue, IssueActivity, IssueComment, IssueId, IssueStatus, ProjectId, User, UserId,
};
use crate::services::code_links::{self, CodeLinks};
use crate::services::short_ids;
use crate::support::event_payload::CLIENT_KEYS;
use crate::support::{event_payload, laravel_context, utc};

/// The tag summary reads only the newest events, so the page stays fast for a large issue.
pub const TAG_SAMPLE_EVENTS: i64 = 5000;
pub const TOP_TAG_VALUES: usize = 5;
/// The most keys of the tag summary. The browser key of a project is public, so a person can send a
/// new key with each event.
pub const TAG_KEYS: i64 = 100;
/// The most tags that the summary reads: 10 for each of 5,000 events. The database sorts them, and a
/// tag can have 1 KB, so more tags take seconds.
pub const MAX_TAG_ROWS: i64 = 50_000;

/// The most rows of the activity list.
pub const ACTIVITY_LIMIT: u64 = 100;

/// The event of the `?event=` query value. A value that is not an event of the issue is 404.
pub async fn selected_event(issue: &Issue, event_id: &str) -> laravel::Result<Event> {
    let event_id: Uuid = event_id.to_lowercase().parse().map_err(|_| laravel::abort(404))?;

    event_of_issue(issue, event_id).await?.or_abort(404)
}

/// The event of the issue with this event id, or `None`. The project id lets the unique
/// (`project_id`, `event_id`) index serve the read. With no project id, the database reads each
/// event of the issue.
pub async fn event_of_issue(issue: &Issue, event_id: Uuid) -> laravel::Result<Option<Event>> {
    Event::query()
        .filter(Event::project_id.eq(issue.project_id) & Event::issue_id.eq(issue.id) & Event::event_id.eq(event_id))
        .first()
        .await
}

/// Whether `event_id` is a valid id that the project of the issue has no event for. An event of
/// another issue of the project is not deleted.
pub async fn is_deleted_event(issue: &Issue, event_id: &str) -> laravel::Result<bool> {
    match event_id.to_lowercase().parse() {
        Ok(event_id) => Ok(event_in_project(issue.project_id, event_id).await?.is_none()),
        Err(_) => Ok(false),
    }
}

/// The event of the project with this event id, or `None`.
pub async fn event_in_project(project_id: ProjectId, event_id: Uuid) -> laravel::Result<Option<Event>> {
    Event::query()
        .filter(Event::project_id.eq(project_id) & Event::event_id.eq(event_id))
        .first()
        .await
}

pub async fn for_issue(issue: &Issue, event: Option<Event>) -> laravel::Result<Value> {
    let event = match event {
        Some(event) => Some(event),
        None => latest_event(issue.id).await?,
    };
    let (payload, omitted) = event.as_ref().map(payload).unwrap_or_default();
    let navigation = match &event {
        Some(event) => Some(navigation(issue.id, event).await?),
        None => None,
    };
    let links = match &event {
        Some(event) => code_links::for_event(issue.project_id, event.release.as_deref(), &payload).await?,
        None => None,
    };

    let (tags, omitted_tags) = tags(issue.id).await?;
    let mut fields = issue_fields(issue).await?;
    fields["mute_ended"] = mute_ended(issue).await?;
    fields["regressed_in_release"] = json!(regressed_in_release(issue).await?);
    let mut detail = json!({
        "issue": fields,
        "event": event.as_ref().map(|event| event_fields(event, &payload, omitted)),
        "navigation": navigation,
        "exceptions": exceptions(&payload, links.as_ref()),
        "breadcrumbs": breadcrumbs(payload.get("breadcrumbs")),
        "tags": tags,
        "user": object(payload.get("user")),
        "request": request(payload.get("request")),
        "contexts": object_or_empty(payload.get("contexts")),
        "laravel": laravel_context::from(&payload),
    });
    if omitted_tags > 0 {
        detail["omitted_tags"] = json!(omitted_tags);
    }

    Ok(detail)
}

/// The query of the latest event of an issue: the event that the ingest received last, and the
/// highest id for two events of one second. The (`issue_id`, `received_at`) index of events serves
/// this order. `tests/issue_search_explain.rs` checks the plan.
pub fn latest_event_query(issue_id: IssueId) -> db::Builder<Event> {
    Event::query()
        .filter(Event::issue_id.eq(issue_id))
        .order_by(Event::received_at.desc())
        .order_by(Event::id.desc())
}

/// The latest event of an issue, or `None` when the issue has no stored event. The issue page, the
/// REST API and the MCP `get-issue` tool show this event.
pub async fn latest_event(issue_id: IssueId) -> laravel::Result<Option<Event>> {
    latest_event_query(issue_id).first().await
}

/// The values that change with each new event. The page shows them in `issue` and polls them
/// alone, so both use this one shape. `times_sampled` is the part of `times_seen` that has no
/// details, because the issue was over the limit of the project.
pub fn counts(issue: &Issue) -> Value {
    json!({
        "last_seen": utc::iso(issue.last_seen),
        "times_seen": issue.times_seen,
        "users_seen": issue.users_seen,
        "times_sampled": issue.times_sampled,
    })
}

/// Each comment of the issue, oldest first, with no limit. The REST API lists them.
pub async fn comments(issue_id: IssueId) -> laravel::Result<Vec<IssueComment>> {
    IssueComment::query()
        .filter(IssueComment::issue_id.eq(issue_id))
        .order_by(IssueComment::id.asc())
        .get()
        .await
}

/// The comments and the activity of the issue, newest first, at most 100 rows. A `commented`
/// activity row does not show, because its comment shows. A `level_raised` row has a null `event_id`
/// when the retention job deleted the event, because no page shows it.
pub async fn activity(issue_id: IssueId) -> laravel::Result<Vec<Value>> {
    let comments = IssueComment::query()
        .filter(IssueComment::issue_id.eq(issue_id))
        .order_by(IssueComment::id.desc())
        .limit(ACTIVITY_LIMIT)
        .get()
        .await?;
    let mut rows = IssueActivity::query()
        .filter(IssueActivity::issue_id.eq(issue_id) & IssueActivity::activity_type.ne("commented"))
        .order_by(IssueActivity::id.desc())
        .limit(ACTIVITY_LIMIT)
        .get()
        .await?;
    hide_deleted_events(issue_id, &mut rows).await?;
    let user_ids: Vec<UserId> = comments
        .iter()
        .filter_map(|comment| comment.user_id)
        .chain(rows.iter().filter_map(|row| row.user_id))
        .collect();
    let names = user_names(user_ids).await?;
    let name = |id: Option<UserId>| id.and_then(|id| names.get(&id).cloned());

    let mut items: Vec<(i64, bool, i64, Value)> = comments
        .into_iter()
        .map(|comment| {
            let created = comment.created_at.map_or(0, laravel::time::Timestamp::as_second);
            let item = json!({
                "key": format!("comment-{}", comment.id),
                "type": "comment",
                "user": name(comment.user_id),
                "body": comment.body,
                "data": null,
                "created_at": utc::iso_opt(comment.created_at),
            });

            (created, true, comment.id, item)
        })
        .chain(rows.into_iter().map(|row| {
            let item = json!({
                "key": format!("activity-{}", row.id),
                "type": row.activity_type,
                "user": name(row.user_id),
                "body": null,
                "data": row.data,
                "created_at": utc::iso(row.created_at),
            });

            (row.created_at.as_second(), false, row.id, item)
        }))
        .collect();

    items.sort_by_key(|item| std::cmp::Reverse((item.0, item.1, item.2)));
    items.truncate(ACTIVITY_LIMIT as usize);

    Ok(items.into_iter().map(|item| item.3).collect())
}

/// Sets `event_id` to null in each `level_raised` row whose event is not in the database.
pub(crate) async fn hide_deleted_events(issue_id: IssueId, rows: &mut [IssueActivity]) -> laravel::Result<()> {
    let event_id = |row: &IssueActivity| -> Option<Uuid> {
        let data = row.data.as_ref().filter(|_| row.activity_type == "level_raised")?;
        data.get("event_id")?.as_str()?.parse().ok()
    };
    let ids: Vec<Uuid> = rows.iter().filter_map(event_id).collect();
    if ids.is_empty() {
        return Ok(());
    }

    let Some(project_id) = Issue::query()
        .filter(Issue::id.eq(issue_id))
        .value(Issue::project_id)
        .await?
    else {
        return Ok(());
    };
    let stored: Vec<Uuid> = Event::query()
        .filter(Event::project_id.eq(project_id) & Event::event_id.is_in(ids))
        .pluck(Event::event_id)
        .await?;

    for row in rows {
        if event_id(row).is_some_and(|id| !stored.contains(&id))
            && let Some(Value::Object(data)) = &mut row.data
        {
            data.insert("event_id".to_owned(), Value::Null);
        }
    }

    Ok(())
}

/// The fields of an issue in a list and after a change, as `IssueDetail::issue()`.
pub async fn issue_fields(issue: &Issue) -> laravel::Result<Value> {
    let assignee = match issue.assigned_user_id {
        Some(id) => User::find(id).await?,
        None => None,
    };

    Ok(fields_with_assignee(issue, assignee.as_ref()))
}

/// Why a muted issue came back: the data of the `unmuted` activity row that the ingest wrote. Null when
/// a person changed the state after it, and for an issue that did not come back.
async fn mute_ended(issue: &Issue) -> laravel::Result<Value> {
    const STATES: [ActivityKind; 6] = [
        ActivityKind::Resolved,
        ActivityKind::ResolvedInRelease,
        ActivityKind::ResolvedByCommit,
        ActivityKind::Unresolved,
        ActivityKind::Muted,
        ActivityKind::Unmuted,
    ];
    if issue.status != IssueStatus::Unresolved {
        return Ok(Value::Null);
    }

    let last = IssueActivity::query()
        .filter(
            IssueActivity::issue_id.eq(issue.id)
                & IssueActivity::activity_type.is_in(STATES.map(|kind| kind.as_str().to_owned())),
        )
        .order_by(IssueActivity::id.desc())
        .first()
        .await?;

    Ok(last
        .filter(|row| row.activity_type == ActivityKind::Unmuted.as_str())
        .and_then(|row| row.data)
        .map_or(Value::Null, |data| json!(data)))
}

/// The release that brought an open issue back. Null when the event of the regression had no release,
/// and for an issue that is not a regression.
async fn regressed_in_release(issue: &Issue) -> laravel::Result<Option<String>> {
    if issue.status != IssueStatus::Unresolved || !issue.is_regression {
        return Ok(None);
    }

    Ok(regression_releases(&[issue.id]).await?.remove(&issue.id))
}

/// The release of the newest regression of each issue, from the `regressed` activity row that the
/// ingest wrote. `issues.last_release` is not that release: it changes with each event. An issue is
/// not in the map when the event of the regression had no release.
pub(crate) async fn regression_releases(ids: &[IssueId]) -> laravel::Result<HashMap<IssueId, String>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    // The index on (`issue_id`, `created_at`) finds the rows. One row is one resolve that did not hold,
    // so an issue has few of them.
    let rows = IssueActivity::query()
        .filter(IssueActivity::issue_id.is_in(ids.to_vec()) & IssueActivity::activity_type.eq("regressed"))
        .order_by(IssueActivity::id.asc())
        .get()
        .await?;
    // The newest row of an issue replaces the rows before it, also when it has no release.
    let newest: HashMap<IssueId, IssueActivity> = rows.into_iter().map(|row| (row.issue_id, row)).collect();

    Ok(newest
        .into_iter()
        .filter_map(|(id, row)| Some((id, row.data?.get("release")?.as_str()?.to_owned())))
        .collect())
}

/// The fields of each issue, in the order of `issues`. One query reads the assignees of all the
/// issues, so a page of 100 issues makes 1 query, not 100.
pub async fn issue_fields_many(issues: &[Issue]) -> laravel::Result<Vec<Value>> {
    let users = users_by_id(issues.iter().filter_map(|issue| issue.assigned_user_id).collect()).await?;

    Ok(issues
        .iter()
        .map(|issue| fields_with_assignee(issue, issue.assigned_user_id.and_then(|id| users.get(&id))))
        .collect())
}

fn fields_with_assignee(issue: &Issue, assignee: Option<&User>) -> Value {
    let mut fields = json!({
        "id": issue.id,
        "short_id": short_ids::format(issue.id),
        "project_id": issue.project_id,
        "title": issue.title,
        "culprit": issue.culprit,
        "level": issue.level,
        "platform": issue.platform,
        "status": issue.status,
        "is_regression": issue.is_regression,
        "regressed_at": utc::iso_opt(issue.regressed_at),
        "resolved_at": utc::iso_opt(issue.resolved_at),
        "resolved_in_release": issue.resolved_in_release,
        "resolved_in_next_release": issue.resolved_in_next_release,
        "muted_until": utc::iso_opt(issue.muted_until),
        "mute_condition": issue.mute_condition,
        "mute_count": issue.mute_target,
        "mute_progress": issue.mute_progress(),
        "first_seen": utc::iso(issue.first_seen),
        "first_release": issue.first_release,
        "last_release": issue.last_release,
        "assignee": assignee.map(|user| json!({ "id": user.id, "name": user.name })),
    });

    if let (Value::Object(fields), Value::Object(counts)) = (&mut fields, counts(issue)) {
        fields.extend(counts);
    }

    fields
}

/// The payload of the event, and the number of values that it does not have
/// (`ingest_core::values::MAX_VALUES`). A broken payload gives an empty event, so the page still
/// shows the issue.
fn payload(event: &Event) -> (Map<String, Value>, usize) {
    event_payload::decode_with_omitted(&event.payload).unwrap_or_else(|error| {
        tracing::error!(event = event.id, %error, "The event payload could not be read.");
        (Map::new(), 0)
    })
}

/// The `event` of `for_issue`. A large event also has `omitted_values`.
fn event_fields(event: &Event, payload: &Map<String, Value>, omitted: usize) -> Value {
    let message = payload.get("message").and_then(Value::as_object);
    let field = |key: &str| payload.get(key).cloned().unwrap_or(Value::Null);

    let mut fields = json!({
        "id": event.id,
        "event_id": event.event_id.to_string(),
        "received_at": utc::iso(event.received_at),
        "occurred_at": utc::iso_opt(event.occurred_at),
        "environment": event.environment,
        "release": event.release,
        "level": event.level,
        "platform": event.platform,
        "user_id": event.user_id,
        "payload_size": event.payload_size,
        "message": event_payload::formatted_message(payload).cloned(),
        "message_template": message.and_then(|message| message.get("message")).cloned(),
        "transaction": field("transaction"),
        "server_name": field("server_name"),
        "logger": field("logger"),
        "dist": field("dist"),
        "fingerprint": field("fingerprint"),
        "tags": object_or_empty(payload.get("tags")),
        "extra": object(payload.get("extra")),
        "modules": object(payload.get("modules")),
        "sdk": object(payload.get("sdk")),
        "source": object(payload.get("source")),
        "client": client(payload),
    });
    if omitted > 0 {
        fields["omitted_values"] = json!(omitted);
    }

    fields
}

/// The browser, the system and the device of the visitor, each a text such as `Chrome 143` or null.
/// They come from the `User-Agent` header at each read, so an old event has them too.
fn client(payload: &Map<String, Value>) -> Value {
    let client = event_payload::client(payload);

    json!({
        "browser": client.browser.map(|browser| browser.to_string()),
        "os": client.os.map(|os| os.to_string()),
        "device": client.device,
    })
}

/// The event ids before and after `event`, in the order of `latest_event_query`: the receive time,
/// then the id. The (`issue_id`, `received_at`) index gives each id with no sort. An order by id
/// sorted each event of the issue.
async fn navigation(issue_id: IssueId, event: &Event) -> laravel::Result<Value> {
    let events = || db::table("events").filter(col("issue_id").eq(issue_id));
    let id = |uuid: Option<Uuid>| uuid.map(|uuid| uuid.to_string());
    let (at, row) = (utc::civil(event.received_at), event.id);

    // The first condition of each filter lets the index start at the time of the event.
    let older = events()
        .filter(col("received_at").le(at) & (col("received_at").lt(at) | col("id").lt(row)))
        .order_by(col("received_at").desc())
        .order_by(col("id").desc())
        .value::<Uuid>("event_id")
        .await?;
    let newer = events()
        .filter(col("received_at").ge(at) & (col("received_at").gt(at) | col("id").gt(row)))
        .order_by(col("received_at").asc())
        .order_by(col("id").asc())
        .value::<Uuid>("event_id")
        .await?;
    let oldest = events()
        .order_by(col("received_at").asc())
        .order_by(col("id").asc())
        .value::<Uuid>("event_id")
        .await?;
    let latest = events()
        .order_by(col("received_at").desc())
        .order_by(col("id").desc())
        .value::<Uuid>("event_id")
        .await?;

    Ok(json!({ "older": id(older), "newer": id(newer), "oldest": id(oldest), "latest": id(latest) }))
}

/// The exception chain, the exception that the app raised last first. An event with no exception
/// and with a stack trace, for example a message with `attach_stacktrace`, gives one entry with no
/// type. Its value is the message. Each frame gets its code link when the project has a repository
/// link.
fn exceptions(payload: &Map<String, Value>, links: Option<&CodeLinks>) -> Vec<Value> {
    let mut values: Vec<Value> = payload
        .get("exception")
        .and_then(|exception| exception.get("values"))
        .and_then(Value::as_array)
        .map(|values| values.iter().rev().filter(|value| value.is_object()).cloned().collect())
        .unwrap_or_default();
    let stacktrace = payload.get("stacktrace");
    let page = page_of_scripts(payload);
    let has_frames = stacktrace
        .and_then(|stacktrace| stacktrace.get("frames"))
        .and_then(Value::as_array)
        .is_some_and(|frames| !frames.is_empty());

    if values.is_empty() && has_frames {
        let message = event_payload::formatted_message(payload).cloned();
        values.push(
            json!({ "value": message, "stacktrace": stacktrace, "raw_stacktrace": payload.get("raw_stacktrace") }),
        );
    }

    values
        .iter()
        .map(|value| {
            let field = |key: &str| value.get(key).cloned().unwrap_or(Value::Null);

            json!({
                "type": field("type"),
                "value": field("value"),
                "module": field("module"),
                "mechanism": object(value.get("mechanism")),
                "frames": frames(value.get("stacktrace").and_then(|stacktrace| stacktrace.get("frames")), links, page),
                "raw_frames": raw_frames(value.get("raw_stacktrace"), page),
            })
        })
        .collect()
}

/// The URL of the page, for an event whose frames can be of an inline script.
fn page_of_scripts(payload: &Map<String, Value>) -> Option<&str> {
    let of_a_browser = payload.get("platform").and_then(Value::as_str) == Some("javascript");
    let request = payload.get("request").filter(|_| of_a_browser)?;
    request.get("url")?.as_str()
}

/// The minified frames of a stack trace that the worker applied a source map to, the most recent
/// call first, in the shape of `frames`. Null when the stack trace has no minified frames. A
/// minified frame has no code link.
fn raw_frames(raw_stacktrace: Option<&Value>, page: Option<&str>) -> Value {
    let frames = raw_stacktrace.and_then(|stacktrace| stacktrace.get("frames"));
    if frames.and_then(Value::as_array).is_none_or(Vec::is_empty) {
        return Value::Null;
    }

    Value::Array(self::frames(frames, None, page))
}

/// The frames with the most recent call first. The payload has the oldest frame first.
/// `source_url` and `source_ref` are null when the frame has no code link. `source_map_skipped` is only on
/// a frame whose source map the worker did not read, because the event was over its limit.
/// `inline_script` is only on a frame of an inline script of the page. The rule runs at each read, so an
/// old event has it too.
fn frames(frames: Option<&Value>, links: Option<&CodeLinks>, page: Option<&str>) -> Vec<Value> {
    let Some(frames) = frames.and_then(Value::as_array) else {
        return Vec::new();
    };

    frames
        .iter()
        .rev()
        .filter(|frame| frame.is_object())
        .map(|frame| {
            let field = |key: &str| frame.get(key).cloned().unwrap_or(Value::Null);
            let lines = |key: &str| frame.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
            let in_app = truthy(frame.get("in_app"));
            let (source_url, source_ref) = code_links::frame_fields(links, frame, in_app);

            let mut fields = json!({
                "filename": field("filename"),
                "abs_path": field("abs_path"),
                "module": field("module"),
                "function": field("function"),
                "lineno": field("lineno"),
                "colno": field("colno"),
                "in_app": in_app,
                "pre_context": lines("pre_context"),
                "context_line": field("context_line"),
                "post_context": lines("post_context"),
                "vars": object(frame.get("vars")),
                "source_url": source_url,
                "source_ref": source_ref,
            });
            if truthy(frame.get("source_map_skipped")) {
                fields["source_map_skipped"] = true.into();
            }
            let text = |key: &str| frame.get(key).and_then(Value::as_str);
            if is_inline_script(page, text("abs_path"), text("filename"), text("module")) {
                fields["inline_script"] = true.into();
            }

            fields
        })
        .collect()
}

fn breadcrumbs(breadcrumbs: Option<&Value>) -> Vec<Value> {
    let Some(breadcrumbs) = breadcrumbs.and_then(Value::as_array) else {
        return Vec::new();
    };

    breadcrumbs
        .iter()
        .filter(|breadcrumb| breadcrumb.is_object())
        .map(|breadcrumb| {
            let field = |key: &str| breadcrumb.get(key).filter(|value| !value.is_null()).cloned();

            json!({
                "timestamp": field("timestamp"),
                "type": field("type").unwrap_or_else(|| json!("default")),
                "category": field("category"),
                "message": field("message"),
                "level": field("level").unwrap_or_else(|| json!("info")),
                "data": object(breadcrumb.get("data")),
            })
        })
        .collect()
}

fn request(request: Option<&Value>) -> Value {
    let Some(request) = request.and_then(Value::as_object).filter(|request| !request.is_empty()) else {
        return Value::Null;
    };
    let query_string = request.get("query_string").and_then(Value::as_str);
    let query: Vec<[String; 2]> = query_string
        .unwrap_or("")
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            [url_decode(key), url_decode(value)]
        })
        .collect();
    let field = |key: &str| request.get(key).cloned().unwrap_or(Value::Null);

    json!({
        "method": field("method"),
        "url": field("url"),
        "query_string": query_string,
        "query": query,
        "headers": object_or_empty(request.get("headers")),
        "cookies": object_or_empty(request.get("cookies")),
        "data": field("data"),
        "env": object_or_empty(request.get("env")),
    })
}

/// The counts of the tag summary. The database does all the work, so the app reads at most
/// `TAG_KEYS` * `TOP_TAG_VALUES` rows. A person with a browser key chooses the tags.
///
/// - `newest` has the newest events, in the order of `latest_event_query`. On SQLite, it reads only
///   the index.
/// - `read` reads the tags of each of these events by `event_id`, newest event first, and stops at
///   `MAX_TAG_ROWS`. An event from before the limit of the ingest can have more than `MAX_TAGS`
///   tags, so it reads the first ones only.
/// - `counts` adds the names from the user agent. An event has such a name only when the app sent no
///   tag with that key, so no event counts two times.
/// - `placed` gives a place to each value of a key, and to each key. The keys of the columns are
///   first, then the keys of the most events.
fn tag_counts_sql(postgres: bool) -> &'static str {
    static SQL: LazyLock<[String; 2]> = LazyLock::new(|| {
        [false, true].map(|postgres| {
            // `CROSS JOIN` keeps the order on SQLite. Without it, SQLite reads each tag of the issue.
            // On Postgres, an order by id can make the planner read the primary key.
            let tags_of_event = if postgres {
                format!(
                    "CROSS JOIN LATERAL (SELECT x.\"key\", x.\"value\" FROM event_tags x \
                     WHERE x.event_id = newest.id LIMIT {MAX_TAGS}) t"
                )
            } else {
                format!(
                    "CROSS JOIN event_tags t WHERE t.id IN (SELECT x.id FROM event_tags x \
                     WHERE x.event_id = newest.id ORDER BY x.id LIMIT {MAX_TAGS})"
                )
            };
            let names = CLIENT_KEYS
                .map(|key| {
                    format!(
                        "UNION ALL SELECT '{key}', {key}, COUNT(*) FROM newest WHERE {key} IS NOT NULL GROUP BY {key}"
                    )
                })
                .join(" ");
            // SQLite compares the bytes of a text. Postgres does the same only with this collation, and
            // it is faster than the collation of a language.
            let bytes = if postgres { " COLLATE \"C\"" } else { "" };
            let first_keys = CLIENT_KEYS.map(|key| format!("'{key}'")).join(", ");
            sql::convert(
                &format!(
                    "WITH newest AS (SELECT id, browser, os, device FROM events WHERE issue_id = ? \
                     ORDER BY received_at DESC, id DESC LIMIT {TAG_SAMPLE_EVENTS}), \
                     read AS (SELECT t.\"key\"{bytes} AS name, t.\"value\"{bytes} AS value FROM newest {tags_of_event} \
                     LIMIT {MAX_TAG_ROWS}), \
                     parts AS (SELECT name, value, COUNT(*) AS n FROM read GROUP BY name, value {names}), \
                     counts AS (SELECT name, value, CAST(SUM(n) AS BIGINT) AS n FROM parts GROUP BY name, value), \
                     valued AS (SELECT name, value, n, CAST(SUM(n) OVER (PARTITION BY name) AS BIGINT) AS total, \
                     ROW_NUMBER() OVER (PARTITION BY name ORDER BY n DESC, value{bytes}) AS place FROM counts), \
                     placed AS (SELECT name, value, n, total, place, DENSE_RANK() OVER (ORDER BY \
                     CASE WHEN name IN ('environment', 'release', {first_keys}) THEN 0 ELSE 1 END, total DESC, name{bytes}) \
                     AS name_place FROM valued WHERE place <= {TOP_TAG_VALUES}), \
                     numbered AS (SELECT name, value, n, total, place, name_place, MAX(name_place) OVER () AS names \
                     FROM placed) \
                     SELECT name, value, n, total, names FROM numbered WHERE name_place <= {TAG_KEYS} \
                     ORDER BY name, place"
                ),
                postgres,
            )
        })
    });

    &SQL[usize::from(postgres)]
}

/// The events of each key, and its top values with their events.
type TagCounts = BTreeMap<String, (i64, Vec<(String, i64)>)>;

/// One value of a tag, with the events of its key and the number of all keys.
#[derive(db::FromRow)]
struct TagRow {
    name: String,
    value: String,
    n: i64,
    total: i64,
    names: i64,
}

/// The top values of each tag in the newest events of the issue, and the number of the keys that the
/// list does not have. The environment and the release come from the event columns when no event of
/// the sample has them as tags.
async fn tags(issue_id: IssueId) -> laravel::Result<(Vec<Value>, i64)> {
    let connection = db::default_connection()?;
    let rows: Vec<TagRow> = if connection.driver() == Driver::Postgres {
        // The query has many steps, and Postgres can give it a high cost. Then it compiles the query
        // first, and that took 2 seconds for a query of 0.05 seconds.
        connection
            .transaction(async |tx| {
                tx.query("SET LOCAL jit = off").statement().await?;
                tx.query(tag_counts_sql(true)).bind(issue_id).select_as().await
            })
            .await?
    } else {
        connection
            .query(tag_counts_sql(false))
            .bind(issue_id)
            .select_as()
            .await?
    };
    let omitted = rows.first().map_or(0, |row| (row.names - TAG_KEYS).max(0));
    let mut tags = TagCounts::new();

    for row in rows {
        let (total, values) = tags.entry(row.name).or_default();
        *total = row.total;
        values.push((row.value, row.n));
    }

    let limit = TAG_SAMPLE_EVENTS;
    if !tags.contains_key("environment") {
        let rows = db::query!(
            "SELECT environment AS value, COUNT(*) AS aggregate \
             FROM (SELECT environment FROM events WHERE issue_id = {issue_id} \
             ORDER BY received_at DESC, id DESC LIMIT {limit}) sample \
             WHERE environment IS NOT NULL GROUP BY environment"
        )
        .select_as::<ColumnCount>()
        .await?;
        add_column_counts(&mut tags, "environment", rows);
    }

    if !tags.contains_key("release") {
        let rows = db::query!(
            "SELECT \"release\" AS value, COUNT(*) AS aggregate \
             FROM (SELECT \"release\" FROM events WHERE issue_id = {issue_id} \
             ORDER BY received_at DESC, id DESC LIMIT {limit}) sample \
             WHERE \"release\" IS NOT NULL GROUP BY \"release\""
        )
        .select_as::<ColumnCount>()
        .await?;
        add_column_counts(&mut tags, "release", rows);
    }

    let tags = tags
        .into_iter()
        .map(|(key, (total, values))| {
            let values: Vec<Value> = values
                .into_iter()
                .map(|(value, count)| {
                    let share = (count as f64 / total as f64 * 10_000.0).round() / 10_000.0;
                    json!({ "value": value, "count": count, "share": share })
                })
                .collect();

            json!({ "key": key, "total": total, "values": values })
        })
        .collect();

    Ok((tags, omitted))
}

/// The events of an issue with this environment or this release. The sample has at most
/// `TAG_SAMPLE_EVENTS` of them.
#[derive(db::FromRow)]
struct ColumnCount {
    value: String,
    aggregate: i64,
}

fn add_column_counts(tags: &mut TagCounts, key: &str, rows: Vec<ColumnCount>) {
    if rows.is_empty() {
        return;
    }

    let total = rows.iter().map(|row| row.aggregate).sum();
    let mut values: Vec<(String, i64)> = rows.into_iter().map(|row| (row.value, row.aggregate)).collect();
    values.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    values.truncate(TOP_TAG_VALUES);
    tags.insert(key.to_owned(), (total, values));
}

async fn user_names(ids: Vec<UserId>) -> laravel::Result<HashMap<UserId, String>> {
    Ok(users_by_id(ids)
        .await?
        .into_iter()
        .map(|(id, user)| (id, user.name))
        .collect())
}

/// The users of the ids, by id, with one query. An id with no user is not in the map.
pub async fn users_by_id(mut ids: Vec<UserId>) -> laravel::Result<HashMap<UserId, User>> {
    ids.sort_unstable();
    ids.dedup();

    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    let users = User::query().filter(User::id.is_in(&ids)).get().await?;

    Ok(users.into_iter().map(|user| (user.id, user)).collect())
}

/// A JSON object, or null. A list or a scalar is not an object.
fn object(value: Option<&Value>) -> Value {
    value.filter(|value| value.is_object()).cloned().unwrap_or(Value::Null)
}

/// A JSON object, or an empty object.
fn object_or_empty(value: Option<&Value>) -> Value {
    value
        .filter(|value| value.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}))
}

/// The truth of a value as PHP `(bool)` reads it.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|number| number != 0.0),
        Some(Value::String(text)) => !text.is_empty() && text != "0",
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(_)) => true,
    }
}

/// `urldecode` of PHP: `+` is a space, and `%XX` is a byte.
fn url_decode(text: &str) -> String {
    form_urlencoded::parse(format!("x={text}").as_bytes())
        .next()
        .map(|(_, value)| value.into_owned())
        .unwrap_or_default()
}
