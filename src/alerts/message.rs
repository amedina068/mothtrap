//! The content of one alert. The senders turn it into an email, a Slack, Discord or Telegram
//! message, a PagerDuty incident, or a signed webhook body. A queued job carries it, so it holds
//! only plain values.
//!
//! The field order is the key order of the PHP array, because the generic webhook posts this
//! struct as its JSON body, and the body must stay byte-identical to the PHP app.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::actions::unmute_issues;
use crate::alerts::text;
use crate::models::{AlertRule, Issue, IssueId, MuteCondition, NotificationChannel, Project, ProjectId, SignalKind};
use crate::queries::issue_search::Sort;
use crate::support::utc;

/// The `type` of the test button.
pub const KIND_TEST: &str = "test";

/// The `type` of the message with the count of the alerts that a rule held.
pub const KIND_HELD: &str = "alert.held";

/// The key in `data` of the held alerts with the id of the rule. The PagerDuty channel uses it for the
/// key of the incident. The webhook body does not have it.
pub const RULE_ID: &str = "rule_id";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertMessage {
    /// `issue.new`, `issue.regression`, `issue.threshold`, `issue.escalation`, `alert.held` or
    /// `test`. The webhook also sends it in the `X-Mothtrap-Event` header.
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
    /// raised the level. When an event ended a mute, `mute` is
    /// `{"condition": "worse", "count": 480, "usual": 40, "muted_at": "2026-12-24T10:00:00Z"}`.
    /// At the end of a mute with a time, the condition is `date`.
    /// The message of the held alerts has no issue, and its data is
    /// `{"count": 290, "window_minutes": 5, "url": "https://...", "issues": [...]}`. `issues` has at
    /// most 5 `HeldIssue`.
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

/// An issue that the message of the held alerts names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldIssue {
    pub id: IssueId,
    pub title: String,
    pub level: String,
    pub url: String,
}

impl HeldIssue {
    /// The title in one line of a list.
    pub fn short_title(&self) -> String {
        text::limit(&text::one_line(&self.title), 120)
    }
}

/// The alerts that a rule held in one window.
pub struct HeldAlerts<'a> {
    pub count: i32,
    pub window_minutes: i64,
    /// The issues to name, the highest level first.
    pub issues: &'a [Issue],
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

    /// The one message for the alerts that a rule held in a window: their count, some of their issues,
    /// and a link to the issue list of the project. The list has the environment of the rule. For a rule
    /// for new issues, it starts with the newest issue. Else it starts with the issue of the last event,
    /// so an issue that came back is near the top.
    pub fn held(project: &Project, rule: &AlertRule, held: &HeldAlerts<'_>) -> Self {
        let mut query = form_urlencoded::Serializer::new(String::new());
        if rule.trigger == SignalKind::NewIssue {
            query.append_pair("sort", Sort::FirstSeen.as_str());
        }
        if let Some(environment) = &rule.environment {
            query.append_pair("environment", environment);
        }
        let query = query.finish();
        let list = format!("/projects/{}/issues", project.id);
        let list = if query.is_empty() {
            list
        } else {
            format!("{list}?{query}")
        };
        let issues: Vec<HeldIssue> = held
            .issues
            .iter()
            .map(|issue| HeldIssue {
                id: issue.id,
                title: issue.title.clone(),
                level: enum_name(&issue.level),
                url: issue_url(project.id, issue.id),
            })
            .collect();

        Self {
            kind: KIND_HELD.to_owned(),
            delivery_id: laravel::str::uuid().to_string(),
            created_at: utc::iso(laravel::now().timestamp()),
            project: Some(ProjectPart {
                id: project.id,
                name: project.name.clone(),
            }),
            issue: None,
            event: None,
            rule: Some(RulePart {
                name: rule.name.clone(),
            }),
            data: serde_json::json!({
                "count": held.count,
                "window_minutes": held.window_minutes,
                "url": crate::services::app_url::to(&list),
                "issues": issues,
                RULE_ID: rule.id,
            }),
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
            "issue.regression" if self.data.get("mute").is_some() => {
                format!(
                    "Muted issue came back in {project}: {}",
                    ended_mute_text(&self.data["mute"])
                )
            }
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
            KIND_HELD if self.data.get("count").and_then(Value::as_i64) == Some(1) => {
                format!("1 more alert in {project}")
            }
            KIND_HELD => format!("{} more alerts in {project}", data_text(&self.data, "count")),
            _ => format!("Alert in {project}"),
        }
    }

    pub fn summary(&self) -> String {
        if self.is_test() {
            let channel = self.data.get("channel").and_then(Value::as_str).unwrap_or_default();

            return format!("The channel \"{channel}\" works. Real alerts will look like this.");
        }

        if self.kind == KIND_HELD {
            let (count, minutes) = (data_text(&self.data, "count"), data_text(&self.data, "window_minutes"));
            let alerts = if count == "1" { "alert" } else { "alerts" };

            return format!("The rule sent many alerts in {minutes} minutes. This message replaces {count} {alerts}.");
        }

        text::limit(self.issue.as_ref().map_or("", |issue| issue.title.as_str()), 250)
    }

    /// The facts under the summary, as label and value pairs. An empty value is left out.
    pub fn facts(&self) -> Vec<(&'static str, String)> {
        let Some(issue) = &self.issue else {
            return self
                .rule
                .iter()
                .map(|rule| ("Rule", rule.name.clone()))
                .filter(|(_, name)| !name.is_empty())
                .collect();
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

    /// The issues that the message of the held alerts names.
    pub fn held_issues(&self) -> Vec<HeldIssue> {
        self.data
            .get("issues")
            .filter(|_| self.kind == KIND_HELD)
            .and_then(|issues| Vec::deserialize(issues).ok())
            .unwrap_or_default()
    }

    /// The id of the rule that held the alerts. A message of an old version has none.
    pub fn held_rule_id(&self) -> Option<i64> {
        self.data
            .get(RULE_ID)
            .filter(|_| self.kind == KIND_HELD)
            .and_then(Value::as_i64)
    }

    /// The page that the alert opens: the event, else the issue. The message of the held alerts opens
    /// the issue list.
    pub fn url(&self) -> Option<&str> {
        self.event
            .as_ref()
            .and_then(|event| event.url.as_deref())
            .or_else(|| self.issue.as_ref().map(|issue| issue.url.as_str()))
            .or_else(|| {
                self.data
                    .get("url")
                    .and_then(Value::as_str)
                    .filter(|_| self.kind == KIND_HELD)
            })
    }

    /// The label of the link to `url`.
    pub fn url_label(&self) -> &'static str {
        if self.kind == KIND_HELD {
            "Open the issue list"
        } else {
            "Open the issue"
        }
    }

    /// The level of the issue, for the color of a Discord embed.
    pub fn level(&self) -> Option<&str> {
        self.issue.as_ref().map(|issue| issue.level.as_str())
    }
}

/// Why a mute ended: `12 times more frequent, 480 events in one hour`, `100 more events`, or
/// `the time of the mute ended, 37 events while muted`.
fn ended_mute_text(mute: &Value) -> String {
    let number = |key: &str| mute.get(key).and_then(Value::as_i64).unwrap_or_default();
    let count = number("count");
    let events = text::number_format(count);

    if mute.get("condition").and_then(Value::as_str) == Some(unmute_issues::DATE) {
        let events = match mute.get("count").and_then(Value::as_i64) {
            // A mute of an old version has no count.
            None => return "the time of the mute ended".to_owned(),
            Some(0) => "no event".to_owned(),
            Some(1) => "1 event".to_owned(),
            Some(_) => format!("{events} events"),
        };
        return format!("the time of the mute ended, {events} while muted");
    }
    if mute.get("condition").and_then(Value::as_str) != Some(MuteCondition::Worse.as_str()) {
        return format!("{events} more {}", if count == 1 { "event" } else { "events" });
    }
    match count.checked_div(number("usual")) {
        Some(times) => format!(
            "{} times more frequent, {events} events in one hour",
            text::number_format(times)
        ),
        None => format!("{events} events in one hour"),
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
