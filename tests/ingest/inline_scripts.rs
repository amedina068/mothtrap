//! The errors of an inline `<script>` (version 3 of the grouping). Before, one error of a layout had one
//! issue for each page. The events are synthetic: Firefox, an inline script, and a callback with no name.

#![allow(clippy::unwrap_used, reason = "the test helpers stop the test on the first failure")]

use crate::discards::owner;
use crate::ingest_support::*;
use crate::old_issues::{add_browser_key, visitor_sends};
use crate::source_maps::{event_with_debug_id, fixture_map, upload_with_no_release};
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

/// An older SDK marked the file as code of the app. The second hash joins the event to the issue, and the
/// issue keeps its hashes, as before version 3.
#[laravel::test]
async fn the_second_hash_of_version_2_finds_the_issue(laravel: Application) {
    let mut app = app_with_browser_key(&laravel).await;
    let id = issue_of(&mut app, &with_menu("/cart/12", true), Version::Two).await;
    visitor_sends(&mut app, &with_menu("/cart/12", false)).await;
    assert_eq!(times_seen(&app, id).await, 2);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT grouping_version FROM issues").await, 2);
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
const OPEN_ISSUES: &str = "SELECT COUNT(*) FROM issues WHERE deleted_at IS NULL";

#[laravel::test]
async fn a_discarded_page_stays_discarded_when_the_issue_has_the_hash(laravel: Application) -> laravel::Result<()> {
    let (mut app, orders) = discarded_cart(&laravel).await?;
    for path in ["/orders/981", "/cart/12", "/help", "/cart/12"] {
        visitor_sends(&mut app, &on_page(path)).await;
    }

    assert_eq!(app.count(DISCARDED).await, 2);
    assert_eq!(times_seen(&app, orders).await, 3);
    assert_eq!(app.count(OPEN_ISSUES).await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 0);
    Ok(())
}

/// The group is of one page, so it does not decide for the other pages.
#[laravel::test]
async fn an_issue_of_another_page_takes_the_hash_after_a_discarded_page(laravel: Application) -> laravel::Result<()> {
    let (mut app, orders) = discarded_cart(&laravel).await?;
    for path in ["/cart/12", "/orders/981", "/help", "/cart/12", "/orders/981"] {
        visitor_sends(&mut app, &on_page(path)).await;
    }

    assert_eq!(app.count(DISCARDED).await, 2);
    assert_eq!(times_seen(&app, orders).await, 4);
    assert_eq!(app.count(OPEN_ISSUES).await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 0);
    Ok(())
}

/// The state after the event of `/cart/12` made one issue for all the pages, and a person deleted this
/// issue. The old issue of `/orders/981` is resolved.
async fn deleted_merged_issue(laravel: &Application, discard: bool) -> laravel::Result<(TestApp, i64)> {
    let mut app = app_with_browser_key(laravel).await;
    let (user, project) = owner().await?;
    let orders = issue_of(&mut app, &on_page("/orders/981"), Version::Two).await;
    let cart = issue_of(&mut app, &on_page("/cart/12"), Version::Two).await;
    visitor_sends(&mut app, &on_page("/cart/12")).await;
    app.exec(&format!(
        "UPDATE issues SET status = 'resolved', resolved_at = '2026-12-11 09:59:00' WHERE id = {orders}"
    ))
    .await;
    issues::delete(&project, &[IssueId::new(cart)], &user, discard).await?;
    Ok((app, orders))
}

#[laravel::test]
async fn a_discard_of_the_merged_issue_is_for_each_page(laravel: Application) -> laravel::Result<()> {
    let (mut app, orders) = deleted_merged_issue(&laravel, true).await?;
    for path in ["/orders/981", "/cart/12", "/help"] {
        visitor_sends(&mut app, &on_page(path)).await;
    }

    assert_eq!(app.count(DISCARDED).await, 3);
    let resolved =
        format!("SELECT COUNT(*) FROM issues WHERE id = {orders} AND status = 'resolved' AND times_seen = 1");
    assert_eq!(app.count(&resolved).await, 1);
    assert_eq!(app.count(OPEN_ISSUES).await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 0);
    Ok(())
}

/// With no discard, the person wants to see the next event. It opens the old issue of its page, one time.
#[laravel::test]
async fn after_a_delete_with_no_discard_the_old_issue_of_the_page_comes_back(
    laravel: Application,
) -> laravel::Result<()> {
    let (mut app, orders) = deleted_merged_issue(&laravel, false).await?;
    for path in ["/orders/981", "/cart/12", "/help"] {
        visitor_sends(&mut app, &on_page(path)).await;
    }

    let back = format!(
        "SELECT COUNT(*) FROM issues WHERE id = {orders} AND status = 'unresolved' AND times_seen = 4 \
         AND grouping_version = 3"
    );
    assert_eq!(app.count(&back).await, 1);
    assert_eq!(app.count(OPEN_ISSUES).await, 1);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM issue_signals WHERE kind = 'regression'")
            .await,
        1
    );
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 1);
    Ok(())
}

/// The error on the page, with a file that the SDK marks as code of the app or not.
fn with_menu(path: &str, in_app: bool) -> Value {
    let mut event = on_page(path);
    let frames = event["exceptions"][0]["frames"].as_array_mut().unwrap();
    let file = "https://shop.example.com/js/menu.js";
    frames.push(json!({ "abs_path": file, "file": file, "function": "load", "line": 3, "in_app": in_app }));
    event
}

/// The issue of `/orders/981` has the new hash, and only an old hash of `version` finds the group.
async fn the_page_stays_discarded(
    laravel: &Application,
    discarded: &Value,
    version: Version,
    page: impl Fn(&str) -> Value,
) -> laravel::Result<()> {
    let mut app = app_with_browser_key(laravel).await;
    let (user, project) = owner().await?;
    let cart = issue_of(&mut app, discarded, version).await;
    issues::delete(&project, &[IssueId::new(cart)], &user, true).await?;
    let mut app = app.restart().await;
    for path in ["/orders/981", "/cart/12", "/help", "/cart/12"] {
        visitor_sends(&mut app, &page(path)).await;
    }

    assert_eq!(app.count(DISCARDED).await, 2);
    assert_eq!(app.count(OPEN_ISSUES).await, 1);
    assert_eq!(
        app.count("SELECT SUM(times_seen) FROM issues WHERE deleted_at IS NULL")
            .await,
        2
    );
    // The group has the hash of its page and not the hash of all the pages.
    assert_eq!(app.count("SELECT grouping_version FROM discarded_groups").await, 2);
    Ok(())
}

#[laravel::test]
async fn the_second_hash_finds_the_discarded_page(laravel: Application) -> laravel::Result<()> {
    let discarded = with_menu("/cart/12", true);
    let page = |path: &str| with_menu(path, false);
    Box::pin(the_page_stays_discarded(&laravel, &discarded, Version::Two, page)).await
}

#[laravel::test]
async fn a_hash_of_version_1_finds_the_discarded_page(laravel: Application) -> laravel::Result<()> {
    Box::pin(the_page_stays_discarded(
        &laravel,
        &on_page("/cart/12"),
        Version::One,
        on_page,
    ))
    .await?;
    Ok(())
}

/// The error of a script file, with an inline frame of the page when `inline` has its `in_app`.
fn in_file(inline: Option<bool>) -> Value {
    let (file, page) = (
        "https://shop.example.com/js/cart.js",
        "https://shop.example.com/cart/12",
    );
    let mut event = on_page("/cart/12");
    let mut frames = vec![json!({ "abs_path": file, "file": file, "function": "openCart", "line": 3, "column": 8 })];
    if let Some(in_app) = inline {
        frames.push(json!({ "abs_path": page, "file": page, "line": 41, "column": 1, "in_app": in_app }));
    }
    event["exceptions"][0]["frames"] = json!(frames);
    event
}

/// A visitor copies a real event and changes its inline frame. The next real event still finds the issue
/// or the group of the file.
async fn the_file_keeps_its_error(laravel: &Application, version: Version) -> laravel::Result<()> {
    // The two strings of the frame are different: one is the page and the other one is the file.
    let root = "https://shop.example.com/";
    let mut root_page = in_file(None);
    root_page["request"]["url"] = json!(root);
    root_page["exceptions"][0]["frames"][0]["abs_path"] = json!(root);
    // The last value is true when the event of the visitor also counts on the issue of the file.
    let mut cases = vec![
        (in_file(None), in_file(Some(false)), true),
        (in_file(None), in_file(Some(true)), false),
        (in_file(Some(false)), in_file(Some(true)), true),
    ];
    // Version 1 gives this event another hash. It then makes a new issue, as in the versions before.
    if version == Version::Two {
        cases.push((in_file(None), root_page, true));
    }
    let mut app = app_with_browser_key(laravel).await;
    let (user, project) = owner().await?;
    for (real, fake, joins) in cases {
        for discard in [false, true] {
            let id = issue_of(&mut app, &real, version).await;
            if discard {
                issues::delete(&project, &[IssueId::new(id)], &user, true).await?;
            }
            // The server looks for issues of version 1 at its start.
            app = app.restart().await;
            visitor_sends(&mut app, &fake).await;
            visitor_sends(&mut app, &real).await;

            let what = format!("joins: {joins}, discard: {discard}");
            let events = 1 + i64::from(joins);
            if discard {
                assert_eq!(app.count(DISCARDED).await, events, "{what}");
            } else {
                assert_eq!(times_seen(&app, id).await, 1 + events, "{what}");
            }
            let others = i64::from(!discard) + i64::from(!joins);
            assert_eq!(app.count(OPEN_ISSUES).await, others, "{what}");
            let signals = app.count("SELECT COUNT(*) FROM issue_signals").await;
            assert_eq!(signals, i64::from(!joins), "{what}");
            // The next case starts with no issue and no group.
            for table in ["issue_signals", "discarded_groups", "issues"] {
                app.exec(&format!("DELETE FROM {table}")).await;
            }
        }
    }
    Ok(())
}

#[laravel::test]
async fn a_visitor_cannot_take_the_error_of_a_file_with_an_inline_frame(laravel: Application) -> laravel::Result<()> {
    Box::pin(the_file_keeps_its_error(&laravel, Version::Two)).await
}

#[laravel::test]
async fn a_visitor_cannot_take_an_error_of_version_1_with_an_inline_frame(laravel: Application) -> laravel::Result<()> {
    Box::pin(the_file_keeps_its_error(&laravel, Version::One)).await
}

/// A visitor sends a copy of the event, and then the real error occurs again. The muted issue or the
/// discarded group of the file gets the two events, and nobody gets an alert.
async fn the_copy_takes_nothing(app: &mut TestApp, real: &Value, copy: &Value) -> laravel::Result<()> {
    let (user, project) = owner().await?;
    visitor_sends(app, real).await;
    let id = app.count("SELECT MAX(id) FROM issues").await;
    app.exec("UPDATE issues SET status = 'muted'").await;
    let hash = app.text("SELECT fingerprint FROM issues").await;
    app.exec("DELETE FROM issue_signals").await;

    visitor_sends(app, copy).await;
    visitor_sends(app, real).await;
    assert_eq!(app.text("SELECT fingerprint FROM issues").await, hash);
    let muted = "SELECT COUNT(*) FROM issues WHERE status = 'muted' AND times_seen = 3 AND grouping_version = 2";
    assert_eq!(app.count(muted).await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);

    issues::delete(&project, &[IssueId::new(id)], &user, true).await?;
    visitor_sends(app, copy).await;
    visitor_sends(app, real).await;
    assert_eq!(app.count(DISCARDED).await, 2);
    assert_eq!(app.count(OPEN_ISSUES).await, 0);
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 0);
    Ok(())
}

/// The visitor adds a frame whose host has the name of a bundler file. The hash does not read this frame.
#[laravel::test]
async fn a_frame_of_a_bundler_does_not_take_the_error_of_a_file(laravel: Application) -> laravel::Result<()> {
    let mut app = app_with_browser_key(&laravel).await;
    let file = "https://shop.example.com/vendor/livewire/livewire.js";
    let mut real = on_page("/cart/12");
    real["exceptions"][0]["frames"] =
        json!([{ "abs_path": file, "file": file, "function": "load", "line": 3, "column": 8, "in_app": false }]);
    let mut copy = real.clone();
    let host = "https://preload-helper-Cz78mqem.js";
    copy["request"]["url"] = json!(format!("{host}/"));
    let added = json!({ "abs_path": host, "file": host, "line": 1, "column": 1 });
    copy["exceptions"][0]["frames"].as_array_mut().unwrap().push(added);
    the_copy_takes_nothing(&mut app, &real, &copy).await
}

/// The visitor sends the debug id of the build with another URL. The source map gives the real places.
#[laravel::test]
async fn a_debug_id_does_not_take_the_error_of_a_file(laravel: Application) -> laravel::Result<()> {
    let mut app = app_with_browser_key(&laravel).await;
    upload_with_no_release(&app, 1, &fixture_map(), "2026-12-11 09:00:00").await;
    let mut real = event_with_debug_id(&new_id(), None)["data"].clone();
    real["request"] = json!({ "url": "https://shop.example.com/cart/12" });
    let mut copy = real.clone();
    let host = "https://app.js";
    copy["request"]["url"] = json!(format!("{host}/"));
    copy["debug_meta"]["images"][0]["code_file"] = json!(host);
    for frame in copy["exceptions"][0]["frames"].as_array_mut().unwrap() {
        if frame.get("file").is_some() {
            frame["file"] = json!(host);
            frame["abs_path"] = json!(host);
        }
    }
    the_copy_takes_nothing(&mut app, &real, &copy).await
}

/// The shape of an error in production: Firefox, four pages, and three frames of one inline script. The
/// lines change with the page, and the columns do not.
#[laravel::test]
async fn an_error_in_nested_callbacks_on_four_pages_is_one_issue(laravel: Application) {
    let mut app = app_with_browser_key(&laravel).await;
    for (path, line) in [("/cart/12", 414), ("/orders/981", 1524), ("/", 423), ("/help", 427)] {
        let url = format!("https://shop.example.com{path}");
        let frame = |function: &str, line: u32, column: u32| json!({ "abs_path": url, "file": url, "function": function, "line": line, "column": column });
        let mut event = on_page(path);
        event["exceptions"][0]["frames"] = json!([
            frame("observer</</addedElements<", line + 4, 84),
            frame("observer</<", line + 3, 69),
            frame("observer<", line, 21),
        ]);
        visitor_sends(&mut app, &event).await;
    }

    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
    assert_eq!(app.count("SELECT times_seen FROM issues").await, 4);
    let culprit = app.text("SELECT culprit FROM issues").await;
    assert_eq!(culprit.as_deref(), Some("observer</</addedElements<"));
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
