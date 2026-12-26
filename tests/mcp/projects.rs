//! `get-project` and `create-alert-rule` of the product MCP server.

use app::models::{AlertRule, NotificationChannel, Organization, OrganizationUser, Project, Role, SignalKind, User};
use laravel::db::{self, values};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

use crate::product::{Call, Shop, call, data, shop, token};
use crate::support::*;

const MARKER: &str = "SECRETMARKER";

async fn channel(organization: &Organization, kind: &str, name: &str, config: Value) -> laravel::Result<i64> {
    let channel = create!(NotificationChannel {
        organization_id: organization.id,
        channel_type: kind,
        name,
        config,
    })
    .await?;

    Ok(channel.id)
}

async fn slack(organization: &Organization, name: &str) -> laravel::Result<i64> {
    channel(
        organization,
        "slack",
        name,
        json!({ "url": format!("https://hooks.slack.com/services/{MARKER}/{MARKER}") }),
    )
    .await
}

async fn link(rule_id: i64, channel_id: i64) -> laravel::Result<()> {
    db::table("alert_rule_channel")
        .insert(values! { alert_rule_id: rule_id, notification_channel_id: channel_id })
        .await?;

    Ok(())
}

/// The rule "New issues" or "Regressions" that each new project has.
async fn default_rule(project: &Project, trigger: SignalKind) -> laravel::Result<AlertRule> {
    Ok(AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id) & AlertRule::trigger.eq(trigger))
        .first()
        .await?
        .expect("a new project has the rule"))
}

fn code(call: &Call) -> String {
    assert!(call.is_error, "{}", call.text);

    call.data()["error"]["code"].as_str().unwrap_or_default().to_owned()
}

#[laravel::test]
async fn get_project_says_who_gets_the_alerts_and_what_is_lost(app: Application) -> laravel::Result<()> {
    let Shop {
        owner,
        organization,
        project,
        ..
    } = shop().await?;
    let member = member_of(&organization, Role::Member).await?;
    let general = slack(&organization, "General").await?;
    channel(
        &organization,
        "email",
        "Mail",
        json!({ "address": "alerts@example.com" }),
    )
    .await?;
    let rule = default_rule(&project, SignalKind::NewIssue).await?;
    link(rule.id, general).await?;
    add_environment(project.id, "production", false).await?;
    add_environment(project.id, "old", true).await?;
    let now = app::support::utc::now();
    db::table("project_event_losses")
        .insert(values! { project_id: project.id, hour: now, reason: "key_limit", count: 7, last_at: now })
        .await?;
    let read = token(&member, &["projects:read"]).await?;

    let answer = call(&app, &read, "get-project", json!({ "project": "shop" })).await;
    assert!(!answer.is_error, "{}", answer.text);
    assert!(answer.text.starts_with("{\"notice\":\""), "{}", answer.text);
    assert!(!answer.text.contains(MARKER), "{}", answer.text);
    assert!(!answer.text.contains(&owner.email) && !answer.text.contains(&member.email));

    let data = answer.data();
    assert_eq!(data["project"]["id"], json!(project.id));
    assert_eq!(data["project"]["slug"], "shop");
    assert_eq!(data["project"]["event_retention_days"], 90);
    assert_eq!(data["project"]["rate_limit_per_minute"], 1000);
    assert_eq!(data["project"]["issue_limit_per_minute"], 100);
    assert_eq!(data["project"]["scrub_defaults"], true);
    assert_eq!(data["project"]["hide_emails"], false);
    assert_eq!(data["project"]["scrub_rules_count"], 0);
    assert_eq!(data["project"]["scrub_allow_count"], 0);
    assert_eq!(data["health"]["unresolved_issues"], 1);
    assert!(data["health"]["last_event_at"].is_string());
    assert_eq!(data["health"]["lost_events"][0]["reason"], "key_limit");
    assert_eq!(
        data["health"]["lost_events"][0]["fix"],
        "Fix the errors that repeat, or increase the limit of the key."
    );
    assert!(
        data["health"]["mail_problem"]
            .as_str()
            .is_some_and(|text| text.contains("not sent"))
    );
    assert_eq!(data["environments"], json!(["production"]));
    assert_eq!(data["members"].as_array().map(Vec::len), Some(2));
    assert_eq!(data["alert_rules"][0]["name"], "New issues");
    assert_eq!(data["alert_rules"][0]["channel_ids"], json!([general]));
    assert_eq!(data["alert_rules"][0]["channels"], json!(["General"]));
    assert_eq!(data["alert_rules"][1]["channels"], json!([]));
    assert_eq!(data["channels"][0]["target"], "https://hooks.slack.com/…");
    assert_eq!(data["channels"][1]["target"], "alerts@example.com");
    assert!(
        data.get("omitted").is_none() && data.get("truncated").is_none(),
        "{data}"
    );

    for reference in [json!(project.id.to_string()), json!("acme/shop")] {
        let same = call(&app, &read, "get-project", json!({ "project": reference })).await;
        assert_eq!(same.data()["project"]["id"], json!(project.id), "{}", same.text);
    }

    Ok(())
}

#[laravel::test]
async fn no_channel_type_shows_a_secret(app: Application) -> laravel::Result<()> {
    let shop = shop().await?;
    slack(&shop.organization, "Slack").await?;
    for (kind, config) in [
        (
            "discord",
            json!({ "url": format!("https://discord.com/api/webhooks/{MARKER}/{MARKER}") }),
        ),
        (
            "telegram",
            json!({ "bot_token": format!("123456789:{MARKER}ABCDEFGHIJKLMNOPQRSTUVWXYZ"), "chat_id": "-100123" }),
        ),
        (
            "webhook",
            json!({
                "url": format!("https://user:{MARKER}@hooks.example.com/{MARKER}/send?token={MARKER}"),
                "secret": format!("whsec_{MARKER}"),
            }),
        ),
    ] {
        channel(&shop.organization, kind, kind, config).await?;
    }
    let token = token(&shop.owner, &["projects:write"]).await?;

    let answer = call(&app, &token, "get-project", json!({ "project": "shop" })).await;
    assert_eq!(answer.data()["channels"].as_array().map(Vec::len), Some(4));
    assert!(!answer.text.contains(MARKER), "{}", answer.text);

    let rule = call(
        &app,
        &token,
        "create-alert-rule",
        json!({ "project": "shop", "trigger": "new_issue", "environment": "production" }),
    )
    .await;
    assert!(!rule.is_error && !rule.text.contains(MARKER), "{}", rule.text);

    Ok(())
}

/// A person who has the public browser key can send an environment name.
#[laravel::test]
async fn a_large_project_is_at_most_24000_characters(app: Application) -> laravel::Result<()> {
    let shop = shop().await?;
    let mut channels = Vec::new();
    for index in 0..120 {
        let id = slack(&shop.organization, &format!("{index} {}", "\"".repeat(240))).await?;
        channels.push(id);
        db::table("notification_channels")
            .filter(db::col("id").eq(id))
            .update(values! { last_error: "\\".repeat(1000) })
            .await?;
    }
    for index in 0..120 {
        let rule = create!(AlertRule {
            project_id: shop.project.id,
            name: format!("{index} {}", "\u{1b}".repeat(240)),
            trigger: SignalKind::NewIssue,
            environment: Some("é".repeat(64)),
        })
        .await?;
        if index < 40 {
            for channel in &channels {
                link(rule.id, *channel).await?;
            }
        }
        add_environment(shop.project.id, &format!("{index} \u{202E}{}", "\"".repeat(50)), false).await?;
        let user = create!(User::factory() { name: format!("{index} {}", "\u{202E}".repeat(240)) }).await?;
        create!(OrganizationUser {
            organization_id: shop.organization.id,
            user_id: user.id,
            role: Role::Member,
        })
        .await?;
    }
    let token = token(&shop.owner, &["projects:read"]).await?;

    let answer = call(&app, &token, "get-project", json!({ "project": "shop" })).await;
    let size = answer.text.chars().count();
    assert!(size <= 24_000, "{size}");

    let data = answer.data();
    for (name, total) in [
        ("environments", 120),
        ("members", 121),
        ("alert_rules", 122),
        ("channels", 120),
    ] {
        let shown = data[name].as_array().map_or(0, Vec::len);
        assert!(shown >= 5, "{name}: {shown}");
        assert_eq!(data["omitted"][name], json!(total - shown), "{name}");
    }
    let rule = data["alert_rules"]
        .as_array()
        .and_then(|rules| rules.iter().find(|rule| rule.get("omitted_channels").is_some()))
        .expect("a rule with many channels");
    let shown = rule["channels"].as_array().map_or(0, Vec::len);
    assert_eq!(rule["omitted_channels"], json!(120 - shown));
    assert_eq!(rule["channel_ids"].as_array().map(Vec::len), Some(shown));
    assert!(
        data["omitted"]["how"]
            .as_str()
            .is_some_and(|how| how.contains("/members"))
    );
    assert!(data["truncated"]["texts"].as_i64() > Some(0));
    assert!(!answer.text.contains('\u{202E}'));

    Ok(())
}

#[laravel::test]
async fn the_project_tools_check_the_organization_the_ability_and_the_role(app: Application) -> laravel::Result<()> {
    let shop = shop().await?;
    slack(&shop.organization, "General").await?;
    let (outsider, _, _) = workspace(Role::Owner).await?;
    let member = member_of(&shop.organization, Role::Member).await?;
    let arguments = json!({ "project": "acme/shop", "trigger": "new_issue", "environment": "production" });
    let project = json!({ "project": shop.project.id.to_string() });

    let foreign = token(&outsider, &["projects:write"]).await?;
    let missing = call(&app, &foreign, "get-project", json!({ "project": "999999" })).await;
    let hidden = call(&app, &foreign, "get-project", project.clone()).await;
    assert_eq!(code(&hidden), "project_not_found");
    assert_eq!(
        hidden.text.replace(&shop.project.id.to_string(), "999999"),
        missing.text,
        "the answer does not show that the project exists"
    );
    assert_eq!(
        code(&call(&app, &foreign, "create-alert-rule", arguments.clone()).await),
        "project_not_found"
    );

    let issues = token(&shop.owner, &["issues:write"]).await?;
    assert_eq!(
        code(&call(&app, &issues, "get-project", project.clone()).await),
        "missing_ability"
    );
    let read = token(&shop.owner, &["projects:read"]).await?;
    assert!(!call(&app, &read, "get-project", project).await.is_error);
    assert_eq!(
        code(&call(&app, &read, "create-alert-rule", arguments.clone()).await),
        "missing_ability"
    );

    let member = token(&member, &["projects:write"]).await?;
    assert_eq!(
        code(&call(&app, &member, "create-alert-rule", arguments).await),
        "forbidden"
    );
    assert_eq!(count("alert_rules").await?, 4);

    Ok(())
}

#[laravel::test]
async fn create_alert_rule_adds_a_rule_one_time(app: Application) -> laravel::Result<()> {
    let shop = shop().await?;
    let general = slack(&shop.organization, "General").await?;
    let paused = slack(&shop.organization, "Paused").await?;
    db::table("notification_channels")
        .filter(db::col("id").eq(paused))
        .update(values! { is_active: false })
        .await?;
    let token = token(&shop.owner, &["projects:write"]).await?;
    let arguments = json!({ "project": "shop", "trigger": "new_issue", "environment": "production" });

    let first = data(&app, &token, "create-alert-rule", arguments.clone()).await;
    assert_eq!(first["created"], true);
    assert_eq!(first["project"]["slug"], "shop");
    assert_eq!(first["rule"]["name"], "New issues in production");
    assert_eq!(first["rule"]["cooldown_minutes"], 60);
    assert_eq!(first["rule"]["is_active"], true);
    assert_eq!(first["rule"]["environment"], "production");
    assert_eq!(first["rule"]["channel_ids"], json!([general]));
    assert_eq!(first["rule"]["channels"], json!(["General"]));

    let second = data(&app, &token, "create-alert-rule", arguments).await;
    assert_eq!(second["created"], false);
    assert_eq!(second["rule"], first["rule"]);
    assert_eq!(count("alert_rules").await?, 3);

    let storm = data(
        &app,
        &token,
        "create-alert-rule",
        json!({ "project": "shop", "trigger": "threshold", "count": 50, "minutes": 10, "min_level": "error" }),
    )
    .await;
    assert_eq!(storm["rule"]["name"], "50 events in 10 minutes, error or higher");
    assert_eq!(storm["rule"]["threshold_count"], 50);
    assert_eq!(storm["rule"]["threshold_window_minutes"], 10);
    assert_eq!(storm["rule"]["min_level"], "error");

    Ok(())
}

/// A project has the rule "New issues" from the start. A person paused it, so the tool says so and
/// changes nothing.
#[laravel::test]
async fn create_alert_rule_returns_a_paused_rule_with_no_change(app: Application) -> laravel::Result<()> {
    let shop = shop().await?;
    slack(&shop.organization, "General").await?;
    let mut rule = default_rule(&shop.project, SignalKind::NewIssue).await?;
    update!(rule { is_active: false }).await?;
    let token = token(&shop.owner, &["projects:write"]).await?;

    let answer = data(
        &app,
        &token,
        "create-alert-rule",
        json!({ "project": "shop", "trigger": "new_issue" }),
    )
    .await;
    assert_eq!(answer["created"], false);
    assert_eq!(answer["rule"]["id"], json!(rule.id));
    assert_eq!(answer["rule"]["is_active"], false);
    assert_eq!(answer["rule"]["channels"], json!([]));
    assert_eq!(count("alert_rule_channel").await?, 0);

    Ok(())
}

/// An agency has one channel for each client. The errors of one client never go to another client.
#[laravel::test]
async fn create_alert_rule_uses_the_channels_of_the_project(app: Application) -> laravel::Result<()> {
    let shop = shop().await?;
    let ours = slack(&shop.organization, "Client one").await?;
    let theirs = slack(&shop.organization, "Client two").await?;
    let other = app::actions::create_project::create_project(&shop.organization, "Other", None).await?;
    db::table("alert_rule_channel").delete().await?;
    link(default_rule(&shop.project, SignalKind::NewIssue).await?.id, ours).await?;
    link(default_rule(&other, SignalKind::NewIssue).await?.id, theirs).await?;
    let token = token(&shop.owner, &["projects:write"]).await?;
    let arguments = |project: &str| json!({ "project": project, "trigger": "regression", "min_level": "fatal" });

    let rule = data(&app, &token, "create-alert-rule", arguments("shop")).await;
    assert_eq!(rule["rule"]["channel_ids"], json!([ours]));

    // A project with no channel, and no channel that the other projects share: a person must choose.
    let third = app::actions::create_project::create_project(&shop.organization, "Third", None).await?;
    let refused = call(&app, &token, "create-alert-rule", arguments("third")).await;
    assert_eq!(code(&refused), "no_channel");
    let fix = refused.data()["error"]["fix"].as_str().unwrap_or_default().to_owned();
    assert!(
        fix.contains(&format!("http://localhost/projects/{}/alerts", third.id)),
        "{fix}"
    );

    Ok(())
}

#[laravel::test]
async fn create_alert_rule_needs_a_channel_that_can_deliver(app: Application) -> laravel::Result<()> {
    let shop = shop().await?;
    let token = token(&shop.owner, &["projects:write"]).await?;
    let arguments = json!({ "project": "shop", "trigger": "new_issue", "environment": "production" });

    let refused = call(&app, &token, "create-alert-rule", arguments.clone()).await;
    assert_eq!(code(&refused), "no_channel");
    assert!(refused.text.contains("http://localhost/channels"), "{}", refused.text);

    // The server of the test sends no email.
    channel(
        &shop.organization,
        "email",
        "Mail",
        json!({ "address": "alerts@example.com" }),
    )
    .await?;
    let refused = call(&app, &token, "create-alert-rule", arguments).await;
    assert_eq!(code(&refused), "no_channel");
    assert!(refused.text.contains("Mail is set to log"), "{}", refused.text);
    assert_eq!(count("alert_rules").await?, 2);

    Ok(())
}

#[laravel::test]
async fn create_alert_rule_checks_its_arguments(app: Application) -> laravel::Result<()> {
    let shop = shop().await?;
    slack(&shop.organization, "General").await?;
    let token = token(&shop.owner, &["projects:write"]).await?;

    for (arguments, name) in [
        (json!({ "trigger": "threshold", "minutes": 10 }), "count"),
        (json!({ "trigger": "threshold", "count": 10 }), "minutes"),
        (json!({ "trigger": "threshold", "count": 0, "minutes": 10 }), "count"),
        (
            json!({ "trigger": "threshold", "count": 5, "minutes": 10_081 }),
            "minutes",
        ),
        (json!({ "trigger": "new_issue", "count": 10 }), "count"),
        (json!({ "trigger": "regression", "minutes": 10 }), "minutes"),
        (json!({ "trigger": "pager" }), "trigger"),
        (json!({}), "trigger"),
        (json!({ "trigger": "new_issue", "min_level": "loud" }), "min_level"),
        (
            json!({ "trigger": "new_issue", "environment": "x".repeat(65) }),
            "environment",
        ),
        (json!({ "trigger": "new_issue", "channel_ids": [1] }), "channel_ids"),
    ] {
        let mut arguments = arguments;
        arguments["project"] = json!("shop");
        let refused = call(&app, &token, "create-alert-rule", arguments.clone()).await;

        assert_eq!(code(&refused), "invalid_arguments", "{arguments}");
        let message = refused.data()["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        assert!(message.contains(name), "{arguments}: {message}");
        assert!(!message.contains("threshold_"), "{arguments}: {message}");
    }
    assert_eq!(count("alert_rules").await?, 2);

    Ok(())
}
