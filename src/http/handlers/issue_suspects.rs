//! The refresh button of the suspect commits card on the issue page.

use laravel::inertia;
use laravel::prelude::*;
use serde_json::json;

use crate::http::access::ProjectIssue;
use crate::queries::issue_detail;
use crate::services::suspect_commits;

/// `POST /projects/{project}/issues/{issue}/suspects`: queues the lookup of the suspect commits
/// again. Each member can do it. The route allows 5 requests each minute for each user.
pub async fn refresh(ProjectIssue { member, issue }: ProjectIssue) -> laravel::Result<Redirect> {
    if !suspect_commits::finds_suspects(member.project.id).await? {
        inertia::flash(
            "toast",
            json!({ "type": "error", "message": suspect_commits::NO_INSTALLATION }),
        )?;

        return Ok(Redirect::back());
    }

    let event_id = issue_detail::latest_event(issue.id).await?.map(|event| event.event_id);
    suspect_commits::queue(issue.id, event_id).await?;
    inertia::flash(
        "toast",
        json!({ "type": "success", "message": suspect_commits::QUEUED }),
    )?;

    Ok(Redirect::back())
}
