use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde_json::json;

use crate::http::access::ProjectIssue;
use crate::models::{IssueCommitReference, User};
use crate::queries::issue_search::{IssueFilters, QueryParams};
use crate::queries::{channels, discarded_groups, event_losses, issue_charts, issue_detail, issue_list};
use crate::services::local_rate_limit::{LocalLimit, LocalRateLimits};
use crate::services::project_access::{self, ProjectMember};
use crate::services::suspect_commits::{self, Viewer};
use crate::services::{issue_tickets, short_ids};

/// The partial reloads that run `fresh`, for each user and each minute. The count is in the
/// memory of the process, so a poll writes no rate limit row to the database.
const FRESH_PER_MINUTE: LocalLimit = LocalLimit::per_minute(60);

/// `GET /projects/{project}/issues`: the issue list. Each prop with a query is lazy or deferred,
/// so a partial reload runs only the queries of the props that it asks for. A deferred prop that
/// fails is rescued, so the page shows a retry and the other props load.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    limits: Inject<LocalRateLimits>,
    member: ProjectMember,
    request: Request,
) -> laravel::Result<Response> {
    let project_id = member.project.id;
    let params = QueryParams::parse(request.uri().query());

    let (filters, kept, bad) = IssueFilters::from_page_params(&params);
    if !bad.is_empty() {
        // The URL loses the bad filters and keeps the others, with a notice.
        let message = match bad.as_slice() {
            [filter] => format!("The {filter} filter is not valid. The list uses the other filters."),
            filters => format!(
                "These filters are not valid: {}. The list uses the other filters.",
                filters.join(", ")
            ),
        };
        inertia::flash("toast", json!({ "type": "warning", "message": message }))?;
        let query = kept.to_query();
        let mark = if query.is_empty() { "" } else { "?" };

        return Ok(Redirect::to(format!("/projects/{project_id}/issues{mark}{query}")).into_response());
    }
    let filters = filters.for_viewer(user.id);

    // A visit of the page with the short id of an issue of the project opens the issue. A partial
    // reload of the rows stays on the list, so a search that the user still types does not leave it.
    if let Some(text) = filters.query.as_deref()
        && !is_partial_reload(&request)
        && let Some(issue_id) = short_ids::find_in_project(project_id, text).await?
    {
        return Ok(Redirect::to(format!("/projects/{project_id}/issues/{issue_id}")).into_response());
    }

    if runs_fresh(&request) {
        limits.attempt(&format!("issues-fresh:{}", user.id), FRESH_PER_MINUTE)?;
    }

    let project = member.project.clone();
    let page = issue_list::page_number(&params);
    let since = params.text("since").map(str::to_owned);
    let organization_id = project.organization_id;
    let (rows_filters, total_filters, options_filters, fresh_filters) =
        (filters.clone(), filters.clone(), filters.clone(), filters.clone());

    Ok(inertia::render(
        "issues/Index",
        props! {
            project => json!({ "id": project.id, "name": project.name }),
            filters => filters.page_prop(&params),
            issues => inertia::lazy(async move || issue_list::rows(project_id, &rows_filters, page).await),
            issues_total => inertia::defer(async move || issue_list::total(project_id, &total_filters).await)
                .group("total")
                .rescue(),
            statusCounts => inertia::defer(async move || issue_list::status_counts(project_id).await)
                .group("counts")
                .rescue(),
            filters_options => inertia::defer(async move || issue_list::filter_options(project_id, &options_filters).await)
                .group("options")
                .rescue(),
            silent_alerts => inertia::lazy(async move || channels::silent_alerts(&project).await),
            members => inertia::defer(async move || issue_list::members(organization_id).await)
                .group("options")
                .rescue(),
            // Not deferred: the notice is above the list, so a late notice moves the rows.
            losses => inertia::lazy(async move || event_losses::lately(project_id).await),
            discarded => inertia::lazy(async move || discarded_groups::totals(project_id).await),
            can => json!({ "update": member.can_update_issues(), "manage": member.role >= project_access::MANAGE }),
            // The client polls `fresh` with `since` set to this `as_of`.
            as_of => issue_list::as_of(),
            fresh => inertia::optional(async move || {
                issue_list::fresh_count(project_id, &fresh_filters, since.as_deref()).await
            }),
        },
    )
    .into_response())
}

/// `GET /projects/{project}/issues/{issue}`: the issue page. `?event=<uuid>` picks an event of the
/// issue. The page polls `counts` with a partial reload, and that reload runs only the counts.
///
/// An alert links to its event, and the retention can delete that event later. The link then opens
/// the newest event with a notice. An event of another project gets the same answer as an event
/// that does not exist, so the answer does not tell that the other project has it.
pub async fn show(ProjectIssue { member, issue }: ProjectIssue, request: Request) -> laravel::Result<Response> {
    let issue_id = issue.id;
    let params = QueryParams::parse(request.uri().query());

    let event = match params.text("event") {
        // A partial reload keeps the event on the page, so it does not go to the newest event.
        Some(event_id)
            if request.header("x-inertia-partial-component").is_none()
                && issue_detail::is_deleted_event(&issue, event_id).await? =>
        {
            let message = match issue_detail::latest_event(issue_id).await? {
                Some(_) => "The event of this link is deleted. This is the newest event.",
                None => "The event of this link is deleted.",
            };
            inertia::flash("toast", json!({ "type": "warning", "message": message }))?;

            return Ok(Redirect::to(format!("/projects/{}/issues/{issue_id}", issue.project_id)).into_response());
        }
        Some(event_id) => Some(issue_detail::selected_event(&issue, event_id).await?),
        None => None,
    };

    let counts = issue_detail::counts(&issue);
    let detail_issue = issue.clone();
    let suspects_issue = issue.clone();
    let viewer = if member.role >= project_access::MANAGE {
        Viewer::Manager
    } else {
        Viewer::Member
    };
    let organization_id = member.project.organization_id;
    let (ticket_member, ticket_issue) = (member.clone(), issue.clone());

    Ok(inertia::render(
        "issues/Show",
        props! {
            project => json!({ "id": member.project.id, "name": member.project.name }),
            detail => inertia::lazy(async move || issue_detail::for_issue(&detail_issue, event).await),
            counts => inertia::optional(async move || Ok::<_, laravel::Error>(counts)),
            chart => inertia::defer(async move || issue_charts::for_issue(issue_id).await)
                .group("chart")
                .rescue(),
            activity => inertia::lazy(async move || issue_detail::activity(issue_id).await),
            // `null` when the viewer sees no card. The card shows the GitHub text as text only.
            suspectCommits => inertia::defer(async move || suspect_commits::for_issue(&suspects_issue, viewer).await)
                .group("suspects")
                .rescue(),
            can => json!({ "update": member.can_update_issues(), "manage": member.role >= project_access::MANAGE }),
            members => inertia::lazy(async move || issue_list::members(organization_id).await),
            tickets => inertia::lazy(async move || issue_tickets::fields(issue_id).await),
            // The commits whose message names the issue in a fix reference. Text only.
            fixedBy => inertia::lazy(async move || IssueCommitReference::fixed_by(issue_id).await),
            ticketProviders => inertia::defer(async move || issue_tickets::providers(&ticket_member, &ticket_issue).await)
                .group("tickets")
                .rescue(),
        },
    )
    .into_response())
}

/// Whether the request is a partial reload of the issue list.
fn is_partial_reload(request: &Request) -> bool {
    request.header("x-inertia-partial-component") == Some("issues/Index")
}

/// Whether the request is a partial reload of the issue list that runs the `fresh` prop.
fn runs_fresh(request: &Request) -> bool {
    if !is_partial_reload(request) {
        return false;
    }

    let names = |header: &str| request.header(header).map(|value| value.split(',').map(str::trim));
    let is_fresh = |name: &str| name == "fresh" || name.starts_with("fresh.");

    if let Some(mut only) = names("x-inertia-partial-data").filter(|only| only.clone().any(|name| !name.is_empty())) {
        return only.any(is_fresh);
    }

    !names("x-inertia-partial-except").is_some_and(|mut except| except.any(is_fresh))
}
