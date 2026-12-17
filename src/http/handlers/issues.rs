use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::models::User;
use crate::queries::issue_search::{IssueFilters, QueryParams};
use crate::queries::{issue_charts, issue_detail, issue_list};
use crate::services::local_rate_limit::{LocalLimit, LocalRateLimits};
use crate::services::project_access;

/// The partial reloads that run `fresh`, for each user and each minute. The count is in the
/// memory of the process, so a poll writes no rate limit row to the database.
const FRESH_PER_MINUTE: LocalLimit = LocalLimit::per_minute(60);

/// `GET /projects/{project}/issues`: the issue list. Each prop with a query is lazy or deferred,
/// so a partial reload runs only the queries of the props that it asks for. A deferred prop that
/// fails is rescued, so the page shows a retry and the other props load.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    limits: Inject<LocalRateLimits>,
    Params(project_id): Params<i64>,
    request: Request,
) -> laravel::Result<Response> {
    let member = project_access::project(&user, project_id).await?;
    let params = QueryParams::parse(request.uri().query());

    let filters = match IssueFilters::from_params(&params) {
        Ok(filters) => filters,
        Err(error) => {
            // A bad value in the URL shows the default list with a notice.
            let message = format!(
                "The {} filter is not valid. The list shows the unresolved issues.",
                error.filter
            );
            inertia::flash("toast", json!({ "type": "warning", "message": message }))?;

            return Ok(Redirect::to(format!("/projects/{project_id}/issues")).into_response());
        }
    };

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
            members => inertia::defer(async move || issue_list::members(organization_id).await)
                .group("options")
                .rescue(),
            can => json!({ "update": member.can_update_issues() }),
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
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params((project_id, issue_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Page> {
    let member = project_access::project(&user, project_id).await?;
    let issue = project_access::issue(&member.project, issue_id).await?;
    let params = QueryParams::parse(request.uri().query());

    let event = match params.text("event") {
        Some(event_id) => Some(issue_detail::selected_event(&issue, event_id).await?),
        None => None,
    };

    let counts = issue_detail::counts(&issue);
    let detail_issue = issue.clone();
    let organization_id = member.project.organization_id;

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
            can => json!({ "update": member.can_update_issues() }),
            members => inertia::lazy(async move || issue_list::members(organization_id).await),
        },
    ))
}

/// Whether the request is a partial reload of the issue list that runs the `fresh` prop.
fn runs_fresh(request: &Request) -> bool {
    if request.header("x-inertia-partial-component") != Some("issues/Index") {
        return false;
    }

    let names = |header: &str| {
        request
            .header(header)
            .map(|value| value.split(',').map(str::trim).map(str::to_owned).collect::<Vec<_>>())
    };
    let names_fresh = |names: &[String]| names.iter().any(|name| name == "fresh" || name.starts_with("fresh."));

    if let Some(only) = names("x-inertia-partial-data").filter(|only| !only.iter().all(String::is_empty)) {
        return names_fresh(&only);
    }

    !names("x-inertia-partial-except").is_some_and(|except| names_fresh(&except))
}
