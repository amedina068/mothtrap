//! The `deploy` item of protocol 1.2 (`docs/ingest-v1.md`, section 12): the HTTP checks, the
//! spool record and the rows that the worker writes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use crate::ingest_support::*;
use app::actions::project_keys::digest;
use app::ingest::pipeline::worker::{RECORD_VERSION, split_record};
use axum::body::Body;
use axum::http::Request;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const URI: &str = "/api/ingest/v1/batch";
const SERVER_KEY: &str = "mts_4f1c0e9a7b2d4c6e8a0b1c2d3e4f5a6b";
const BROWSER_KEY: &str = "mtp_9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b";
const DEPLOY_ID: &str = "5d6e7f80-9a1b-4c2d-8e3f-4a5b6c7d8e9f";
const SHA: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";

async fn with_keys(laravel: &Application) -> TestApp {
    let app = TestApp::new(laravel).await;
    let at = "'2026-12-11 09:00:00'";
    let server = digest(SERVER_KEY).unwrap();
    app.exec(&format!(
        "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) VALUES
        (1, 'Server key', 'rustybar', '{}', 'server', true, {at}, {at}),
        (1, 'Browser key', 'rustybar', '{BROWSER_KEY}', 'browser', true, {at}, {at})",
        server.as_str(),
    ))
    .await;
    app.reload().await;
    app
}

fn deploy(id: &str, data: Value) -> Value {
    let mut item = json!({"type": "deploy", "id": id});
    item["data"] = data;
    item
}

fn full_deploy() -> Value {
    deploy(
        DEPLOY_ID,
        json!({
            "release": "shop@2.4.0",
            "environment": "production",
            "started_at": "2026-12-11T09:58:00Z",
            "finished_at": "2026-12-11T09:59:30Z",
            "commit": {"sha": SHA, "repository": "acme/shop"},
            "name": "forge #123",
            "url": "https://forge.example.com/deployments/123",
        }),
    )
}

fn batch_of(items: &[Value]) -> Value {
    json!({
        "sent_at": "2026-12-11T09:59:59.900Z",
        "sdk": {"name": "mothtrap.php.laravel", "version": "1.0.0"},
        "items": items,
    })
}

fn server_post(body: &Value) -> Request<Body> {
    post_with(
        URI,
        &[
            ("content-type", "application/json"),
            ("authorization", &format!("Bearer {SERVER_KEY}")),
        ],
        serde_json::to_vec(body).unwrap(),
    )
}

fn browser_post(body: &Value) -> Request<Body> {
    post_with(
        &format!("{URI}?key={BROWSER_KEY}&protocol=1.2"),
        &[("content-type", "text/plain;charset=UTF-8")],
        serde_json::to_vec(body).unwrap(),
    )
}

fn event(id: &str) -> Value {
    json!({
        "type": "event",
        "id": id,
        "data": {
            "timestamp": "2026-12-11T09:59:59.500Z",
            "level": "error",
            "platform": "javascript",
            "message": {"formatted": "Checkout failed"}
        }
    })
}

#[laravel::test]
async fn a_server_key_sends_a_deploy_and_the_worker_stores_it_with_the_release(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    let answer = app.send(server_post(&batch_of(&[full_deploy()]))).await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(answer.json["protocol"], "1.2");
    assert_eq!(answer.header("mothtrap-protocol"), Some("1.2"));
    assert_eq!(answer.header("rustybar-protocol"), Some("1.2"));
    assert_eq!(answer.json["items"], json!([{"id": DEPLOY_ID, "status": "accepted"}]));

    assert_eq!(app.process().await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 0);
    assert_eq!(app.count("SELECT COUNT(*) FROM deploys").await, 1);
    let row = |column: &str| format!("SELECT CAST({column} AS TEXT) FROM deploys");
    assert_eq!(app.text(&row("client_id")).await.as_deref(), Some(DEPLOY_ID));
    assert_eq!(app.text(&row("environment")).await.as_deref(), Some("production"));
    assert_eq!(app.text(&row("commit_sha")).await.as_deref(), Some(SHA));
    assert_eq!(app.text(&row("commit_repository")).await.as_deref(), Some("acme/shop"));
    assert_eq!(app.text(&row("name")).await.as_deref(), Some("forge #123"));
    assert_eq!(
        app.text(&row("url")).await.as_deref(),
        Some("https://forge.example.com/deployments/123")
    );
    assert!(
        app.text(&row("started_at"))
            .await
            .unwrap()
            .starts_with("2026-12-11 09:58:00")
    );
    assert!(
        app.text(&row("deployed_at"))
            .await
            .unwrap()
            .starts_with("2026-12-11 09:59:30")
    );
    assert_eq!(
        app.count(
            "SELECT COUNT(*) FROM deploys d JOIN releases r ON r.id = d.release_id \
             WHERE r.version = 'shop@2.4.0' AND d.project_id = 1"
        )
        .await,
        1
    );

    // The release gets the commit of the deploy and the deploy time.
    let release = |column: &str| format!("SELECT CAST({column} AS TEXT) FROM releases WHERE version = 'shop@2.4.0'");
    assert_eq!(app.text(&release("commit_sha")).await.as_deref(), Some(SHA));
    assert_eq!(app.text(&release("commit_source")).await.as_deref(), Some("deploy"));
    assert_eq!(
        app.text(&release("commit_repository")).await.as_deref(),
        Some("acme/shop")
    );
    assert!(
        app.text(&release("released_at"))
            .await
            .unwrap()
            .starts_with("2026-12-11 09:59:30")
    );
    assert_eq!(
        app.count("SELECT COUNT(*) FROM environments WHERE project_id = 1 AND name = 'production'")
            .await,
        1
    );
}

#[laravel::test]
async fn a_deploy_with_no_time_gets_the_receive_time_and_no_commit(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    let item = deploy(DEPLOY_ID, json!({"release": "shop@2.4.0", "environment": "staging"}));
    let answer = app.send(server_post(&batch_of(&[item]))).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    app.process().await;

    assert!(
        app.text("SELECT CAST(deployed_at AS TEXT) FROM deploys")
            .await
            .unwrap()
            .starts_with("2026-12-11 10:00:00")
    );
    assert_eq!(
        app.count("SELECT COUNT(*) FROM deploys WHERE commit_sha IS NULL").await,
        1
    );
    assert_eq!(
        app.count("SELECT COUNT(*) FROM releases WHERE commit_source IS NULL")
            .await,
        1
    );
}

#[laravel::test]
async fn a_browser_key_gets_item_type_not_allowed_for_a_deploy(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    let answer = app.send(browser_post(&batch_of(&[full_deploy()]))).await;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", answer.text);
    assert_eq!(answer.json["error"]["code"], "no_item_accepted");
    let item = &answer.json["items"][0];
    assert_eq!(item["id"], DEPLOY_ID);
    assert_eq!(item["status"], "rejected");
    assert_eq!(item["error"]["code"], "item_type_not_allowed");
    assert_eq!(item["error"]["path"], "/items/0/type");
    assert_eq!(
        answer.header("mothtrap-rate-limits"),
        None,
        "the type is known, so no unsupported entry"
    );

    // An event in the same batch is still accepted.
    let event_id = new_id();
    let mixed = app
        .send(browser_post(&batch_of(&[event(&event_id), full_deploy()])))
        .await;
    assert_eq!(mixed.status, StatusCode::ACCEPTED, "{}", mixed.text);
    assert_eq!(mixed.json["items"][0]["status"], "accepted");
    assert_eq!(mixed.json["items"][1]["error"]["code"], "item_type_not_allowed");

    app.process().await;
    assert_eq!(app.count("SELECT COUNT(*) FROM deploys").await, 0);
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);
}

#[laravel::test]
async fn a_deploy_that_breaks_a_rule_gets_invalid_item_with_the_path(laravel: Application) {
    let app = with_keys(&laravel).await;
    let cases = [
        (json!({"environment": "production"}), "/items/0/data/release"),
        (json!({"release": "1"}), "/items/0/data/environment"),
        (
            json!({"release": "1", "environment": "production", "commit": {"sha": "HEAD"}}),
            "/items/0/data/commit/sha",
        ),
        (
            json!({"release": "1", "environment": "production",
                   "commit": {"sha": SHA, "repository": "https://github.com/a/b"}}),
            "/items/0/data/commit/repository",
        ),
    ];
    for (data, path) in cases {
        let answer = app.send(server_post(&batch_of(&[deploy(&new_id(), data)]))).await;
        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", answer.text);
        assert_eq!(answer.json["items"][0]["error"]["code"], "invalid_item", "{path}");
        assert_eq!(answer.json["items"][0]["error"]["path"], path);
    }
}

#[laravel::test]
async fn a_duplicate_deploy_is_accepted_again_and_stored_one_time(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    let first = app.send(server_post(&batch_of(&[full_deploy()]))).await;
    // The same id with another commit: the server keeps the first deploy.
    let mut again = full_deploy();
    again["data"]["commit"]["sha"] = json!("0000000000000000000000000000000000000000");
    let second = app.send(server_post(&batch_of(&[again]))).await;

    assert_eq!(first.status, StatusCode::ACCEPTED);
    assert_eq!(second.status, StatusCode::ACCEPTED);
    assert_eq!(second.json["items"][0], json!({"id": DEPLOY_ID, "status": "accepted"}));
    assert_eq!(app.process().await, 2);
    assert_eq!(app.count("SELECT COUNT(*) FROM deploys").await, 1);
    assert_eq!(app.text("SELECT commit_sha FROM releases").await.as_deref(), Some(SHA));
}

#[laravel::test]
async fn a_deploy_commit_wins_over_the_release_name_and_a_deploy_with_no_commit_keeps_it(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    app.exec(
        "INSERT INTO releases (project_id, version, released_at, commit_sha, commit_source, created_at, updated_at) \
         VALUES (1, 'shop@2.4.0', '2026-12-10 08:00:00', 'ffffffffffffffffffffffffffffffffffffffff', 'release_name', \
         '2026-12-10 08:00:00', '2026-12-10 08:00:00')",
    )
    .await;

    app.send(server_post(&batch_of(&[full_deploy()]))).await;
    let no_commit = deploy(&new_id(), json!({"release": "shop@2.4.0", "environment": "staging"}));
    app.send(server_post(&batch_of(&[no_commit]))).await;
    app.process().await;

    assert_eq!(app.count("SELECT COUNT(*) FROM releases").await, 1);
    assert_eq!(app.text("SELECT commit_sha FROM releases").await.as_deref(), Some(SHA));
    assert_eq!(
        app.text("SELECT commit_source FROM releases").await.as_deref(),
        Some("deploy")
    );
    // The release keeps its first deploy time.
    assert!(
        app.text("SELECT CAST(released_at AS TEXT) FROM releases")
            .await
            .unwrap()
            .starts_with("2026-12-10 08:00:00")
    );
    assert_eq!(app.count("SELECT COUNT(*) FROM deploys").await, 2);
}

#[laravel::test]
async fn the_spool_record_of_a_deploy_has_version_3_and_the_item_type(laravel: Application) {
    let mut app = with_keys(&laravel).await;
    app.send(server_post(&batch_of(&[full_deploy(), event(&new_id())])))
        .await;

    let mut metas: Vec<_> = spool_records(&app)
        .iter()
        .map(|record| split_record(record).expect("a spool record").0)
        .collect();
    metas.sort_by_key(|meta| meta.v);

    assert_eq!(RECORD_VERSION, 3);
    // An event record keeps version 2, so an older binary still reads it.
    assert_eq!(metas[0].v, 2);
    assert_eq!(metas[1].v, 3);
    assert_eq!(metas[1].event_id, DEPLOY_ID);
    let line = serde_json::to_value(&metas[1]).unwrap();
    assert_eq!(line["item"], "deploy");
    assert!(serde_json::to_value(&metas[0]).unwrap().get("item").is_none());
    assert_eq!(app.process().await, 2);
}

#[laravel::test]
async fn a_deploy_takes_one_token_of_the_rate_limit(laravel: Application) {
    let app = with_keys(&laravel).await;
    app.exec("UPDATE project_keys SET rate_limit_per_minute = 1").await;
    app.reload().await;

    let items = [
        full_deploy(),
        deploy(&new_id(), json!({"release": "2", "environment": "production"})),
    ];
    let answer = app.send(server_post(&batch_of(&items))).await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.text);
    assert_eq!(answer.json["items"][0]["status"], "accepted");
    assert_eq!(answer.json["items"][1]["error"]["code"], "rate_limited");
}

/// The records of the spool files: each record starts with `{"v":`, after its length.
fn spool_records(app: &TestApp) -> Vec<Vec<u8>> {
    let mut records = Vec::new();
    for entry in std::fs::read_dir(app.spool_dir()).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_file() {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let mut at = 0;
        while let Some(found) = bytes[at..].windows(5).position(|window| window == b"{\"v\":") {
            let start = at + found;
            let length = u32::from_le_bytes(bytes[start - 8..start - 4].try_into().unwrap()) as usize;
            records.push(bytes[start..start + length].to_vec());
            at = start + length;
        }
    }
    records
}
