//! `/api/v1/projects/{project}/alert-rules`: list, create, change and delete the alert rules of a
//! project. Each member reads them, and an admin or an owner changes them.

use laravel::prelude::*;
use serde_json::json;

use super::{data, json_with_status};
use crate::actions::alert_rules::{self, RuleChanges, RuleInput};
use crate::http::access::{ApiAlertRule, ApiProject, ApiProjectManager};
use crate::models::AlertRule;
use crate::queries::alert_rules::{RuleRow, for_project, with_channels};

/// `GET /api/v1/projects/{project}/alert-rules`: the rules by name, with no pagination.
pub async fn index(ApiProject { member, .. }: ApiProject) -> laravel::Result<Response> {
    let rules: Vec<RuleRow> = for_project(member.project.id)
        .await?
        .into_iter()
        .map(RuleRow::from)
        .collect();

    data(rules)
}

/// `POST /api/v1/projects/{project}/alert-rules`.
pub async fn store(
    ApiProjectManager(managed): ApiProjectManager,
    Valid(input): Valid<RuleInput>,
) -> laravel::Result<Response> {
    let project = managed.member.project;
    let values = input.values(project.organization_id).await?;
    let rule = alert_rules::create_alert_rule(project.id, values).await?;

    Ok(json_with_status(
        StatusCode::CREATED,
        json!({ "data": stored(rule).await? }),
    ))
}

/// `PATCH /api/v1/projects/{project}/alert-rules/{rule}`: changes only the fields of the request.
pub async fn update(
    ApiAlertRule { project, mut rule }: ApiAlertRule,
    Valid(changes): Valid<RuleChanges>,
) -> laravel::Result<Response> {
    let input = changes.onto(with_channels(rule.clone()).await?).await?;
    let values = input.values(project.organization_id).await?;
    alert_rules::update_alert_rule(&mut rule, values).await?;

    data(stored(rule).await?)
}

/// `DELETE /api/v1/projects/{project}/alert-rules/{rule}`.
pub async fn destroy(ApiAlertRule { rule, .. }: ApiAlertRule) -> laravel::Result<Response> {
    alert_rules::delete_alert_rule(rule).await?;

    Ok(StatusCode::NO_CONTENT.into_response())
}

/// The rule as the database has it.
async fn stored(rule: AlertRule) -> laravel::Result<RuleRow> {
    let rule = rule.fresh().await?.or_abort(StatusCode::NOT_FOUND)?;

    Ok(with_channels(rule).await?.into())
}
