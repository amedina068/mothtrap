//! The deprecation of the Sentry and Rollbar routes: the `Deprecation`, `Link` and `Sunset`
//! headers on each answer, and the daily log line of each legacy key.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use crate::ingest_support::*;
use axum::body::Body;
use axum::http::Request;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const DEPRECATION: &str = "@1797543900";
const LINK: &str = "<http://localhost/docs/migrate>; rel=\"deprecation\"";

fn sunset_app() -> Application {
    app::testing::configure()
        .with_env("MOTHTRAP_LEGACY_SUNSET", "2027-04-01")
        .create()
}

fn rollbar_item() -> Value {
    json!({"data": {"environment": "production", "body": {"message": {"body": "Hello"}}}})
}

fn rollbar(token: &str) -> Request<Body> {
    post_with(
        "/api/1/item/",
        &[("content-type", "application/json"), ("x-rollbar-access-token", token)],
        serde_json::to_vec(&rollbar_item()).unwrap(),
    )
}

fn sentry(path: &str, key: &str) -> Request<Body> {
    let body = if path == "envelope" {
        envelope(&json!({}), &json!({"message": "Hello"}))
    } else {
        serde_json::to_vec(&json!({"message": "Hello"})).unwrap()
    };
    let content_type = if path == "envelope" {
        "application/x-sentry-envelope"
    } else {
        "application/json"
    };
    post(&format!("/api/1/{path}/?sentry_key={key}"), content_type, body)
}

fn preflight(uri: &str) -> Request<Body> {
    Request::options(uri)
        .header("origin", "https://shop.example.com")
        .header("access-control-request-method", "POST")
        .body(Body::empty())
        .unwrap()
}

/// The legacy answers: a success, a refusal and a preflight on each route.
async fn legacy_answers(app: &TestApp) -> Vec<(String, Answer)> {
    let mut answers = Vec::new();
    for path in ["envelope", "store"] {
        answers.push((format!("{path} ok"), app.send(sentry(path, SENTRY_KEY)).await));
        answers.push((
            format!("{path} disabled key"),
            app.send(sentry(path, DISABLED_KEY)).await,
        ));
        answers.push((
            format!("{path} unknown key"),
            app.send(sentry(path, "00000000000000000000000000000000")).await,
        ));
        answers.push((
            format!("{path} preflight"),
            app.send(preflight(&format!("/api/1/{path}/"))).await,
        ));
    }
    answers.push(("item ok".to_owned(), app.send(rollbar(ROLLBAR_SERVER)).await));
    answers.push((
        "item disabled token".to_owned(),
        app.send(rollbar(ROLLBAR_DISABLED)).await,
    ));
    answers.push((
        "item bad body".to_owned(),
        app.send(post_with(
            "/api/1/item/",
            &[("x-rollbar-access-token", ROLLBAR_SERVER)],
            "{nope",
        ))
        .await,
    ));
    answers.push(("item preflight".to_owned(), app.send(preflight("/api/1/item/")).await));
    answers
}

#[laravel::test]
async fn each_legacy_answer_has_the_deprecation_headers(laravel: Application) {
    let app = TestApp::new(&laravel).await;

    let answers = legacy_answers(&app).await;
    let statuses: Vec<u16> = answers.iter().map(|(_, answer)| answer.status.as_u16()).collect();
    assert!(statuses.contains(&200), "{statuses:?}");
    assert!(statuses.iter().any(|status| *status >= 400), "{statuses:?}");

    // A browser SDK can read the headers.
    let exposed = answers[0].1.header("access-control-expose-headers").unwrap();
    for header in ["deprecation", "sunset", "link"] {
        assert!(exposed.split(", ").any(|name| name == header), "{exposed}");
    }

    for (name, answer) in &answers {
        assert_eq!(answer.header("deprecation"), Some(DEPRECATION), "{name}");
        assert_eq!(answer.header("link"), Some(LINK), "{name}");
        assert_eq!(answer.header("sunset"), None, "{name}");
    }
}

#[laravel::test]
async fn a_429_has_the_deprecation_headers(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    app.exec("UPDATE project_keys SET rate_limit_per_minute = 1 WHERE id IN (1, 2)")
        .await;
    app.reload().await;

    assert_eq!(app.send(sentry("store", SENTRY_KEY)).await.status, StatusCode::OK);
    assert_eq!(app.send(rollbar(ROLLBAR_SERVER)).await.status, StatusCode::OK);

    for path in ["envelope", "store"] {
        let answer = app.send(sentry(path, SENTRY_KEY)).await;
        assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{path}");
        assert_eq!(answer.header("deprecation"), Some(DEPRECATION), "{path}");
        assert_eq!(answer.header("link"), Some(LINK), "{path}");
    }
    let answer = app.send(rollbar(ROLLBAR_SERVER)).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.header("deprecation"), Some(DEPRECATION));
    assert_eq!(answer.header("link"), Some(LINK));
}

#[laravel::test(app = sunset_app)]
async fn the_sunset_header_comes_from_the_setting(laravel: Application) {
    let app = TestApp::new(&laravel).await;

    for (name, answer) in legacy_answers(&app).await {
        assert_eq!(answer.header("sunset"), Some("Thu, 01 Apr 2027 00:00:00 GMT"), "{name}");
        assert_eq!(answer.header("deprecation"), Some(DEPRECATION), "{name}");
    }
}

#[laravel::test(app = sunset_app)]
async fn other_routes_have_no_deprecation_headers(laravel: Application) {
    let app = TestApp::new(&laravel).await;

    for uri in ["/api/1/items/", "/api/1/deploy/"] {
        let answer = app.send(Request::post(uri).body(Body::empty()).unwrap()).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(answer.header("deprecation"), None, "{uri}");
        assert_eq!(answer.header("sunset"), None, "{uri}");
    }
    // The v1 route of the Mothtrap SDKs is not deprecated.
    for uri in ["/api/ingest/v1/batch", "/api/ingest/v9/batch"] {
        let answer = app.send(Request::post(uri).body(Body::empty()).unwrap()).await;
        assert!(answer.status.is_client_error(), "{uri}: {}", answer.status);
        assert_eq!(answer.header("deprecation"), None, "{uri}");
        assert_eq!(answer.header("link"), None, "{uri}");
        assert_eq!(answer.header("sunset"), None, "{uri}");
        let preflight = app.send(preflight(uri)).await;
        assert_eq!(preflight.header("deprecation"), None, "{uri}");
    }
    let answer = app.send(Request::get("/healthz").body(Body::empty()).unwrap()).await;
    assert_eq!(answer.header("deprecation"), None);
}

#[laravel::test]
async fn each_legacy_key_gets_one_warning_each_day(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let warnings = || app.state.keys().legacy_warnings(app.state.now());
    let sentry_line = "Project Shop still sends Sentry payloads with key 1. Move to the Mothtrap SDK before v1.0.0.";
    let rollbar_line = "Project Shop still sends Rollbar payloads with key 2. Move to the Mothtrap SDK before v1.0.0.";

    // No use: no warning.
    assert_eq!(warnings().await.unwrap(), Vec::<String>::new());

    send_event(&app, &json!({"message": "x"})).await;
    app.send(rollbar(ROLLBAR_SERVER)).await;
    assert_eq!(warnings().await.unwrap(), [rollbar_line, sentry_line]);

    // More uses on the same day: no second warning.
    app.set_time("2026-12-11T23:59:59Z");
    send_event(&app, &json!({"message": "x"})).await;
    assert_eq!(warnings().await.unwrap(), Vec::<String>::new());

    // The next day: one more warning for the key that a request used that day.
    app.set_time("2026-12-12T00:00:01Z");
    assert_eq!(warnings().await.unwrap(), Vec::<String>::new());
    send_event(&app, &json!({"message": "x"})).await;
    let lines = warnings().await.unwrap();
    assert_eq!(lines, [sentry_line]);

    // The line names the key id, never the key value.
    assert!(!lines[0].contains(SENTRY_KEY));
}
