//! The alert rules of a project. A rule sends to the notification channels of the organization.
//! A project of another organization answers 404. A member reads the rules, and an admin or an
//! owner changes them.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{InvalidInput, ValidatesRequest};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::actions::alert_rules::{RuleValues, create_alert_rule, update_alert_rule};
use crate::alerts::message::time;
use crate::models::{
    AlertRule, AlertRuleChannel, Environment, Level, NotificationChannel, Project, Role, SignalKind, User,
};
use crate::services::current_organization::{self, Membership};

/// One row of the rule list.
#[derive(Debug, Serialize)]
struct RuleRow {
    id: i64,
    name: String,
    trigger: SignalKind,
    threshold_count: Option<i32>,
    threshold_window_minutes: Option<i32>,
    environment: Option<String>,
    min_level: Option<Level>,
    cooldown_minutes: i32,
    is_active: bool,
    last_fired_at: Option<String>,
    channel_ids: Vec<i64>,
}

#[derive(Debug, Serialize)]
struct ChannelChoice {
    id: i64,
    name: String,
    #[serde(rename = "type")]
    channel_type: String,
    is_active: bool,
}

/// `GET /projects/{project}/alerts`.
pub async fn index(Authenticated(user): Authenticated<User>, Params(project_id): Params<i64>) -> laravel::Result<Page> {
    let (project, membership) = visible_project(&user, project_id).await?;

    let rules = AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id))
        .order_by(AlertRule::name.asc())
        .get()
        .await?;
    let rule_ids: Vec<i64> = rules.iter().map(|rule| rule.id).collect();
    let links = AlertRuleChannel::query()
        .filter(AlertRuleChannel::alert_rule_id.is_in(rule_ids))
        .order_by(AlertRuleChannel::notification_channel_id.asc())
        .get()
        .await?;

    let rows: Vec<RuleRow> = rules
        .into_iter()
        .map(|rule| RuleRow {
            channel_ids: links
                .iter()
                .filter(|link| link.alert_rule_id == rule.id)
                .map(|link| link.notification_channel_id)
                .collect(),
            id: rule.id,
            name: rule.name,
            trigger: rule.trigger,
            threshold_count: rule.threshold_count,
            threshold_window_minutes: rule.threshold_window_minutes,
            environment: rule.environment,
            min_level: rule.min_level,
            cooldown_minutes: rule.cooldown_minutes,
            is_active: rule.is_active,
            last_fired_at: rule.last_fired_at.map(time),
        })
        .collect();

    let channels: Vec<ChannelChoice> = NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(project.organization_id))
        .order_by(NotificationChannel::name.asc())
        .get()
        .await?
        .into_iter()
        .map(|channel| ChannelChoice {
            id: channel.id,
            name: channel.name,
            channel_type: channel.channel_type,
            is_active: channel.is_active,
        })
        .collect();

    let environments: Vec<String> = Environment::query()
        .filter(Environment::project_id.eq(project.id) & Environment::is_hidden.eq(false))
        .order_by(Environment::name.asc())
        .pluck(Environment::name)
        .await?;

    Ok(inertia::render(
        "alerts/Index",
        props! {
            project => json!({ "id": project.id, "name": project.name }),
            rules => rows,
            channels => channels,
            environments => environments,
            levels => ["fatal", "error", "warning", "info", "debug"],
            triggers => ["new_issue", "regression", "threshold"],
            can => json!({ "manage": membership.has_role(Role::Admin) }),
        },
    ))
}

/// The form of a rule.
#[laravel::input]
pub struct SaveAlertRule {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required)]
    trigger: SignalKind,
    #[validate(required_if(trigger, "threshold"), min_value(1), max_value(10_000_000))]
    threshold_count: Option<i64>,
    #[validate(required_if(trigger, "threshold"), min_value(1), max_value(10_080))]
    threshold_window_minutes: Option<i64>,
    #[validate(max_length(64))]
    environment: Option<String>,
    min_level: Option<Level>,
    #[validate(required, min_value(0), max_value(10_080))]
    cooldown_minutes: i64,
    is_active: Option<bool>,
    #[validate(present)]
    channel_ids: Vec<i64>,
}

impl ValidatesRequest for SaveAlertRule {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        let user = request.user::<User>().await?.or_abort(401)?;
        let project_id: i64 = request.route_as("project").map_err(|_| laravel::abort(404))?;
        let (_, membership) = visible_project(&user, project_id).await?;

        Ok(membership.has_role(Role::Admin))
    }
}

/// `POST /projects/{project}/alerts`.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(project_id): Params<i64>,
    Valid(form): Valid<SaveAlertRule>,
) -> laravel::Result<Redirect> {
    let (project, _) = manageable_project(&user, project_id).await?;
    let values = values(form, project.organization_id).await?;

    create_alert_rule(project.id, values).await?;
    toast("Alert rule created.")?;

    Ok(Redirect::back())
}

/// `PATCH /projects/{project}/alerts/{rule}`. A body with only `is_active` turns the rule on or
/// off with no other check and no toast, as the switch of the list does.
pub async fn update(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let project_id: i64 = request.route_as("project").map_err(|_| laravel::abort(404))?;
    let (project, _) = manageable_project(&user, project_id).await?;
    let mut rule = project_rule(&request, &project).await?;

    let input: Map<String, Value> = request.parse()?;
    let keys: Vec<&String> = input.keys().filter(|key| key.as_str() != "_method").collect();

    if keys.len() == 1 && keys[0] == "is_active" {
        let is_active = input.get("is_active").is_some_and(truthy);
        laravel::model::update!(rule { is_active }).await?;

        return Ok(Redirect::back());
    }

    let form: SaveAlertRule = request.validate().await?;
    let values = values(form, project.organization_id).await?;

    update_alert_rule(&mut rule, values).await?;
    toast("Alert rule saved.")?;

    Ok(Redirect::back())
}

/// `DELETE /projects/{project}/alerts/{rule}`.
pub async fn destroy(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let project_id: i64 = request.route_as("project").map_err(|_| laravel::abort(404))?;
    let (project, _) = manageable_project(&user, project_id).await?;
    let rule = project_rule(&request, &project).await?;

    rule.delete().await?;
    toast("Alert rule deleted.")?;

    Ok(Redirect::back())
}

/// The rule values, after a check that each channel belongs to the organization of the project.
async fn values(form: SaveAlertRule, organization_id: i64) -> laravel::Result<RuleValues> {
    let known: Vec<i64> = NotificationChannel::query()
        .filter(
            NotificationChannel::organization_id.eq(organization_id)
                & NotificationChannel::id.is_in(form.channel_ids.clone()),
        )
        .pluck(NotificationChannel::id)
        .await?;
    let mut errors = InvalidInput::new();

    for (index, channel_id) in form.channel_ids.iter().enumerate() {
        if !known.contains(channel_id) {
            errors.add(
                format!("channel_ids.{index}"),
                format!("The selected channel_ids.{index} is invalid."),
            );
        }
    }

    if !errors.is_empty() {
        return Err(errors.into());
    }

    let small = |value: Option<i64>| value.and_then(|value| i32::try_from(value).ok());

    Ok(RuleValues {
        name: form.name,
        trigger: form.trigger,
        threshold_count: small(form.threshold_count),
        threshold_window_minutes: small(form.threshold_window_minutes),
        environment: form.environment,
        min_level: form.min_level,
        cooldown_minutes: i32::try_from(form.cooldown_minutes).unwrap_or_default(),
        is_active: form.is_active.unwrap_or(true),
        channel_ids: form.channel_ids,
    })
}

/// `$request->boolean()` of Laravel: `1`, `"1"`, `true`, `"true"`, `"on"` and `"yes"` are true.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_i64() == Some(1),
        Value::String(text) => matches!(text.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"),
        _ => false,
    }
}

fn toast(message: &str) -> laravel::Result<()> {
    inertia::flash("toast", json!({ "type": "success", "message": message }))
}

/// The project, when the user is a member of its organization. Else 404, the same answer as for a
/// project that does not exist.
async fn visible_project(user: &User, project_id: i64) -> laravel::Result<(Project, Membership)> {
    let membership = current_organization::for_user_or_fail(user).await?;
    let project = Project::find(project_id).await?.or_abort(404)?;

    if project.organization_id != membership.organization.id {
        return Err(laravel::abort(404));
    }

    Ok((project, membership))
}

/// Like [`visible_project`], and 403 for a user who is not an admin or an owner.
async fn manageable_project(user: &User, project_id: i64) -> laravel::Result<(Project, Membership)> {
    let (project, membership) = visible_project(user, project_id).await?;

    if !membership.has_role(Role::Admin) {
        return Err(laravel::abort(403));
    }

    Ok((project, membership))
}

/// The rule of the route, scoped to the project: a rule of another project answers 404.
async fn project_rule(request: &Request, project: &Project) -> laravel::Result<AlertRule> {
    let id: i64 = request.route_as("rule").map_err(|_| laravel::abort(404))?;
    let rule = AlertRule::find(id).await?.or_abort(404)?;

    if rule.project_id != project.id {
        return Err(laravel::abort(404));
    }

    Ok(rule)
}
