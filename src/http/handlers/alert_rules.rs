//! The alert rules of a project. A rule sends to the notification channels of the organization.
//! A project of another organization answers 404. A member reads the rules, and an admin or an
//! owner changes them.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::actions::alert_rules::{self, RuleValues, create_alert_rule, update_alert_rule};
use crate::http::access::{NotAuthorized, ProjectManager};
use crate::models::{AlertRule, Level, OrganizationId, Project, SignalKind};
use crate::queries;
use crate::queries::alert_rules::RuleWithChannels;
use crate::services::project_access::{self, ProjectMember};
use crate::support::utc;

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
pub async fn index(ProjectMember { project, role }: ProjectMember) -> laravel::Result<Page> {
    let rows: Vec<RuleRow> = queries::alert_rules::for_project(project.id)
        .await?
        .into_iter()
        .map(|RuleWithChannels { rule, channel_ids }| RuleRow {
            channel_ids,
            id: rule.id,
            name: rule.name,
            trigger: rule.trigger,
            threshold_count: rule.threshold_count,
            threshold_window_minutes: rule.threshold_window_minutes,
            environment: rule.environment,
            min_level: rule.min_level,
            cooldown_minutes: rule.cooldown_minutes,
            is_active: rule.is_active,
            last_fired_at: rule.last_fired_at.map(utc::iso),
        })
        .collect();

    let channels: Vec<ChannelChoice> = queries::channels::for_organization(project.organization_id)
        .await?
        .into_iter()
        .map(|channel| ChannelChoice {
            id: channel.id,
            name: channel.name,
            channel_type: channel.channel_type,
            is_active: channel.is_active,
        })
        .collect();

    let environments = queries::environments::visible(project.id).await?;
    let omitted_environments = environments.omitted;
    let environments: Vec<String> = environments.rows.into_iter().map(|row| row.name).collect();
    let can_manage = role >= project_access::MANAGE;
    let alerts = queries::channels::of_project(&project, can_manage).await?;

    Ok(inertia::render(
        "alerts/Index",
        props! {
            project => json!({ "id": project.id, "name": project.name }),
            rules => rows,
            channels => channels,
            environments => environments,
            omitted_environments => omitted_environments,
            alerts => alerts,
            levels => Level::ALL,
            triggers => SignalKind::ALL,
            can => json!({ "manage": can_manage }),
        },
    ))
}

/// The form of a rule.
#[laravel::input]
#[validate(authenticated)]
pub struct SaveAlertRule {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, one_of("new_issue", "regression", "threshold"))]
    trigger: SignalKind,
    #[validate(required_if(trigger, "threshold"), min_value(1), max_value(10_000_000))]
    threshold_count: Option<i32>,
    #[validate(required_if(trigger, "threshold"), min_value(1), max_value(10_080))]
    threshold_window_minutes: Option<i32>,
    #[validate(max_length(64))]
    environment: Option<String>,
    min_level: Option<Level>,
    #[validate(required, min_value(0), max_value(10_080))]
    cooldown_minutes: i32,
    is_active: Option<bool>,
    #[validate(present)]
    channel_ids: Vec<i64>,
}

/// `POST /projects/{project}/alerts`. A role below admin gets the 403 "This action is
/// unauthorized.", as the form check of the PHP app answered.
pub async fn store(
    manager: ProjectManager<NotAuthorized>,
    Valid(form): Valid<SaveAlertRule>,
) -> laravel::Result<Redirect> {
    let project = manager.into_project();
    let values = values(form, project.organization_id).await?;

    create_alert_rule(project.id, values).await?;
    toast("Alert rule created.")?;

    Ok(Redirect::back())
}

/// `PATCH /projects/{project}/alerts/{rule}`. A body with only `is_active` turns the rule on or
/// off with no other check and no toast, as the switch of the list does.
pub async fn update(manager: ProjectManager, request: Request) -> laravel::Result<Redirect> {
    let project = manager.into_project();
    let mut rule = project_rule(&request, &project).await?;

    let input: Map<String, Value> = request.parse()?;
    let keys: Vec<&String> = input.keys().filter(|key| key.as_str() != "_method").collect();

    if keys.len() == 1 && keys[0] == "is_active" {
        let is_active = input.get("is_active").is_some_and(truthy);
        alert_rules::set_active(&mut rule, is_active).await?;

        return Ok(Redirect::back());
    }

    let form: SaveAlertRule = request.validate().await?;
    let values = values(form, project.organization_id).await?;

    update_alert_rule(&mut rule, values).await?;
    toast("Alert rule saved.")?;

    Ok(Redirect::back())
}

/// `DELETE /projects/{project}/alerts/{rule}`.
pub async fn destroy(manager: ProjectManager, request: Request) -> laravel::Result<Redirect> {
    let project = manager.into_project();
    let rule = project_rule(&request, &project).await?;

    alert_rules::delete_alert_rule(rule).await?;
    toast("Alert rule deleted.")?;

    Ok(Redirect::back())
}

/// The rule values, after a check that each channel belongs to the organization of the project.
async fn values(form: SaveAlertRule, organization_id: OrganizationId) -> laravel::Result<RuleValues> {
    let known = queries::channels::ids_in_organization(organization_id, form.channel_ids.clone()).await?;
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

    Ok(RuleValues {
        name: form.name,
        trigger: form.trigger,
        threshold_count: form.threshold_count,
        threshold_window_minutes: form.threshold_window_minutes,
        environment: form.environment,
        min_level: form.min_level,
        cooldown_minutes: form.cooldown_minutes,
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

/// The rule of the route, scoped to the project: a rule of another project answers 404.
async fn project_rule(request: &Request, project: &Project) -> laravel::Result<AlertRule> {
    let id: i64 = request
        .route_as("rule")
        .map_err(|_| laravel::abort(StatusCode::NOT_FOUND))?;
    queries::alert_rules::find(project.id, id)
        .await?
        .or_abort(StatusCode::NOT_FOUND)
}
