//! The SSRF checks of the Slack, Discord and webhook channels: both address families, the
//! private networks, the pinned connection and the error text. A port of
//! `tests/Feature/Alerts/WebhookUrlSecurityTest.php`.

use crate::alerts_support::{channel, fake_http, workspace};
use app::alerts::deliver::deliver;
use app::alerts::message::AlertMessage;
use app::alerts::senders::ChannelType;
use app::alerts::webhook_http::FakeAnswer;
use app::alerts::webhook_url::{self, is_blocked_text};
use app::models::Role;
use laravel::testing::prelude::*;
use serde_json::json;

const BLOCKED: &[&str] = &[
    "127.0.0.1",
    "127.1.2.3",
    "0.0.0.0",
    "0.1.2.3",
    "169.254.169.254",
    "10.0.0.5",
    "172.20.1.1",
    "192.168.1.10",
    "100.100.100.200",
    "192.0.0.192",
    "224.0.0.1",
    "255.255.255.255",
    "::1",
    "::",
    "fe80::1",
    "fc00::1",
    "fd00:ec2::254",
    "ff02::1",
    "::ffff:127.0.0.1",
    "::ffff:7f00:1",
    "64:ff9b::a9fe:a9fe",
    "64:ff9b:1::a9fe:a9fe",
    "64:ff9b:1:a9fe:a9:fe00::",
    "64:ff9b:1::7f00:1",
    "2002:a00:1::1",
];

fn app_with_private_webhooks() -> Application {
    app::testing::configure()
        .with_env("RUSTYBAR_ALLOW_PRIVATE_WEBHOOKS", "true")
        .create()
}

async fn error(kind: ChannelType, url: &str) -> Option<String> {
    webhook_url::error(kind, url)
        .await
        .expect("the check runs")
        .map(webhook_url::Refused::into_message)
}

#[laravel::test]
async fn a_host_that_resolves_to_a_blocked_address_is_refused(app: Application) {
    let http = fake_http(&app);

    for ip in BLOCKED {
        http.dns("evil.example.com", &[ip]);

        assert!(
            error(ChannelType::Webhook, "https://evil.example.com/hook")
                .await
                .is_some(),
            "{ip}"
        );
    }
}

#[laravel::test]
async fn a_blocked_ip_literal_is_refused(app: Application) {
    fake_http(&app);

    for ip in BLOCKED {
        let host = if ip.contains(':') {
            format!("[{ip}]")
        } else {
            (*ip).to_owned()
        };

        assert!(
            error(ChannelType::Webhook, &format!("http://{host}/hook"))
                .await
                .is_some(),
            "{ip}"
        );
    }
}

#[laravel::test]
async fn an_ipv4_literal_in_another_form_is_read_as_the_address(app: Application) {
    fake_http(&app);

    // The WHATWG parser of the HTTP client reads these hosts as 127.0.0.1, so the check does too.
    for url in ["http://2130706433/hook", "http://0x7f.1/hook", "http://127.1/hook"] {
        assert!(error(ChannelType::Webhook, url).await.is_some(), "{url}");
    }
}

#[laravel::test]
async fn a_host_with_only_an_aaaa_record_is_checked(app: Application) {
    fake_http(&app).dns("v6only.example.com", &["fd00:ec2::254"]);

    assert!(
        error(ChannelType::Webhook, "https://v6only.example.com/hook")
            .await
            .is_some()
    );
}

#[laravel::test]
async fn one_blocked_record_among_public_records_blocks_the_host(app: Application) {
    fake_http(&app).dns("mixed.example.com", &["93.184.215.14", "2606:2800:220:1::1", "::1"]);

    assert!(
        error(ChannelType::Webhook, "https://mixed.example.com/hook")
            .await
            .is_some()
    );
}

#[laravel::test]
async fn a_host_with_no_address_is_refused(app: Application) {
    fake_http(&app);

    assert_eq!(
        error(ChannelType::Webhook, "https://nothing.example.com/hook")
            .await
            .as_deref(),
        Some("The host nothing.example.com has no A or AAAA record.")
    );
}

#[laravel::test]
async fn public_addresses_of_both_families_are_allowed(app: Application) {
    fake_http(&app).dns(
        "dual.example.com",
        &["93.184.215.14", "2606:2800:220:1:248:1893:25c8:1946"],
    );

    assert_eq!(error(ChannelType::Webhook, "https://dual.example.com/hook").await, None);
    assert_eq!(
        error(ChannelType::Webhook, "http://[2606:2800:220:1:248:1893:25c8:1946]/hook").await,
        None
    );
}

#[laravel::test(app = app_with_private_webhooks)]
async fn the_opt_in_allows_private_networks_but_never_loopback_or_metadata(app: Application) {
    let http = fake_http(&app);

    for ip in ["10.0.0.5", "172.20.1.1", "192.168.1.10", "100.64.0.1", "fc00::1"] {
        http.dns("internal.example.com", &[ip]);

        assert_eq!(
            error(ChannelType::Webhook, "https://internal.example.com/hook").await,
            None,
            "{ip}"
        );
    }

    for ip in [
        "127.0.0.1",
        "::1",
        "169.254.169.254",
        "fd00:ec2::254",
        "100.100.100.200",
        "0.0.0.0",
        "fe80::1",
        "224.0.0.1",
    ] {
        http.dns("internal.example.com", &[ip]);

        assert_eq!(
            error(ChannelType::Webhook, "https://internal.example.com/hook")
                .await
                .as_deref(),
            Some("The URL must not point to a loopback, link-local, multicast or metadata address."),
            "{ip}"
        );
    }
}

#[laravel::test]
async fn slack_and_discord_urls_get_the_same_address_check(app: Application) {
    let http = fake_http(&app);

    assert_eq!(
        error(ChannelType::Slack, "https://hooks.slack.com/services/T0/B0/x").await,
        None
    );
    assert_eq!(
        error(ChannelType::Discord, "https://discord.com/api/webhooks/1/abc").await,
        None
    );

    http.dns("hooks.slack.com", &["10.0.0.1"]).dns("discord.com", &["::1"]);

    assert!(
        error(ChannelType::Slack, "https://hooks.slack.com/services/T0/B0/x")
            .await
            .is_some()
    );
    assert!(
        error(ChannelType::Discord, "https://discord.com/api/webhooks/1/abc")
            .await
            .is_some()
    );
}

#[laravel::test]
async fn the_prefix_and_the_scheme_are_checked(app: Application) {
    fake_http(&app);

    assert_eq!(
        error(ChannelType::Slack, "https://example.com/hook").await.as_deref(),
        Some("The URL must start with https://hooks.slack.com/.")
    );
    assert_eq!(
        error(ChannelType::Discord, "https://hooks.slack.com/x")
            .await
            .as_deref(),
        Some("The URL must start with https://discord.com/api/webhooks/.")
    );
    assert_eq!(
        error(ChannelType::Webhook, "ftp://example.com/x").await.as_deref(),
        Some("The URL must start with http:// or https://.")
    );
    assert_eq!(
        error(ChannelType::Webhook, "https://user:pass@hooks.example.com/x")
            .await
            .as_deref(),
        Some("The URL must not hold a user name or a password.")
    );
}

#[laravel::test]
fn an_address_that_does_not_parse_is_blocked() {
    assert!(is_blocked_text("not-an-ip", false));
    assert!(is_blocked_text("1.2.3.4.5", true));
}

#[laravel::test]
async fn the_channel_form_refuses_a_private_webhook_by_default(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Admin).await?;
    fake_http(&app).dns("internal.example.com", &["10.0.0.5"]);

    for url in [
        "http://10.0.0.5/hook",
        "https://internal.example.com/hook",
        "http://[::1]:8080/hook",
    ] {
        app.post("/channels")
            .acting_as(&user)
            .json(json!({ "type": "webhook", "name": "W", "url": url }))
            .await
            .assert_invalid(&["url"]);
    }

    Ok(())
}

#[laravel::test]
async fn the_connection_is_pinned_to_the_checked_address(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let (_, _, organization) = workspace(Role::Owner).await?;
    let cases = [
        (
            "webhook",
            "https://hooks.example.com/rustybar",
            "hooks.example.com:443:93.184.215.14",
        ),
        (
            "slack",
            "https://hooks.slack.com/services/T0/B0/x",
            "hooks.slack.com:443:54.230.1.1",
        ),
        (
            "discord",
            "https://discord.com/api/webhooks/1/abc",
            "discord.com:443:162.159.128.233",
        ),
    ];

    for (index, (kind, url, pin)) in cases.into_iter().enumerate() {
        let mut channel = channel(&organization, kind, kind, json!({ "url": url, "secret": "whsec_test" })).await?;
        let message = AlertMessage::test(&channel);

        deliver(&mut channel, &message).await?.expect("the send works");

        let sent = &http.sent()[index];
        assert_eq!(sent.url.as_str(), url);
        assert_eq!(
            sent.pin.as_ref().map(webhook_url::Pin::curl_resolve).as_deref(),
            Some(pin)
        );
    }

    Ok(())
}

#[laravel::test]
async fn an_ipv6_address_is_pinned_in_brackets_after_the_ipv4_address(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    http.dns("dual.example.com", &["2606:2800:220:1::1", "93.184.215.14"]);
    let (_, _, organization) = workspace(Role::Owner).await?;
    let mut channel = channel(
        &organization,
        "webhook",
        "Dual",
        json!({ "url": "http://dual.example.com:8443/x", "secret": "whsec_test" }),
    )
    .await?;
    let message = AlertMessage::test(&channel);

    deliver(&mut channel, &message).await?.expect("the send works");

    assert_eq!(
        http.sent()[0]
            .pin
            .as_ref()
            .map(webhook_url::Pin::curl_resolve)
            .as_deref(),
        Some("dual.example.com:8443:93.184.215.14,[2606:2800:220:1::1]")
    );

    Ok(())
}

#[laravel::test]
async fn a_dns_answer_that_changed_after_the_save_stops_the_send(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let (_, _, organization) = workspace(Role::Owner).await?;

    for (kind, url, host) in [
        ("webhook", "https://hooks.example.com/rustybar", "hooks.example.com"),
        ("slack", "https://hooks.slack.com/services/T0/B0/x", "hooks.slack.com"),
        ("discord", "https://discord.com/api/webhooks/1/abc", "discord.com"),
    ] {
        let mut channel = channel(&organization, kind, kind, json!({ "url": url, "secret": "whsec_test" })).await?;
        http.dns(host, &["169.254.169.254"]);
        let message = AlertMessage::test(&channel);

        assert!(deliver(&mut channel, &message).await?.is_err(), "{kind}");
        assert!(
            channel
                .last_error
                .as_deref()
                .unwrap_or_default()
                .contains("must not point to")
        );
    }

    assert!(http.sent().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_failed_send_shows_the_status_code_but_never_the_response_body(app: Application) -> laravel::Result<()> {
    fake_http(&app).answer(FakeAnswer::Status(500, "root:x:0:0:secret-internal-body".to_owned()));
    let (user, _, organization) = workspace(Role::Owner).await?;
    let channel = channel(
        &organization,
        "webhook",
        "Hook",
        json!({ "url": "https://hooks.example.com/rustybar", "secret": "whsec_test" }),
    )
    .await?;

    let response = app
        .post(format!("/channels/{}/test", channel.id))
        .acting_as(&user)
        .await;
    let flash = crate::alerts_support::flash(&response).to_string();

    assert!(flash.contains("HTTP 500"));
    assert!(!flash.contains("secret-internal-body"));

    let stored = channel.fresh().await?.unwrap().last_error.unwrap_or_default();
    assert!(stored.contains("HTTP 500"));
    assert!(!stored.contains("secret-internal-body"));

    Ok(())
}

#[laravel::test]
async fn a_connection_error_does_not_show_the_address_or_the_port(app: Application) -> laravel::Result<()> {
    fake_http(&app).answer(FakeAnswer::ConnectionError);
    let (_, _, organization) = workspace(Role::Owner).await?;
    let mut channel = channel(
        &organization,
        "webhook",
        "Hook",
        json!({ "url": "https://hooks.example.com/rustybar", "secret": "whsec_test" }),
    )
    .await?;
    let message = AlertMessage::test(&channel);

    assert!(deliver(&mut channel, &message).await?.is_err());

    let stored = channel.last_error.clone().unwrap_or_default();
    assert_eq!(
        stored,
        "The webhook did not answer in 10 seconds, or rustybar could not connect to it. Check the URL, then try again."
    );
    assert!(!stored.contains("93.184.215.14"));

    Ok(())
}
