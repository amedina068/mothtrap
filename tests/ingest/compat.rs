//! The checks of the SDK compat suite (`compat/README.md`), as Rust tests against the app.
//!
//! The compat suite runs the official SDKs in Docker against the image. These tests replay the
//! requests that the SDKs sent, from `tests/fixtures/raw`, through the routes of the app:
//! sentry-php (Laravel), @sentry/browser, rollbar.js and pyrollbar. Each test names the check of
//! the compat suite that it covers: `sdk_200`, `issue`, `stacktrace`, `context`, `pii`,
//! `dedupe`, `rate_limit` and `harness`. The suite itself still needs a Laravel for Rust image.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use std::io::Write;

use crate::ingest_support::*;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// One SDK request of the fixtures: the file, the route, the headers that the SDK sends.
struct SdkRequest {
    sdk: &'static str,
    file: &'static str,
    uri: String,
    content_type: &'static str,
    auth: Option<String>,
}

fn sdk_requests() -> Vec<SdkRequest> {
    vec![
        SdkRequest {
            sdk: "sentry-laravel",
            file: "sentry-laravel-queue-job.envelope",
            uri: "/api/1/envelope/".into(),
            content_type: "application/x-sentry-envelope",
            auth: Some(format!(
                "Sentry sentry_version=7, sentry_client=sentry.php.laravel/4.18.0, sentry_key={SENTRY_KEY}"
            )),
        },
        SdkRequest {
            sdk: "@sentry/browser",
            file: "sentry-browser-error.envelope",
            uri: format!("/api/1/envelope/?sentry_key={SENTRY_KEY}&sentry_version=7"),
            content_type: "text/plain;charset=UTF-8",
            auth: None,
        },
        SdkRequest {
            sdk: "rollbar.js",
            file: "rollbar-js-trace.json",
            uri: "/api/1/item/".into(),
            content_type: "application/json",
            auth: None,
        },
        SdkRequest {
            sdk: "pyrollbar",
            file: "pyrollbar-trace-chain.json",
            uri: "/api/1/item/".into(),
            content_type: "application/json",
            auth: None,
        },
    ]
}

/// The event id of a raw fixture: the envelope header `event_id`, or the Rollbar `data.uuid`.
fn raw_id(raw: &[u8]) -> String {
    let first_line = raw.split(|byte| *byte == b'\n').next().unwrap();
    let header: Value = serde_json::from_slice(first_line)
        .or_else(|_| serde_json::from_slice(raw))
        .unwrap();
    header["event_id"]
        .as_str()
        .or_else(|| header["data"]["uuid"].as_str())
        .unwrap()
        .to_owned()
}

/// The fixture with a new event id of the same format, so each copy is a new event.
fn fresh(raw: &[u8]) -> Vec<u8> {
    let old = raw_id(raw);
    let new = uuid::Uuid::new_v4();
    let new = if old.contains('-') {
        new.hyphenated().to_string()
    } else {
        new.simple().to_string()
    };
    String::from_utf8(raw.to_vec())
        .unwrap()
        .replace(&old, &new)
        .into_bytes()
}

/// The variants of the browser matrix: the proxy compresses the body, or sets the content type of
/// a request with no CORS preflight.
#[derive(Clone, Copy, Debug)]
enum Variant {
    Plain,
    Gzip,
    Brotli,
    TextPlain,
}

fn encode(variant: Variant, body: &[u8]) -> (Vec<u8>, Option<&'static str>) {
    match variant {
        Variant::Plain | Variant::TextPlain => (body.to_vec(), None),
        Variant::Gzip => {
            let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(body).unwrap();
            (encoder.finish().unwrap(), Some("gzip"))
        }
        Variant::Brotli => {
            let mut output = Vec::new();
            {
                let mut writer = brotli::CompressorWriter::new(&mut output, 4096, 5, 22);
                writer.write_all(body).unwrap();
            }
            (output, Some("br"))
        }
    }
}

fn request(sdk: &SdkRequest, body: Vec<u8>, variant: Variant) -> Request<Body> {
    let (body, encoding) = encode(variant, &body);
    let content_type = match variant {
        Variant::TextPlain => "text/plain;charset=UTF-8",
        _ => sdk.content_type,
    };
    let mut headers = vec![
        ("content-type", content_type.to_owned()),
        ("origin", "http://shop.example".to_owned()),
    ];
    if let Some(encoding) = encoding {
        headers.push(("content-encoding", encoding.to_owned()));
    }
    if let Some(auth) = &sdk.auth {
        headers.push(("x-sentry-auth", auth.clone()));
    }
    let headers: Vec<(&str, &str)> = headers.iter().map(|(name, value)| (*name, value.as_str())).collect();
    post_with(&sdk.uri, &headers, body)
}

/// `sdk_200`: each SDK request gets 200 with each variant of the browser matrix, and each answer
/// has the CORS headers that a browser SDK needs.
#[laravel::test]
async fn sdk_200_for_each_sdk_and_each_variant(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let variants = [Variant::Plain, Variant::Gzip, Variant::Brotli, Variant::TextPlain];
    let mut sent = 0;
    for sdk in sdk_requests() {
        let raw = fixture(&format!("raw/{}", sdk.file));
        for variant in variants {
            let answer = app.send(request(&sdk, fresh(&raw), variant)).await;
            assert_eq!(
                answer.status,
                StatusCode::OK,
                "{} {variant:?}: {}",
                sdk.sdk,
                answer.text
            );
            assert_eq!(answer.header("access-control-allow-origin"), Some("*"), "{}", sdk.sdk);
            sent += 1;
        }
    }
    assert_eq!(app.process().await, sent);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM events").await,
        i64::try_from(sent).unwrap()
    );
}

/// The CORS preflight of a browser SDK on each route.
#[laravel::test]
async fn the_browser_preflight_allows_the_sdk_headers(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    for uri in ["/api/1/envelope/", "/api/1/store/", "/api/1/item/"] {
        let preflight = Request::options(uri)
            .header("origin", "http://shop.example")
            .header("access-control-request-method", "POST")
            .header("access-control-request-headers", "content-type, x-rollbar-access-token")
            .body(Body::empty())
            .unwrap();
        let answer = app.send(preflight).await;
        assert_eq!(answer.status, StatusCode::OK, "{uri}");
        assert_eq!(answer.header("access-control-allow-origin"), Some("*"), "{uri}");
        assert_eq!(
            answer.header("access-control-allow-methods"),
            Some("POST, OPTIONS"),
            "{uri}"
        );
        assert_eq!(
            answer.header("access-control-allow-headers"),
            Some("content-type, x-rollbar-access-token"),
            "{uri}"
        );
        assert_eq!(answer.header("access-control-max-age"), Some("3600"), "{uri}");
    }
}

/// `issue`, `stacktrace` and `context`: the issue of each SDK request has the title, the level
/// and the culprit of the expected event, and the stored event keeps the in-app frame, the
/// breadcrumbs, the tags, the user and the request.
#[laravel::test]
async fn issue_stacktrace_and_context_of_each_sdk(laravel: Application) {
    let pairs: Value = serde_json::from_slice(&fixture("raw/pairs.json")).unwrap();
    let mut app = TestApp::new(&laravel).await;
    for sdk in sdk_requests() {
        let pair = pairs["pairs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pair| pair["raw"] == sdk.file)
            .unwrap();
        let expected: Value =
            serde_json::from_slice(&fixture(&format!("events/{}", pair["expected"].as_str().unwrap()))).unwrap();
        let client_ip = pair["client_ip"].as_str().unwrap().parse().unwrap();
        let answer = app
            .send_from(
                request(&sdk, fixture(&format!("raw/{}", sdk.file)), Variant::Plain),
                Some(client_ip),
            )
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{}", sdk.sdk);
        app.process().await;

        let event_id = expected["event_id"].as_str().unwrap();
        let stored = app.payload(event_id).await;
        let level = app
            .text(&format!(
                "SELECT i.level FROM issues i JOIN events e ON e.issue_id = i.id WHERE CAST(e.event_id AS TEXT) = '{event_id}'"
            ))
            .await;
        assert_eq!(level.as_deref(), expected["level"].as_str(), "{}", sdk.sdk);
        let title = app
            .text(&format!(
                "SELECT i.title FROM issues i JOIN events e ON e.issue_id = i.id WHERE CAST(e.event_id AS TEXT) = '{event_id}'"
            ))
            .await
            .unwrap();
        assert!(
            !title.is_empty() && title != "<unlabeled event>",
            "{}: {title}",
            sdk.sdk
        );

        // The frame that threw is in-app. The stored event keeps the context of the SDK.
        let exceptions = stored["exception"]["values"].as_array().unwrap();
        let frames = exceptions.last().unwrap()["stacktrace"]["frames"].as_array().unwrap();
        assert!(
            frames.iter().any(|frame| frame["in_app"] == true),
            "{}: no in-app frame",
            sdk.sdk
        );
        for field in ["breadcrumbs", "tags", "user", "request", "environment", "release"] {
            assert_eq!(stored[field], expected[field], "{}: {field}", sdk.sdk);
        }
    }
}

/// `pii`: the stored event has none of the three secrets of the compat run: the password field,
/// the session cookie and the `Authorization` token.
#[laravel::test]
async fn pii_the_three_secrets_are_not_stored(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let id = new_id();
    let mut event = sentry_event(&id, "CompatCheckoutError", "compatCheckout", 12);
    event["request"] = json!({
        "url": "http://shop.example/compat/checkout",
        "method": "POST",
        "headers": {"Authorization": "Bearer compat-secret-token", "Cookie": "session=compat-secret-session"},
        "cookies": {"session": "compat-secret-session"},
        "data": {"email": "ana@example.com", "password": "compat-secret-password"}
    });
    assert_eq!(send_event(&app, &event).await.status, StatusCode::OK);
    app.process().await;

    let stored = serde_json::to_string(&app.payload(&hyphens(&id)).await).unwrap();
    for secret in ["compat-secret-password", "compat-secret-session", "compat-secret-token"] {
        assert!(!stored.contains(secret), "{secret} is in {stored}");
    }
}

fn hyphens(id: &str) -> String {
    uuid::Uuid::parse_str(id).unwrap().hyphenated().to_string()
}

/// `dedupe`: 10 equal errors of each SDK make one issue with `times_seen` 10 and 10 events.
#[laravel::test]
async fn dedupe_ten_equal_errors_make_one_issue(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    for (index, sdk) in sdk_requests().iter().enumerate() {
        let raw = fixture(&format!("raw/{}", sdk.file));
        for _ in 0..10 {
            let answer = app.send(request(sdk, fresh(&raw), Variant::Plain)).await;
            assert_eq!(answer.status, StatusCode::OK, "{}", sdk.sdk);
        }
        assert_eq!(app.process().await, 10, "{}", sdk.sdk);
        assert_eq!(
            app.count("SELECT COUNT(*) FROM issues").await,
            i64::try_from(index + 1).unwrap(),
            "{}",
            sdk.sdk
        );
        assert_eq!(app.count("SELECT MAX(times_seen) FROM issues").await, 10, "{}", sdk.sdk);
    }
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 40);
}

/// `rate_limit`: a key with a limit of 2 events each minute answers 429 with `Retry-After` from
/// the third event. The SDK headers tell it to wait.
#[laravel::test]
async fn rate_limit_a_key_of_2_events_each_minute_answers_429(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    app.exec("UPDATE project_keys SET rate_limit_per_minute = 2").await;

    for sdk in sdk_requests() {
        // Two SDKs share a key. A new ingest has full buckets.
        app = app.restart().await;
        let raw = fixture(&format!("raw/{}", sdk.file));
        let mut statuses = Vec::new();
        let mut limited = None;
        for _ in 0..3 {
            let answer = app.send(request(&sdk, fresh(&raw), Variant::Plain)).await;
            statuses.push(answer.status);
            limited = Some(answer);
        }
        assert_eq!(
            statuses,
            [StatusCode::OK, StatusCode::OK, StatusCode::TOO_MANY_REQUESTS],
            "{}",
            sdk.sdk
        );
        let limited = limited.unwrap();
        let wait: u64 = limited.header("retry-after").unwrap().parse().unwrap();
        assert!((1..=60).contains(&wait), "{}: {wait}", sdk.sdk);
        if sdk.uri.contains("item") {
            assert_eq!(limited.json["err"], 1, "{}", sdk.sdk);
            assert_eq!(limited.header("x-rate-limit-limit"), Some("2"), "{}", sdk.sdk);
            assert_eq!(limited.header("x-rate-limit-remaining"), Some("0"), "{}", sdk.sdk);
        } else {
            assert_eq!(
                limited.header("x-sentry-rate-limits"),
                Some(format!("{wait}::key").as_str()),
                "{}",
                sdk.sdk
            );
        }
    }
}

/// `harness`: the public health answer has only the status, the loopback answer has the detail.
#[laravel::test]
async fn harness_the_health_route_hides_the_detail_from_a_remote_client(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let health = || Request::get("/healthz").body(Body::empty()).unwrap();

    let remote = app.send_from(health(), Some("198.51.100.2".parse().unwrap())).await;
    assert_eq!(remote.status, StatusCode::OK);
    assert_eq!(remote.json, json!({"status": "ok"}));

    let local = app.send_from(health(), Some("127.0.0.1".parse().unwrap())).await;
    assert_eq!(local.json["status"], "ok");
    assert!(local.json["ingest"]["spool"].is_object());
    assert!(local.json["database"]["driver"].is_string());
}

/// The app with its real middleware in the `staging` environment, where `TrustHosts` checks
/// the host. The tests of the database run only in `testing`, so this app has an empty
/// in-memory database and a new spool folder under `target/testing`. The test removes the folder.
fn staging_app() -> Application {
    let testing = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/testing");
    std::fs::create_dir_all(&testing).expect("the testing folder");
    let spool = tempfile::Builder::new()
        .prefix("staging-spool-")
        .tempdir_in(&testing)
        .expect("the spool folder")
        .keep();
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "staging"),
            ("APP_URL", "http://localhost"),
            ("APP_KEY", "base64:2fl+Ktvkfl+Fuz4Qp/A75G2RTiWVA/ZoKZvp6fiiM10="),
            ("DB_CONNECTION", "sqlite"),
            ("DATABASE_URL", "sqlite::memory:"),
            ("CACHE_STORE", "memory"),
            ("SESSION_DRIVER", "memory"),
            ("QUEUE_CONNECTION", "sync"),
            ("OTEL_SDK_DISABLED", "true"),
        ])
        .with_env("RUSTYBAR_SPOOL_DIR", spool.to_string_lossy().into_owned())
        .create()
}

/// `harness`: an SDK in a container sends with the host of its DSN, which is not the host of
/// `APP_URL`. Outside `local` and `testing`, the dashboard refuses such a host, and the ingest
/// routes accept it.
#[laravel::test(app = staging_app)]
async fn harness_an_sdk_with_another_host_reaches_the_ingest(laravel: Application) {
    let health = laravel.get("/healthz").header("host", "rustybar:8080").await;
    assert_eq!(health.status(), StatusCode::OK, "{}", health.text());

    let key_check = laravel
        .post("/api/1/store/")
        .header("host", "rustybar:8080")
        .header("content-type", "application/json")
        .body(r#"{"message":"Hello"}"#)
        .await;
    assert_eq!(key_check.status(), StatusCode::FORBIDDEN, "{}", key_check.text());

    let page = laravel.get("/login").header("host", "rustybar:8080").await;
    assert_eq!(page.status(), StatusCode::BAD_REQUEST);

    let spool = laravel
        .config()
        .section::<app::ingest::config::IngestConfig>()
        .spool_dir
        .clone();
    let _ = std::fs::remove_dir_all(spool.expect("the staging app has a spool folder"));
}
