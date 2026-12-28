//! The REST API of one project: the limits and the privacy rules, the health, the members, the
//! channels and the alert rules. No answer has a secret of a channel or the email of a member.

mod alerts_support;
mod support;

use alerts_support::channel;
use app::models::{AlertRule, NotificationChannel, Organization, Project, Role, User};
use app::services::api_tokens;
use laravel::db::{self, values};
use laravel::http::Method;
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::*;

/// A text in each secret place of each channel config.
const MARKER: &str = "SECRETMARKER";

async fn token(user: &User, abilities: &[&str]) -> String {
    let abilities: Vec<String> = abilities.iter().map(|ability| (*ability).to_owned()).collect();

    api_tokens::create_token(user, "agent", &abilities, None)
        .await
        .expect("the database answers")
        .expect("the token request is valid")
        .plain_text
}

fn path(project: &Project, rest: &str) -> String {
    format!("/api/v1/projects/{}{rest}", project.id)
}

/// One channel of each type, with a marker in each secret part.
async fn channels_with_secrets(organization: &Organization) -> laravel::Result<Vec<NotificationChannel>> {
    let mut channels = Vec::new();

    for (kind, config) in [
        ("email", json!({ "address": "alerts@example.com" })),
        (
            "slack",
            json!({ "url": format!("https://hooks.slack.com/services/{MARKER}1/{MARKER}2/{MARKER}3") }),
        ),
        (
            "teams",
            json!({ "url": format!("https://prod-1.westus.logic.azure.com/workflows/{MARKER}?sig={MARKER}") }),
        ),
        (
            "google_chat",
            json!({ "url": format!("https://chat.googleapis.com/v1/spaces/{MARKER}/messages?key={MARKER}&token={MARKER}") }),
        ),
        (
            "discord",
            json!({ "url": format!("https://discord.com/api/webhooks/{MARKER}1/{MARKER}2") }),
        ),
        (
            "telegram",
            json!({ "bot_token": format!("123456789:{MARKER}ABCDEFGHIJKLMNOPQRSTUVWXYZ"), "chat_id": "-100123" }),
        ),
        ("pagerduty", json!({ "routing_key": MARKER, "region": "eu" })),
        (
            "webhook",
            json!({
                "url": format!("https://user:{MARKER}@hooks.example.com/{MARKER}/send/?token={MARKER}#{MARKER}"),
                "secret": format!("whsec_{MARKER}"),
            }),
        ),
    ] {
        channels.push(channel(organization, kind, &format!("The {kind}"), config).await?);
    }

    Ok(channels)
}

#[laravel::test]
async fn a_project_shows_its_limits_and_its_privacy_rules(app: Application) -> laravel::Result<()> {
    let (user, _, mut project) = workspace(Role::Member).await?;
    let token = token(&user, &["projects:read"]).await;

    app.get(path(&project, ""))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.scrub_defaults", true)
        .assert_json_path("data.scrub_rules", json!([]))
        .assert_json_path("data.scrub_allow", json!([]))
        .assert_json_path("data.issue_limit_per_minute", 100);

    update!(project {
        issue_limit_per_minute: None::<i32>,
        scrub_rules: Some(json!(["iban"])),
        scrub_allow: Some(json!(["author"])),
    })
    .await?;

    app.get(path(&project, ""))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.scrub_rules", json!(["iban"]))
        .assert_json_path("data.scrub_allow", json!(["author"]))
        .assert_json_path("data.issue_limit_per_minute", Value::Null);

    Ok(())
}

#[laravel::test]
async fn the_limit_of_an_issue_changes_only_when_it_is_sent(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Admin).await?;
    let admin = token(&user, &["projects:write"]).await;
    let change = async |body: Value| app.patch(path(&project, "")).token(&admin).json(body).await;

    change(json!({ "issue_limit_per_minute": 25 }))
        .await
        .assert_ok()
        .assert_json_path("data.issue_limit_per_minute", 25)
        .assert_json_path("data.rate_limit_per_minute", 1000);
    change(json!({ "name": "Renamed" }))
        .await
        .assert_ok()
        .assert_json_path("data.issue_limit_per_minute", 25);

    for value in [json!(0), json!(1_000_001), json!("many")] {
        change(json!({ "issue_limit_per_minute": value }))
            .await
            .assert_status(422)
            .assert_invalid(&["issue_limit_per_minute"]);
    }

    change(json!({ "issue_limit_per_minute": null }))
        .await
        .assert_ok()
        .assert_json_path("data.issue_limit_per_minute", Value::Null);

    let member = member_of(&organization, Role::Member).await?;
    app.patch(path(&project, ""))
        .token(&token(&member, &["projects:write"]).await)
        .json(json!({ "issue_limit_per_minute": 1 }))
        .await
        .assert_status(403);

    Ok(())
}

#[laravel::test]
async fn the_health_says_why_a_project_has_no_new_events(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let token = token(&user, &["projects:read"]).await;

    let mail_problem = app
        .get(path(&project, "/health"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.last_event_at", Value::Null)
        .assert_json_path("data.unresolved_issues", 0)
        .assert_json_path("data.lost_events", json!([]))
        .json()["data"]["mail_problem"]
        .clone();
    assert!(
        mail_problem.as_str().is_some_and(|text| text.contains("not sent")),
        "the log mailer sends no email: {mail_problem}"
    );

    create_issue(
        project.id,
        NewIssue {
            last_seen: Some(at("2026-12-13 10:00:00")),
            ..NewIssue::default()
        },
    )
    .await?;
    create_issue(
        project.id,
        NewIssue {
            status: "resolved",
            last_seen: Some(at("2026-12-13 11:00:00")),
            ..NewIssue::default()
        },
    )
    .await?;
    let now = app::support::utc::now();
    for (reason, count, hours) in [
        ("project_limit", 40, 1),
        ("project_limit", 2, 2),
        ("invalid", 3, 1),
        ("too_large", 9, 48),
    ] {
        db::table("project_event_losses")
            .insert(values! {
                project_id: project.id,
                hour: now - hours.hours(),
                reason: reason,
                count: count,
                last_at: now - hours.hours(),
            })
            .await?;
    }

    let discarded = async || {
        app.get(path(&project, "/health"))
            .token(&token)
            .await
            .assert_ok()
            .json()["data"]["discarded"]
            .clone()
    };
    assert_eq!(discarded().await, json!({ "groups": 0, "events": 0 }));
    let (_, _, other) = workspace(Role::Owner).await?;
    discarded_group(project.id, "one", 1204).await?;
    discarded_group(project.id, "two", 3).await?;
    discarded_group(other.id, "one", 9).await?;
    assert_eq!(discarded().await, json!({ "groups": 2, "events": 1207 }));

    let health = app
        .get(path(&project, "/health"))
        .token(&token)
        .await
        .assert_ok()
        .json()["data"]
        .clone();
    assert_eq!(health["last_event_at"], "2026-12-13T11:00:00Z");
    assert_eq!(health["unresolved_issues"], 1);
    let lost = health["lost_events"].as_array().expect("a list");
    assert_eq!(lost.len(), 2, "{health}");
    assert_eq!(
        (&lost[0]["reason"], &lost[0]["count"]),
        (&json!("project_limit"), &json!(42))
    );
    assert_eq!(lost[0]["fix"], "Fix the errors that repeat, or increase the limit.");
    assert_eq!(lost[1]["fix"], "Update the SDK of the app.");
    assert!(lost[0]["last_at"].as_str().is_some_and(|time| time.ends_with('Z')));

    Ok(())
}

fn mail_app() -> Application {
    app::testing::configure_with_mail().create()
}

#[laravel::test(app = mail_app)]
async fn the_health_has_no_mail_problem_when_the_server_sends_email(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;

    app.get(path(&project, "/health"))
        .token(&token(&user, &["projects:read"]).await)
        .await
        .assert_ok()
        .assert_json_path("data.mail_problem", Value::Null);

    Ok(())
}

#[laravel::test]
async fn the_members_have_a_role_and_no_email(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;
    let answer = app
        .get(path(&project, "/members"))
        .token(&token(&user, &["projects:read"]).await)
        .await;
    answer.assert_ok();
    let mut expected = vec![
        json!({ "id": user.id, "name": user.name, "role": "admin" }),
        json!({ "id": member.id, "name": member.name, "role": "member" }),
    ];
    expected.sort_by_key(|row| row["name"].as_str().unwrap_or_default().to_owned());

    assert_eq!(answer.json()["data"], json!(expected));
    assert!(!answer.text().contains('@'), "{}", answer.text());

    Ok(())
}

#[laravel::test]
async fn the_channels_never_show_a_secret(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Member).await?;
    let mut channels = channels_with_secrets(&organization).await?;
    let slack = &mut channels[1];
    update!(slack {
        is_active: false,
        last_error: Some("Slack returned HTTP 404. Check the webhook URL.".to_owned()),
        last_error_at: Some(laravel::now().timestamp()),
    })
    .await?;

    let answer = app
        .get(path(&project, "/channels"))
        .token(&token(&user, &["projects:read"]).await)
        .await;
    answer.assert_ok().assert_json_count_at("data", 8);
    assert!(!answer.text().contains(MARKER), "{}", answer.text());
    assert!(!answer.text().contains("config"), "{}", answer.text());

    let rows = answer.json()["data"].clone();
    let targets: Vec<(&str, &str)> = rows
        .as_array()
        .expect("a list")
        .iter()
        .map(|row| {
            (
                row["type"].as_str().unwrap_or_default(),
                row["target"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        targets,
        [
            ("discord", "https://discord.com/…"),
            ("email", "alerts@example.com"),
            ("google_chat", "https://chat.googleapis.com/…"),
            ("pagerduty", "events.eu.pagerduty.com"),
            ("slack", "https://hooks.slack.com/…"),
            ("teams", "https://prod-1.westus.logic.azure.com/…"),
            ("telegram", "-100123"),
            ("webhook", "https://hooks.example.com/…"),
        ]
    );
    assert_eq!(rows[4]["is_active"], false);
    assert_eq!(rows[4]["last_error"], "Slack returned HTTP 404. Check the webhook URL.");
    assert!(rows[4]["last_error_at"].is_string());
    assert_eq!(rows[0]["last_error"], Value::Null);

    Ok(())
}

fn rule_body() -> Value {
    json!({
        "name": "Checkout storm",
        "trigger": "threshold",
        "threshold_count": 50,
        "threshold_window_minutes": 10,
        "environment": "production",
        "min_level": "error",
        "cooldown_minutes": 30,
        "channel_ids": [],
    })
}

#[laravel::test]
async fn an_admin_makes_changes_and_deletes_an_alert_rule(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Admin).await?;
    let admin = token(&user, &["projects:write"]).await;
    let slack = channel(
        &organization,
        "slack",
        "Slack",
        json!({ "url": "https://hooks.slack.com/x" }),
    )
    .await?;
    let mut body = rule_body();
    body["channel_ids"] = json!([slack.id]);

    let created = app
        .post(path(&project, "/alert-rules"))
        .token(&admin)
        .json(body)
        .await
        .assert_created()
        .assert_json_path("data.name", "Checkout storm")
        .assert_json_path("data.trigger", "threshold")
        .assert_json_path("data.threshold_count", 50)
        .assert_json_path("data.threshold_window_minutes", 10)
        .assert_json_path("data.environment", "production")
        .assert_json_path("data.min_level", "error")
        .assert_json_path("data.cooldown_minutes", 30)
        .assert_json_path("data.is_active", true)
        .assert_json_path("data.last_fired_at", Value::Null)
        .assert_json_path("data.channel_ids", json!([slack.id]))
        .json()["data"]
        .clone();
    let rule = path(&project, &format!("/alert-rules/{}", created["id"]));

    let listed = app
        .get(path(&project, "/alert-rules"))
        .token(&admin)
        .await
        .assert_ok()
        .json();
    // A new project has the rules "New issues" and "Regressions".
    assert_eq!(listed["data"].as_array().map(Vec::len), Some(3));
    assert_eq!(listed["data"][0], created);

    // A change keeps each field that the request does not have.
    let changed = app
        .patch(&rule)
        .token(&admin)
        .json(json!({ "is_active": false, "threshold_count": 80 }))
        .await
        .assert_ok()
        .json()["data"]
        .clone();
    let mut expected = created.clone();
    expected["is_active"] = json!(false);
    expected["threshold_count"] = json!(80);
    assert_eq!(changed, expected);

    app.patch(&rule)
        .token(&admin)
        .json(json!({ "environment": null, "min_level": null, "channel_ids": [], "trigger": "new_issue" }))
        .await
        .assert_ok()
        .assert_json_path("data.environment", Value::Null)
        .assert_json_path("data.min_level", Value::Null)
        .assert_json_path("data.channel_ids", json!([]))
        .assert_json_path("data.threshold_count", Value::Null);

    app.delete(&rule).token(&admin).await.assert_status(204);
    app.delete(&rule).token(&admin).await.assert_status(404);
    app.get(path(&project, "/alert-rules"))
        .token(&admin)
        .await
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn an_alert_rule_that_is_not_valid_changes_nothing(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let other = alerts_support::other_organization().await?;
    let foreign = channel(&other, "slack", "Theirs", json!({ "url": "https://hooks.slack.com/x" })).await?;
    let admin = token(&user, &["projects:write"]).await;
    let first = AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id))
        .first()
        .await?
        .expect("the first rule");
    let rule = path(&project, &format!("/alert-rules/{}", first.id));

    app.post(path(&project, "/alert-rules"))
        .token(&admin)
        .json(json!({}))
        .await
        .assert_status(422)
        .assert_invalid(&["name", "trigger", "channel_ids"]);

    let cases = [
        (json!({ "threshold_count": null }), "threshold_count"),
        (json!({ "threshold_count": 0 }), "threshold_count"),
        (
            json!({ "threshold_window_minutes": 10_081 }),
            "threshold_window_minutes",
        ),
        (json!({ "cooldown_minutes": -1 }), "cooldown_minutes"),
        (json!({ "environment": "x".repeat(65) }), "environment"),
        (json!({ "min_level": "loud" }), "min_level"),
        (json!({ "trigger": "always" }), "trigger"),
        (json!({ "name": "x".repeat(256) }), "name"),
        (json!({ "channel_ids": [foreign.id] }), "channel_ids.0"),
    ];
    for (change, field) in cases {
        let mut body = rule_body();
        for (key, value) in change.as_object().expect("an object") {
            body[key] = value.clone();
        }

        app.post(path(&project, "/alert-rules"))
            .token(&admin)
            .json(body)
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }

    // The same checks run on a change.
    for (body, field) in [
        (json!({ "trigger": "threshold" }), "threshold_count"),
        (json!({ "name": null }), "name"),
        (json!({ "name": "  " }), "name"),
        (json!({ "cooldown_minutes": 10_081 }), "cooldown_minutes"),
        (json!({ "is_active": null }), "is_active"),
        (json!({ "channel_ids": null }), "channel_ids"),
        (json!({ "channel_ids": [foreign.id] }), "channel_ids.0"),
    ] {
        app.patch(&rule)
            .token(&admin)
            .json(body)
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }

    assert_eq!(count("alert_rules").await?, 2);
    assert_eq!(count("alert_rule_channel").await?, 0);
    assert_eq!(first.fresh().await?.expect("the rule").name, first.name);

    Ok(())
}

#[laravel::test]
async fn a_rule_of_another_project_is_not_found(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    let sibling = app::actions::create_project::create_project(&organization, "Sibling", None).await?;
    let admin = token(&user, &["projects:write"]).await;
    let rule = AlertRule::query()
        .filter(AlertRule::project_id.eq(sibling.id))
        .first()
        .await?
        .expect("a rule");

    for id in [rule.id.to_string(), "999999".to_owned(), "abc".to_owned()] {
        let uri = path(&project, &format!("/alert-rules/{id}"));

        app.patch(&uri)
            .token(&admin)
            .json(json!({ "is_active": false }))
            .await
            .assert_status(404);
        app.delete(&uri).token(&admin).await.assert_status(404);
    }
    assert!(rule.fresh().await?.expect("the rule stays").is_active);

    Ok(())
}

/// Each new route with another organization, with a token that has too few abilities, and with the
/// member role.
#[laravel::test]
async fn each_route_checks_the_organization_the_ability_and_the_role(app: Application) -> laravel::Result<()> {
    let (outsider, _, _) = workspace(Role::Owner).await?;
    let (owner, organization, project) = workspace(Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;
    let rule = AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id))
        .first()
        .await?
        .expect("a rule");
    let one = format!("/alert-rules/{}", rule.id);
    let foreign = token(&outsider, &api_tokens::PRODUCT).await;
    let no_project = token(&owner, &["issues:write", "releases:write"]).await;
    let read = token(&owner, &["projects:read"]).await;
    let member = token(&member, &["projects:write"]).await;
    let send = async |method: &Method, rest: &str, token: &str| -> TestResponse {
        let request = app.request(method.clone(), path(&project, rest)).token(token);

        if *method == Method::GET {
            request.await
        } else {
            request.json(rule_body()).await
        }
    };

    for rest in ["/health", "/members", "/channels", "/alert-rules"] {
        send(&Method::GET, rest, &foreign).await.assert_status(404);
        send(&Method::GET, rest, &no_project).await.assert_status(403);
        send(&Method::GET, rest, &member).await.assert_ok();
    }

    for (method, rest) in [
        (Method::POST, "/alert-rules"),
        (Method::PATCH, one.as_str()),
        (Method::DELETE, one.as_str()),
    ] {
        send(&method, rest, &foreign).await.assert_status(404);
        send(&method, rest, &no_project).await.assert_status(403);
        send(&method, rest, &read).await.assert_status(403);
        send(&method, rest, &member)
            .await
            .assert_status(403)
            .assert_exact_json(json!({ "message": "This action is unauthorized." }));
    }
    assert_eq!(count("alert_rules").await?, 4);

    Ok(())
}

#[laravel::test]
async fn an_issue_says_how_many_events_have_no_details(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    db::table("issues")
        .update(values! { times_seen: 9, times_sampled: 4 })
        .await?;
    let token = token(&user, &["issues:read"]).await;

    app.get(format!("/api/v1/issues/{issue}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.issue.times_sampled", 4);
    app.get(path(&project, "/issues"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.0.times_sampled", 4);

    Ok(())
}
