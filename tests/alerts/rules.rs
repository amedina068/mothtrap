//! The alert rules page and forms. A port of the rule parts of
//! `tests/Feature/Alerts/ChannelsAndRulesTest.php` and of `DefaultAlertRuleTest.php`.

use crate::alerts_support::{channel, flash, other_organization, workspace};
use app::actions::create_project::create_project;
use app::models::{AlertRule, AlertRuleChannel, Environment, Level, Role, SignalKind};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn rule_channels(rule: &AlertRule) -> laravel::Result<Vec<i64>> {
    AlertRuleChannel::query()
        .filter(AlertRuleChannel::alert_rule_id.eq(rule.id))
        .pluck(AlertRuleChannel::notification_channel_id)
        .await
}

#[laravel::test]
async fn the_alert_rules_page_and_crud(app: Application) -> laravel::Result<()> {
    let (user, project, organization) = workspace(Role::Admin).await?;
    let ours = channel(&organization, "email", "On call", json!({ "address": "a@example.com" })).await?;
    let other = other_organization().await?;
    let foreign = channel(&other, "email", "Theirs", json!({ "address": "b@example.com" })).await?;
    create!(Environment {
        project_id: project.id,
        name: "production",
    })
    .await?;

    app.get(format!("/projects/{}/alerts", project.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("alerts/Index")
        .equals("project", json!({ "id": project.id, "name": "Checkout" }))
        .equals(
            "channels",
            json!([{
                "id": ours.id,
                "name": "On call",
                "type": "email",
                "is_active": true,
                "last_error": null,
                "last_error_at": null,
            }]),
        )
        .equals("environments", json!(["production"]))
        .equals(
            "levels",
            json!(["fatal", "critical", "error", "warning", "info", "debug"]),
        )
        .equals("triggers", json!(["new_issue", "regression", "threshold"]))
        .equals("can.manage", true)
        .has_count("rules", 2)
        .equals("rules.0.name", "New issues")
        .equals("rules.0.trigger", "new_issue")
        .equals("rules.0.cooldown_minutes", 60)
        .equals("rules.0.channel_ids", json!([]))
        .equals("rules.0.last_fired_at", json!(null));

    let created = app
        .post(format!("/projects/{}/alerts", project.id))
        .acting_as(&user)
        .json(json!({
            "name": " Spikes ",
            "trigger": "threshold",
            "threshold_count": 100,
            "threshold_window_minutes": 10,
            "environment": "production",
            "min_level": "error",
            "cooldown_minutes": 30,
            "channel_ids": [ours.id],
        }))
        .await;
    created.assert_redirect();
    assert_eq!(
        flash(&created)["toast"],
        json!({ "type": "success", "message": "Alert rule created." })
    );

    let mut rule = AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id) & AlertRule::name.eq("Spikes"))
        .first()
        .await?
        .expect("the rule exists");
    assert_eq!(rule.trigger, SignalKind::Threshold);
    assert_eq!(rule.min_level, Some(Level::Error));
    assert_eq!(rule.threshold_count, Some(100));
    assert_eq!(rule.threshold_window_minutes, Some(10));
    assert_eq!(rule.environment.as_deref(), Some("production"));
    assert_eq!(rule.cooldown_minutes, 30);
    assert!(rule.is_active);
    assert_eq!(rule_channels(&rule).await?, [ours.id]);

    app.post(format!("/projects/{}/alerts", project.id))
        .acting_as(&user)
        .json(json!({ "name": "X", "trigger": "threshold", "cooldown_minutes": 60, "channel_ids": [] }))
        .await
        .assert_invalid(&["threshold_count", "threshold_window_minutes"]);
    app.post(format!("/projects/{}/alerts", project.id))
        .acting_as(&user)
        .json(json!({ "name": "X", "trigger": "new_issue", "cooldown_minutes": 60, "channel_ids": [foreign.id] }))
        .await
        .assert_invalid(&["channel_ids.0"]);
    app.post(format!("/projects/{}/alerts", project.id))
        .acting_as(&user)
        .json(json!({ "name": "X", "trigger": "pager", "cooldown_minutes": 99999, "channel_ids": [] }))
        .await
        .assert_invalid(&["trigger", "cooldown_minutes"]);
    // `escalation` is the kind of a signal, not a trigger of a rule.
    app.post(format!("/projects/{}/alerts", project.id))
        .acting_as(&user)
        .json(json!({ "name": "X", "trigger": "escalation", "cooldown_minutes": 60, "channel_ids": [] }))
        .await
        .assert_invalid(&["trigger"]);
    // A number over the range of the column is a field error, not a server error.
    app.post(format!("/projects/{}/alerts", project.id))
        .acting_as(&user)
        .json(json!({ "name": "X", "trigger": "threshold", "threshold_count": 5_000_000_000_i64, "threshold_window_minutes": 10, "cooldown_minutes": 60, "channel_ids": [] }))
        .await
        .assert_invalid(&["threshold_count"]);

    let saved = app
        .patch(format!("/projects/{}/alerts/{}", project.id, rule.id))
        .acting_as(&user)
        .json(json!({ "name": "New issues", "trigger": "new_issue", "threshold_count": 5, "environment": "", "cooldown_minutes": 60, "channel_ids": [] }))
        .await;
    saved.assert_redirect().assert_valid(&["name"]);
    assert_eq!(flash(&saved)["toast"]["message"], "Alert rule saved.");

    rule.refresh().await?;
    assert_eq!(rule.trigger, SignalKind::NewIssue);
    assert_eq!(rule.threshold_count, None);
    assert_eq!(rule.environment, None);
    assert_eq!(rule_channels(&rule).await?, [] as [i64; 0]);

    let toggled = app
        .patch(format!("/projects/{}/alerts/{}", project.id, rule.id))
        .acting_as(&user)
        .json(json!({ "is_active": false }))
        .await;
    toggled.assert_redirect();
    assert_eq!(flash(&toggled).get("toast"), None);
    rule.refresh().await?;
    assert!(!rule.is_active);

    app.patch(format!("/projects/{}/alerts/{}", project.id, rule.id))
        .acting_as(&user)
        .json(json!({ "is_active": "1", "_method": "PATCH" }))
        .await
        .assert_redirect();
    rule.refresh().await?;
    assert!(rule.is_active);

    app.delete(format!("/projects/{}/alerts/{}", project.id, rule.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert!(rule.fresh().await?.is_none());

    Ok(())
}

#[laravel::test]
async fn the_rule_environment_choices_leave_out_hidden_environments(app: Application) -> laravel::Result<()> {
    let (user, project, _) = workspace(Role::Admin).await?;

    for (name, is_hidden) in [("staging", false), ("production", false), ("ci", true)] {
        create!(Environment {
            project_id: project.id,
            name,
            is_hidden,
        })
        .await?;
    }

    app.get(format!("/projects/{}/alerts", project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("environments", json!(["production", "staging"]));

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_change_alert_rules(app: Application) -> laravel::Result<()> {
    let (user, project, _) = workspace(Role::Member).await?;
    let rule = AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id))
        .first()
        .await?
        .unwrap();

    app.get(format!("/projects/{}/alerts", project.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can.manage", false);

    app.post(format!("/projects/{}/alerts", project.id))
        .acting_as(&user)
        .json(json!({ "name": "X", "trigger": "new_issue", "cooldown_minutes": 60, "channel_ids": [] }))
        .await
        .assert_forbidden();
    app.patch(format!("/projects/{}/alerts/{}", project.id, rule.id))
        .acting_as(&user)
        .json(json!({ "is_active": false }))
        .await
        .assert_forbidden();
    app.delete(format!("/projects/{}/alerts/{}", project.id, rule.id))
        .acting_as(&user)
        .await
        .assert_forbidden();

    assert!(rule.fresh().await?.unwrap().is_active);

    Ok(())
}

#[laravel::test]
async fn a_project_of_another_organization_answers_404(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;
    let other = other_organization().await?;
    let theirs = create_project(&other, "Theirs", None).await?;
    let rule = AlertRule::query()
        .filter(AlertRule::project_id.eq(theirs.id))
        .first()
        .await?
        .unwrap();

    app.get(format!("/projects/{}/alerts", theirs.id))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.post(format!("/projects/{}/alerts", theirs.id))
        .acting_as(&user)
        .json(json!({ "name": "X", "trigger": "new_issue", "cooldown_minutes": 60, "channel_ids": [] }))
        .await
        .assert_not_found();
    app.delete(format!("/projects/{}/alerts/{}", theirs.id, rule.id))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.get("/projects/999999/alerts")
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_rule_of_another_project_answers_404(app: Application) -> laravel::Result<()> {
    let (user, project, organization) = workspace(Role::Owner).await?;
    let second = create_project(&organization, "Second", None).await?;
    let rule = AlertRule::query()
        .filter(AlertRule::project_id.eq(second.id))
        .first()
        .await?
        .unwrap();

    app.delete(format!("/projects/{}/alerts/{}", project.id, rule.id))
        .acting_as(&user)
        .await
        .assert_not_found();
    assert!(rule.fresh().await?.is_some());

    Ok(())
}

#[laravel::test]
async fn a_new_project_gets_a_rule_for_new_issues_and_one_for_regressions(_app: Application) -> laravel::Result<()> {
    let (_, project, _) = workspace(Role::Owner).await?;
    let rules = AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id))
        .order_by(AlertRule::id.asc())
        .get()
        .await?;

    assert_eq!(rules.len(), 2);
    for (rule, (name, trigger)) in rules.iter().zip([
        ("New issues", SignalKind::NewIssue),
        ("Regressions", SignalKind::Regression),
    ]) {
        assert_eq!(rule.name, name);
        assert_eq!(rule.trigger, trigger);
        assert!(rule.is_active);
        assert_eq!(rule.environment, None);
        assert_eq!(rule.min_level, None);
        assert_eq!(rule_channels(rule).await?, [] as [i64; 0]);
    }

    Ok(())
}

/// The page of the rules says which channel does not work, so a rule does not look healthy.
#[laravel::test]
async fn the_rule_page_has_the_last_error_of_each_channel(app: Application) -> laravel::Result<()> {
    let (user, project, organization) = workspace(Role::Member).await?;
    let channel = channel(
        &organization,
        "slack",
        "#errors",
        json!({ "url": "https://hooks.slack.com/services/T/B/secret" }),
    )
    .await?;
    let id = channel.id;
    let message = "Slack returned HTTP 404.";
    db::query!(
        "UPDATE notification_channels SET last_error = {message}, last_error_at = '2026-12-28 10:00:00' \
         WHERE id = {id}"
    )
    .update()
    .await?;

    let page = app
        .get(format!("/projects/{}/alerts", project.id))
        .acting_as(&user)
        .await;
    page.assert_ok()
        .assert_dont_see("secret")
        .assert_inertia()
        .equals("channels.0.last_error", message)
        .equals("channels.0.last_error_at", "2026-12-28T10:00:00Z");

    Ok(())
}

#[laravel::test]
async fn the_rule_page_needs_a_login(app: Application) -> laravel::Result<()> {
    let (_, project, _) = workspace(Role::Owner).await?;

    app.get(format!("/projects/{}/alerts", project.id))
        .await
        .assert_redirect_to("/login");
    app.get("/channels").await.assert_redirect_to("/login");

    Ok(())
}
