//! The bodies of the product tools. Each tool checks
//! its arguments with the Laravel messages, finds the project or the issue among the projects of
//! the token user, and calls the same queries and actions as the REST API and the dashboard.

use std::collections::HashMap;

use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::{InvalidInput, Sometimes};
use serde_json::{Map, Value, json};

use super::compact::{self, Section, Source};
use super::{ambiguous_project, error, forbidden, issue_not_found, notice, ok, project, project_not_found};
use crate::actions::issues::change_state::{NOT_A_MEMBER, member_by_email};
use crate::actions::issues::{self, IssueStateChange, StateChangeInput};
use crate::integrations::github::paths::{self, PathRules};
use crate::mcp::ToolOutput;
use crate::mcp::args::invalid_arguments;
use crate::mcp::args::{Args, Rule};
use crate::mcp::text::{Cleaner, LIST_TEXT_CHARS, json_chars, truncated};
use crate::models::{
    Event, Issue, IssueComment, IssueId, IssueStatus, MuteCondition, OrganizationId, OrganizationUser, Project,
    ProjectId, Release,
};
use crate::queries::issue_search::{self, API_PARAMETERS, IssueFilters, QueryParams};
use crate::queries::{deploys, issue_detail, issue_history, keyset_pages, release_summary};
use crate::services::api_tokens::ApiToken;
use crate::services::page::{self, CursorPage, CursorValue, Keyset, Order};
use crate::services::project_access::Found;
use crate::services::suspect_commits::{self, Viewer};
use crate::services::{code_links, issue_tickets, project_access, projects, short_ids};
use crate::support::{event_payload, utc};

/// The largest page of `list-events`. Each row costs one payload decode for the message.
const MAX_EVENTS_PER_PAGE: i64 = 50;

/// The fields of an issue that the monitored app wrote.
const ISSUE_TEXTS: [&str; 6] = [
    "title",
    "culprit",
    "platform",
    "first_release",
    "last_release",
    "resolved_in_release",
];

/// The fields of a row of `list-events` that the monitored app wrote.
const EVENT_TEXTS: [&str; 4] = ["environment", "release", "platform", "user_id"];

/// The longest message and the longest other text of a row of `list-events`. `list-events` uses the
/// first pair that fits in one answer. The last pair fits with the largest page.
const EVENT_ROW_CHARS: [(usize, usize); 7] = [
    (LIST_TEXT_CHARS, 200),
    (200, 200),
    (120, 200),
    (60, 200),
    (60, 64),
    (20, 20),
    (10, 10),
];

/// The characters of `list-events` around the rows: the notice, the title, the links and the cursors.
const EVENT_LIST_RESERVE: usize = 3000;

/// The fields of a row of `list-deploys` that the app or a deploy script wrote.
const DEPLOY_TEXTS: [&str; 5] = ["release", "environment", "commit", "name", "url"];

/// The longest version of `list-releases` and the longest text of `list-deploys`. The ingest cuts
/// a URL at this length, so a link is complete.
const RELEASE_TEXT_CHARS: usize = 2048;

const FULL_ISSUE: &str = "Call `get-issue` with the id of the issue to read the full text.";
const FULL_RELEASE: &str = "Read the release with the REST API: GET /api/v1/projects/{project}/releases.";
const FULL_DEPLOY: &str =
    "Read the deploy with the REST API: GET /api/v1/projects/{project}/releases/{release}/deploys.";
const FULL_EVENT: &str = "Call `get-event` with the event_id to read the full text.";

const PAGE_RULES: [(&str, &[Rule]); 2] = [("per_page", &[Rule::Integer]), ("cursor", &[Rule::Str])];

pub(super) async fn run(token: &ApiToken, name: &str, arguments: &Map<String, Value>) -> laravel::Result<ToolOutput> {
    let args = Args::new(arguments);
    let result = match name {
        "list-projects" => list_projects(token, &args).await,
        "get-project" => project::get_project(token, &args).await,
        "list-issues" => list_issues(token, &args).await,
        "get-issue" => get_issue(token, &args).await,
        "list-events" => list_events(token, &args).await,
        "get-event" => get_event(token, &args).await,
        "resolve-issue" => resolve_issue(token, &args).await,
        "unresolve-issue" => unresolve_issue(token, &args).await,
        "mute-issue" => mute_issue(token, &args).await,
        "assign-issue" => assign_issue(token, &args).await,
        "comment-issue" => comment_issue(token, &args).await,
        "list-releases" => list_releases(token, &args).await,
        "list-deploys" => list_deploys(token, &args).await,
        "create-alert-rule" => project::create_alert_rule(token, &args).await,
        _ => return Ok(error("unknown_tool", &format!("The tool {name} does not exist."), "")),
    };

    match result {
        Ok(output) => Ok(output),
        Err(error) => refusal(error),
    }
}

/// A validation error or a policy refusal of an action becomes a tool error with a fix.
fn refusal(error: laravel::Error) -> laravel::Result<ToolOutput> {
    if let Some(invalid) = error.downcast_ref::<InvalidInput>() {
        let message: Vec<&str> = invalid.errors().values().flatten().map(String::as_str).collect();

        return Ok(invalid_arguments(&message.join(" ")));
    }

    if error.status() == StatusCode::FORBIDDEN {
        return Ok(forbidden());
    }

    Err(error)
}

fn per_page(args: &Args<'_>) -> u64 {
    page::per_page(args.i64("per_page").map(|size| size.to_string()).as_deref())
}

fn bad_cursor() -> ToolOutput {
    invalid_arguments(page::BAD_CURSOR)
}

/// The issue when the token user can see its project. An issue of another organization is the
/// same as an id that does not exist.
async fn find_issue(token: &ApiToken, id: IssueId) -> laravel::Result<Option<(Issue, Project)>> {
    Ok(project_access::find_issue(&token.user, id)
        .await?
        .map(|(issue, project, _)| (issue, project)))
}

/// The project of the `project` argument, or the error for the caller.
pub(super) async fn find_project(token: &ApiToken, args: &Args<'_>) -> laravel::Result<Result<Project, ToolOutput>> {
    let reference = args.str("project").unwrap_or_default();

    Ok(match project_access::find_by_reference(&token.user, reference).await? {
        Found::One(project) => Ok(*project),
        Found::None => Err(project_not_found(reference)),
        Found::Many(choices) => Err(ambiguous_project(reference, &choices)),
    })
}

/// The answer with `truncated` as its last key when the cleaner cut a text.
pub(super) fn with_truncated(mut answer: Value, cleaner: Cleaner, how: &str) -> Value {
    if cleaner.cut > 0 {
        answer["truncated"] = truncated(cleaner.cut, how);
    }

    answer
}

/// The JSON object of a page. A serialize error is an error of the tool, not a `null` page.
fn page_value<T>(page: CursorPage<T>, data: Vec<Value>) -> laravel::Result<Map<String, Value>> {
    match serde_json::to_value(page.into_page(data))? {
        Value::Object(page) => Ok(page),
        _ => Err(laravel::Error::msg("a page serializes to a JSON object")),
    }
}

/// The page with `extra` keys first, as `['project' => ...] + Page::fromCursor(...)`.
fn with_first(key: &str, value: Value, page: Map<String, Value>) -> Value {
    let mut map = Map::new();
    map.insert(key.to_owned(), value);
    map.extend(page);

    Value::Object(map)
}

async fn list_projects(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    if let Err(output) = args.check(&PAGE_RULES) {
        return Ok(output);
    }

    let roles = OrganizationUser::roles_of_user(token.user.id).await?;
    let organizations: Vec<OrganizationId> = roles.keys().copied().collect();
    let builder = db::table("projects")
        .select(["projects.*"])
        .filter(col("projects.organization_id").is_in(organizations))
        .filter(col("projects.deleted_at").is_null());
    let Ok(page) = Keyset::new([Order::integer("projects.id", "id", false)])
        .paginate::<Project>(builder, per_page(args), args.str("cursor"), |project| {
            vec![CursorValue::Integer(project.id.get())]
        })
        .await?
    else {
        return Ok(bad_cursor());
    };
    let data = projects::describe_many(&page.items).await?;

    Ok(ok(Value::Object(page_value(page, data)?)))
}

async fn list_issues(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    // The search checks the values, with the messages of the REST API. A user and an assignee can be
    // the number of an id.
    let rules: [(&str, &[Rule]); 14] = [
        ("project", &[Rule::Str, Rule::Max(255)]),
        ("status", &[Rule::Str]),
        ("level", &[]),
        ("environment", &[Rule::Str]),
        ("release", &[Rule::Str]),
        ("tag", &[]),
        ("query", &[Rule::Str]),
        ("url", &[Rule::Str]),
        ("seen", &[Rule::Str]),
        ("from", &[Rule::Str]),
        ("to", &[Rule::Str]),
        ("sort", &[Rule::Str]),
        ("per_page", &[Rule::Integer]),
        ("cursor", &[Rule::Str]),
    ];

    if let Err(output) = args.check(&rules) {
        return Ok(output);
    }

    let one_project = args.str("project").is_some_and(|project| !project.trim().is_empty());
    let projects = if one_project {
        match find_project(token, args).await? {
            Ok(project) => vec![project],
            Err(output) => return Ok(output),
        }
    } else {
        projects::of_user(token.user.id).await?
    };
    let filters = match IssueFilters::from_params(&filter_params(args)) {
        Ok(filters) => filters.for_viewer(token.user.id),
        Err(invalid) => return Ok(invalid_arguments(&invalid.message)),
    };
    let project_ids: Vec<ProjectId> = projects.iter().map(|project| project.id).collect();
    let Ok(page) = keyset_pages::issues(&project_ids, &filters, per_page(args), args.str("cursor")).await? else {
        return Ok(bad_cursor());
    };
    let mut data = issue_detail::issue_fields_many(&page.items).await?;
    let mut cleaner = Cleaner::new(LIST_TEXT_CHARS);
    let by_id: HashMap<ProjectId, &Project> = projects.iter().map(|project| (project.id, project)).collect();

    for (fields, issue) in data.iter_mut().zip(&page.items) {
        cleaner.fields(fields, &ISSUE_TEXTS);

        if let Some(project) = by_id.get(&issue.project_id) {
            fields["project"] = json!({ "id": project.id, "slug": project.slug, "name": project.name });
        }
    }

    let mut page = page_value(page, data)?;
    // Only while the job adds the old events. An empty list is then not "no errors".
    if let Some(percent) = issue_search::indexing_percent(&filters).await? {
        page["meta"]["indexing"] = percent.into();
    }
    let answer = if one_project {
        let project = &projects[0];
        with_first("project", json!({ "id": project.id, "slug": project.slug }), page)
    } else {
        Value::Object(page)
    };

    Ok(ok(with_truncated(answer, cleaner, FULL_ISSUE)))
}

/// The filters of `list-issues` as the query string of the REST API, with all its names: text as
/// `key=value`, a list as `key[]=value`. A null or empty value is no filter.
fn filter_params(args: &Args<'_>) -> QueryParams {
    let mut query = form_urlencoded::Serializer::new(String::new());

    for key in API_PARAMETERS {
        match args.get(key) {
            None => {}
            Some(Value::String(text)) if text.is_empty() => {}
            Some(Value::Array(items)) => {
                for item in items {
                    query.append_pair(&format!("{key}[]"), &scalar(item));
                }
            }
            Some(Value::Object(map)) => {
                for item in map.values() {
                    query.append_pair(&format!("{key}[]"), &scalar(item));
                }
            }
            Some(value) => {
                query.append_pair(key, &scalar(value));
            }
        }
    }

    QueryParams::parse(Some(&query.finish()))
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "1".into(),
        Value::Bool(false) | Value::Null => String::new(),
        other => other.to_string(),
    }
}

async fn get_issue(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let rules: [(&str, &[Rule]); 2] = [
        ("issue_id", &[Rule::Required]),
        ("event_id", &[Rule::Str, Rule::Max(64)]),
    ];

    if let Err(output) = args.check(&rules).and_then(|()| args.check(&SECTION_RULES)) {
        return Ok(output);
    }

    let issue_id = match issue_reference(args) {
        Ok(issue_id) => issue_id,
        Err(output) => return Ok(output),
    };
    let Some((issue, _)) = find_issue(token, issue_id).await? else {
        return Ok(issue_not_found(issue_id));
    };
    let event = match args.str("event_id") {
        Some(event_id) => {
            let event = match event_id.to_lowercase().parse::<Uuid>() {
                Ok(uuid) => issue_detail::event_of_issue(&issue, uuid).await?,
                Err(_) => None,
            };

            let Some(event) = event else {
                return Ok(error(
                    "event_not_found",
                    &format!("The issue {} has no event `{event_id}`.", issue.id),
                    "Call `list-events` with this issue_id to read the event ids.",
                ));
            };

            Some(event)
        }
        None => issue_detail::latest_event(issue.id).await?,
    };

    event_detail("get-issue", &issue, event, args).await
}

/// The `issue_id` of a tool: the issue id, or the short id that the issue page shows, for example
/// `MOTH-48213`.
fn issue_reference(args: &Args<'_>) -> Result<IssueId, ToolOutput> {
    args.i64("issue_id")
        .map(IssueId::new)
        .or_else(|| args.str("issue_id").and_then(short_ids::parse))
        .ok_or_else(|| {
            invalid_arguments(&format!(
                "The issue_id field must be an issue id or a short id, for example {}-48213.",
                short_ids::prefix()
            ))
        })
}

/// The `section` and the `offset` of `get-issue` and `get-event`.
const SECTION_RULES: [(&str, &[Rule]); 2] = [
    ("section", &[Rule::Str, Rule::In(&Section::NAMES)]),
    ("offset", &[Rule::Integer, Rule::Min(0)]),
];

/// The rows of one part of the section `activity`.
const HISTORY_PAGE: usize = 100;

/// The answer of `get-issue` and `get-event`: the summary, or one part of a section. The event text
/// comes from the monitored app, so it stays in one object, `untrusted_event_data`.
async fn event_detail(tool: &str, issue: &Issue, event: Option<Event>, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let section = args.str("section").and_then(Section::parse);
    let offset = usize::try_from(args.i64("offset").unwrap_or(0)).unwrap_or(0);

    if section.is_none() && args.i64("offset").is_some() {
        return Ok(invalid_arguments("The offset field needs the section field."));
    }

    let mut detail = issue_detail::for_issue(issue, event).await?;
    let event_id = detail["event"]["event_id"].as_str().map(str::to_owned);
    let rules = path_rules(issue, &detail).await?;

    if section.is_none() {
        detail["tickets"] = Value::Array(issue_tickets::fields(issue.id).await?);
    }

    // The commit messages and the author names come from GitHub, so they stay with the untrusted data.
    if section.is_none() && tool == "get-issue" {
        detail["suspect_commits"] = suspect_commits::for_issue(issue, Viewer::Token)
            .await?
            .unwrap_or(Value::Null);
    }

    let source = Source {
        issue_id: issue.id,
        project_id: issue.project_id,
        event_id: event_id.as_deref(),
        detail: &detail,
        rules: &rules,
        reserved: notice::chars(tool),
    };
    let part = match section {
        None => {
            let history = issue_history::newest(issue.id, compact::HISTORY_ROWS as u64).await?;

            return Ok(ok(compact::summary(&source, &history)));
        }
        Some(Section::Activity) => {
            let history = issue_history::page(issue.id, offset, HISTORY_PAGE).await?;

            compact::activity(&source, offset, &history)
        }
        Some(section) => compact::section(&source, section, offset),
    };

    Ok(match part {
        Ok(part) => ok(part),
        Err(total) => {
            let name = section.map_or("", Section::name);
            let last = match total {
                0 => "the only offset is 0".to_owned(),
                total => format!("the last offset is {}", total - 1),
            };

            invalid_arguments(&format!("The section {name} has {total} items, so {last}."))
        }
    })
}

/// The rules that make a repository path from a frame: the repository link of the project, and the
/// project folder of the event.
async fn path_rules(issue: &Issue, detail: &Value) -> laravel::Result<PathRules> {
    let frames = detail["exceptions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|exception| exception["frames"].as_array())
        .flatten();
    let folder = paths::project_folder(frames.map(|frame| code_links::frame_file(frame, true)));

    Ok(match code_links::link_for(issue.project_id).await? {
        Some(link) => PathRules::new(link.source_root.as_deref(), &link.strip_prefixes, folder),
        None => PathRules::new(None, &[], folder),
    })
}

async fn list_events(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let rules: [(&str, &[Rule]); 5] = [
        ("issue_id", &[Rule::Required]),
        ("environment", &[Rule::Str, Rule::Max(64)]),
        ("release", &[Rule::Str, Rule::Max(200)]),
        (
            "per_page",
            &[Rule::Integer, Rule::Min(1), Rule::Max(MAX_EVENTS_PER_PAGE)],
        ),
        ("cursor", &[Rule::Str]),
    ];

    if let Err(output) = args.check(&rules) {
        return Ok(output);
    }

    let issue_id = match issue_reference(args) {
        Ok(issue_id) => issue_id,
        Err(output) => return Ok(output),
    };
    let Some((issue, _)) = find_issue(token, issue_id).await? else {
        return Ok(issue_not_found(issue_id));
    };
    let size = args.i64("per_page").map_or(page::API_PER_PAGE, |size| size as u64);
    let environment = args.str("environment").filter(|value| !value.is_empty());
    let release = args.str("release").filter(|value| !value.is_empty());

    // The pair tables answer whether the issue ever had the value, so a value that it never had
    // reads no event.
    let has_pairs = has_pair("issue_environments", "environment", issue.id, environment).await?
        && has_pair("issue_releases", "release", issue.id, release).await?;
    let page = if has_pairs {
        match keyset_pages::issue_events(issue.id, environment, release, size, args.str("cursor")).await? {
            Ok(page) => page,
            Err(_) => return Ok(bad_cursor()),
        }
    } else {
        CursorPage::empty(size)
    };

    let messages = messages(page.items.iter().map(|event| event.id).collect()).await?;
    let rows: Vec<Value> = page
        .items
        .iter()
        .map(|event| {
            json!({
                "event_id": event.event_id.to_string(),
                "received_at": utc::iso(event.received_at),
                "occurred_at": utc::iso_opt(event.occurred_at),
                "environment": event.environment,
                "release": event.release,
                "level": event.level,
                "platform": event.platform,
                "user_id": event.user_id,
                "message": messages.get(&event.id).cloned().flatten(),
            })
        })
        .collect();
    let (data, cut) = fit_event_rows(&rows);
    let mut cleaner = Cleaner::new(LIST_TEXT_CHARS);
    cleaner.cut = cut;
    let answer = with_first(
        "issue",
        json!({ "id": issue.id, "title": cleaner.line(&issue.title), "times_seen": issue.times_seen }),
        page_value(page, data)?,
    );

    Ok(ok(with_truncated(answer, cleaner, FULL_EVENT)))
}

/// The rows of `list-events` with the longest texts that fit in one answer, and the count of the cut
/// texts.
fn fit_event_rows(rows: &[Value]) -> (Vec<Value>, usize) {
    let mut fitted = (Vec::new(), 0);

    for (message, other) in EVENT_ROW_CHARS {
        let mut messages = Cleaner::new(message);
        let mut others = Cleaner::new(other);
        let data = rows
            .iter()
            .map(|row| {
                let mut row = row.clone();
                messages.fields(&mut row, &["message"]);
                others.fields(&mut row, &EVENT_TEXTS);

                row
            })
            .collect();
        let data = Value::Array(data);
        let fits = json_chars(&data) <= compact::MAX_ANSWER_CHARS - EVENT_LIST_RESERVE;

        if let Value::Array(data) = data {
            fitted = (data, messages.cut + others.cut);
        }

        if fits {
            break;
        }
    }

    fitted
}

async fn has_pair(table: &str, column: &str, issue_id: IssueId, value: Option<&str>) -> laravel::Result<bool> {
    let Some(value) = value else {
        return Ok(true);
    };

    db::table(table)
        .filter(col("issue_id").eq(issue_id))
        .filter(col(column).eq(value))
        .exists()
        .await
}

/// The message of each event: the type and value of the exception that the app raised last, or
/// the log message.
async fn messages(ids: Vec<i64>) -> laravel::Result<HashMap<i64, Option<String>>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    let events = Event::query().filter(Event::id.is_in(ids)).get().await?;

    Ok(events
        .into_iter()
        .map(|event| (event.id, message(&event.payload)))
        .collect())
}

fn message(payload: &[u8]) -> Option<String> {
    event_payload::summary(&event_payload::decode(payload).ok()?)
}

async fn get_event(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let rules: [(&str, &[Rule]); 1] = [("event_id", &[Rule::Required, Rule::Str, Rule::Max(64)])];

    if let Err(output) = args.check(&rules).and_then(|()| args.check(&SECTION_RULES)) {
        return Ok(output);
    }

    let given = args.str("event_id").unwrap_or_default();
    let event_id = crate::support::event_id::with_hyphens(&given.trim().to_lowercase());
    let not_found = || {
        error(
            "event_not_found",
            &format!("No event of your projects has the id `{given}`."),
            "Call `list-events` with an issue_id to read the event ids. The retention job deletes old events.",
        )
    };
    let Ok(uuid) = event_id.parse::<Uuid>() else {
        return Ok(not_found());
    };
    let organizations = projects::organization_ids(token.user.id).await?;
    let project_ids: Vec<ProjectId> = Project::query()
        .filter(Project::organization_id.is_in(organizations) & Project::is_live())
        .pluck(Project::id)
        .await?;
    let event = Event::query()
        .filter(Event::project_id.is_in(project_ids) & Event::event_id.eq(uuid))
        .first()
        .await?;
    let Some(event) = event else {
        return Ok(not_found());
    };
    let Some(issue) = Issue::find_live(event.issue_id).await? else {
        return Ok(not_found());
    };

    event_detail("get-event", &issue, Some(event), args).await
}

/// Applies a state change to the issue and returns `{issue}`.
async fn change(token: &ApiToken, issue_id: IssueId, input: StateChangeInput) -> laravel::Result<ToolOutput> {
    let Some((issue, project)) = find_issue(token, issue_id).await? else {
        return Ok(issue_not_found(issue_id));
    };
    let change = IssueStateChange::from_input(&input)?;

    issues::change_one(&project, issue.id, &token.user, &change).await?;
    let issue = Issue::find_live(issue.id).await?.or_abort(404)?;

    let mut fields = issue_detail::issue_fields(&issue).await?;
    let mut cleaner = Cleaner::new(LIST_TEXT_CHARS);
    cleaner.fields(&mut fields, &ISSUE_TEXTS);

    Ok(ok(with_truncated(json!({ "issue": fields }), cleaner, FULL_ISSUE)))
}

fn state_input(status: Option<IssueStatus>) -> StateChangeInput {
    StateChangeInput {
        status: status.map_or(Sometimes::Missing, Sometimes::Present),
        in_release: None,
        in_next_release: Sometimes::Missing,
        muted_until: None,
        mute_condition: None,
        mute_count: None,
        assignee_id: Sometimes::Missing,
    }
}

async fn resolve_issue(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let rules: [(&str, &[Rule]); 3] = [
        ("issue_id", &[Rule::Required]),
        (
            "in_release",
            &[Rule::Str, Rule::Max(200), Rule::Prohibits("in_next_release")],
        ),
        ("in_next_release", &[Rule::Boolean, Rule::Prohibits("in_release")]),
    ];

    if let Err(output) = args.check(&rules) {
        return Ok(output);
    }

    let issue_id = match issue_reference(args) {
        Ok(issue_id) => issue_id,
        Err(output) => return Ok(output),
    };
    let mut input = state_input(Some(IssueStatus::Resolved));
    input.in_release = args.str("in_release").map(str::to_owned);

    if args.has("in_next_release") {
        input.in_next_release = Sometimes::Present(args.bool("in_next_release").unwrap_or(false));
    }

    change(token, issue_id, input).await
}

async fn unresolve_issue(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let rules: [(&str, &[Rule]); 1] = [("issue_id", &[Rule::Required])];

    if let Err(output) = args.check(&rules) {
        return Ok(output);
    }

    let issue_id = match issue_reference(args) {
        Ok(issue_id) => issue_id,
        Err(output) => return Ok(output),
    };

    change(token, issue_id, state_input(Some(IssueStatus::Unresolved))).await
}

async fn mute_issue(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let rules: [(&str, &[Rule]); 6] = [
        ("issue_id", &[Rule::Required]),
        ("until", &[Rule::Prohibited]),
        (
            "for_hours",
            &[
                Rule::Integer,
                Rule::Min(1),
                Rule::Max(8760),
                Rule::Prohibits("muted_until"),
            ],
        ),
        ("muted_until", &[Rule::Date, Rule::AfterNow]),
        (
            "mute_condition",
            &[Rule::In(&["worse", "events"]), Rule::Prohibits("for_hours")],
        ),
        ("mute_count", &[Rule::Integer]),
    ];

    if let Err(message) = args.validate_with(&rules, &[("until.prohibited", "Use muted_until.")]) {
        return Ok(invalid_arguments(&message));
    }

    let issue_id = match issue_reference(args) {
        Ok(issue_id) => issue_id,
        Err(output) => return Ok(output),
    };
    let mut input = state_input(Some(IssueStatus::Muted));
    input.muted_until = match args.i64("for_hours") {
        Some(hours) => {
            let until = laravel::now().timestamp().checked_add(hours.hours())?;
            Some(utc::iso(until))
        }
        None => args.str("muted_until").map(str::to_owned),
    };
    // `IssueStateChange` checks these two together, as for the REST API.
    input.mute_condition = match args.str("mute_condition") {
        Some("worse") => Some(MuteCondition::Worse),
        Some(_) => Some(MuteCondition::Events),
        None => None,
    };
    input.mute_count = args.i64("mute_count");

    change(token, issue_id, input).await
}

async fn assign_issue(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let rules: [(&str, &[Rule]); 3] = [
        ("issue_id", &[Rule::Required]),
        (
            "assignee_email",
            &[Rule::Str, Rule::Max(255), Rule::Prohibits("assignee_id")],
        ),
        ("assignee_id", &[Rule::Integer]),
    ];

    if let Err(output) = args.check(&rules) {
        return Ok(output);
    }

    let email = args.str("assignee_email").unwrap_or_default().trim();

    // A forgotten argument and an empty email must not remove the assignee. Only a null
    // `assignee_id` does it.
    if email.is_empty() && !args.has("assignee_id") {
        return Ok(invalid_arguments(
            "Give assignee_id or assignee_email. To remove the assignee, send assignee_id with the value null.",
        ));
    }

    let issue_id = match issue_reference(args) {
        Ok(issue_id) => issue_id,
        Err(output) => return Ok(output),
    };
    let Some((_, project)) = find_issue(token, issue_id).await? else {
        return Ok(issue_not_found(issue_id));
    };
    let assignee_id = if email.is_empty() {
        args.i64("assignee_id")
    } else {
        match member_by_email(project.organization_id, email).await? {
            Some(id) => Some(id.get()),
            None => return Ok(invalid_arguments(NOT_A_MEMBER)),
        }
    };
    let mut input = state_input(None);
    input.assignee_id = Sometimes::Present(assignee_id);

    change(token, issue_id, input).await
}

async fn comment_issue(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let rules: [(&str, &[Rule]); 2] = [
        ("issue_id", &[Rule::Required]),
        ("body", &[Rule::Required, Rule::Str, Rule::Max(10_000)]),
    ];

    if let Err(output) = args.check(&rules) {
        return Ok(output);
    }

    let issue_id = match issue_reference(args) {
        Ok(issue_id) => issue_id,
        Err(output) => return Ok(output),
    };
    let Some((issue, project)) = find_issue(token, issue_id).await? else {
        return Ok(issue_not_found(issue_id));
    };
    let id = issues::comment(&project, issue.id, &token.user, args.str("body").unwrap_or_default()).await?;
    let created = IssueComment::find(id).await?.or_abort(404)?;

    Ok(ok(json!({
        "comment": {
            "id": created.id,
            "issue_id": created.issue_id,
            "user": { "id": token.user.id, "name": token.user.name },
            "body": created.body,
            "created_at": utc::iso_opt(created.created_at),
        },
    })))
}

async fn list_releases(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let rules: [(&str, &[Rule]); 3] = [
        ("project", &[Rule::Required, Rule::Str, Rule::Max(255)]),
        ("per_page", &[Rule::Integer]),
        ("cursor", &[Rule::Str]),
    ];

    if let Err(output) = args.check(&rules) {
        return Ok(output);
    }

    let project = match find_project(token, args).await? {
        Ok(project) => project,
        Err(output) => return Ok(output),
    };
    let Ok(page) = keyset_pages::releases(project.id, per_page(args), args.str("cursor")).await? else {
        return Ok(bad_cursor());
    };
    let versions: Vec<String> = page.items.iter().map(|release| release.version.clone()).collect();
    let counts = release_summary::new_issue_counts(project.id, versions).await?;
    let mut cleaner = Cleaner::new(RELEASE_TEXT_CHARS);
    let data: Vec<Value> = page
        .items
        .iter()
        .map(|release| {
            json!({
                "version": cleaner.line(&release.version),
                "created_at": utc::iso_opt(release.created_at),
                "new_issues": counts.get(&release.version).copied().unwrap_or(0),
            })
        })
        .collect();

    let answer = with_first(
        "project",
        json!({ "id": project.id, "slug": project.slug }),
        page_value(page, data)?,
    );

    Ok(ok(with_truncated(answer, cleaner, FULL_RELEASE)))
}

async fn list_deploys(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let rules: [(&str, &[Rule]); 4] = [
        ("project", &[Rule::Required, Rule::Str, Rule::Max(255)]),
        ("release", &[Rule::Required, Rule::Str, Rule::Max(200)]),
        ("per_page", &[Rule::Integer]),
        ("cursor", &[Rule::Str]),
    ];

    if let Err(output) = args.check(&rules) {
        return Ok(output);
    }

    let project = match find_project(token, args).await? {
        Ok(project) => project,
        Err(output) => return Ok(output),
    };
    let version = args.str("release").unwrap_or_default();
    let Some(release) = Release::query()
        .filter(Release::project_id.eq(project.id) & Release::version.eq(version))
        .first()
        .await?
    else {
        return Ok(error(
            "release_not_found",
            &format!("The project has no release `{version}`."),
            "Call `list-releases` to read the versions. Then call this tool again.",
        ));
    };
    let Ok(page) = keyset_pages::deploys(project.id, release.id, per_page(args), args.str("cursor")).await? else {
        return Ok(bad_cursor());
    };
    let rows = deploys::rows(project.id, &release, page.items.clone()).await?;
    let mut data = rows
        .into_iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()?;
    let mut cleaner = Cleaner::new(RELEASE_TEXT_CHARS);

    for deploy in &mut data {
        cleaner.fields(deploy, &DEPLOY_TEXTS);
    }

    let answer = with_first(
        "project",
        json!({ "id": project.id, "slug": project.slug }),
        page_value(page, data)?,
    );

    Ok(ok(with_truncated(answer, cleaner, FULL_DEPLOY)))
}
