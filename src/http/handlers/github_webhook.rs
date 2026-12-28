//! `POST /api/integrations/github/webhook`: the webhook of the GitHub App. The route has no
//! session and no CSRF. The handler reads the raw body (at most 2 MiB), checks the signature in
//! constant time, writes one delivery row, and only then parses the JSON.

use axum::body::to_bytes;
use axum::extract::Request as RawRequest;
use axum::http::HeaderMap;
use laravel::db::{self, col, values};
use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::integrations::github::webhook::{self, MAX_BODY_BYTES, MAX_DELIVERY_ID};
use crate::models::GithubApp;
use crate::support::{transaction, utc};

pub async fn store(request: RawRequest) -> laravel::Result<Response> {
    let (parts, body) = request.into_parts();
    let Ok(body) = to_bytes(body, MAX_BODY_BYTES).await else {
        return Ok(answer(StatusCode::PAYLOAD_TOO_LARGE, "The body is larger than 2 MiB."));
    };
    let headers = parts.headers;

    let Some(signature) = header(&headers, "x-hub-signature-256") else {
        return Ok(answer(StatusCode::UNAUTHORIZED, "The signature is missing."));
    };
    let Some(app) = signed_by(&headers, &body, signature).await? else {
        return Ok(answer(StatusCode::UNAUTHORIZED, "The signature is not valid."));
    };

    let delivery = header(&headers, "x-github-delivery").unwrap_or_default();
    let event = header(&headers, "x-github-event").unwrap_or_default();

    if delivery.is_empty() || delivery.len() > MAX_DELIVERY_ID || event.is_empty() || event.len() > 64 {
        return Ok(answer(StatusCode::BAD_REQUEST, "The delivery headers are missing."));
    }

    let app_id = app.id;
    // In a transaction, the framework does not run the insert again after a lost connection. A
    // second insert finds the row of the first one, and a new delivery then looks like a duplicate.
    let new = transaction::write(async move |_| {
        db::table("github_webhook_deliveries")
            .insert_or_ignore(values! {
                delivery_id: delivery,
                github_app_id: app_id,
                event: event,
                received_at: utc::now(),
                result: "received",
            })
            .await
    })
    .await?;

    if new == 0 {
        return Ok(answer(StatusCode::OK, "duplicate"));
    }

    let mut app = app;
    update!(app {
        webhook_active: true,
        last_webhook_at: Some(laravel::now().timestamp()),
    })
    .await?;

    let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
        record(delivery, "bad_json").await?;

        return Ok(answer(StatusCode::BAD_REQUEST, "The body is not JSON."));
    };

    let outcome = webhook::handle(&app, event, &payload).await?;
    record(delivery, outcome.as_str()).await?;

    let status = match outcome {
        webhook::Outcome::Handled => StatusCode::OK,
        webhook::Outcome::Queued | webhook::Outcome::Unclaimed | webhook::Outcome::Ignored => StatusCode::ACCEPTED,
    };

    Ok(answer(status, outcome.as_str()))
}

/// The app whose webhook secret signed the body. GitHub names the app in
/// `X-GitHub-Hook-Installation-Target-ID`. With no such header, each app is a candidate.
async fn signed_by(headers: &HeaderMap, body: &[u8], signature: &str) -> laravel::Result<Option<GithubApp>> {
    let target = header(headers, "x-github-hook-installation-target-id").and_then(|id| id.parse::<i64>().ok());
    let apps = match target {
        Some(app_id) => GithubApp::query().filter(GithubApp::app_id.eq(app_id)).get().await?,
        None => GithubApp::query().get().await?,
    };

    Ok(apps.into_iter().find(|app| {
        app.read_credentials()
            .is_ok_and(|credentials| webhook::verify(&credentials.webhook_secret, body, signature))
    }))
}

async fn record(delivery: &str, result: &str) -> laravel::Result<()> {
    db::table("github_webhook_deliveries")
        .filter(col("delivery_id").eq(delivery))
        .update(values! { result: result })
        .await?;

    Ok(())
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok()).map(str::trim)
}

fn answer(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "message": message }))).into_response()
}
