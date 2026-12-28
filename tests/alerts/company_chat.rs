//! The Microsoft Teams and Google Chat channels: the form, the check of the URL, the "Send a test"
//! button, the errors, the retry of a rate limit and the size of a message.

use crate::alerts_support::{channel, fake_http, flash, workspace};
use app::alerts::json;
use app::alerts::message::{AlertMessage, EventPart, IssuePart, ProjectPart, RulePart};
use app::alerts::senders::{ChannelType, google_chat, teams};
use app::alerts::webhook_http::FakeAnswer;
use app::alerts::webhook_url::{self, Refused};
use app::jobs::send_alert_notification::SendAlertNotification;
use app::models::{IssueId, ProjectId, Role};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const TEAMS_URL: &str = "https://default0a1b.c2.environment.api.powerplatform.com:443/workflows/0a/triggers/manual/paths/invoke?api-version=1&sp=%2Ftriggers%2Fmanual%2Frun&sv=1.0&sig=remote-secret-7f3a";
const GOOGLE_CHAT_URL: &str =
    "https://chat.googleapis.com/v1/spaces/AAAA/messages?key=remote-secret-key&token=remote-secret-7f3a%3D";

const TEAMS_STEPS: &str = "In Teams, open the menu (...) of the channel and click Workflows. Select \"Send webhook alerts to a channel\", save the workflow, and copy its webhook URL.";

async fn refusal(kind: ChannelType, url: &str) -> Option<String> {
    webhook_url::error(kind, url)
        .await
        .expect("the check runs")
        .map(Refused::into_message)
}

#[laravel::test]
async fn an_admin_adds_a_teams_and_a_google_chat_channel(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, _) = workspace(Role::Admin).await?;

    for (kind, url) in [("teams", TEAMS_URL), ("google_chat", GOOGLE_CHAT_URL)] {
        app.post("/channels")
            .acting_as(&user)
            .json(json!({ "type": kind, "name": kind, "url": url }))
            .await
            .assert_redirect()
            .assert_valid(&["type", "name", "url"]);
        app.assert_database_has("notification_channels", json!({ "type": kind }))
            .await;
    }

    let response = app.get("/channels").acting_as(&user).await;
    response
        .assert_inertia()
        .has_count("channels", 2)
        .equals("channels.0.target", "https://chat.googleapis.com/…")
        .equals("channels.0.editable", json!({ "url": { "value": null, "set": true } }))
        .equals(
            "channels.1.target",
            "https://default0a1b.c2.environment.api.powerplatform.com:443/…",
        )
        .equals("fields.teams.0.secret", true)
        .equals("fields.google_chat.0.label", "Webhook URL");
    assert!(!response.text().contains("remote-secret"));

    Ok(())
}

#[laravel::test]
async fn a_teams_url_must_have_the_host_of_a_workflow(app: Application) {
    let http = fake_http(&app);

    for host in [
        "default0a1b.c2.environment.api.powerplatform.com",
        "prod-12.westus.logic.azure.com",
        "a.b.environment.api.gov.powerplatform.microsoft.us",
        "a.b.environment.api.high.powerplatform.microsoft.us",
        "a.b.environment.api.appsplatform.us",
        "prod-1.usgovtexas.logic.azure.us",
        "a.b.environment.api.powerplatform.partner.microsoftonline.cn",
        "prod-1.chinaeast2.logic.azure.cn",
    ] {
        http.dns(host, &["20.42.0.1"]);
        for url in [
            format!("https://{host}:443/workflows/0a?sig=x"),
            format!("https://{}/workflows/0a?sig=x", host.to_uppercase()),
        ] {
            assert_eq!(refusal(ChannelType::Teams, &url).await, None, "{url}");
        }
    }

    for url in [
        "https://evil-logic.azure.com.example.com/workflows/0a?sig=x",
        "https://prod-1.westus.logic.azure.com.example.com/x",
        "https://evil-logic.azure.com/x",
        "https://.logic.azure.com/x",
        "https://example.com/.logic.azure.com",
        "https://example.com/?x=prod-1.westus.logic.azure.com",
        "https://example.com\\.logic.azure.com/x",
        "https://prod-1.westus.logic.azure.com@example.com/x",
        "http://prod-1.westus.logic.azure.com/x",
        "https://hooks.slack.com/services/T0/B0/x",
        "https://20.42.0.1/x",
        "prod-1.westus.logic.azure.com",
    ] {
        assert_eq!(
            refusal(ChannelType::Teams, url).await,
            Some(format!(
                "The URL must be the https:// webhook URL of a Teams workflow. {TEAMS_STEPS}"
            )),
            "{url}"
        );
    }

    http.dns("prod-9.westus.logic.azure.com", &["10.0.0.5"]);
    let blocked = refusal(ChannelType::Teams, "https://prod-9.westus.logic.azure.com/x").await;
    assert!(blocked.unwrap().contains("must not point to a private"));
    assert_eq!(
        refusal(ChannelType::Teams, "https://a:b@prod-1.westus.logic.azure.com/x")
            .await
            .as_deref(),
        Some("The URL must not hold a user name or a password.")
    );
}

#[laravel::test]
async fn the_url_of_an_old_teams_connector_says_that_microsoft_retired_it(app: Application) {
    fake_http(&app);

    for url in [
        "https://contoso.webhook.office.com/webhookb2/a@b/IncomingWebhook/c/d",
        "https://outlook.office.com/webhook/a@b/IncomingWebhook/c/d",
        "https://outlook.office365.com/webhook/a@b/IncomingWebhook/c/d",
    ] {
        assert_eq!(
            refusal(ChannelType::Teams, url).await,
            Some(format!(
                "Microsoft retired this type of webhook in May 2026, so Teams does not show its messages. Make a workflow. {TEAMS_STEPS}"
            )),
            "{url}"
        );
    }
}

#[laravel::test]
async fn a_google_chat_url_must_have_the_host_and_the_path_of_a_space(app: Application) {
    fake_http(&app);

    assert_eq!(refusal(ChannelType::GoogleChat, GOOGLE_CHAT_URL).await, None);
    for url in [
        "https://chat.googleapis.com.example.com/v1/spaces/AAAA/messages",
        "https://chat.google.com/room/AAAA",
        "https://chat.googleapis.com/v1/media/x",
        "http://chat.googleapis.com/v1/spaces/AAAA/messages",
    ] {
        assert_eq!(
            refusal(ChannelType::GoogleChat, url).await.as_deref(),
            Some("The URL must start with https://chat.googleapis.com/v1/spaces/."),
            "{url}"
        );
    }
}

/// A workflow answers `202` before it posts the card, so the text for Teams does not say that the
/// message arrived.
#[laravel::test]
async fn the_test_button_says_what_the_service_confirms(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let (user, _, organization) = workspace(Role::Admin).await?;

    for (kind, url, status, toast) in [
        (
            "teams",
            TEAMS_URL,
            202,
            json!({ "type": "info", "message": "Microsoft Teams accepted the test for On call, but it does not tell if it posted the message. Look for the message in Teams. If it is not there, open the run history of the workflow." }),
        ),
        (
            "google_chat",
            GOOGLE_CHAT_URL,
            200,
            json!({ "type": "success", "message": "Test notification delivered to On call." }),
        ),
    ] {
        http.answer(FakeAnswer::Status(status, String::new()));
        let saved = channel(&organization, kind, "On call", json!({ "url": url })).await?;
        let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

        assert_eq!(flash(&response)["toast"], toast);
    }

    let sent = http.sent();
    // The parser removes the default port. The query with the secret stays as it is.
    assert_eq!(sent[0].url.as_str(), TEAMS_URL.replace(":443", ""));
    assert_eq!(sent[1].url.as_str(), GOOGLE_CHAT_URL);
    for request in &sent {
        assert!(!format!("{request:?}").contains("remote-secret"), "{request:?}");
    }
    let card: Value = serde_json::from_str(&sent[0].body).unwrap();
    assert_eq!(card["attachments"][0]["contentUrl"], Value::Null);
    let message: Value = serde_json::from_str(&sent[1].body).unwrap();
    assert!(
        message["fallbackText"]
            .as_str()
            .unwrap()
            .starts_with("Test notification from Mothtrap: ")
    );

    Ok(())
}

#[laravel::test]
async fn a_failed_send_says_what_to_do_and_never_shows_the_url(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let (user, _, organization) = workspace(Role::Admin).await?;
    let limited = "It limits the rate of messages. Try again in a minute.";

    for (kind, url, status, message) in [
        (
            "teams",
            TEAMS_URL,
            401,
            "Microsoft Teams returned HTTP 401. Open the workflow, and let \"Anyone\" trigger it. Then copy its webhook URL again and save it in this channel.".to_owned(),
        ),
        (
            "teams",
            TEAMS_URL,
            404,
            "Microsoft Teams returned HTTP 404. Copy the webhook URL of the workflow again and save it in this channel.".to_owned(),
        ),
        ("teams", TEAMS_URL, 429, format!("Microsoft Teams returned HTTP 429. {limited}")),
        (
            "google_chat",
            GOOGLE_CHAT_URL,
            404,
            "Google Chat returned HTTP 404. Check the webhook URL.".to_owned(),
        ),
        ("google_chat", GOOGLE_CHAT_URL, 429, format!("Google Chat returned HTTP 429. {limited}")),
    ] {
        http.answer(FakeAnswer::Status(status, "remote-secret-7f3a".to_owned()));
        let saved = channel(&organization, kind, "On call", json!({ "url": url })).await?;
        let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

        assert_eq!(flash(&response)["toast"], json!({ "type": "error", "message": message }));
        let failed = saved.fresh().await?.expect("the channel exists");
        assert_eq!(failed.last_error.as_deref(), Some(message.as_str()));
    }

    Ok(())
}

/// The rate limit of Google Chat is one message each second for a space.
#[laravel::test]
async fn a_rate_limit_tries_the_alert_again(app: Application) -> laravel::Result<()> {
    fake_http(&app).answer(FakeAnswer::Status(429, String::new()));
    let (_, _, organization) = workspace(Role::Admin).await?;

    for (kind, url) in [("teams", TEAMS_URL), ("google_chat", GOOGLE_CHAT_URL)] {
        let saved = channel(&organization, kind, kind, json!({ "url": url })).await?;
        let result = app
            .job(SendAlertNotification {
                channel_id: saved.id,
                message: AlertMessage::test(&saved),
            })
            .await;

        result.assert_failed();
        assert!(format!("{result:?}").contains("retry: true"), "{result:?}");
    }

    Ok(())
}

fn alert(part: &str) -> AlertMessage {
    AlertMessage {
        kind: "issue.new".to_owned(),
        delivery_id: "d-1".to_owned(),
        created_at: "2026-12-11T10:00:00Z".to_owned(),
        project: Some(ProjectPart {
            id: ProjectId::new(1),
            name: part.to_owned(),
        }),
        issue: Some(IssuePart {
            id: IssueId::new(7),
            title: part.to_owned(),
            culprit: Some(part.to_owned()),
            level: "error".to_owned(),
            status: "unresolved".to_owned(),
            times_seen: 1234,
            first_seen: None,
            last_seen: None,
            url: "https://errors.example.com/projects/1/issues/7".to_owned(),
        }),
        event: Some(EventPart {
            event_id: Some("e-1".to_owned()),
            environment: Some(part.to_owned()),
            release: Some(part.to_owned()),
            url: None,
        }),
        rule: Some(RulePart { name: part.to_owned() }),
        data: json!([]),
    }
}

/// The limit of Teams is 28 KB, and the limit of Google Chat is 32,000 bytes. The worst texts are
/// long, and have the characters that become longer in JSON and in HTML.
#[laravel::test]
fn a_long_alert_stays_under_the_size_limit_of_each_service() {
    for part in ["&", "\"", "<", "日", "😀", "\u{1}", "a\n", "\\"] {
        let long = part.repeat(20_000);
        let mut held = alert(&long);
        held.kind = "alert.held".to_owned();
        held.issue = None;
        held.event = None;
        let url = format!(
            "https://errors.example.com/projects/1/issues?environment={}",
            "%F0%9F%98%80".repeat(64)
        );
        let issue = json!({ "id": 7, "title": long, "level": "fatal", "url": "https://errors.example.com/projects/1/issues/7" });
        held.data =
            json!({ "count": 290, "window_minutes": 5, "url": url, "issues": [issue, issue, issue, issue, issue] });

        for message in [alert(&long), held] {
            for (name, payload, limit) in [
                ("teams", teams::payload(&message), 28_000),
                ("google_chat", google_chat::payload(&message), 32_000),
            ] {
                let size = json::encode(&payload).unwrap().len();
                assert!(size < limit, "{name} {part:?}: {size} bytes");
            }
        }
    }
}

/// Google Chat needs a text in each widget, so a value with no visible character has no widget.
#[laravel::test]
fn an_empty_fact_makes_no_empty_widget() {
    let mut message = alert("Boom");
    message.event.as_mut().unwrap().release = Some(" \u{1} ".to_owned());
    let payload = google_chat::payload(&message);
    let labels: Vec<&str> = payload["cardsV2"][0]["card"]["sections"][0]["widgets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|widget| widget["decoratedText"]["topLabel"].as_str())
        .collect();

    assert_eq!(labels, ["Level", "Culprit", "Environment", "Events", "Rule"]);
}

/// Teams needs a text in each `TextRun`, and a workflow does not tell that Teams refused the card.
#[laravel::test]
fn a_blank_event_text_makes_no_empty_text_run() {
    let blank = " \u{1} ";
    let mut message = alert(blank);
    let mut held = alert("Boom");
    held.kind = "alert.held".to_owned();
    held.issue = None;
    held.data = json!({
        "count": 2,
        "window_minutes": 5,
        "issues": [{ "id": 7, "title": blank, "level": "error", "url": "https://errors.example.com/projects/1/issues/7" }],
    });
    message.issue.as_mut().unwrap().level = "error".to_owned();

    for message in [message, held] {
        let payload = teams::payload(&message);
        let body = payload["attachments"][0]["content"]["body"].as_array().unwrap().clone();

        assert!(body.len() > 1);
        for inline in body.iter().flat_map(|block| block["inlines"].as_array().unwrap()) {
            assert_ne!(inline["text"].as_str().unwrap().trim(), "", "{payload}");
        }
    }
}
