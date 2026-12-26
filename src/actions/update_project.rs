//! The writes of the settings of a project: the name, the platform, the retention, the rate
//! limit, the limit for each issue, the PII rules and the hidden environments. The settings page writes all the general
//! settings with `update_settings`. The REST API and the admin MCP tool `set-setting` change only
//! the fields of the request with `patch_settings`.
//!
//! `projects.scrub_rules` is a JSON array of key words. The ingest adds each word to the
//! sensitive key words of the default PII rules (docs/event-model.md, "PII rules").
//! `projects.scrub_allow` is a JSON array of the key names that the default rules do not filter.
//! `projects.hide_emails` adds the rule for email addresses to the default rules.

use laravel::model::update;
use serde_json::{Value, json};

use crate::models::{Environment, Project};
use crate::support::names;

/// The validated input of the general settings.
#[derive(Debug, Clone)]
pub struct Settings {
    pub name: String,
    /// `None` keeps the stored platform.
    pub platform: Option<String>,
    pub event_retention_days: i16,
    pub rate_limit_per_minute: Option<i32>,
    /// `None` stores no limit for each issue.
    pub issue_limit_per_minute: Option<i32>,
    pub scrub_defaults: bool,
    pub scrub_rules: Vec<String>,
    /// `None` keeps the stored names.
    pub scrub_allow: Option<Vec<String>>,
    /// `None` keeps the stored value.
    pub hide_emails: Option<bool>,
}

pub async fn update_settings(project: &mut Project, settings: Settings) -> laravel::Result<()> {
    let scrub_rules = json_list(&settings.scrub_rules);
    let scrub_allow = match &settings.scrub_allow {
        Some(names) => json_list(names),
        None => project.scrub_allow.clone(),
    };
    let hide_emails = settings.hide_emails.unwrap_or(project.hide_emails);
    let platform = settings.platform.or_else(|| project.platform.clone());

    update!(project {
        name: names::clean(&settings.name),
        platform,
        event_retention_days: settings.event_retention_days,
        rate_limit_per_minute: settings.rate_limit_per_minute,
        issue_limit_per_minute: settings.issue_limit_per_minute,
        scrub_defaults: settings.scrub_defaults,
        scrub_rules,
        scrub_allow,
        hide_emails,
    })
    .await
}

/// A change of some general settings. A field that is `None` keeps the stored value.
#[derive(Debug, Clone, Default)]
pub struct SettingsPatch {
    pub name: Option<String>,
    /// `Some(None)` stores no platform. The settings page instead keeps the stored platform when
    /// the form sends none (see `Settings::platform`).
    pub platform: Option<Option<String>>,
    pub event_retention_days: Option<i16>,
    /// `Some(None)` stores no project limit.
    pub rate_limit_per_minute: Option<Option<i32>>,
    /// `Some(None)` stores no limit for each issue.
    pub issue_limit_per_minute: Option<Option<i32>>,
    pub scrub_defaults: Option<bool>,
    pub hide_emails: Option<bool>,
}

/// Writes only the fields of `patch` that are set, and `updated_at`. The name is on one line (`names::clean`).
pub async fn patch_settings(project: &mut Project, patch: SettingsPatch) -> laravel::Result<()> {
    let mut builder = project.update();

    if let Some(name) = patch.name {
        builder = builder.name(names::clean(&name));
    }

    if let Some(platform) = patch.platform {
        builder = builder.platform(platform);
    }

    if let Some(days) = patch.event_retention_days {
        builder = builder.event_retention_days(days);
    }

    if let Some(limit) = patch.rate_limit_per_minute {
        builder = builder.rate_limit_per_minute(limit);
    }

    if let Some(limit) = patch.issue_limit_per_minute {
        builder = builder.issue_limit_per_minute(limit);
    }

    if let Some(scrub) = patch.scrub_defaults {
        builder = builder.scrub_defaults(scrub);
    }

    if let Some(hide) = patch.hide_emails {
        builder = builder.hide_emails(hide);
    }

    builder.await
}

/// Hides an environment from the filters, or shows it again. The events of a hidden environment
/// stay.
pub async fn set_environment_hidden(environment: &mut Environment, is_hidden: bool) -> laravel::Result<()> {
    update!(environment { is_hidden }).await
}

/// The JSON array of the key words, or `None` for an empty list.
fn json_list(words: &[String]) -> Option<Value> {
    let words = normalized_rules(words);

    (!words.is_empty()).then(|| json!(words))
}

/// The key words in lowercase, with no space around them and no repeated word, in the order of
/// the form.
fn normalized_rules(rules: &[String]) -> Vec<String> {
    let mut seen = Vec::new();

    for rule in rules {
        let rule = rule.trim().to_lowercase();

        if !seen.contains(&rule) {
            seen.push(rule);
        }
    }

    seen
}

#[cfg(test)]
mod tests {
    use super::normalized_rules;

    #[test]
    fn the_rules_are_lowercase_and_unique() {
        let rules = ["IBAN", "phone", " iban "].map(str::to_owned);

        assert_eq!(normalized_rules(&rules), ["iban", "phone"]);
    }
}
