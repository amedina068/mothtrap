//! A sender that posts to a URL must pass the SSRF check. The only path to the network is
//! `alerts::webhook_http`, which `senders::url::send_body` calls after the check. A port of
//! `tests/Unit/Alerts/UrlSenderArchitectureTest.php`.

use std::fs;
use std::path::Path;

use app::alerts::senders::{self, ChannelType};

fn source(path: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).expect("the source file exists")
}

#[laravel::test]
fn only_the_webhook_client_makes_http_requests() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    let mut folders = vec![folder];

    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();

            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }

    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        let name = file.to_string_lossy();
        // The ingest health check calls the URL of the operator config, never a URL of a user.
        let allowed = name.ends_with("alerts/webhook_http.rs") || name.ends_with("services/ingest_health.rs");

        for pattern in [
            "reqwest::Client",
            "client::post(",
            "client::get(",
            "TcpStream",
            "hyper::",
        ] {
            assert!(
                allowed || !text.contains(pattern),
                "{name} uses {pattern}: send through alerts::webhook_http"
            );
        }
    }
}

#[laravel::test]
fn the_url_send_checks_the_url_before_it_connects() {
    let url_sender = source("src/alerts/senders/url.rs");
    let check = url_sender
        .find("webhook_url::inspect(")
        .expect("the send checks the URL");
    let post = url_sender.find("http.post_with_answer(").expect("the send posts");

    assert!(check < post);
    assert_eq!(url_sender.matches("http.post").count(), 1, "url.rs posts in one place");

    for file in [
        "slack.rs",
        "teams.rs",
        "google_chat.rs",
        "discord.rs",
        "telegram.rs",
        "pagerduty.rs",
        "webhook.rs",
        "email.rs",
    ] {
        let text = source(&format!("src/alerts/senders/{file}"));

        assert!(!text.contains("WebhookHttp"), "{file} must send through senders::url");
        assert!(!text.contains("reqwest"), "{file} must not make its own HTTP client");
    }

    // The hosts of Telegram and PagerDuty are fixed, but the send still checks them and pins the
    // connection.
    for file in ["telegram.rs", "pagerduty.rs"] {
        assert!(source(&format!("src/alerts/senders/{file}")).contains("url::post_checked("));
    }
}

#[laravel::test]
fn each_type_with_a_url_field_sends_through_the_checked_path() {
    for kind in ChannelType::ALL {
        let fields = kind.fields();
        let has_url = fields.as_array().unwrap().iter().any(|field| field["input"] == "url");

        assert_eq!(has_url, kind.uses_url(), "{}", kind.as_str());
    }

    assert_eq!(
        senders::types(),
        [
            "email",
            "slack",
            "teams",
            "google_chat",
            "discord",
            "telegram",
            "pagerduty",
            "webhook"
        ]
    );
}
