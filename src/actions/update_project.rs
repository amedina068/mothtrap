//! The writes of the settings page of a project: the name, the platform, the retention, the rate
//! limit, the PII rules and the hidden environments. The grouping version is read-only.
//!
//! `projects.scrub_rules` is a JSON array of key words. The ingest adds each word to the
//! sensitive key words of the default PII rules (docs/event-model.md, "PII rules").

use laravel::model::update;
use serde_json::json;

use crate::models::{Environment, Project};

/// The validated input of the general settings.
#[derive(Debug, Clone)]
pub struct Settings {
    pub name: String,
    /// `None` keeps the stored platform.
    pub platform: Option<String>,
    pub event_retention_days: i16,
    pub rate_limit_per_minute: Option<i32>,
    pub scrub_defaults: bool,
    pub scrub_rules: Vec<String>,
}

pub async fn update_settings(project: &mut Project, settings: Settings) -> laravel::Result<()> {
    let rules = normalized_rules(&settings.scrub_rules);
    let scrub_rules = (!rules.is_empty()).then(|| json!(rules));
    let platform = settings.platform.or_else(|| project.platform.clone());

    update!(project {
        name: settings.name.trim(),
        platform,
        event_retention_days: settings.event_retention_days,
        rate_limit_per_minute: settings.rate_limit_per_minute,
        scrub_defaults: settings.scrub_defaults,
        scrub_rules,
    })
    .await
}

/// Hides an environment from the filters, or shows it again. The events of a hidden environment
/// stay.
pub async fn set_environment_hidden(environment: &mut Environment, is_hidden: bool) -> laravel::Result<()> {
    update!(environment { is_hidden }).await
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
