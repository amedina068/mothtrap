//! The errors of an inline `<script>` (version 3 of the grouping). Before, one error of a layout had one
//! issue for each page. The events are synthetic: Firefox, an inline script, and a callback with no name.

#![allow(clippy::unwrap_used, reason = "the test helpers stop the test on the first failure")]

use crate::discards::owner;
use crate::ingest_support::*;
use crate::old_issues::{add_browser_key, visitor_sends};
use app::actions::issues;
use app::ingest::store;
use app::models::IssueId;
use ingest_core::grouping::Version;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// The error on the page at `path`, as the browser SDK sends it.
fn on_page(path: &str) -> Value {
    let url = format!("https://shop.example.com{path}");
    json!({
        "platform": "javascript",
        "level": "error",
        "request": { "url": url },
        "exceptions": [{
            "type": "TypeError",
            "message": "can't access property \"open\", cart is undefined",
            "mechanism": { "type": "onerror", "handled": false },
            "frames": [{ "abs_path": url, "file": url, "function": "", "line": 200 + path.len(), "column": 31 }],
        }],
    })
}

async fn app_with_browser_key(laravel: &Application) -> TestApp {
    let app = TestApp::new(laravel).await;
    add_browser_key(&app).await;
    app
}

/// Adds the issue that an older server made from the event.
async fn issue_of(app: &mut TestApp, event: &Value, version: Version) -> i64 {
    // An event with a fingerprint of its own makes a new issue in each case.
    let mut new = event.clone();
    new["fingerprint"] = json!([new_id()]);
    visitor_sends(app, &new).await;
    let id = app.count("SELECT MAX(id) FROM issues").await;
    app.exec(&hashes_sql(event, id, version)).await;
    let culprit = event["request"]["url"]
        .as_str()
        .unwrap()
        .rsplit_once(".com/")
        .unwrap()
        .1;
    app.exec(&format!("UPDATE issues SET culprit = '{culprit}' WHERE id = {id}"))
        .await;
    app.exec("DELETE FROM issue_signals").await;
    id
}

async fn times_seen(app: &TestApp, issue: i64) -> i64 {
    app.count(&format!("SELECT times_seen FROM issues WHERE id = {issue}"))
        .await
}

#[laravel::test]
async fn one_error_on_many_pages_makes_one_issue(laravel: Application) {
    let mut app = app_with_browser_key(&laravel).await;
    for path in ["/cart/12", "/orders/981?step=2", "/", "/help"] {
        visitor_sends(&mut app, &on_page(path)).await;
    }

    let issue =
        "SELECT COUNT(*) FROM issues WHERE times_seen = 4 AND grouping_version = 3 AND culprit = 'Inline script'";
    assert_eq!(app.count(issue).await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 1);
    // The issues of version 3 do not make the project pay for the old rules.
    assert!(!store::has_old_issues(1).await.unwrap());
}

async fn the_first_page_takes_its_issue(laravel: &Application, version: Version) {
    let mut app = app_with_browser_key(laravel).await;
    let orders = issue_of(&mut app, &on_page("/orders/981"), version).await;
    let cart = issue_of(&mut app, &on_page("/cart/12"), version).await;
    app.exec(&format!(
        "UPDATE issues SET status = 'muted', times_seen = 40, title = 'My title' WHERE id = {cart}"
    ))
    .await;
    let mut app = app.restart().await;

    for path in ["/cart/12", "/orders/981", "/help"] {
        visitor_sends(&mut app, &on_page(path)).await;
    }

    let taken = format!(
        "SELECT COUNT(*) FROM issues WHERE id = {cart} AND status = 'muted' AND times_seen = 43 \
         AND grouping_version = 3 AND title = 'My title' AND culprit = 'Inline script'"
    );
    assert_eq!(app.count(&taken).await, 1);
    let untouched = format!(
        "SELECT COUNT(*) FROM issues WHERE id = {orders} AND times_seen = 1 AND grouping_version = {}",
        version.number()
    );
    assert_eq!(app.count(&untouched).await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 2);
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 0);
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_activity").await, 0);
}

#[laravel::test]
async fn an_issue_of_version_2_takes_the_new_hash(laravel: Application) {
    Box::pin(the_first_page_takes_its_issue(&laravel, Version::Two)).await;
}

#[laravel::test]
async fn an_issue_of_version_1_takes_the_new_hash(laravel: Application) {
    Box::pin(the_first_page_takes_its_issue(&laravel, Version::One)).await;
}

/// The two frames of the event are the same, but an older SDK did not mark the script as code of the app.
#[laravel::test]
async fn the_second_hash_of_version_2_finds_the_issue(laravel: Application) {
    let with_library = |in_app: bool| {
        let mut event = on_page("/cart/12");
        let frames = event["exceptions"][0]["frames"].as_array_mut().unwrap();
        let file = "https://shop.example.com/js/menu.js";
        frames.push(json!({ "abs_path": file, "file": file, "function": "load", "line": 3, "in_app": in_app }));
        event
    };
    let mut app = app_with_browser_key(&laravel).await;
    let id = issue_of(&mut app, &with_library(true), Version::Two).await;
    visitor_sends(&mut app, &with_library(false)).await;
    assert_eq!(times_seen(&app, id).await, 2);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
}

/// The project has an open issue of `/orders/981`, and the owner discarded the error of `/cart/12`.
async fn discarded_cart(laravel: &Application) -> laravel::Result<(TestApp, i64)> {
    let mut app = app_with_browser_key(laravel).await;
    let (user, project) = owner().await?;
    let orders = issue_of(&mut app, &on_page("/orders/981"), Version::Two).await;
    let cart = issue_of(&mut app, &on_page("/cart/12"), Version::Two).await;
    issues::delete(&project, &[IssueId::new(cart)], &user, true).await?;
    Ok((app, orders))
}

const DISCARDED: &str = "SELECT events FROM discarded_groups";

#[laravel::test]
async fn a_discarded_page_stays_discarded_when_the_issue_has_the_hash(laravel: Application) -> laravel::Result<()> {
    let (mut app, orders) = discarded_cart(&laravel).await?;
    for path in ["/orders/981", "/cart/12", "/help", "/cart/12"] {
        visitor_sends(&mut app, &on_page(path)).await;
    }

    assert_eq!(app.count(DISCARDED).await, 2);
    assert_eq!(times_seen(&app, orders).await, 3);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM issues WHERE deleted_at IS NULL").await,
        1
    );
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 0);
    Ok(())
}

#[laravel::test]
async fn an_open_issue_stays_open_when_the_discarded_group_has_the_hash(laravel: Application) -> laravel::Result<()> {
    let (mut app, orders) = discarded_cart(&laravel).await?;
    for path in ["/cart/12", "/orders/981", "/help", "/cart/12", "/orders/981"] {
        visitor_sends(&mut app, &on_page(path)).await;
    }

    assert_eq!(app.count(DISCARDED).await, 3);
    assert_eq!(times_seen(&app, orders).await, 3);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM issues WHERE deleted_at IS NULL").await,
        1
    );
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 0);
    Ok(())
}

/// Each visitor can read the browser key and copy the hash of an issue of the server.
#[laravel::test]
async fn a_visitor_cannot_take_an_issue_of_the_server(laravel: Application) -> laravel::Result<()> {
    let mut app = app_with_browser_key(&laravel).await;
    let event = on_page("/cart/12");
    let id = issue_of(&mut app, &event, Version::Two).await;
    app.exec("UPDATE issues SET platform = 'php', status = 'muted'").await;
    let hash = format!("SELECT fingerprint FROM issues WHERE id = {id}");
    let before = app.text(&hash).await;

    visitor_sends(&mut app, &event).await;
    assert_eq!(app.text(&hash).await, before);
    let counted = "SELECT COUNT(*) FROM issues WHERE times_seen = 2 AND grouping_version = 2 AND culprit = 'cart/12'";
    assert_eq!(app.count(counted).await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);

    // The same rule for a discarded group.
    let (user, project) = owner().await?;
    issues::delete(&project, &[IssueId::new(id)], &user, true).await?;
    visitor_sends(&mut app, &event).await;
    let group = "SELECT COUNT(*) FROM discarded_groups WHERE events = 1 AND grouping_version = 2";
    assert_eq!(app.count(group).await, 1);
    Ok(())
}
