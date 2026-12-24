//! The content of one alert. The senders turn it into an email, a Slack, Discord or Telegram
//! message, or a signed webhook body. A queued job carries it, so it holds only plain values.
//!
//! The field order is the key order of the PHP array, because the generic webhook posts this
//! struct as its JSON body, and the body must stay byte-identical to the PHP app.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::alerts::text;
use crate::models::{Issue, IssueId, NotificationChannel, Project, ProjectId};
use crate::support::utc;

/// The `type` of the test button.
pub const KIND_TEST: &str = "test";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertMessage {
    /// `issue.new`, `issue.regression`, `issue.threshold`, `issue.escalation` or `test`. The
    /// webhook also sends it in the `X-Mothtrap-Event` header.
    #[serde(rename = "type")]
    pub kind: String,
    pub delivery_id: String,
    pub created_at: String,
    pub project: Option<ProjectPart>,
    pub issue: Option<IssuePart>,
    pub event: Option<EventPart>,
    pub rule: Option<RulePart>,
    /// The data of the signal: `{"count": 120, "window_minutes": 60}` for a threshold, and
    /// `{"level": "fatal", "previous_level": "warning"}` for an escalation and for a regression that
    /// raised the level. The last alert before the limit of the rule also has `rule_limit`.
    pub data: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectPart {
    pub id: ProjectId,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IssuePart {
    pub id: IssueId,
    pub title: String,
    pub culprit: Option<String>,
    pub level: String,
    pub status: String,
    pub times_seen: i64,
    pub first_seen: Option<String>,
    pub last_seen: Option<String>,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventPart {
    pub event_id: Option<String>,
    pub environment: Option<String>,
    pub release: Option<String>,
    /// The page of this event, when the alert is about this event and not only about the issue.
    /// `issue.url` stays the page of the issue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RulePart {
    pub name: String,
}

/// The parts of a signal that a message needs.
pub struct SignalParts<'a> {
    pub kind: &'a str,
    pub event_id: Option<String>,
    /// The alert opens the event, not the newest event of the issue.
    pub links_event: bool,
    pub environment: Option<String>,
    pub release: Option<String>,
    pub data: Value,
}

/// A line of its own in a message, with a link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    /// The issue list of the project.
    pub url: String,
}

/// The text of the link of a notice.
pub const NOTICE_LINK: &str = "See all the issues of the project";

impl AlertMessage {
    /// The message of a signal. `rule_name` holds the names of the matched rules.
    pub fn from_signal(signal: SignalParts<'_>, issue: &Issue, project: &Project, rule_name: Option<String>) -> Self {
        let event_url = signal
            .event_id
            .as_ref()
            .filter(|_| signal.links_event)
            .map(|event_id| event_url(project.id, issue.id, event_id));

        Self {
            kind: Self::type_of(signal.kind).to_owned(),
            delivery_id: laravel::str::uuid().to_string(),
            created_at: utc::iso(laravel::now().timestamp()),
            project: Some(ProjectPart {
                id: project.id,
                name: project.name.clone(),
            }),
            issue: Some(IssuePart {
                id: issue.id,
                title: issue.title.clone(),
                culprit: issue.culprit.clone(),
                level: enum_name(&issue.level),
                status: enum_name(&issue.status),
                times_seen: issue.times_seen,
                first_seen: Some(utc::iso(issue.first_seen)),
                last_seen: Some(utc::iso(issue.last_seen)),
                url: issue_url(project.id, issue.id),
            }),
            event: Some(EventPart {
                event_id: signal.event_id,
                environment: signal.environment,
                release: signal.release,
                url: event_url,
            }),
            rule: rule_name.map(|name| RulePart { name }),
            data: signal.data,
        }
    }

    /// The message of the "Send a test notification" button.
    pub fn test(channel: &NotificationChannel) -> Self {
        Self {
            kind: KIND_TEST.to_owned(),
            delivery_id: laravel::str::uuid().to_string(),
            created_at: utc::iso(laravel::now().timestamp()),
            project: None,
            issue: None,
            event: None,
            rule: None,
            data: serde_json::json!({ "channel": channel.name }),
        }
    }

    /// The `type` of a signal kind.
    pub fn type_of(signal_kind: &str) -> &str {
        match signal_kind {
            "new_issue" => "issue.new",
            "regression" => "issue.regression",
            "threshold" => "issue.threshold",
            "escalation" => "issue.escalation",
            other => other,
        }
    }

    pub fn is_test(&self) -> bool {
        self.kind == KIND_TEST
    }

    /// One line for a chat message or an email subject.
    pub fn headline(&self) -> String {
        if self.is_test() {
            return "Test notification from Mothtrap".to_owned();
        }

        let project = self.project.as_ref().map_or("", |project| project.name.as_str());

        match self.kind.as_str() {
            "issue.new" => format!("New issue in {project}"),
            "issue.regression" if self.data.get("previous_level").is_some() => format!(
                "Regression in {project}, level raised from {} to {}",
                data_text(&self.data, "previous_level"),
                data_text(&self.data, "level"),
            ),
            "issue.regression" => format!("Regression in {project}"),
            "issue.threshold" => format!(
                "{} events in {} minutes in {project}",
                data_text(&self.data, "count"),
                data_text(&self.data, "window_minutes"),
            ),
            "issue.escalation" => format!(
                "Level raised from {} to {} in {project}",
                data_text(&self.data, "previous_level"),
                data_text(&self.data, "level"),
            ),
            _ => format!("Alert in {project}"),
        }
    }

    pub fn summary(&self) -> String {
        if self.is_test() {
            let channel = self.data.get("channel").and_then(Value::as_str).unwrap_or_default();

            return format!("The channel \"{channel}\" works. Real alerts will look like this.");
        }

        text::limit(self.issue.as_ref().map_or("", |issue| issue.title.as_str()), 250)
    }

    /// The facts under the summary, as label and value pairs. An empty value is left out.
    pub fn facts(&self) -> Vec<(&'static str, String)> {
        let Some(issue) = &self.issue else {
            return Vec::new();
        };
        let event = self.event.as_ref();

        [
            ("Level", Some(issue.level.clone())),
            ("Culprit", issue.culprit.clone()),
            ("Environment", event.and_then(|event| event.environment.clone())),
            ("Release", event.and_then(|event| event.release.clone())),
            ("Events", Some(text::number_format(issue.times_seen))),
            ("Rule", self.rule.as_ref().map(|rule| rule.name.clone())),
        ]
        .into_iter()
        .filter_map(|(label, value)| value.filter(|value| !value.is_empty()).map(|value| (label, value)))
        .collect()
    }

    /// The page that the alert opens: the event, else the issue.
    pub fn url(&self) -> Option<&str> {
        self.event
            .as_ref()
            .and_then(|event| event.url.as_deref())
            .or_else(|| self.issue.as_ref().map(|issue| issue.url.as_str()))
    }

    /// The notice that this alert is the last one before the limit of its rule. The senders show it
    /// as a line of its own, because it is not a fact of the issue.
    pub fn notice(&self) -> Option<Notice> {
        let limit = self.data.get("rule_limit")?;
        // The issue list is the parent of the issue page, `/projects/{project}/issues/{issue}`.
        let (url, _) = self.issue.as_ref()?.url.rsplit_once('/')?;
        let alerts = data_text(limit, "alerts");
        let minutes = data_text(limit, "cooldown_minutes");
        let text = if self.kind == "issue.threshold" {
            format!(
                "This is alert {alerts} of {alerts} for this rule in {minutes} minutes. The rule sends no alert for \
                 more issues until the cooldown of an earlier alert ends."
            )
        } else {
            format!(
                "This is alert {alerts} of {alerts} for issues that got worse in {minutes} minutes. The rule sends no \
                 alert for more issues that get worse until an earlier alert is {minutes} minutes old."
            )
        };

        Some(Notice {
            text,
            url: url.to_owned(),
        })
    }

    /// The level of the issue, for the color of a Discord embed.
    pub fn level(&self) -> Option<&str> {
        self.issue.as_ref().map(|issue| issue.level.as_str())
    }
}

/// The URL of the issue page.
pub fn issue_url(project_id: ProjectId, issue_id: IssueId) -> String {
    crate::services::app_url::to(&format!("/projects/{project_id}/issues/{issue_id}"))
}

/// The URL of the issue page with one event of the issue.
fn event_url(project_id: ProjectId, issue_id: IssueId, event_id: &str) -> String {
    format!("{}?event={event_id}", issue_url(project_id, issue_id))
}

/// The `snake_case` name of an enum value, as the database stores it.
fn enum_name(value: &impl Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// A value of the signal data as text, or `?`, as `sprintf('%s', $data['count'] ?? '?')`.
fn data_text(data: &Value, key: &str) -> String {
    match data.get(key) {
        None | Some(Value::Null) => "?".to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(true)) => "1".to_owned(),
        Some(Value::Bool(false)) => String::new(),
        Some(other) => other.to_string(),
    }
}
