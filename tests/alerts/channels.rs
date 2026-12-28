//! The channel pages and forms. A port of the channel parts of
//! `tests/Feature/Alerts/ChannelsAndRulesTest.php`, `ChannelSecretsTest.php` and
//! `ChannelTestResultTest.php`.

use crate::alerts_support::{assert_secret_not_flashed, channel, fake_http, flash, other_organization, workspace};
use app::alerts::senders;
use app::alerts::webhook_http::FakeAnswer;
use app::mail::alert_mail::AlertMail;
use app::models::{NotificationChannel, Role};
use laravel::crypt::Encrypter;
use laravel::mail;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const SLACK_URL: &str = "https://hooks.slack.com/services/T01ABCDEFGH/B01ABCDEFGH/slack-token-123";
const TEAMS_URL: &str = "https://default0a1b.c2.environment.api.powerplatform.com:443/workflows/0a/triggers/manual/paths/invoke?api-version=1&sv=1.0&sig=teams-token-321";
const GOOGLE_CHAT_URL: &str =
    "https://chat.googleapis.com/v1/spaces/AAAA/messages?key=chat-key-654&token=chat-token-654";
const DISCORD_URL: &str = "https://discord.com/api/webhooks/1/discord-token-456";
const WEBHOOK_URL: &str = "https://hooks.example.com/mothtrap?token=hook-token-789";
const SIGNING_SECRET: &str = "whsec_signing-secret-000";

async fn four_channels(organization: &app::models::Organization) -> laravel::Result<Vec<NotificationChannel>> {
    Ok(vec![
        channel(
            organization,
            "email",
            "A email",
            json!({ "address": "alerts@example.com" }),
        )
        .await?,
        channel(organization, "slack", "B slack", json!({ "url": SLACK_URL })).await?,
        channel(organization, "discord", "C discord", json!({ "url": DISCORD_URL })).await?,
        channel(
            organization,
            "webhook",
            "D hook",
            json!({ "url": WEBHOOK_URL, "secret": SIGNING_SECRET }),
        )
        .await?,
    ])
}

async fn stored(channel: &NotificationChannel) -> laravel::Result<NotificationChannel> {
    Ok(channel.fresh().await?.expect("the channel exists"))
}

fn mail_app() -> Application {
    app::testing::configure_with_mail().create()
}

#[laravel::test]
async fn an_admin_adds_each_channel_type(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, organization) = workspace(Role::Admin).await?;

    for body in [
        json!({ "type": "email", "name": "On call", "address": "Oncall@Example.com" }),
        json!({ "type": "slack", "name": "Slack", "url": "https://hooks.slack.com/services/T0/B0/x" }),
        json!({ "type": "discord", "name": "Discord", "url": "https://discord.com/api/webhooks/1/abc" }),
        json!({ "type": "webhook", "name": "Hook", "url": "https://hooks.example.com/mothtrap" }),
    ] {
        app.post("/channels")
            .acting_as(&user)
            .json(body)
            .await
            .assert_redirect()
            .assert_valid(&["type", "name", "url", "address"]);
    }

    let channels = NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization.id))
        .order_by(NotificationChannel::id.asc())
        .get()
        .await?;
    let types: Vec<&str> = channels.iter().map(|channel| channel.channel_type.as_str()).collect();

    assert_eq!(types, ["email", "slack", "discord", "webhook"]);
    assert_eq!(*channels[0].config, json!({ "address": "oncall@example.com" }));
    assert!(channels[3].config["secret"].as_str().unwrap().starts_with("whsec_"));
    assert_eq!(channels[3].config["secret"].as_str().unwrap().len(), 46);

    app.get("/channels")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("channels/Index")
        .has_count("channels", 4)
        .equals("channels.1.editable.secret", json!({ "value": null, "set": true }))
        .equals(
            "types",
            json!([
                "email",
                "slack",
                "teams",
                "google_chat",
                "discord",
                "telegram",
                "pagerduty",
                "webhook"
            ]),
        )
        .equals("can.manage", true);

    Ok(())
}

#[laravel::test]
async fn the_config_is_encrypted_at_rest_in_the_laravel_format(app: Application) -> laravel::Result<()> {
    let (_, _, organization) = workspace(Role::Owner).await?;
    let saved = channel(
        &organization,
        "webhook",
        "Hook",
        json!({ "url": WEBHOOK_URL, "secret": SIGNING_SECRET }),
    )
    .await?;
    let id = saved.id;

    let raw: String = laravel::db::query!("SELECT config FROM notification_channels WHERE id = {id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!raw.contains("hook-token-789"));
    assert!(!raw.contains(SIGNING_SECRET));

    // The column is the base64 of the envelope {iv, value, mac, tag} of the Laravel encrypter.
    let envelope: Value = serde_json::from_slice(&base64_decode(&raw)).unwrap();
    for key in ["iv", "value", "mac", "tag"] {
        assert!(envelope.get(key).is_some(), "{key}");
    }

    let plain: Value = laravel::crypt::decrypt(&raw)?;
    assert_eq!(plain, json!({ "url": WEBHOOK_URL, "secret": SIGNING_SECRET }));

    let _ = app;
    Ok(())
}

#[laravel::test]
async fn a_config_that_the_php_app_encrypted_reads_back(_app: Application) -> laravel::Result<()> {
    let fixture: Value = serde_json::from_str(include_str!("../fixtures/alerts/golden-channel-config.json")).unwrap();
    let (_, _, organization) = workspace(Role::Owner).await?;
    let saved = channel(&organization, "webhook", "Hook", json!({})).await?;
    let id = saved.id;
    let ciphertext = fixture["config"].as_str().unwrap();

    // The tests use the same APP_KEY as the recording.
    assert_eq!(laravel::config().app.key.as_deref(), fixture["app_key"].as_str());

    laravel::db::query!("UPDATE notification_channels SET config = {ciphertext} WHERE id = {id}")
        .update()
        .await?;

    let loaded = stored(&saved).await?;
    assert_eq!(*loaded.config, fixture["plain"]);

    // The framework encrypter reads the PHP value directly too.
    let encrypter = Encrypter::from_config(&laravel::config().app)?;
    let plain: Value = encrypter.decrypt(ciphertext).expect("the PHP value decrypts");
    assert_eq!(plain, fixture["plain"]);

    Ok(())
}

#[laravel::test]
async fn the_urls_are_checked(app: Application) -> laravel::Result<()> {
    fake_http(&app).dns("internal.example.com", &["169.254.169.254"]);
    let (user, _, _) = workspace(Role::Owner).await?;

    for (body, field) in [
        (
            json!({ "type": "slack", "name": "S", "url": "https://example.com/hook" }),
            "url",
        ),
        (
            json!({ "type": "discord", "name": "D", "url": "https://hooks.slack.com/x" }),
            "url",
        ),
        (
            json!({ "type": "webhook", "name": "W", "url": "http://127.0.0.1:8080/hook" }),
            "url",
        ),
        (
            json!({ "type": "webhook", "name": "W", "url": "https://internal.example.com/x" }),
            "url",
        ),
        (
            json!({ "type": "webhook", "name": "W", "url": "ftp://example.com/x" }),
            "url",
        ),
        (json!({ "type": "webhook", "name": "W" }), "url"),
        (
            json!({ "type": "email", "name": "E", "address": "not-an-email" }),
            "address",
        ),
        (json!({ "type": "pager", "name": "P" }), "type"),
        (
            json!({ "type": "webhook", "name": "W", "url": "http://10.0.0.5/hook" }),
            "url",
        ),
        (json!({ "type": "email", "address": "a@example.com" }), "name"),
    ] {
        app.post("/channels")
            .acting_as(&user)
            .json(body)
            .await
            .assert_invalid(&[field]);
    }

    assert_eq!(NotificationChannel::query().count().await?, 0);

    Ok(())
}

fn private_app() -> Application {
    app::testing::configure()
        .with_env("MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS", "true")
        .create()
}

#[laravel::test(app = private_app)]
async fn a_private_network_needs_the_opt_in(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, _) = workspace(Role::Owner).await?;

    app.post("/channels")
        .acting_as(&user)
        .json(json!({ "type": "webhook", "name": "W", "url": "http://10.0.0.5/hook" }))
        .await
        .assert_redirect()
        .assert_valid(&["url"]);

    Ok(())
}

#[laravel::test]
async fn a_member_reads_the_channels_but_cannot_change_them(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, organization) = workspace(Role::Member).await?;
    let saved = channel(
        &organization,
        "webhook",
        "Hook",
        json!({ "url": "https://hooks.example.com/x", "secret": "whsec_1" }),
    )
    .await?;

    app.get("/channels")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("can.manage", false)
        .equals("channels.0.editable", json!(null))
        .missing("channels.0.config");

    app.post("/channels")
        .acting_as(&user)
        .json(json!({ "type": "email", "name": "E", "address": "a@example.com" }))
        .await
        .assert_forbidden();
    app.post(format!("/channels/{}/test", saved.id))
        .acting_as(&user)
        .await
        .assert_forbidden();
    app.patch(format!("/channels/{}", saved.id))
        .acting_as(&user)
        .json(json!({ "name": "X" }))
        .await
        .assert_forbidden();
    app.delete(format!("/channels/{}", saved.id))
        .acting_as(&user)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn update_rotate_and_delete_a_channel(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, organization) = workspace(Role::Owner).await?;
    let saved = channel(
        &organization,
        "webhook",
        "Hook",
        json!({ "url": "https://hooks.example.com/a", "secret": "whsec_old" }),
    )
    .await?;

    app.patch(format!("/channels/{}", saved.id))
        .acting_as(&user)
        .json(json!({ "name": "Renamed", "url": "https://hooks.example.com/b", "is_active": false }))
        .await
        .assert_redirect()
        .assert_valid(&["name", "url"]);

    let renamed = stored(&saved).await?;
    assert_eq!(renamed.name, "Renamed");
    assert_eq!(renamed.config["url"], "https://hooks.example.com/b");
    assert_eq!(renamed.config["secret"], "whsec_old");
    assert!(!renamed.is_active);

    app.patch(format!("/channels/{}", saved.id))
        .acting_as(&user)
        .json(json!({ "name": "Renamed", "url": "https://hooks.example.com/b", "rotate_secret": true }))
        .await
        .assert_redirect();
    let rotated = stored(&saved).await?;
    assert_ne!(rotated.config["secret"], "whsec_old");
    // A save with no is_active keeps the stored value.
    assert!(!rotated.is_active);

    app.patch(format!("/channels/{}", saved.id))
        .acting_as(&user)
        .json(json!({ "name": "Renamed", "type": "slack" }))
        .await
        .assert_invalid(&["type"]);

    let other = other_organization().await?;
    let foreign = channel(&other, "email", "Theirs", json!({ "address": "x@example.com" })).await?;
    app.delete(format!("/channels/{}", foreign.id))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.patch(format!("/channels/{}", foreign.id))
        .acting_as(&user)
        .json(json!({ "name": "Mine" }))
        .await
        .assert_not_found();
    app.post(format!("/channels/{}/test", foreign.id))
        .acting_as(&user)
        .await
        .assert_not_found();

    app.delete(format!("/channels/{}", saved.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert!(saved.fresh().await?.is_none());

    Ok(())
}

#[laravel::test]
async fn the_page_props_hold_no_stored_secret(app: Application) -> laravel::Result<()> {
    for role in [Role::Owner, Role::Member] {
        let (user, _, organization) = workspace(role).await?;
        four_channels(&organization).await?;

        let response = app.get("/channels").acting_as(&user).await;
        let body = response.text();

        for secret in ["slack-token-123", "discord-token-456", "hook-token-789", SIGNING_SECRET] {
            assert!(!body.contains(secret), "The {role:?} page holds a secret.");
        }
    }

    Ok(())
}

#[laravel::test]
async fn the_edit_form_gets_a_set_flag_for_each_secret(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Admin).await?;
    four_channels(&organization).await?;

    app.get("/channels")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("channels.0.editable", json!({ "address": { "value": "alerts@example.com", "set": true } }))
        .equals("channels.1.editable", json!({ "url": { "value": null, "set": true } }))
        .equals("channels.2.editable", json!({ "url": { "value": null, "set": true } }))
        .equals(
            "channels.3.editable",
            json!({ "url": { "value": null, "set": true }, "secret": { "value": null, "set": true } }),
        )
        .equals("fields.slack.0.name", "url")
        .equals("fields.slack.0.secret", true)
        .equals(
            "fields.email",
            json!([{ "name": "address", "label": "Email address", "input": "email", "secret": false, "placeholder": "alerts@example.com" }]),
        );

    Ok(())
}

#[laravel::test]
async fn an_invalid_form_does_not_flash_a_secret_field(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, _) = workspace(Role::Owner).await?;
    let fields = senders::all_fields();
    let mut checked = Vec::new();

    for (kind, inputs) in fields.as_object().expect("the fields of each type") {
        for input in inputs.as_array().expect("the inputs of a type") {
            if input["secret"] != true {
                continue;
            }

            let field = input["name"].as_str().expect("the name of the input");
            let secret = secret_value(kind, field);
            // The empty name fails, so the form redirects back with its old input.
            let response = app
                .post("/channels")
                .acting_as(&user)
                .from("/channels")
                .form([("type", kind.as_str()), ("name", ""), (field, secret)])
                .await;

            response
                .assert_invalid(&["name"])
                .assert_session_has_input("type", kind);
            assert_secret_not_flashed(&response, field, secret);
            checked.push(format!("{kind}.{field}"));
        }
    }

    assert_eq!(
        checked,
        [
            "slack.url",
            "teams.url",
            "google_chat.url",
            "discord.url",
            "telegram.bot_token",
            "pagerduty.routing_key",
            "webhook.url"
        ]
    );

    Ok(())
}

#[laravel::test]
async fn an_invalid_update_does_not_flash_the_new_url(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, organization) = workspace(Role::Owner).await?;
    let channels = four_channels(&organization).await?;

    for (saved, url) in channels[1..].iter().zip([SLACK_URL, DISCORD_URL, WEBHOOK_URL]) {
        let response = app
            .patch(format!("/channels/{}", saved.id))
            .acting_as(&user)
            .from("/channels")
            .form([("name", ""), ("url", url)])
            .await;

        response.assert_invalid(&["name"]);
        assert_secret_not_flashed(&response, "url", url);
    }

    Ok(())
}

/// A valid value for each secret input, so only the empty name fails.
fn secret_value(kind: &str, field: &str) -> &'static str {
    match (kind, field) {
        ("slack", "url") => SLACK_URL,
        ("teams", "url") => TEAMS_URL,
        ("google_chat", "url") => GOOGLE_CHAT_URL,
        ("discord", "url") => DISCORD_URL,
        ("webhook", "url") => WEBHOOK_URL,
        ("telegram", "bot_token") => "123456789:telegram-secret-token-ABCDEFGHIJKLMNOP",
        _ => "secret-value-of-a-new-input",
    }
}

#[laravel::test]
async fn the_target_hides_the_last_path_segment(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Member).await?;
    channel(
        &organization,
        "slack",
        "Short slack",
        json!({ "url": "https://hooks.slack.com/services/T0/B0/short-id-token" }),
    )
    .await?;
    channel(
        &organization,
        "discord",
        "Short discord",
        json!({ "url": "https://discord.com/api/webhooks/1/short-id-token" }),
    )
    .await?;
    channel(
        &organization,
        "webhook",
        "Short webhook",
        json!({ "url": "https://hooks.example.com:8443/a/short-id-token/?token=query-token" }),
    )
    .await?;
    four_channels(&organization).await?;

    let response = app.get("/channels").acting_as(&user).await;
    response
        .assert_inertia()
        .equals("channels.0.target", "alerts@example.com")
        .equals("channels.1.target", "https://hooks.slack.com/…")
        .equals("channels.2.target", "https://discord.com/…")
        .equals("channels.3.target", "https://hooks.example.com/…")
        .equals("channels.4.target", "https://discord.com/…")
        .equals("channels.5.target", "https://hooks.slack.com/…")
        .equals("channels.6.target", "https://hooks.example.com:8443/…");

    let body = response.text();
    assert!(!body.contains("short"));
    assert!(!body.contains("T01ABCDEFGH"));
    assert!(!body.contains("query-token"));

    Ok(())
}

#[laravel::test]
async fn an_empty_url_on_update_keeps_the_stored_url(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, organization) = workspace(Role::Owner).await?;
    let channels = four_channels(&organization).await?;

    app.patch(format!("/channels/{}", channels[1].id))
        .acting_as(&user)
        .json(json!({ "name": "Renamed", "url": "" }))
        .await
        .assert_redirect()
        .assert_valid(&["url"]);
    app.patch(format!("/channels/{}", channels[3].id))
        .acting_as(&user)
        .json(json!({ "name": "Renamed" }))
        .await
        .assert_redirect()
        .assert_valid(&["url"]);

    assert_eq!(*stored(&channels[1]).await?.config, json!({ "url": SLACK_URL }));
    assert_eq!(
        *stored(&channels[3]).await?.config,
        json!({ "url": WEBHOOK_URL, "secret": SIGNING_SECRET })
    );

    Ok(())
}

#[laravel::test]
async fn a_new_signing_secret_shows_one_time_in_the_flash(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, organization) = workspace(Role::Owner).await?;

    let created = app
        .post("/channels")
        .acting_as(&user)
        .json(json!({ "type": "webhook", "name": "Hook", "url": "https://hooks.example.com/a" }))
        .await;
    let webhook = NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization.id))
        .first()
        .await?
        .unwrap();
    let secret = webhook.config["secret"].clone();

    assert_eq!(flash(&created)["channel_secret"], secret);
    assert_eq!(
        flash(&created)["toast"],
        json!({ "type": "success", "message": "Channel added. It gets the alerts of all projects." })
    );

    let kept = app
        .patch(format!("/channels/{}", webhook.id))
        .acting_as(&user)
        .json(json!({ "name": "Hook" }))
        .await;
    assert_eq!(flash(&kept).get("channel_secret"), None);
    assert_eq!(flash(&kept)["toast"]["message"], "Channel saved.");

    let rotated = app
        .patch(format!("/channels/{}", webhook.id))
        .acting_as(&user)
        .json(json!({ "name": "Hook", "rotate_secret": true }))
        .await;
    assert_eq!(
        flash(&rotated)["channel_secret"],
        stored(&webhook).await?.config["secret"]
    );
    assert_ne!(flash(&rotated)["channel_secret"], secret);

    // An email channel has no secret, so its save flashes none.
    let email = app
        .post("/channels")
        .acting_as(&user)
        .json(json!({ "type": "email", "name": "Mail", "address": "a@example.com" }))
        .await;
    assert_eq!(flash(&email).get("channel_secret"), None);

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn the_test_button_sends_each_type(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let mail = mail::fake();
    let (user, _, organization) = workspace(Role::Owner).await?;
    let channels = [
        channel(
            &organization,
            "email",
            "Mail",
            json!({ "address": "alerts@example.com" }),
        )
        .await?,
        channel(
            &organization,
            "slack",
            "Slack",
            json!({ "url": "https://hooks.slack.com/services/x" }),
        )
        .await?,
        channel(
            &organization,
            "discord",
            "Discord",
            json!({ "url": "https://discord.com/api/webhooks/1/x" }),
        )
        .await?,
        channel(
            &organization,
            "webhook",
            "Hook",
            json!({ "url": "https://hooks.example.com/r", "secret": "whsec_test" }),
        )
        .await?,
    ];

    for saved in &channels {
        let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;
        response.assert_redirect();
        assert_eq!(flash(&response)["toast"]["type"], "success", "{}", saved.name);
    }

    mail.assert_sent_where::<AlertMail>(|sent| {
        sent.has_to("alerts@example.com") && sent.subject().starts_with("Test notification")
    });

    let sent = http.sent();
    assert_eq!(sent.len(), 3);

    let slack: Value = serde_json::from_str(&sent[0].body).unwrap();
    assert_eq!(sent[0].url.as_str(), "https://hooks.slack.com/services/x");
    assert!(slack["text"].as_str().unwrap().contains("Test notification"));

    let discord: Value = serde_json::from_str(&sent[1].body).unwrap();
    assert_eq!(discord["content"], "Test notification from Mothtrap");

    let hook = &sent[2];
    assert_eq!(hook.header("X-Mothtrap-Event"), Some("test"));
    // A receiver of v0.4.0 reads the old headers. They have the same values until v1.0.0.
    assert_eq!(hook.header("X-Rustybar-Event"), Some("test"));
    assert_eq!(hook.header("X-Rustybar-Signature"), hook.header("X-Mothtrap-Signature"));
    assert!(app::alerts::signature::verify(
        hook.header("X-Mothtrap-Signature").unwrap(),
        hook.header("X-Mothtrap-Timestamp").unwrap(),
        &hook.body,
        "whsec_test"
    ));

    Ok(())
}

#[laravel::test]
async fn an_email_test_with_the_log_mailer_says_logged_not_sent(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Admin).await?;
    let saved = channel(
        &organization,
        "email",
        "On call",
        json!({ "address": "alerts@example.com" }),
    )
    .await?;

    let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

    assert_eq!(
        flash(&response)["toast"],
        json!({ "type": "warning", "message": "Test email logged, not sent. Set MAIL_MAILER to a mailer that sends email." })
    );

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn an_email_test_with_a_real_mailer_says_queued(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let (user, _, organization) = workspace(Role::Admin).await?;
    let saved = channel(
        &organization,
        "email",
        "On call",
        json!({ "address": "alerts@example.com" }),
    )
    .await?;

    let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

    assert_eq!(
        flash(&response)["toast"],
        json!({ "type": "success", "message": "Test email queued. The mail server accepted it for On call." })
    );

    Ok(())
}

#[laravel::test]
async fn a_webhook_test_says_delivered(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, organization) = workspace(Role::Admin).await?;
    let saved = channel(
        &organization,
        "slack",
        "On call",
        json!({ "url": "https://hooks.slack.com/services/T0/B0/remote-secret-7f3a" }),
    )
    .await?;

    let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

    assert_eq!(
        flash(&response)["toast"],
        json!({ "type": "success", "message": "Test notification delivered to On call." })
    );

    Ok(())
}

#[laravel::test]
async fn a_failed_test_shows_a_fixed_sentence_and_the_status(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let (user, _, organization) = workspace(Role::Admin).await?;

    for (kind, url, status, message) in [
        (
            "slack",
            "https://hooks.slack.com/services/T0/B0/x",
            404,
            "Slack returned HTTP 404. Check the webhook URL.",
        ),
        (
            "slack",
            "https://hooks.slack.com/services/T0/B0/x",
            429,
            "Slack returned HTTP 429. It limits the rate of messages. Try again in a minute.",
        ),
        (
            "discord",
            "https://discord.com/api/webhooks/1/x",
            404,
            "Discord returned HTTP 404. Check the webhook URL.",
        ),
        (
            "discord",
            "https://discord.com/api/webhooks/1/x",
            429,
            "Discord returned HTTP 429. It limits the rate of messages. Try again in a minute.",
        ),
        (
            "webhook",
            "https://hooks.example.com/r",
            503,
            "The webhook returned HTTP 503. The destination has a problem. Try again later.",
        ),
    ] {
        http.answer(FakeAnswer::Status(
            status,
            "{\"error\":\"remote-secret-7f3a\"}".to_owned(),
        ));
        let saved = channel(
            &organization,
            kind,
            "On call",
            json!({ "url": url, "secret": "whsec_test" }),
        )
        .await?;

        let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

        assert_eq!(
            flash(&response)["toast"],
            json!({ "type": "error", "message": message })
        );
        let failed = stored(&saved).await?;
        assert_eq!(failed.last_error.as_deref(), Some(message));
        assert!(failed.last_error_at.is_some());
    }

    Ok(())
}

#[laravel::test]
async fn a_timeout_does_not_show_the_url_or_the_exception(app: Application) -> laravel::Result<()> {
    fake_http(&app).answer(FakeAnswer::ConnectionError);
    let (user, _, organization) = workspace(Role::Admin).await?;

    for (kind, url, label) in [
        (
            "slack",
            "https://hooks.slack.com/services/T0/B0/remote-secret-7f3a",
            "Slack",
        ),
        (
            "discord",
            "https://discord.com/api/webhooks/1/remote-secret-7f3a",
            "Discord",
        ),
    ] {
        let saved = channel(&organization, kind, "On call", json!({ "url": url })).await?;
        let message = format!(
            "{label} did not answer in 10 seconds, or Mothtrap could not connect to it. Check the URL, then try again."
        );

        let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

        assert_eq!(
            flash(&response)["toast"],
            json!({ "type": "error", "message": message })
        );
        assert_eq!(stored(&saved).await?.last_error.as_deref(), Some(message.as_str()));
    }

    Ok(())
}

#[laravel::test]
async fn a_success_clears_the_last_error(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let (user, _, organization) = workspace(Role::Admin).await?;
    let saved = channel(
        &organization,
        "slack",
        "On call",
        json!({ "url": "https://hooks.slack.com/services/x" }),
    )
    .await?;

    http.answer(FakeAnswer::Status(500, String::new()));
    app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;
    assert!(stored(&saved).await?.last_error.is_some());

    http.answer(FakeAnswer::Status(200, String::new()));
    app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;
    let cleared = stored(&saved).await?;
    assert_eq!(cleared.last_error, None);
    assert_eq!(cleared.last_error_at, None);

    app.get("/channels")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("channels.0.last_error", json!(null))
        .equals("channels.0.rules_count", 0);

    Ok(())
}

#[laravel::test]
async fn the_pages_share_the_mail_health(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;

    app.get("/channels")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("mail_health", "Email is not set up, so email alerts are not sent.");

    Ok(())
}

#[laravel::test(app = mail_app)]
async fn a_mailer_that_sends_has_no_mail_health_warning(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;

    app.get("/channels")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("mail_health", json!(null));

    Ok(())
}

fn base64_decode(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits = 0_u32;
    let mut count = 0;
    let mut bytes = Vec::new();

    for byte in text.bytes().filter(|byte| *byte != b'=') {
        let value = ALPHABET.iter().position(|letter| *letter == byte).unwrap() as u32;
        bits = (bits << 6) | value;
        count += 6;

        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }

    bytes
}

fn database_cache_app() -> Application {
    app::testing::configure().with_env("CACHE_STORE", "database").create()
}

/// The route allows 10 tests in one minute, as `throttle:10,1` in the PHP app. The e2e spec
/// `channel-test.spec.ts` checks the toast of the 429. The image uses the database cache.
#[laravel::test(app = database_cache_app)]
async fn the_eleventh_test_in_one_minute_gets_429(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Admin).await?;
    let saved = channel(
        &organization,
        "email",
        "On call",
        json!({ "address": "alerts@example.com" }),
    )
    .await?;

    for _ in 0..10 {
        let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;
        assert_ne!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    }

    app.post(format!("/channels/{}/test", saved.id))
        .acting_as(&user)
        .await
        .assert_status(429);

    Ok(())
}
