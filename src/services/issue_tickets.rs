//! The tickets of an issue: the providers that a member can use, the draft of a new ticket and the
//! `tickets` field of the issue page, the REST API and the MCP server.
//!
//! The draft follows section 8.2 of the plan. It has the link to the issue, the short id, the
//! error, the culprit, the counts and the in-app frames of the latest event. It has no event
//! payload: no user data, no request headers, no local variables and no breadcrumbs. The error
//! text goes into code spans and the frames into a code block, so `@name` and `#123` in an error
//! text do not notify people or link other issues on GitHub. A backtick becomes a space, so the
//! text cannot close its code span. Linear renders the same Markdown, so both trackers get the same
//! draft.

use serde_json::{Map, Value, json};

use crate::integrations::github::linked::{self, LinkedRepository};
use crate::models::{
    Event, GithubInstallation, Issue, IssueId, IssueTicket, LinearTeam, OrganizationId, OrganizationIntegration,
    Project, ProjectRepository, Role, TicketProvider,
};
use crate::queries::issue_detail;
use crate::services::project_access::ProjectMember;
use crate::services::{app_url, short_ids};
use crate::support::event_payload;

/// The most frames of the draft.
pub const MAX_FRAMES: usize = 20;

/// The most characters of one code span or one frame line.
pub const MAX_SPAN_CHARS: usize = 300;

/// The text when the organization has no ticket provider.
pub const NOT_CONNECTED: &str = "Connect GitHub or Linear on the Integrations page.";

/// The text of the Linear item for an admin after Linear refused the stored key.
pub const LINEAR_REFUSED: &str = "Linear refused the key. Paste a new key on the Integrations page.";

/// The `tickets` field: each ticket of the issue, oldest first.
pub async fn fields(issue_id: IssueId) -> laravel::Result<Vec<Value>> {
    Ok(IssueTicket::for_issue(issue_id)
        .await?
        .iter()
        .map(IssueTicket::fields)
        .collect())
}

/// Whether Mothtrap can create a GitHub issue for the project.
pub enum GithubTarget {
    /// The linked repository of an active installation.
    Ready(Box<LinkedRepository>),
    /// GitHub is connected, but Mothtrap cannot write issues for this project.
    Unavailable { target: Option<String>, reason: String },
    /// The organization has no GitHub installation.
    NotConnected,
}

impl GithubTarget {
    /// The state of GitHub for the project.
    pub async fn for_project(project: &Project) -> laravel::Result<Self> {
        if let Some(linked) = linked::for_project(project.id).await? {
            return Ok(Self::Ready(Box::new(linked)));
        }

        let link = ProjectRepository::query()
            .filter(ProjectRepository::project_id.eq(project.id))
            .first()
            .await?;

        match link {
            Some(link) if link.github_installation_id.is_some() || link.github_repository_id.is_some() => {
                let repository = format!("{}/{}", link.owner, link.name);

                Ok(Self::Unavailable {
                    reason: format!("The GitHub App cannot write issues in `{repository}`."),
                    target: Some(repository),
                })
            }
            Some(link) if has_installation(project.organization_id).await? => Ok(Self::Unavailable {
                target: Some(format!("{}/{}", link.owner, link.name)),
                reason: "Pick the repository from the GitHub list in the project settings.".to_owned(),
            }),
            None if has_installation(project.organization_id).await? => Ok(Self::Unavailable {
                target: None,
                reason: "Link the project to a GitHub repository in the project settings.".to_owned(),
            }),
            _ => Ok(Self::NotConnected),
        }
    }
}

/// Whether Mothtrap can create a Linear issue for the organization.
pub enum LinearTarget {
    /// The key and the default team.
    Ready {
        integration: Box<OrganizationIntegration>,
        api_key: String,
        team: LinearTeam,
    },
    /// Linear is connected, but Mothtrap cannot use it: Linear refused the key, `APP_KEY` cannot
    /// read it, or the connection has no team. Only an admin can repair it.
    Broken { reason: String },
    /// The organization has no Linear connection.
    NotConnected,
}

impl LinearTarget {
    /// The state of Linear for the organization.
    pub async fn for_organization(organization_id: OrganizationId) -> laravel::Result<Self> {
        let Some(integration) = OrganizationIntegration::linear_for(organization_id).await? else {
            return Ok(Self::NotConnected);
        };

        if integration.last_error.is_some() {
            return Ok(Self::Broken {
                reason: LINEAR_REFUSED.to_owned(),
            });
        }

        let Ok(config) = integration.read_linear_config() else {
            return Ok(Self::Broken {
                reason: "Mothtrap cannot read the Linear key. Paste the key again on the Integrations page.".to_owned(),
            });
        };
        let Some(team) = integration.linear_settings().default_team().cloned() else {
            return Ok(Self::Broken {
                reason: "Pick a Linear team on the Integrations page.".to_owned(),
            });
        };

        Ok(Self::Ready {
            integration: Box::new(integration),
            api_key: config.api_key,
            team,
        })
    }
}

/// The text of a Linear team in the menu, for example "Engineering (ENG)".
pub fn team_label(team: &LinearTeam) -> String {
    format!("{} ({})", team.name, team.key)
}

/// The deferred `ticketProviders` prop of the issue page: the items of the "Create ticket" menu,
/// the draft of the dialog, and whether the user can connect a provider.
pub async fn providers(member: &ProjectMember, issue: &Issue) -> laravel::Result<Value> {
    let mut items = Vec::new();
    let provider = TicketProvider::Github;

    match GithubTarget::for_project(&member.project).await? {
        GithubTarget::Ready(linked) => items.push(json!({
            "provider": provider.as_str(),
            "label": provider.label(),
            "target": format!("{}/{}", linked.link.owner, linked.link.name),
            "available": true,
            "reason": null,
        })),
        GithubTarget::Unavailable { target, reason } => items.push(json!({
            "provider": provider.as_str(),
            "label": provider.label(),
            "target": target,
            "available": false,
            "reason": reason,
        })),
        GithubTarget::NotConnected => {}
    }

    let linear = TicketProvider::Linear;
    let can_connect = member.role >= Role::Admin;

    match LinearTarget::for_organization(member.project.organization_id).await? {
        LinearTarget::Ready { team, .. } => items.push(json!({
            "provider": linear.as_str(),
            "label": linear.label(),
            "target": team_label(&team),
            "available": true,
            "reason": null,
        })),
        // A member cannot repair the connection, so a member sees no Linear item.
        LinearTarget::Broken { reason } if can_connect => items.push(json!({
            "provider": linear.as_str(),
            "label": "Reconnect Linear",
            "target": null,
            "available": false,
            "reason": reason,
        })),
        LinearTarget::Broken { .. } | LinearTarget::NotConnected => {}
    }

    Ok(json!({
        "providers": items,
        "draft": draft(issue).await?,
        "can_connect": can_connect,
    }))
}

/// The title and the body of a new ticket.
pub async fn draft(issue: &Issue) -> laravel::Result<Value> {
    let event = issue_detail::latest_event(issue.id).await?;

    Ok(json!({
        "title": issue.title.chars().take(255).collect::<String>(),
        "body": body(issue, event.as_ref()),
    }))
}

fn body(issue: &Issue, event: Option<&Event>) -> String {
    let short_id = short_ids::format(issue.id);
    let url = app_url::to(&format!("/projects/{}/issues/{}", issue.project_id, issue.id));
    let mut lines = vec![format!("Mothtrap issue [{short_id}]({url})"), String::new()];

    if let Some(title) = code_span(&issue.title) {
        lines.push(format!("**Error:** {title}"));
    }

    if let Some(culprit) = issue.culprit.as_deref().and_then(code_span) {
        lines.push(format!("**Where:** {culprit}"));
    }

    let mut facts = vec![
        format!("**First seen:** {}", issue.first_seen.strftime("%Y-%m-%d %H:%M UTC")),
        format!("**Events:** {}", issue.times_seen),
    ];

    if let Some(release) = issue.last_release.as_deref().and_then(code_span) {
        facts.push(format!("**Release:** {release}"));
    }

    lines.push(facts.join(" · "));

    let frames = event.map(app_frames).unwrap_or_default();

    if !frames.is_empty() {
        lines.extend([
            String::new(),
            "App frames (newest first):".to_owned(),
            String::new(),
            "```".to_owned(),
        ]);
        lines.extend(frames);
        lines.push("```".to_owned());
    }

    lines.join("\n")
}

/// The in-app frames of the exception that the app raised last, newest first, one line each:
/// `path:line  function`. Only the path, the line and the function: no context line and no
/// variables.
fn app_frames(event: &Event) -> Vec<String> {
    let Ok(payload) = event_payload::decode(&event.payload) else {
        return Vec::new();
    };
    let frames = last_exception_frames(&payload).unwrap_or_default();

    frames
        .iter()
        .rev()
        .filter(|frame| frame.get("in_app").and_then(Value::as_bool) == Some(true))
        .filter_map(frame_line)
        .take(MAX_FRAMES)
        .collect()
}

fn last_exception_frames(payload: &Map<String, Value>) -> Option<Vec<Value>> {
    let frames = |value: &Value| value.get("stacktrace")?.get("frames")?.as_array().cloned();

    payload
        .get("exception")
        .and_then(|exception| exception.get("values"))
        .and_then(Value::as_array)
        .and_then(|values| values.iter().rev().find_map(frames))
        .or_else(|| frames(&Value::Object(payload.clone())))
}

fn frame_line(frame: &Value) -> Option<String> {
    let text = |key: &str| {
        frame
            .get(key)
            .and_then(Value::as_str)
            .map(plain)
            .filter(|text| !text.is_empty())
    };
    let path = text("filename").or_else(|| text("abs_path"))?;
    let location = match frame.get("lineno").and_then(Value::as_i64) {
        Some(line) => format!("{path}:{line}"),
        None => path,
    };
    let line = match text("function") {
        Some(function) => format!("{location}  {function}"),
        None => location,
    };

    Some(line.chars().take(MAX_SPAN_CHARS).collect())
}

/// The text in one code span, or `None` for an empty text.
pub fn code_span(text: &str) -> Option<String> {
    let text: String = plain(text).chars().take(MAX_SPAN_CHARS).collect();
    let text = text.trim();

    (!text.is_empty()).then(|| format!("`{text}`"))
}

/// The text with a space in place of each backtick and each control character, so it stays on
/// one line and cannot close a code span or a code block.
fn plain(text: &str) -> String {
    text.chars()
        .map(|char| if char == '`' || char.is_control() { ' ' } else { char })
        .collect()
}

async fn has_installation(organization_id: OrganizationId) -> laravel::Result<bool> {
    Ok(GithubInstallation::query()
        .filter(GithubInstallation::organization_id.eq(organization_id))
        .get()
        .await?
        .iter()
        .any(GithubInstallation::is_active))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_span_has_no_backtick_and_no_line_break() {
        assert_eq!(
            code_span("Exception: `@octocat` #12").as_deref(),
            Some("`Exception:  @octocat  #12`")
        );
        assert_eq!(code_span("a\nb\r\tc").as_deref(), Some("`a b  c`"));
        assert_eq!(code_span("``` "), None);
        assert_eq!(
            code_span(&"x".repeat(400)).map(|span| span.len()),
            Some(MAX_SPAN_CHARS + 2)
        );
    }

    #[test]
    fn a_frame_line_has_the_path_the_line_and_the_function_only() {
        let frame = json!({
            "filename": "app/Pay```ments.php",
            "lineno": 44,
            "function": "charge",
            "vars": { "card": "4242" },
            "context_line": "secret",
        });

        assert_eq!(frame_line(&frame).as_deref(), Some("app/Pay   ments.php:44  charge"));
        assert_eq!(
            frame_line(&json!({ "abs_path": "/srv/a.php" })).as_deref(),
            Some("/srv/a.php")
        );
        assert_eq!(frame_line(&json!({ "function": "main" })), None);
    }
}
