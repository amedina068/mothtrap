//! `get-project` and `create-alert-rule`: what a project gets, who gets its alerts, and a new rule.
//!
//! `get-project` has at most `MAX_ANSWER_CHARS` characters. The names of the environments come from
//! the monitored app, and an organization can have any number of members. So the answer uses the
//! first size of `SIZES` that fits, and `omitted` counts the other rows.

use laravel::prelude::*;
use laravel::validation::{Sometimes, Validate, ValidationError};
use serde_json::{Map, Value, json};

use super::compact::MAX_ANSWER_CHARS;
use super::tools::{find_project, with_truncated};
use super::{error, forbidden, notice, ok};
use crate::actions::alert_rules::{self, RuleInput};
use crate::mcp::ToolOutput;
use crate::mcp::args::{Args, Rule, invalid_arguments};
use crate::mcp::text::{Cleaner, json_chars};
use crate::models::{Level, Project, SignalKind};
use crate::queries::alert_rules::{RuleRow, for_project, with_channels};
use crate::queries::environments::{self, Environments};
use crate::queries::project_overview::{self, Channel, Health, Member};
use crate::queries::{self};
use crate::services::api_tokens::ApiToken;
use crate::services::{app_url, mail_health, project_access, project_settings};

const TRIGGERS: [&str; 3] = ["new_issue", "regression", "threshold"];
const LEVELS: [&str; 6] = ["fatal", "critical", "error", "warning", "info", "debug"];

/// The most names of environments in the answer.
const MOST_ENVIRONMENTS: usize = 50;

/// The longest name, the longest error of a channel and the most rows of each list.
const SIZES: [(usize, usize, usize); 5] = [
    (120, 300, 100),
    (80, 200, 50),
    (60, 200, 25),
    (40, 150, 10),
    (20, 100, 5),
];

/// The characters around the lists: `omitted` and `truncated`.
const RESERVE: usize = 700;

pub(super) async fn get_project(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    if let Err(output) = args.check(&[("project", PROJECT_RULES)]) {
        return Ok(output);
    }

    let project = match find_project(token, args).await? {
        Ok(project) => project,
        Err(output) => return Ok(output),
    };
    let overview = Overview {
        health: project_overview::health(project.id).await?,
        environments: environments::visible_up_to(project.id, MOST_ENVIRONMENTS as u64).await?,
        members: project_overview::members(project.organization_id).await?,
        rules: for_project(project.id).await?.into_iter().map(RuleRow::from).collect(),
        channels: project_overview::organization_channels(project.organization_id).await?,
        project,
    };
    let most = MAX_ANSWER_CHARS - RESERVE - notice::chars("get-project");
    let mut answer = Value::Null;

    for size in SIZES {
        answer = overview.answer(size)?;

        if json_chars(&answer) <= most {
            break;
        }
    }

    Ok(ok(answer))
}

const PROJECT_RULES: &[Rule] = &[Rule::Required, Rule::Str, Rule::Max(255)];

struct Overview {
    project: Project,
    health: Health,
    environments: Environments,
    members: Vec<Member>,
    rules: Vec<RuleRow>,
    channels: Vec<Channel>,
}

impl Overview {
    fn answer(&self, (name_chars, error_chars, rows): (usize, usize, usize)) -> laravel::Result<Value> {
        let project = &self.project;
        let mut names = Cleaner::new(name_chars);
        let mut errors = Cleaner::new(error_chars);
        let count = |words: Option<&Value>| project_settings::words(words).as_array().map_or(0, Vec::len);

        let mut settings = json!({
            "id": project.id,
            "name": names.line(&project.name),
            "slug": project.slug,
            "platform": project.platform,
        });
        if let (Value::Object(settings), Value::Object(values)) =
            (&mut settings, project_settings::setting_values(project))
        {
            settings.extend(values);
        }
        settings["scrub_rules_count"] = json!(count(project.scrub_rules.as_ref()));
        settings["scrub_allow_count"] = json!(count(project.scrub_allow.as_ref()));

        let environments: Vec<String> = self
            .environments
            .rows
            .iter()
            .take(rows)
            .map(|environment| names.line(&environment.name))
            .collect();
        let mut members = Vec::new();
        for member in self.members.iter().take(rows) {
            let mut row = serde_json::to_value(member)?;
            row["name"] = json!(names.line(&member.name));
            members.push(row);
        }
        let mut rules = Vec::new();
        for rule in self.rules.iter().take(rows) {
            rules.push(rule_row(rule, &self.channels, &mut names, rows)?);
        }
        let mut channels = Vec::new();
        for channel in self.channels.iter().take(rows) {
            let mut row = serde_json::to_value(channel)?;
            row["name"] = json!(names.line(&channel.name));
            row["target"] = json!(names.line(&channel.target));
            row["last_error"] = json!(channel.last_error.as_deref().map(|error| errors.line(error)));
            channels.push(row);
        }

        let mut omitted = Map::new();
        let environments_total = self.environments.rows.len() + usize::try_from(self.environments.omitted)?;
        for (name, total, shown) in [
            ("environments", environments_total, environments.len()),
            ("members", self.members.len(), members.len()),
            ("alert_rules", self.rules.len(), rules.len()),
            ("channels", self.channels.len(), channels.len()),
        ] {
            if total > shown {
                omitted.insert(name.to_owned(), json!(total - shown));
            }
        }
        let how = format!(
            "Read the full lists with the REST API: GET /api/v1/projects/{0}/members, /api/v1/projects/{0}/alert-rules and /api/v1/projects/{0}/channels.",
            project.id
        );
        let mut answer = json!({
            "project": settings,
            "health": self.health,
            "environments": environments,
            "members": members,
            "alert_rules": rules,
            "channels": channels,
        });
        if !omitted.is_empty() {
            omitted.insert("how".to_owned(), json!(how));
            answer["omitted"] = Value::Object(omitted);
        }
        names.cut += errors.cut;

        Ok(with_truncated(answer, names, &how))
    }
}

/// The fields of the rule, with the names of its channels in the order of `channel_ids`. The row
/// has at most `most` channels, and `omitted_channels` counts the others.
fn rule_row(rule: &RuleRow, channels: &[Channel], names: &mut Cleaner, most: usize) -> laravel::Result<Value> {
    let ids: Vec<i64> = rule.channel_ids.iter().copied().take(most).collect();
    let channel_names: Vec<String> = ids
        .iter()
        .filter_map(|id| channels.iter().find(|channel| channel.id == *id))
        .map(|channel| names.line(&channel.name))
        .collect();
    let omitted = rule.channel_ids.len() - ids.len();
    let mut row = serde_json::to_value(rule)?;

    row["name"] = json!(names.line(&rule.name));
    row["environment"] = json!(rule.environment.as_deref().map(|environment| names.line(environment)));
    row["channel_ids"] = json!(ids);
    row["channels"] = json!(channel_names);
    if omitted > 0 {
        row["omitted_channels"] = json!(omitted);
    }

    Ok(row)
}

/// Adds a rule. An agent cannot change, turn off or delete a rule: a rule that stops sends no
/// alert, and nobody sees that.
pub(super) async fn create_alert_rule(token: &ApiToken, args: &Args<'_>) -> laravel::Result<ToolOutput> {
    let is_threshold = args.str("trigger") == Some("threshold");
    let number: &[Rule] = if is_threshold {
        &[Rule::Required, Rule::Integer]
    } else {
        &[Rule::Prohibited]
    };
    let only_threshold = "Send count and minutes only with the trigger threshold.";

    if let Err(message) = args.validate_with(
        &[
            ("project", PROJECT_RULES),
            ("trigger", &[Rule::Required, Rule::Str, Rule::In(&TRIGGERS)]),
            ("count", number),
            ("minutes", number),
            ("environment", &[Rule::Str]),
            ("min_level", &[Rule::Str, Rule::In(&LEVELS)]),
        ],
        &[
            ("count.prohibited", only_threshold),
            ("minutes.prohibited", only_threshold),
        ],
    ) {
        return Ok(invalid_arguments(&message));
    }

    let project = match find_project(token, args).await? {
        Ok(project) => project,
        Err(output) => return Ok(output),
    };
    let role = project_access::role_in(token.user.id, &project).await?;
    if role.is_none_or(|role| role < project_access::MANAGE) {
        return Ok(forbidden());
    }

    // The largest integer is out of the range, so the check of the rule refuses it.
    let integer = |name: &str| args.i64(name).map(|number| i32::try_from(number).unwrap_or(i32::MAX));
    let mut input = RuleInput {
        name: String::new(),
        trigger: match args.str("trigger") {
            Some("regression") => SignalKind::Regression,
            Some("threshold") => SignalKind::Threshold,
            _ => SignalKind::NewIssue,
        },
        threshold_count: integer("count"),
        threshold_window_minutes: integer("minutes"),
        environment: args.str("environment").map(str::trim).map(str::to_owned),
        min_level: args.str("min_level").and_then(Level::parse),
        cooldown_minutes: Sometimes::Missing,
        is_active: Some(true),
        channel_ids: Vec::new(),
    };
    input.name = name_of(&input);

    match input.validate().await {
        Ok(()) => {}
        Err(ValidationError::Invalid(invalid)) => {
            let messages: Vec<String> = invalid
                .errors()
                .iter()
                .filter(|(field, _)| *field != "name")
                .flat_map(|(_, messages)| messages)
                .map(|message| argument_names(message))
                .collect();

            return Ok(invalid_arguments(&messages.join(" ")));
        }
        Err(ValidationError::Failed(error)) => return Err(error),
    }

    let Some(channels) = queries::channels::for_new_rule(&project).await? else {
        return no_channel(&project).await;
    };
    input.channel_ids = channels.into_iter().collect();
    let values = input.values(project.organization_id).await?;
    let (rule, created) = alert_rules::create_missing_alert_rule(project.id, values).await?;
    let rule = RuleRow::from(with_channels(rule.fresh().await?.or_abort(404)?).await?);
    let channels = project_overview::organization_channels(project.organization_id).await?;
    let (name_chars, _, rows) = SIZES[0];
    let mut names = Cleaner::new(name_chars);

    Ok(ok(json!({
        "created": created,
        "project": { "id": project.id, "slug": project.slug },
        "rule": rule_row(&rule, &channels, &mut names, rows)?,
    })))
}

/// For example "New issues in production, error or higher".
fn name_of(input: &RuleInput) -> String {
    let mut name = match input.trigger {
        SignalKind::Regression => "Regressions".to_owned(),
        SignalKind::Threshold => format!(
            "{} events in {} minutes",
            input.threshold_count.unwrap_or_default(),
            input.threshold_window_minutes.unwrap_or_default()
        ),
        _ => "New issues".to_owned(),
    };

    if let Some(environment) = input.environment.as_deref().filter(|name| !name.is_empty()) {
        name.push_str(" in ");
        name.push_str(environment);
    }

    if let Some(level) = input.min_level {
        name.push_str(", ");
        name.push_str(level.as_str());
        name.push_str(" or higher");
    }

    name
}

/// The message of the shared check, with the argument names of the tool.
fn argument_names(message: &str) -> String {
    message
        .replace("threshold_window_minutes", "minutes")
        .replace("threshold window minutes", "minutes")
        .replace("threshold_count", "count")
        .replace("threshold count", "count")
}

/// No channel can send the alerts of the rule, or a person must choose one.
async fn no_channel(project: &Project) -> laravel::Result<ToolOutput> {
    let page = format!("{}/projects/{}/alerts", app_url::root(), project.id);

    if !queries::channels::delivering_ids(project.organization_id)
        .await?
        .is_empty()
    {
        return Ok(error(
            "no_channel",
            "This project uses no channel, and its organization has more than one choice.",
            &format!(
                "Ask the user to choose a channel for the rules of the project at {page}. Then call this tool again."
            ),
        ));
    }

    let message = match mail_health::message() {
        Some(problem) => format!("The organization has no active channel that can send an alert. {problem}"),
        None => "The organization has no active channel.".to_owned(),
    };

    Ok(error(
        "no_channel",
        &message,
        &format!(
            "Ask an admin of the organization to add a channel at {}/channels. Then call this tool again.",
            app_url::root()
        ),
    ))
}
