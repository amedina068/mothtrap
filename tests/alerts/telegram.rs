//! The Telegram channel: the form, the stored config, the "Send a test" button, the errors of the
//! Bot API, the retry of a rate limit and the message text.

use std::time::Duration;

use crate::alerts_support::{assert_secret_not_flashed, channel, fake_http, flash, workspace};
use app::alerts::message::{AlertMessage, EventPart, IssuePart, ProjectPart, RulePart};
use app::alerts::senders::telegram;
use app::alerts::webhook_http::FakeAnswer;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::models::{IssueId, NotificationChannel, Organization, ProjectId, Role};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const TOKEN: &str = "123456789:telegram-secret-token-ABCDEFGHIJKLMNOP";
const CHAT: &str = "-1001234567890";

async fn telegram_channel(organization: &Organization, name: &str) -> laravel::Result<NotificationChannel> {
    channel(
        organization,
        "telegram",
        name,
        json!({ "bot_token": TOKEN, "chat_id": CHAT }),
    )
    .await
}

async fn stored(channel: &NotificationChannel) -> laravel::Result<NotificationChannel> {
    Ok(channel.fresh().await?.expect("the channel exists"))
}

fn message(title: &str, culprit: &str, environment: &str, release: &str, rule: &str) -> AlertMessage {
    AlertMessage {
        kind: "issue.new".to_owned(),
        delivery_id: "d-1".to_owned(),
        created_at: "2026-12-11T10:00:00Z".to_owned(),
        project: Some(ProjectPart {
            id: ProjectId::new(1),
            name: "Checkout".to_owned(),
        }),
        issue: Some(IssuePart {
            id: IssueId::new(7),
            title: title.to_owned(),
            culprit: Some(culprit.to_owned()),
            level: "error".to_owned(),
            status: "unresolved".to_owned(),
            times_seen: 1234,
            first_seen: Some("2026-12-11T09:00:00Z".to_owned()),
            last_seen: Some("2026-12-11T10:00:00Z".to_owned()),
            url: "http://localhost:8080/projects/1/issues/7".to_owned(),
        }),
        event: Some(EventPart {
            event_id: Some("e-1".to_owned()),
            environment: Some(environment.to_owned()),
            release: Some(release.to_owned()),
            url: None,
        }),
        rule: Some(RulePart { name: rule.to_owned() }),
        data: json!([]),
    }
}

/// The text that Telegram shows: the tags removed and the four entities decoded.
fn visible(html: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;

    for character in html.chars() {
        match character {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }

    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

/// Each `&` starts one of the four entities of the Bot API, so no cut broke an entity.
fn assert_whole_entities(html: &str) {
    for (index, _) in html.match_indices('&') {
        let rest = &html[index..];

        assert!(
            ["&amp;", "&lt;", "&gt;", "&quot;"]
                .iter()
                .any(|entity| rest.starts_with(entity)),
            "a broken entity at {index}: {}",
            &rest[..rest.len().min(12)]
        );
    }
}

#[laravel::test]
async fn an_admin_adds_a_telegram_channel(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, organization) = workspace(Role::Admin).await?;

    app.post("/channels")
        .acting_as(&user)
        .json(json!({ "type": "telegram", "name": "On call", "bot_token": format!(" {TOKEN} "), "chat_id": " @mothtrap_alerts " }))
        .await
        .assert_redirect()
        .assert_valid(&["type", "name", "bot_token", "chat_id"]);

    let saved = NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization.id))
        .first()
        .await?
        .unwrap();

    assert_eq!(saved.channel_type, "telegram");
    assert_eq!(
        *saved.config,
        json!({ "bot_token": TOKEN, "chat_id": "@mothtrap_alerts" })
    );

    let response = app.get("/channels").acting_as(&user).await;
    response
        .assert_inertia()
        .equals("types", json!(["email", "slack", "discord", "telegram", "webhook"]))
        .equals("channels.0.target", "@mothtrap_alerts")
        .equals(
            "channels.0.editable",
            json!({ "bot_token": { "value": null, "set": true }, "chat_id": { "value": "@mothtrap_alerts", "set": true } }),
        )
        .equals("fields.telegram.0.name", "bot_token")
        .equals("fields.telegram.0.secret", true)
        .equals("fields.telegram.1.name", "chat_id")
        .equals("fields.telegram.1.secret", false);

    assert!(!response.text().contains("telegram-secret-token"));

    Ok(())
}

#[laravel::test]
async fn a_member_page_holds_no_bot_token(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Member).await?;
    telegram_channel(&organization, "On call").await?;

    let response = app.get("/channels").acting_as(&user).await;

    response
        .assert_inertia()
        .equals("channels.0.target", CHAT)
        .equals("channels.0.editable", json!(null));
    assert!(!response.text().contains("telegram-secret-token"));

    Ok(())
}

#[laravel::test]
async fn an_invalid_form_does_not_flash_the_bot_token(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, organization) = workspace(Role::Owner).await?;

    let response = app
        .post("/channels")
        .acting_as(&user)
        .from("/channels")
        .form([
            ("type", "telegram"),
            ("name", "T"),
            ("bot_token", TOKEN),
            ("chat_id", "channel"),
        ])
        .await;
    response
        .assert_invalid(&["chat_id"])
        .assert_session_has_input("chat_id", "channel");
    assert_secret_not_flashed(&response, "bot_token", TOKEN);

    let saved = telegram_channel(&organization, "On call").await?;
    let new_token = "987654321:another-secret-token-ABCDEFGHIJKLMNOP";
    let response = app
        .patch(format!("/channels/{}", saved.id))
        .acting_as(&user)
        .from("/channels")
        .form([("name", "On call"), ("bot_token", new_token), ("chat_id", "12a")])
        .await;
    response.assert_invalid(&["chat_id"]);
    assert_secret_not_flashed(&response, "bot_token", new_token);

    Ok(())
}

#[laravel::test]
async fn the_token_and_the_chat_id_are_checked(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, _) = workspace(Role::Owner).await?;

    for (token, chat, field) in [
        ("", CHAT, "bot_token"),
        ("not-a-token", CHAT, "bot_token"),
        ("123456789:short", CHAT, "bot_token"),
        ("abc:telegram-secret-token-ABCDEFGHIJKLMNOP", CHAT, "bot_token"),
        ("123456789:telegram secret token ABCDEFGHIJKLMNOP", CHAT, "bot_token"),
        (
            "https://api.telegram.org/bot123456789:telegram-secret-token-ABCDEFGHIJKLMNOP",
            CHAT,
            "bot_token",
        ),
        (TOKEN, "", "chat_id"),
        (TOKEN, "channel", "chat_id"),
        (TOKEN, "12a", "chat_id"),
        (TOKEN, "-", "chat_id"),
        (TOKEN, "@abc", "chat_id"),
        (TOKEN, "@1channel", "chat_id"),
        (TOKEN, "@bad-name", "chat_id"),
        (TOKEN, "123456789012345678901", "chat_id"),
    ] {
        app.post("/channels")
            .acting_as(&user)
            .json(json!({ "type": "telegram", "name": "T", "bot_token": token, "chat_id": chat }))
            .await
            .assert_invalid(&[field]);
    }

    assert_eq!(NotificationChannel::query().count().await?, 0);

    for chat in ["123456789", "-1001234567890", "@mothtrap_alerts", "@abcde"] {
        app.post("/channels")
            .acting_as(&user)
            .json(json!({ "type": "telegram", "name": "T", "bot_token": TOKEN, "chat_id": chat }))
            .await
            .assert_valid(&["bot_token", "chat_id"]);
    }

    Ok(())
}

#[laravel::test]
fn the_token_format_has_digits_a_colon_and_35_characters() {
    assert!(telegram::is_token(TOKEN));
    assert!(telegram::is_token("1:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"));
    assert!(!telegram::is_token("1:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"));
    assert!(!telegram::is_token(":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"));
    assert!(!telegram::is_token("1:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA/"));
    assert!(!telegram::is_token("1:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA?x"));

    assert!(telegram::is_chat_id("42"));
    assert!(telegram::is_chat_id("-42"));
    assert!(telegram::is_chat_id("@abcde"));
    assert!(!telegram::is_chat_id("@abcd"));
    assert!(!telegram::is_chat_id("@_abcde"));
    assert!(!telegram::is_chat_id("+42"));
}

#[laravel::test]
async fn an_empty_token_on_update_keeps_the_stored_token(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, organization) = workspace(Role::Owner).await?;
    let saved = telegram_channel(&organization, "On call").await?;

    app.patch(format!("/channels/{}", saved.id))
        .acting_as(&user)
        .json(json!({ "name": "Renamed", "bot_token": "", "chat_id": "@mothtrap_alerts" }))
        .await
        .assert_redirect()
        .assert_valid(&["bot_token", "chat_id"]);

    let renamed = stored(&saved).await?;
    assert_eq!(renamed.name, "Renamed");
    assert_eq!(
        *renamed.config,
        json!({ "bot_token": TOKEN, "chat_id": "@mothtrap_alerts" })
    );

    let new_token = "987654321:another-secret-token-ABCDEFGHIJKLMNOP";
    app.patch(format!("/channels/{}", saved.id))
        .acting_as(&user)
        .json(json!({ "name": "Renamed", "bot_token": new_token, "chat_id": CHAT }))
        .await
        .assert_redirect();
    assert_eq!(stored(&saved).await?.config["bot_token"], new_token);

    app.patch(format!("/channels/{}", saved.id))
        .acting_as(&user)
        .json(json!({ "name": "Renamed", "chat_id": "" }))
        .await
        .assert_invalid(&["chat_id"]);

    Ok(())
}

#[laravel::test]
async fn the_test_button_sends_a_telegram_message(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let (user, _, organization) = workspace(Role::Admin).await?;
    let saved = telegram_channel(&organization, "On call").await?;

    let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

    assert_eq!(
        flash(&response)["toast"],
        json!({ "type": "success", "message": "Test notification delivered to On call." })
    );

    let sent = http.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].url.as_str(),
        format!("https://api.telegram.org/bot{TOKEN}/sendMessage")
    );
    assert_eq!(
        sent[0].pin.as_ref().map(|pin| pin.host.as_str()),
        Some("api.telegram.org")
    );

    let body: Value = serde_json::from_str(&sent[0].body).unwrap();
    assert_eq!(
        body,
        json!({
            "chat_id": CHAT,
            "text": "<b>Test notification from Mothtrap</b>\nThe channel \"On call\" works. Real alerts will look like this.",
            "parse_mode": "HTML",
            "link_preview_options": { "is_disabled": true },
        })
    );
    assert!(!format!("{:?}", sent[0]).contains("telegram-secret-token"));

    Ok(())
}

#[laravel::test]
async fn a_failed_send_shows_a_clear_message(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);

    for (status, answer, message) in [
        (
            400,
            r#"{"ok":false,"error_code":400,"description":"Bad Request: chat not found"}"#,
            "Telegram cannot find the chat (HTTP 400). Check the chat ID. For a group or a channel, add the bot to it first.",
        ),
        (
            400,
            r#"{"ok":false,"error_code":400,"description":"Bad Request: group chat was upgraded to a supergroup chat","parameters":{"migrate_to_chat_id":-1009876543210}}"#,
            "The group is now a supergroup with a new chat ID (HTTP 400). Change the chat ID to -1009876543210.",
        ),
        (
            400,
            r#"{"ok":false,"error_code":400,"description":"Bad Request: message text is empty"}"#,
            "Telegram refused the message (HTTP 400). Check the chat ID.",
        ),
        (
            401,
            r#"{"ok":false,"error_code":401,"description":"Unauthorized"}"#,
            "Telegram refused the bot token (HTTP 401). Copy the token from @BotFather again.",
        ),
        (
            404,
            r#"{"ok":false,"error_code":404,"description":"Not Found"}"#,
            "Telegram refused the bot token (HTTP 404). Copy the token from @BotFather again.",
        ),
        (
            403,
            r#"{"ok":false,"error_code":403,"description":"Forbidden: bot was blocked by the user"}"#,
            "The user blocked the bot (HTTP 403). The user must unblock the bot in Telegram.",
        ),
        (
            403,
            r#"{"ok":false,"error_code":403,"description":"Forbidden: bot was kicked from the supergroup chat"}"#,
            "The bot is not a member of the chat (HTTP 403). Add the bot to the group or the channel.",
        ),
        (
            403,
            r#"{"ok":false,"error_code":403,"description":"Forbidden: bot is not a member of the channel chat"}"#,
            "The bot is not a member of the chat (HTTP 403). Add the bot to the group or the channel.",
        ),
        (
            403,
            r#"{"ok":false,"error_code":403,"description":"Forbidden: bot can't initiate conversation with a user"}"#,
            "The bot cannot start a chat with the user (HTTP 403). The user must press Start in the chat with the bot.",
        ),
        (
            403,
            r#"{"ok":false,"error_code":403,"description":"Forbidden: not enough rights to send text messages to the chat"}"#,
            "Telegram refused the message (HTTP 403). Give the bot the right to send messages in the chat.",
        ),
        (
            429,
            r#"{"ok":false,"error_code":429,"description":"Too Many Requests: retry after 17","parameters":{"retry_after":17}}"#,
            "Telegram returned HTTP 429. It limits the rate of messages. Try again in 17 seconds.",
        ),
        (
            429,
            "not json",
            "Telegram returned HTTP 429. It limits the rate of messages. Try again in a minute.",
        ),
        (
            502,
            "<html>Bad Gateway</html>",
            "Telegram returned HTTP 502. The destination has a problem. Try again later.",
        ),
    ] {
        http.answer(FakeAnswer::Status(status, answer.to_owned()));
        // The route allows 10 tests in one minute for each user, so each case has its own user.
        let (user, _, organization) = workspace(Role::Admin).await?;
        let saved = telegram_channel(&organization, "On call").await?;

        let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

        assert_eq!(
            flash(&response)["toast"],
            json!({ "type": "error", "message": message }),
            "{answer}"
        );
        let failed = stored(&saved).await?;
        assert_eq!(failed.last_error.as_deref(), Some(message));
        assert!(failed.last_error_at.is_some());
    }

    Ok(())
}

#[laravel::test]
async fn a_timeout_shows_no_token(app: Application) -> laravel::Result<()> {
    fake_http(&app).answer(FakeAnswer::ConnectionError);
    let (user, _, organization) = workspace(Role::Admin).await?;
    let saved = telegram_channel(&organization, "On call").await?;
    let message = "Telegram did not answer in 10 seconds, or Mothtrap could not connect to it. Check the network of this server, then try again.";

    let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

    assert_eq!(
        flash(&response)["toast"],
        json!({ "type": "error", "message": message })
    );
    assert_eq!(stored(&saved).await?.last_error.as_deref(), Some(message));

    Ok(())
}

#[laravel::test]
async fn a_private_address_for_the_api_host_is_refused(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    http.dns("api.telegram.org", &["10.0.0.5"]);
    let (user, _, organization) = workspace(Role::Admin).await?;
    let saved = telegram_channel(&organization, "On call").await?;

    let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

    assert_eq!(flash(&response)["toast"]["type"], "error");
    assert!(http.sent().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_rate_limit_releases_the_job_for_the_wait_of_telegram(app: Application) -> laravel::Result<()> {
    fake_http(&app).answer(FakeAnswer::Status(
        429,
        r#"{"ok":false,"error_code":429,"description":"Too Many Requests: retry after 17","parameters":{"retry_after":17}}"#
            .to_owned(),
    ));
    let (_, _, organization) = workspace(Role::Admin).await?;
    let saved = telegram_channel(&organization, "On call").await?;

    app.job(SendAlertNotification {
        channel_id: saved.id,
        message: AlertMessage::test(&saved),
    })
    .await
    .assert_released_after(Duration::from_secs(17));

    Ok(())
}

#[laravel::test]
async fn a_blocked_bot_fails_the_job_with_no_retry(app: Application) -> laravel::Result<()> {
    fake_http(&app).answer(FakeAnswer::Status(
        403,
        r#"{"ok":false,"error_code":403,"description":"Forbidden: bot was blocked by the user"}"#.to_owned(),
    ));
    let (_, _, organization) = workspace(Role::Admin).await?;
    let saved = telegram_channel(&organization, "On call").await?;

    let result = app
        .job(SendAlertNotification {
            channel_id: saved.id,
            message: AlertMessage::test(&saved),
        })
        .await;

    result.assert_failed();
    assert!(format!("{result:?}").contains("retry: false"), "{result:?}");
    assert!(!format!("{result:?}").contains("telegram-secret-token"), "{result:?}");

    Ok(())
}

#[laravel::test]
async fn a_server_error_of_telegram_retries(app: Application) -> laravel::Result<()> {
    fake_http(&app).answer(FakeAnswer::Status(502, String::new()));
    let (_, _, organization) = workspace(Role::Admin).await?;
    let saved = telegram_channel(&organization, "On call").await?;

    let result = app
        .job(SendAlertNotification {
            channel_id: saved.id,
            message: AlertMessage::test(&saved),
        })
        .await;

    result.assert_failed();
    assert!(format!("{result:?}").contains("retry: true"), "{result:?}");

    Ok(())
}

#[laravel::test]
fn the_text_has_the_title_the_facts_and_the_link() {
    let text = telegram::text(&message(
        "RuntimeException: The payment failed",
        "app/Billing/Charge.php in charge",
        "production",
        "v1.2.3",
        "New issues",
    ));

    assert_eq!(
        text,
        "<b>New issue in Checkout</b>\nRuntimeException: The payment failed\n\nLevel: <code>error</code>\nCulprit: \
         <code>app/Billing/Charge.php in charge</code>\nEnvironment: <code>production</code>\nRelease: \
         <code>v1.2.3</code>\nEvents: <code>1,234</code>\nRule: <code>New issues</code>\n\nOpen the issue: \
         http://localhost:8080/projects/1/issues/7"
    );
}

#[laravel::test]
fn the_payload_sends_html_with_no_link_preview() {
    let payload = telegram::payload(&message("Boom", "c", "prod", "1", "All"), "@mothtrap_alerts");

    assert_eq!(payload["chat_id"], "@mothtrap_alerts");
    assert_eq!(payload["parse_mode"], "HTML");
    assert_eq!(payload["link_preview_options"], json!({ "is_disabled": true }));
    assert!(
        payload["text"]
            .as_str()
            .unwrap()
            .starts_with("<b>New issue in Checkout</b>\nBoom\n")
    );
}

#[laravel::test]
fn a_hostile_title_shows_as_plain_text() {
    let hostile =
        "<b>bold</b> <a href=\"https://evil.example.com\">click</a> & &amp; <code>x</code> <tg-spoiler>s</tg-spoiler>";
    let text = telegram::text(&message(hostile, "<i>c</i> & d", "<pre>", "1.0\"<u>", "<s>All</s>"));

    for raw in [
        "<b>bold",
        "<a href",
        "<code>x",
        "<tg-spoiler>",
        "<i>",
        "<pre>",
        "<u>",
        "<s>",
    ] {
        assert!(!text.contains(raw), "{raw}");
    }

    assert!(text.contains("&lt;b&gt;bold&lt;/b&gt;"));
    assert!(text.contains("&amp; &amp;amp;"));
    assert!(text.contains("Culprit: <code>&lt;i&gt;c&lt;/i&gt; &amp; d</code>"));
    assert!(text.contains("Release: <code>1.0\"&lt;u&gt;</code>"));
    assert_whole_entities(&text);
    assert!(visible(&text).contains(hostile));
}

#[laravel::test]
fn a_long_message_stays_under_the_limit_of_telegram() {
    for unit in ["&", "<", "x", "日", "😀", "𝐀"] {
        let long = unit.repeat(10_000);
        let mut alert = message(&long, &long, &long, &long, &long);
        alert.project.as_mut().unwrap().name = long.clone();
        alert.issue.as_mut().unwrap().url = format!("http://localhost:8080/{long}/7");
        alert.data = json!({ "rule_limit": { "alerts": 10, "cooldown_minutes": 10080 } });

        let text = telegram::text(&alert);
        let shown = visible(&text);

        assert!(
            shown.encode_utf16().count() <= telegram::MAX_TEXT_LENGTH,
            "{unit}: {}",
            shown.encode_utf16().count()
        );
        assert_whole_entities(&text);
        assert!(text.contains("Open the issue: http://localhost:8080/"), "{unit}");
        assert!(
            text.contains("\n\nThis is alert 10 of 10 for issues that got worse in 10080 minutes."),
            "{unit}"
        );
        assert!(
            text.contains("\nSee all the issues of the project: http://localhost:8080/"),
            "{unit}"
        );
        assert!(text.contains("..."), "{unit}");
    }

    assert_eq!(telegram::MAX_TEXT_LENGTH, 4096);
}

#[laravel::test]
fn the_cut_keeps_whole_characters() {
    assert_eq!(telegram::cut("abcdef", 6), "abcdef");
    assert_eq!(telegram::cut("abcdefg", 6), "abc...");
    // An emoji is two UTF-16 units, so it does not fit in the last free unit.
    assert_eq!(telegram::cut("ab😀cdef", 6), "ab...");
    assert_eq!(telegram::cut("ab  cdefg", 7), "ab...");
}
