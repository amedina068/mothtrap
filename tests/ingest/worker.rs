//! The full path: an HTTP route, the spool, the worker and the database.
//! Each test runs on SQLite, or on Postgres when `TEST_DATABASE_URL` is set.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ingest_support::*;
use app::alerts::dispatcher;
use app::ingest::store::index_old_events;
use app::models::{AlertRule, AlertRuleChannel, Event, Level, NotificationChannel, Project, ProjectId, SignalKind};
use app::queries::issue_search::{self, IssueFilters, QueryParams};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// The same event with a new id.
fn with_new_id(mut event: Value) -> Value {
    event["event_id"] = json!(new_id());
    event
}

/// Each pair of `tests/fixtures/raw/pairs-v1.json` goes through the HTTP route and the worker.
/// Each stored payload must equal its expected event.
#[laravel::test]
async fn the_golden_pairs_store_the_expected_events(laravel: Application) {
    let pairs: Value = serde_json::from_slice(&fixture("raw/pairs-v1.json")).unwrap();
    let mut events = 0;
    for mut app in TestApp::all(&laravel).await {
        for pair in pairs["pairs"].as_array().unwrap() {
            let raw_name = pair["raw"].as_str().unwrap();
            app.set_time(pair["received_at"].as_str().unwrap());
            let authorization = format!("Bearer {INGEST_KEY}");
            let headers = [
                ("content-type", "application/json"),
                ("authorization", authorization.as_str()),
                ("x-forwarded-for", pair["client_ip"].as_str().unwrap()),
            ];
            let answer = app
                .send(post_with(BATCH_URI, &headers, fixture(&format!("raw/{raw_name}"))))
                .await;
            assert_eq!(answer.status, StatusCode::ACCEPTED, "{raw_name}: {}", answer.json);
            let expected_names = pair["expected"].as_array().unwrap();
            assert_eq!(app.process().await, expected_names.len(), "{raw_name}");

            for name in expected_names {
                let expected: Value =
                    serde_json::from_slice(&fixture(&format!("events/{}", name.as_str().unwrap()))).unwrap();
                let event_id = expected["event_id"].as_str().unwrap();
                let stored = app.payload(event_id).await;
                assert_eq!(
                    stored,
                    expected,
                    "{raw_name} on {:?}\nstored:   {}\nexpected: {}",
                    app.backend,
                    serde_json::to_string(&stored).unwrap(),
                    serde_json::to_string(&expected).unwrap()
                );
                events += 1;
            }
        }
        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, events);
    }
}

#[laravel::test]
async fn the_worker_writes_the_event_columns_and_the_issue(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let id = new_id();
        let answer = send_event(&app, &error_event(&id, "KeyError", "refund", 10)).await;
        assert_eq!(answer.status, StatusCode::ACCEPTED);
        assert_eq!(app.process().await, 1);

        let event_id = id.clone();
        let row = |column: &str| {
            format!("SELECT CAST({column} AS TEXT) FROM events WHERE CAST(event_id AS TEXT) = '{event_id}'")
        };
        let text = |sql: String| {
            let app = &app;
            async move { app.text(&sql).await }
        };
        assert_eq!(text(row("received_at")).await.as_deref(), Some("2026-12-11 10:00:00"));
        assert_eq!(text(row("environment")).await.as_deref(), Some("production"));
        assert_eq!(text(row("\"release\"")).await.as_deref(), Some("shop@1.0.0"));
        assert_eq!(text(row("level")).await.as_deref(), Some("error"));
        assert_eq!(text(row("platform")).await.as_deref(), Some("python"));
        assert_eq!(text(row("user_id")).await.as_deref(), Some("42"));
        assert!(app.count("SELECT payload_size FROM events").await > 100);

        assert_eq!(
            app.text("SELECT title FROM issues").await.as_deref(),
            Some("KeyError: KeyError in refund")
        );
        assert_eq!(app.text("SELECT culprit FROM issues").await.as_deref(), Some("refund"));
        assert_eq!(
            app.text("SELECT status FROM issues").await.as_deref(),
            Some("unresolved")
        );
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 1);
        assert_eq!(app.count("SELECT users_seen FROM issues").await, 1);
        assert_eq!(app.count("SELECT grouping_version FROM issues").await, 2);
        assert_eq!(
            app.text("SELECT CAST(first_seen AS TEXT) FROM issues").await.as_deref(),
            Some("2026-12-11 10:00:00")
        );
        assert_eq!(
            app.text("SELECT first_release FROM issues").await.as_deref(),
            Some("shop@1.0.0")
        );
        assert_eq!(
            app.count("SELECT COUNT(*) FROM releases WHERE version = 'shop@1.0.0'")
                .await,
            1
        );
        assert_eq!(
            app.count("SELECT COUNT(*) FROM environments WHERE name = 'production'")
                .await,
            1
        );
        assert_eq!(
            app.count("SELECT COUNT(*) FROM event_tags WHERE \"key\" = 'tenant' AND \"value\" = 'acme'")
                .await,
            1
        );
        assert_eq!(
            app.count("SELECT count FROM issue_hourly_counts WHERE CAST(hour AS TEXT) = '2026-12-11 10:00:00'")
                .await,
            1
        );
        assert_eq!(
            app.count("SELECT COUNT(*) FROM issue_signals WHERE kind = 'new_issue' AND processed_at IS NULL")
                .await,
            1
        );
        assert_eq!(
            app.text("SELECT CAST(event_id AS TEXT) FROM issue_signals").await,
            Some(event_id.clone())
        );

        // Two events of the same issue, one hour later, by another user.
        app.set_time("2026-12-11T11:05:00Z");
        let mut event = error_event(&new_id(), "KeyError", "refund", 10);
        event["user"] = json!({"id": "43"});
        event["release"] = json!("shop@1.0.1");
        send_event(&app, &event).await;
        send_event(&app, &with_new_id(event)).await;
        assert_eq!(app.process().await, 2);
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 3);
        assert_eq!(app.count("SELECT users_seen FROM issues").await, 2);
        assert_eq!(
            app.text("SELECT CAST(last_seen AS TEXT) FROM issues").await.as_deref(),
            Some("2026-12-11 11:05:00")
        );
        assert_eq!(
            app.text("SELECT last_release FROM issues").await.as_deref(),
            Some("shop@1.0.1")
        );
        assert_eq!(
            app.text("SELECT first_release FROM issues").await.as_deref(),
            Some("shop@1.0.0")
        );
        assert_eq!(app.count("SELECT COUNT(*) FROM issue_hourly_counts").await, 2);
        assert_eq!(app.count("SELECT COUNT(*) FROM releases").await, 2);
        assert_eq!(app.count("SELECT COUNT(*) FROM issue_signals").await, 1);
    }
}

/// The platform of project 1 after one event of the SDK. The project starts with `before`.
async fn platform_after(app: &mut TestApp, before: &str, sdk: &str, platform: &str) -> Option<String> {
    app.exec(&format!("UPDATE projects SET platform = {before} WHERE id = 1"))
        .await;
    let mut event = error_event(&new_id(), "KeyError", &format!("f_{}", new_id().replace('-', "")), 10);
    event["platform"] = json!(platform);
    let mut body: Value = serde_json::from_slice(&batch(&[event])).unwrap();
    body["sdk"]["name"] = json!(sdk);
    let authorization = format!("Bearer {INGEST_KEY}");
    let headers = [
        ("content-type", "application/json"),
        ("authorization", authorization.as_str()),
    ];
    let answer = app.send(post_with(BATCH_URI, &headers, body.to_string())).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED);
    assert_eq!(app.process().await, 1);
    app.text("SELECT COALESCE(platform, 'none') FROM projects WHERE id = 1")
        .await
}

#[laravel::test]
async fn the_first_event_sets_the_platform_of_a_project_with_none(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        for (sdk, platform, expected) in [
            ("mothtrap.php.laravel", "php", "laravel"),
            ("mothtrap.php", "php", "php"),
            ("mothtrap.javascript.browser", "javascript", "javascript"),
            ("mothtrap.javascript.vue", "javascript", "vue"),
            ("mothtrap.javascript.react", "javascript", "react"),
            ("mothtrap.javascript.node", "node", "node"),
            ("mothtrap.python", "python", "python"),
            ("mothtrap.rust", "rust", "rust"),
            ("mothtrap.go", "go", "go"),
            ("rustybar.php.laravel", "php", "laravel"),
            ("a.custom.client", "python", "python"),
            // The test event of curl has no platform that a person knows.
            ("curl", "other", "none"),
            ("a.custom.client", "ruby", "none"),
        ] {
            assert_eq!(
                platform_after(&mut app, "NULL", sdk, platform).await.as_deref(),
                Some(expected),
                "{sdk}"
            );
        }
        // The choice of a person stays, also "other".
        for chosen in ["other", "vue"] {
            assert_eq!(
                platform_after(&mut app, &format!("'{chosen}'"), "mothtrap.python", "python")
                    .await
                    .as_deref(),
                Some(chosen)
            );
        }
    }
}

#[laravel::test]
async fn a_repeated_event_id_is_stored_one_time(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let event = error_event(&new_id(), "KeyError", "refund", 10);
        send_event(&app, &event).await;
        send_event(&app, &event).await;
        assert_eq!(app.process().await, 2);
        send_event(&app, &event).await;
        assert_eq!(app.process().await, 1);

        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 1);
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 1);
        let report = app.state.metrics().report(&app.state.now(), app.state.spool());
        assert_eq!(report["totals"]["duplicates"], 2);
    }
}

#[laravel::test]
async fn a_restart_writes_the_events_that_the_last_process_did_not_write(laravel: Application) {
    for app in TestApp::all(&laravel).await {
        for _ in 0..3 {
            let answer = send_event(&app, &error_event(&new_id(), "E", "f", 1)).await;
            assert_eq!(answer.status, StatusCode::ACCEPTED);
        }
        // The process stops before the worker runs.
        let mut app = app.restart().await;
        assert_eq!(app.state.spool().pending(), 3);
        assert_eq!(app.process().await, 3);
        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 3);
        assert_eq!(app.state.spool().pending(), 0);
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}

#[laravel::test]
async fn a_stop_after_the_commit_and_before_the_ack_writes_no_event_twice(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        for _ in 0..3 {
            send_event(&app, &error_event(&new_id(), "E", "f", 1)).await;
        }
        // Keep a copy of the spool. The worker writes the events. Then the
        // copy goes back in place: this is the disk of a process that
        // stopped after the commit and before the spool deleted the
        // records.
        let spool = app.spool_dir();
        let copy = spool.with_extension("copy");
        copy_dir(&spool, &copy);
        assert_eq!(app.process().await, 3);
        let stopped = app.restart().await;
        std::fs::remove_dir_all(&spool).unwrap();
        std::fs::rename(&copy, &spool).unwrap();

        let mut app = stopped.restart().await;
        assert_eq!(app.state.spool().pending(), 3);
        assert_eq!(app.process().await, 3);
        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 3);
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 3);
    }
}

#[laravel::test]
async fn the_same_error_1000_times_is_one_issue(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        for _ in 0..1000 {
            let answer = send_event(&app, &error_event(&new_id(), "KeyError", "refund", 10)).await;
            assert_eq!(answer.status, StatusCode::ACCEPTED);
        }
        app.process().await;
        assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 1000);
        // The limit of the issue: 100 events with their details in each minute.
        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 100);
        assert_eq!(app.count("SELECT times_sampled FROM issues").await, 900);
        assert_eq!(app.count("SELECT SUM(count) FROM issue_hourly_counts").await, 1000);
    }
}

#[laravel::test]
async fn grouping_ignores_line_numbers_and_splits_functions(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        send_event(&app, &error_event(&new_id(), "KeyError", "refund", 10)).await;
        send_event(&app, &error_event(&new_id(), "KeyError", "refund", 99)).await;
        send_event(&app, &error_event(&new_id(), "KeyError", "charge", 10)).await;
        assert_eq!(app.process().await, 3);
        assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 2);
        assert_eq!(
            app.count("SELECT times_seen FROM issues WHERE culprit = 'refund'")
                .await,
            2
        );
    }
}

#[laravel::test]
async fn the_secondary_hash_joins_an_event_with_other_in_app_flags(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        send_event(&app, &error_event(&new_id(), "KeyError", "refund", 10)).await;
        // The same frames, but the SDK marks the library frame as in-app.
        let mut event = error_event(&new_id(), "KeyError", "refund", 10);
        event["exceptions"][0]["frames"][1]["in_app"] = json!(true);
        send_event(&app, &event).await;
        assert_eq!(app.process().await, 2);
        assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 2);
    }
}

/// Protocol 1.3: the worker stores the link fields of each mechanism. The ids do not change the
/// issue. The same exceptions with other ids join the same issue.
#[laravel::test]
async fn the_link_fields_of_an_exception_group_are_stored_and_do_not_change_the_issue(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let group = new_id();
        let mut event = error_event(&group, "ExceptionGroup", "checkout", 10);
        let member = event["exceptions"][0].clone();
        event["exceptions"][0]["mechanism"] =
            json!({"type": "excepthook", "handled": false, "exception_id": 0, "is_exception_group": true});
        event["exceptions"].as_array_mut().unwrap().push(member);
        event["exceptions"][1]["type"] = json!("ValueError");
        event["exceptions"][1]["mechanism"] =
            json!({"type": "chained", "source": "exceptions[0]", "exception_id": 1, "parent_id": 0});
        send_event(&app, &event).await;
        let mut other = with_new_id(event);
        other["exceptions"][0]["mechanism"]["exception_id"] = json!(4);
        other["exceptions"][1]["mechanism"] = json!({"type": "chained", "exception_id": 7, "parent_id": 4});
        send_event(&app, &other).await;
        assert_eq!(app.process().await, 2);

        let stored = app.payload(&group).await;
        let values = &stored["exception"]["values"];
        assert_eq!(
            values[1]["mechanism"],
            json!({"type": "excepthook", "handled": false, "exception_id": 0, "is_exception_group": true})
        );
        assert_eq!(
            values[0]["mechanism"],
            json!({"type": "chained", "source": "exceptions[0]", "exception_id": 1, "parent_id": 0})
        );
        assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 2);
    }
}

#[laravel::test]
async fn the_default_and_the_project_pii_rules_apply(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        app.exec(r#"UPDATE projects SET scrub_rules = '["iban","phone"]' WHERE id = 1"#)
            .await;
        app.reload().await;
        let id = new_id();
        let event = json!({
            "event_id": id,
            "message": "Card 4111 1111 1111 1111 declined",
            "request": {
                "url": "https://shop.example.com/pay?token=abc&page=2",
                "headers": {"Authorization": "Bearer x", "Accept": "a"},
                "cookies": "laravel_session=abc",
                "body": {"password": "p", "email": "ana@example.com"}
            },
            "extra": {"iban": "DE00", "phone_number": "555-0100", "cookie": "a=b", "retry": 1},
            "user": {"id": "42", "email": "ana@example.com"}
        });
        send_event(&app, &event).await;
        app.process().await;

        let stored = app.payload(&id.clone()).await;
        assert_eq!(stored["message"]["formatted"], "Card [Filtered] declined");
        assert_eq!(stored["request"]["query_string"], "token=[Filtered]&page=2");
        assert_eq!(stored["request"]["headers"]["Authorization"], "[Filtered]");
        assert_eq!(stored["request"]["headers"]["Accept"], "a");
        assert_eq!(stored["request"]["cookies"]["laravel_session"], "[Filtered]");
        assert_eq!(stored["request"]["data"]["password"], "[Filtered]");
        // An email address tells who has the error.
        assert_eq!(stored["request"]["data"]["email"], "ana@example.com");
        assert_eq!(stored["extra"]["iban"], "[Filtered]");
        assert_eq!(stored["extra"]["phone_number"], "[Filtered]");
        assert_eq!(stored["extra"]["cookie"], "[Filtered]");
        assert_eq!(stored["extra"]["retry"], 1);
        assert_eq!(stored["user"]["email"], "ana@example.com");
    }
}

/// The app gives `user.data` on purpose: it stays, but the credentials, the words of the project
/// and the switch for email addresses apply to it. The user does not change the issue.
#[laravel::test]
async fn the_user_data_that_the_app_gives_stays_with_no_credential(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        app.exec(r#"UPDATE projects SET scrub_rules = '["team"]' WHERE id = 1"#)
            .await;
        app.reload().await;
        let mut event = error_event(&new_id(), "KeyError", "refund", 10);
        event["user"] = json!({"id": "42", "data": {
            "phone": "+4915123456787",
            "second_email": "bo@example.com",
            "plan": "pro",
            "team": "a",
            "password": "p",
            "card": "4111 1111 1111 1111",
            "site": "https://ana:hunter2@db.example.com/x"
        }});
        send_event(&app, &event).await;
        app.process().await;
        let stored = app.payload(event["event_id"].as_str().unwrap()).await;
        assert_eq!(
            stored["user"]["data"],
            json!({
                "phone": "+4915123456787",
                "second_email": "bo@example.com",
                "plan": "pro",
                "team": "[Filtered]",
                "password": "[Filtered]",
                "card": "[Filtered]",
                "site": "https://ana:[Filtered]@db.example.com/x"
            })
        );

        app.exec("UPDATE projects SET hide_emails = TRUE WHERE id = 1").await;
        app.reload().await;
        event["event_id"] = json!(new_id());
        send_event(&app, &event).await;
        app.process().await;
        let stored = app.payload(event["event_id"].as_str().unwrap()).await;
        assert_eq!(stored["user"]["data"]["second_email"], "[Filtered]");
        assert_eq!(stored["user"]["data"]["phone"], "+4915123456787");

        let plain = error_event(&new_id(), "KeyError", "refund", 10);
        send_event(&app, &plain).await;
        app.process().await;
        assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 3);
    }
}

/// The switch changes the text of the events and not their issue.
#[laravel::test]
async fn the_switch_hides_the_email_addresses_and_keeps_the_issue(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let (before, after) = (new_id(), new_id());
        for (id, email, shown) in [
            (&before, "ana@example.com", "No account for ana@example.com"),
            (&after, "eva@example.com", "No account for [Filtered]"),
        ] {
            let event = json!({
                "event_id": id,
                "message": format!("No account for {email}"),
                "user": {"id": "42", "email": email},
            });
            send_event(&app, &event).await;
            app.process().await;

            let stored = app.payload(id).await;
            assert_eq!(stored["message"]["formatted"], shown);
            assert_eq!(stored["user"]["email"], email);

            app.exec("UPDATE projects SET hide_emails = TRUE WHERE id = 1").await;
            app.reload().await;
        }
        // Each address in a message is the same issue, with the switch and with no switch.
        assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 2);
    }
}

#[laravel::test]
async fn an_allowed_key_keeps_its_value_but_not_a_token(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        app.exec(r#"UPDATE projects SET scrub_allow = '["token_type","iban"]', scrub_rules = '["iban"]' WHERE id = 1"#)
            .await;
        app.reload().await;
        let id = new_id();
        let event = json!({
            "event_id": id,
            "message": "Sign in failed",
            "extra": {"token_type": "refresh", "token": "abc", "iban": "DE00", "data": {"Token-Type": "Bearer abcdef123456"}}
        });
        send_event(&app, &event).await;
        app.process().await;

        let extra = app.payload(&id.clone()).await["extra"].clone();
        assert_eq!(extra["token_type"], "refresh");
        assert_eq!(extra["token"], "[Filtered]");
        assert_eq!(extra["iban"], "[Filtered]", "a key word of the project wins");
        assert_eq!(extra["data"]["Token-Type"], "Bearer [Filtered]");
    }
}

/// A project word that is a part of a typed context field (`sim` in `simulator`) made the scrubber
/// fail open: the worker stored the raw event. Now the event is stored with the PII rules.
#[laravel::test]
async fn a_project_word_in_a_typed_context_field_does_not_skip_the_pii_rules(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        app.exec(r#"UPDATE projects SET scrub_rules = '["sim"]' WHERE id = 1"#)
            .await;
        app.reload().await;
        let id = new_id();
        let body = json!({"password": "hunter2", "note": "n".repeat(2000)}).to_string();
        let event = json!({
            "event_id": id,
            "message": "Payment failed",
            "request": {
                "headers": {"Authorization": "Bearer x", "Content-Type": "application/json"},
                "body": body
            },
            "extra": {"password": "hunter2"},
            "contexts": {"device": {"name": "Pixel", "simulator": true}}
        });
        send_event(&app, &event).await;
        app.process().await;

        let stored = app.payload(&id.clone()).await;
        assert_eq!(stored["extra"]["password"], "[Filtered]");
        assert_eq!(stored["request"]["headers"]["Authorization"], "[Filtered]");
        assert_eq!(stored["contexts"]["device"]["name"], "Pixel");
        assert!(stored["contexts"]["device"].get("simulator").is_none());
        let data = stored["request"]["data"].as_str().unwrap();
        assert!(data.starts_with(r#"{"password":"[Filtered]""#), "{data}");
        assert!(!stored.to_string().contains("hunter2"));
    }
}

/// Marks the issue resolved, as Laravel does. `next_release` is "Resolve in the next release":
/// then `release` is the latest release at the resolve.
async fn resolve(app: &TestApp, release: Option<&str>, next_release: bool) {
    let release = release.map_or_else(|| "NULL".to_owned(), |r| format!("'{r}'"));
    let next_release = if next_release { "'1'" } else { "'0'" };
    app.exec(&format!(
        "UPDATE issues SET status = 'resolved', resolved_at = '2026-12-11 10:30:00', is_regression = '0', \
         resolved_in_release = {release}, resolved_in_next_release = {next_release}"
    ))
    .await;
}

fn released(release: &str) -> Value {
    let mut event = error_event(&new_id(), "KeyError", "refund", 10);
    event["release"] = json!(release);
    event
}

async fn regressions(app: &TestApp) -> i64 {
    app.count("SELECT COUNT(*) FROM issue_signals WHERE kind = 'regression'")
        .await
}

#[laravel::test]
async fn an_event_for_a_resolved_issue_is_a_regression(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        send_event(&app, &released("1.0")).await;
        app.process().await;
        resolve(&app, None, false).await;

        app.set_time("2026-12-11T11:00:00Z");
        send_event(&app, &released("1.0")).await;
        app.process().await;

        assert_eq!(
            app.text("SELECT status FROM issues").await.as_deref(),
            Some("unresolved")
        );
        assert_eq!(app.count("SELECT CAST(is_regression AS INTEGER) FROM issues").await, 1);
        assert_eq!(
            app.count("SELECT COUNT(*) FROM issues WHERE resolved_at IS NULL").await,
            1
        );
        assert_eq!(
            app.text("SELECT CAST(regressed_at AS TEXT) FROM issues")
                .await
                .as_deref(),
            Some("2026-12-11 11:00:00")
        );
        assert_eq!(regressions(&app).await, 1);

        // A muted issue gets its events, and no state change.
        app.exec("UPDATE issues SET status = 'muted'").await;
        send_event(&app, &released("1.0")).await;
        app.process().await;
        assert_eq!(app.text("SELECT status FROM issues").await.as_deref(), Some("muted"));
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 3);
        assert_eq!(regressions(&app).await, 1);
    }
}

#[laravel::test]
async fn resolved_in_the_next_release_respects_the_release_order(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        // The releases in order: 1.0, 1.1, then 1.2 later. The issue is resolved in the next
        // release after 1.1.
        send_event(&app, &released("1.0")).await;
        app.process().await;
        send_event(&app, &released("1.1")).await;
        app.process().await;
        resolve(&app, Some("1.1"), true).await;

        // The same release and an older release: no regression.
        send_event(&app, &released("1.1")).await;
        send_event(&app, &released("1.0")).await;
        // An event with no release: no regression.
        let mut no_release = released("x");
        no_release.as_object_mut().unwrap().remove("release");
        send_event(&app, &no_release).await;
        app.process().await;
        assert_eq!(app.text("SELECT status FROM issues").await.as_deref(), Some("resolved"));
        assert_eq!(app.count("SELECT times_seen FROM issues").await, 5);
        assert_eq!(regressions(&app).await, 0);

        // A newer release: a regression.
        send_event(&app, &released("1.2")).await;
        app.process().await;
        assert_eq!(
            app.text("SELECT status FROM issues").await.as_deref(),
            Some("unresolved")
        );
        assert_eq!(regressions(&app).await, 1);
    }
}

async fn thresholds(app: &TestApp) -> i64 {
    app.count("SELECT COUNT(*) FROM issue_signals WHERE kind = 'threshold'")
        .await
}

#[laravel::test]
async fn a_threshold_rule_writes_one_signal_in_each_window(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        app.exec(
            "INSERT INTO alert_rules (project_id, name, \"trigger\", threshold_count, threshold_window_minutes, environment, cooldown_minutes, is_active, created_at, updated_at)
             VALUES (1, 'Spike', 'threshold', 3, 60, 'production', 60, '1', '2026-12-11 09:00:00', '2026-12-11 09:00:00')",
        )
        .await;
        app.reload().await;

        for _ in 0..2 {
            send_event(&app, &error_event(&new_id(), "KeyError", "refund", 10)).await;
        }
        // An event of another environment does not count.
        let mut staging = error_event(&new_id(), "KeyError", "refund", 10);
        staging["environment"] = json!("staging");
        send_event(&app, &staging).await;
        app.process().await;
        assert_eq!(thresholds(&app).await, 0);

        send_event(&app, &error_event(&new_id(), "KeyError", "refund", 10)).await;
        app.process().await;
        assert_eq!(thresholds(&app).await, 1);
        let data: Value = serde_json::from_str(
            &app.text("SELECT CAST(data AS TEXT) FROM issue_signals WHERE kind = 'threshold'")
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(data, json!({"count": 3, "window_minutes": 60, "level": "error"}));
        assert_eq!(
            app.count("SELECT COUNT(*) FROM issue_signals WHERE kind = 'threshold' AND alert_rule_id IS NOT NULL")
                .await,
            1
        );

        // More events in the same window: no second signal.
        send_event(&app, &error_event(&new_id(), "KeyError", "refund", 10)).await;
        app.process().await;
        assert_eq!(thresholds(&app).await, 1);

        // In the next window, 3 new events give a new signal.
        app.set_time("2026-12-11T11:30:00Z");
        for _ in 0..3 {
            send_event(&app, &error_event(&new_id(), "KeyError", "refund", 10)).await;
        }
        app.process().await;
        assert_eq!(thresholds(&app).await, 2);
    }
}

/// An event of one issue with a level.
fn leveled(level: &str) -> Value {
    let mut event = error_event(&new_id(), "KeyError", "refund", 10);
    event["level"] = json!(level);
    event
}

/// An active rule of project 1 with an email channel. Returns the id of the rule.
async fn add_rule(app: &TestApp, trigger: &str, min_level: Option<Level>) -> i64 {
    let project = Project::find(ProjectId::from(1)).await.unwrap().unwrap();
    let email = create!(NotificationChannel {
        organization_id: project.organization_id,
        channel_type: "email",
        name: "Email",
        config: json!({ "address": "oncall@example.com" }),
        is_active: true,
    })
    .await
    .unwrap();
    let rule = create!(AlertRule {
        project_id: project.id,
        name: format!("{trigger} {min_level:?}"),
        trigger: match trigger {
            "new_issue" => SignalKind::NewIssue,
            "regression" => SignalKind::Regression,
            _ => SignalKind::Threshold,
        },
        threshold_count: (trigger == "threshold").then_some(2),
        threshold_window_minutes: (trigger == "threshold").then_some(60),
        min_level,
        cooldown_minutes: 60,
        is_active: true,
    })
    .await
    .unwrap();
    create!(AlertRuleChannel {
        alert_rule_id: rule.id,
        notification_channel_id: email.id,
    })
    .await
    .unwrap();
    app.reload().await;
    rule.id
}

/// Writes the events, then runs one pass of the alert dispatcher. Returns the count of the alerts.
async fn alerts_of(app: &mut TestApp, events: &[Value]) -> u64 {
    for event in events {
        send_event(app, event).await;
    }
    app.process().await;
    dispatcher::run(500).await.unwrap().notifications
}

#[laravel::test]
async fn an_issue_that_gets_worse_alerts_a_rule_with_a_minimum_level_one_time(laravel: Application) {
    let _queue = queue::fake();
    for mut app in TestApp::all(&laravel).await {
        add_rule(&app, "new_issue", Some(Level::Error)).await;

        assert_eq!(alerts_of(&mut app, &[leveled("warning")]).await, 0);
        assert_eq!(alerts_of(&mut app, &[leveled("fatal")]).await, 1);
        assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
        assert_eq!(app.text("SELECT level FROM issues").await.as_deref(), Some("fatal"));

        // The issue has the level `fatal` now, so no other event alerts again.
        for level in ["fatal", "error", "warning", "fatal"] {
            assert_eq!(alerts_of(&mut app, &[leveled(level)]).await, 0, "{level}");
        }
        assert_eq!(app.text("SELECT level FROM issues").await.as_deref(), Some("fatal"));
    }
}

/// An event of one issue with a level and an environment.
fn leveled_in(level: &str, environment: &str) -> Value {
    let mut event = leveled(level);
    event["environment"] = json!(environment);
    event
}

async fn level(app: &TestApp) -> Option<String> {
    app.text("SELECT level FROM issues").await
}

/// The key of a browser project is public. One forged `fatal` event must not make a rule for
/// `fatal` alert for the usual `warning` events.
#[laravel::test]
async fn a_threshold_rule_counts_only_the_events_of_its_minimum_level(laravel: Application) {
    let _queue = queue::fake();
    for mut app in TestApp::all(&laravel).await {
        add_rule(&app, "threshold", Some(Level::Error)).await;

        assert_eq!(alerts_of(&mut app, &[leveled("warning"), leveled("fatal")]).await, 0);
        assert_eq!(level(&app).await.as_deref(), Some("fatal"));
        let warnings = [leveled("warning"), leveled("warning"), leveled("warning")];
        assert_eq!(alerts_of(&mut app, &warnings).await, 0);
        assert_eq!(signals(&app, "threshold").await, 0);

        // `critical` counts for a rule with the level `error`. The last event of the batch does not.
        let critical = leveled("critical");
        let id = critical["event_id"].as_str().unwrap().to_owned();
        assert_eq!(alerts_of(&mut app, &[critical, leveled("warning")]).await, 1);
        assert_eq!(
            app.text("SELECT CAST(event_id AS TEXT) FROM issue_signals WHERE kind = 'threshold'")
                .await,
            Some(id)
        );
        let data = app
            .text("SELECT CAST(data AS TEXT) FROM issue_signals WHERE kind = 'threshold'")
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&data).unwrap(),
            json!({ "count": 2, "window_minutes": 60, "level": "critical" })
        );
    }
}

#[laravel::test]
async fn a_staging_event_does_not_change_a_threshold_rule_of_production(laravel: Application) {
    let _queue = queue::fake();
    for mut app in TestApp::all(&laravel).await {
        let rule = add_rule(&app, "threshold", Some(Level::Fatal)).await;
        app.exec(&format!(
            "UPDATE alert_rules SET environment = 'production' WHERE id = {rule}"
        ))
        .await;
        app.reload().await;

        let staging = [leveled_in("fatal", "staging"), leveled_in("fatal", "staging")];
        assert_eq!(alerts_of(&mut app, &staging).await, 0);
        let production = [leveled_in("warning", "production"), leveled_in("fatal", "production")];
        assert_eq!(alerts_of(&mut app, &production).await, 0);
        assert_eq!(alerts_of(&mut app, &[leveled_in("fatal", "production")]).await, 1);
    }
}

#[laravel::test]
async fn a_regression_gives_the_issue_the_level_of_the_event_that_opened_it(laravel: Application) {
    let _queue = queue::fake();
    for mut app in TestApp::all(&laravel).await {
        add_rule(&app, "new_issue", Some(Level::Error)).await;
        add_rule(&app, "regression", Some(Level::Error)).await;
        // One wrong event raises the level, and a resolve clears it.
        assert_eq!(alerts_of(&mut app, &[leveled("warning"), leveled("fatal")]).await, 1);
        resolve(&app, None, false).await;
        assert_eq!(alerts_of(&mut app, &[leveled("warning")]).await, 0);
        assert_eq!(level(&app).await.as_deref(), Some("warning"));
        assert_eq!(regressions(&app).await, 1);

        // The next `error` is a rise again, so both rules alert.
        assert_eq!(alerts_of(&mut app, &[leveled("error")]).await, 2);
    }
}

/// A late event of an old release does not open a resolved issue. It sends nothing, and it does
/// not use the alert of the regression that comes later.
#[laravel::test]
async fn a_late_event_of_a_resolved_issue_does_not_raise_its_level(laravel: Application) {
    let _queue = queue::fake();
    for mut app in TestApp::all(&laravel).await {
        add_rule(&app, "new_issue", Some(Level::Error)).await;
        let of = |release: &str, level: &str| {
            let mut event = leveled(level);
            event["release"] = json!(release);
            event
        };
        assert_eq!(alerts_of(&mut app, &[of("1.0", "warning")]).await, 0);
        resolve(&app, Some("1.0"), true).await;

        assert_eq!(alerts_of(&mut app, &[of("1.0", "fatal")]).await, 0);
        assert_eq!(level(&app).await.as_deref(), Some("warning"));
        assert_eq!(signals(&app, "escalation").await, 0);
        assert_eq!(app.count("SELECT COUNT(*) FROM issue_activity").await, 0);

        assert_eq!(alerts_of(&mut app, &[of("1.1", "fatal")]).await, 1);
        assert_eq!(level(&app).await.as_deref(), Some("fatal"));
        assert_eq!(regressions(&app).await, 1);
    }
}

/// The `level_raised` rows of the activity, oldest first.
async fn rises(app: &TestApp) -> Vec<Value> {
    let count = app
        .count("SELECT COUNT(*) FROM issue_activity WHERE type = 'level_raised' AND user_id IS NULL")
        .await;
    let mut rows = Vec::new();
    for offset in 0..count {
        let data = app
            .text(&format!(
                "SELECT CAST(data AS TEXT) FROM issue_activity WHERE type = 'level_raised' \
                 ORDER BY id LIMIT 1 OFFSET {offset}"
            ))
            .await
            .unwrap();
        rows.push(serde_json::from_str(&data).unwrap());
    }
    rows
}

#[laravel::test]
async fn each_rise_of_the_level_adds_an_activity_row_with_its_event(laravel: Application) {
    let _queue = queue::fake();
    for mut app in TestApp::all(&laravel).await {
        let events = [leveled("warning"), leveled("error"), leveled("info"), leveled("error")];
        let raised = events[1]["event_id"].clone();
        alerts_of(&mut app, &events).await;
        assert_eq!(
            rises(&app).await,
            [json!({ "from": "warning", "to": "error", "event_id": raised })]
        );

        // A regression that also raises the level has both rows.
        resolve(&app, None, false).await;
        let fatal = leveled("fatal");
        let raised = fatal["event_id"].clone();
        alerts_of(&mut app, &[fatal]).await;
        assert_eq!(
            rises(&app).await[1..],
            [json!({ "from": "error", "to": "fatal", "event_id": raised })]
        );
        assert_eq!(
            app.count("SELECT COUNT(*) FROM issue_activity WHERE type = 'regressed'")
                .await,
            1
        );
    }
}

/// `error_event` is an event of `production`.
#[laravel::test]
async fn a_threshold_rule_of_an_environment_names_an_event_of_that_environment(laravel: Application) {
    let _queue = queue::fake();
    for mut app in TestApp::all(&laravel).await {
        let rule = add_rule(&app, "threshold", None).await;
        app.exec(&format!(
            "UPDATE alert_rules SET environment = 'production' WHERE id = {rule}"
        ))
        .await;
        app.reload().await;

        // The last event of the batch is from another environment.
        let events = [leveled("error"), leveled("error"), leveled_in("error", "staging")];
        assert_eq!(alerts_of(&mut app, &events).await, 1);
    }
}

async fn signals(app: &TestApp, kind: &str) -> i64 {
    app.count(&format!("SELECT COUNT(*) FROM issue_signals WHERE kind = '{kind}'"))
        .await
}

#[laravel::test]
async fn a_new_issue_that_gets_worse_before_the_dispatcher_runs_alerts_one_time(laravel: Application) {
    let _queue = queue::fake();
    for mut app in TestApp::all(&laravel).await {
        add_rule(&app, "new_issue", Some(Level::Error)).await;

        // One batch: the new issue and each rise of its level.
        let events = ["info", "warning", "error", "critical", "fatal", "fatal"].map(leveled);
        assert_eq!(alerts_of(&mut app, &events).await, 1);
        assert_eq!(signals(&app, "new_issue").await, 1);
        assert_eq!(signals(&app, "escalation").await, 4);
        assert_eq!(app.text("SELECT level FROM issues").await.as_deref(), Some("fatal"));
        // Each event keeps its own level.
        assert_eq!(app.count("SELECT COUNT(*) FROM events WHERE level = 'info'").await, 1);
    }
}

#[laravel::test]
async fn a_regression_that_also_raises_the_level_writes_one_signal(laravel: Application) {
    let _queue = queue::fake();
    for mut app in TestApp::all(&laravel).await {
        add_rule(&app, "new_issue", Some(Level::Error)).await;
        add_rule(&app, "regression", Some(Level::Error)).await;
        assert_eq!(alerts_of(&mut app, &[leveled("warning")]).await, 0);
        resolve(&app, None, false).await;

        // One alert for each of the two channels. The next event sends nothing.
        assert_eq!(alerts_of(&mut app, &[leveled("fatal")]).await, 2);
        assert_eq!(regressions(&app).await, 1);
        assert_eq!(signals(&app, "escalation").await, 0);
        assert_eq!(alerts_of(&mut app, &[leveled("fatal")]).await, 0);
    }
}

#[laravel::test]
async fn a_regression_that_gets_worse_later_alerts_the_regression_rule(laravel: Application) {
    let _queue = queue::fake();
    for mut app in TestApp::all(&laravel).await {
        add_rule(&app, "regression", Some(Level::Error)).await;
        assert_eq!(alerts_of(&mut app, &[leveled("warning")]).await, 0);
        resolve(&app, None, false).await;

        assert_eq!(alerts_of(&mut app, &[leveled("warning")]).await, 0);
        assert_eq!(alerts_of(&mut app, &[leveled("fatal")]).await, 1);
        assert_eq!(alerts_of(&mut app, &[leveled("fatal")]).await, 0);
    }
}

#[laravel::test]
async fn last_used_at_is_written_at_most_one_time_each_minute(laravel: Application) {
    for app in TestApp::all(&laravel).await {
        let last_used = "SELECT CAST(last_used_at AS TEXT) FROM project_keys WHERE id = 1";
        let flush = || app.state.keys().flush_used(app.state.now());

        send_event(&app, &json!({"message": "x"})).await;
        assert_eq!(flush().await.unwrap(), 1);
        assert_eq!(app.text(last_used).await.as_deref(), Some("2026-12-11 10:00:00"));
        // The write does not change updated_at.
        assert_eq!(
            app.text("SELECT CAST(updated_at AS TEXT) FROM project_keys WHERE id = 1")
                .await
                .as_deref(),
            Some("2026-12-11 09:00:00")
        );

        app.set_time("2026-12-11T10:00:30Z");
        send_event(&app, &json!({"message": "x"})).await;
        assert_eq!(flush().await.unwrap(), 0);

        app.set_time("2026-12-11T10:01:00Z");
        assert_eq!(flush().await.unwrap(), 1);
        assert_eq!(app.text(last_used).await.as_deref(), Some("2026-12-11 10:00:30"));

        // No new use: no write.
        app.set_time("2026-12-11T10:05:00Z");
        assert_eq!(flush().await.unwrap(), 0);
    }
}

#[laravel::test]
async fn an_event_of_a_deleted_project_is_dropped(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        send_event(&app, &json!({"message": "x"})).await;
        app.exec("DELETE FROM projects WHERE id = 1").await;
        app.reload().await;
        assert_eq!(app.process().await, 1);
        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 0);
        assert_eq!(app.state.spool().pending(), 0);
    }
}

async fn pairs(app: &TestApp, table: &str) -> i64 {
    app.count(&format!("SELECT COUNT(*) FROM {table}")).await
}

#[laravel::test]
async fn the_worker_writes_the_issue_filter_pairs(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        // A new issue: one pair in each table.
        send_event(&app, &error_event(&new_id(), "KeyError", "refund", 10)).await;
        app.process().await;
        let issue = app.count("SELECT id FROM issues").await;
        assert_eq!(
            app.count(&format!(
                "SELECT COUNT(*) FROM issue_environments WHERE project_id = 1 AND issue_id = {issue} AND environment = 'production'"
            ))
            .await,
            1
        );
        assert_eq!(
            app.count(&format!(
                "SELECT COUNT(*) FROM issue_releases WHERE project_id = 1 AND issue_id = {issue} AND \"release\" = 'shop@1.0.0'"
            ))
            .await,
            1
        );

        // An existing issue gets its new pairs. A repeated pair, in the same
        // batch or in a later batch, writes no second row.
        let mut staging = error_event(&new_id(), "KeyError", "refund", 10);
        staging["environment"] = json!("staging");
        staging["release"] = json!("shop@1.0.1");
        send_event(&app, &staging).await;
        send_event(&app, &with_new_id(staging)).await;
        send_event(&app, &error_event(&new_id(), "KeyError", "refund", 10)).await;
        assert_eq!(app.process().await, 3);
        assert_eq!(pairs(&app, "issue_environments").await, 2);
        assert_eq!(pairs(&app, "issue_releases").await, 2);
        assert_eq!(
            app.count(&format!(
                "SELECT COUNT(*) FROM issue_environments WHERE issue_id = {issue} AND environment = 'staging'"
            ))
            .await,
            1
        );

        // No environment and no release: no pair.
        let mut bare = error_event(&new_id(), "KeyError", "refund", 10);
        bare.as_object_mut().unwrap().remove("environment");
        bare.as_object_mut().unwrap().remove("release");
        send_event(&app, &bare).await;
        assert_eq!(app.process().await, 1);
        assert_eq!(pairs(&app, "issue_environments").await, 2);
        assert_eq!(pairs(&app, "issue_releases").await, 2);
    }
}

#[laravel::test]
async fn a_long_value_has_the_same_pair_as_the_event_column(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let id = new_id();
        let mut event = error_event(&id, "KeyError", "refund", 10);
        event["environment"] = json!("e".repeat(65));
        event["release"] = json!("r".repeat(201));
        send_event(&app, &event).await;
        assert_eq!(app.process().await, 1);

        let event_id = id.clone();
        let environment = app
            .text(&format!(
                "SELECT environment FROM events WHERE CAST(event_id AS TEXT) = '{event_id}'"
            ))
            .await
            .unwrap();
        let release = app
            .text(&format!(
                "SELECT \"release\" FROM events WHERE CAST(event_id AS TEXT) = '{event_id}'"
            ))
            .await
            .unwrap();
        assert_eq!(environment.chars().count(), 64);
        assert_eq!(release.chars().count(), 200);
        assert_eq!(
            app.text("SELECT environment FROM issue_environments").await,
            Some(environment)
        );
        assert_eq!(app.text("SELECT \"release\" FROM issue_releases").await, Some(release));
    }
}

#[laravel::test]
async fn a_batch_writes_one_row_for_each_distinct_pair(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        // 500 events over 30 issues. index % 30 picks the issue. An even
        // issue sees the environments 0 and 2, an odd issue sees 1 and 3:
        // 60 pairs. Each issue has at least 16 events, so it sees each of
        // the 7 releases: 210 pairs.
        for index in 0..500u64 {
            let mut event = error_event(&new_id(), "KeyError", &format!("f{}", index % 30), 1);
            event["environment"] = json!(format!("env{}", index % 4));
            event["release"] = json!(format!("shop@1.0.{}", index % 7));
            send_event(&app, &event).await;
        }
        assert_eq!(app.process().await, 500);
        assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 30);
        assert_eq!(pairs(&app, "issue_environments").await, 60);
        assert_eq!(pairs(&app, "issue_releases").await, 210);
    }
}

/// The event of `count_on_issue`: issue 1 of project 1, with no release.
fn plain_event() -> app::ingest::store::NewEvent {
    app::ingest::store::NewEvent {
        project_id: 1,
        event_id: String::new(),
        received_at: "2026-12-12 11:00:00".into(),
        received_hour: "2026-12-12 11:00:00".into(),
        occurred_at: None,
        environment: None,
        release: None,
        level: "error".into(),
        project_platform: None,
        platform: None,
        user_id: None,
        client: app::ingest::store::ClientNames::default(),
        search: app::ingest::store::SearchValues::default(),
        payload: Vec::new(),
        payload_size: 0,
        tags: Vec::new(),
        fingerprint: String::new(),
        secondary_hash: None,
        version_2: None,
        old: None,
        title: String::new(),
        culprit: None,
        key_id: 1,
        browser: false,
        others: Vec::new(),
        known: false,
        known_others: 0,
        issue_limit: None,
    }
}

/// Issue 1 in `status`, and the worker read it as resolved. Returns the return value of the
/// regression UPDATE and the status, `times_seen` and `is_regression` of the issue after it.
async fn regress_issue_in(app: &TestApp, status: &str) -> (bool, Option<String>, i64, i64) {
    let at = "'2026-12-12 10:00:00'";
    app.exec(&format!(
        "INSERT INTO issues (id, project_id, fingerprint, title, level, status, first_seen, last_seen, times_seen, created_at, updated_at) \
         VALUES (1, 1, 'f1', 'Error', 'error', '{status}', {at}, {at}, 1, {at}, {at})"
    ))
    .await;
    let regressed = app::ingest::store::count_on_issue(&plain_event(), 1, true, "2026-12-12 11:00:00")
        .await
        .expect("count the event");
    (
        regressed,
        app.text("SELECT status FROM issues WHERE id = 1").await,
        app.count("SELECT times_seen FROM issues WHERE id = 1").await,
        app.count("SELECT CAST(is_regression AS INTEGER) FROM issues WHERE id = 1")
            .await,
    )
}

/// A user mutes the issue after the worker read it as resolved. The regression must not
/// overwrite the mute (B-010). The event still counts.
#[laravel::test]
async fn a_regression_does_not_overwrite_a_status_that_a_user_changed(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let (regressed, status, times_seen, is_regression) = regress_issue_in(&app, "muted").await;
    assert!(!regressed);
    assert_eq!(status.as_deref(), Some("muted"));
    assert_eq!((times_seen, is_regression), (2, 0));
}

#[laravel::test]
async fn a_regression_reopens_a_resolved_issue(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let (regressed, status, times_seen, is_regression) = regress_issue_in(&app, "resolved").await;
    assert!(regressed);
    assert_eq!(status.as_deref(), Some("unresolved"));
    assert_eq!((times_seen, is_regression), (2, 1));
}

/// Another writer raised the issue to `fatal` after the worker read `warning`. The `error` event
/// must not lower it or report a rise.
#[laravel::test]
async fn a_rise_does_not_overwrite_a_level_that_another_writer_stored(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let at = "'2026-12-12 10:00:00'";
    app.exec(&format!(
        "INSERT INTO issues (id, project_id, fingerprint, title, level, status, first_seen, last_seen, times_seen, created_at, updated_at) \
         VALUES (1, 1, 'f1', 'Error', 'fatal', 'unresolved', {at}, {at}, 1, {at}, {at})"
    ))
    .await;
    let raise = async |read_level: &str| {
        app::ingest::store::raise_on_issue(&plain_event(), 1, read_level)
            .await
            .expect("raise the level")
    };

    assert_eq!(raise("warning").await, None);
    assert_eq!(level(&app).await.as_deref(), Some("fatal"));

    app.exec("UPDATE issues SET level = 'info'").await;
    assert_eq!(raise("debug").await.as_deref(), Some("info"));
    assert_eq!(level(&app).await.as_deref(), Some("error"));
}

/// A worker step that stops between the read and the ack (a cancel, or a panic that the tick
/// catches) must not make the next ack skip its records.
#[laravel::test]
async fn a_cancelled_step_does_not_skip_its_records(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    // A large event keeps the prepare task busy for some milliseconds, so the step is still in
    // the prepare when the time limit drops it. A drop during the database write would also
    // drop the transaction of the test.
    let mut large = error_event(&new_id(), "E", "f", 1);
    large["message"] = json!("x".repeat(500_000));
    let answer = send_event(&app, &large).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED);

    // The first poll reads the record and waits for the prepare task. The time limit then
    // drops the step.
    let cut = tokio::time::timeout(std::time::Duration::ZERO, app.ingest.process()).await;
    assert!(cut.is_err(), "the step ended before the time limit");

    let answer = send_event(&app, &error_event(&new_id(), "E", "f", 1)).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED);
    app.process().await;
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 2);
    assert_eq!(app.state.spool().pending(), 0);
}

/// One event with the largest year of chrono made the worker panic. The worker then read the
/// same batch again and again, and no project could store an event. Now the event gets the time
/// when the server received it, and the next event is stored.
#[laravel::test]
async fn a_time_at_the_largest_year_does_not_stop_the_worker(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let bad = new_id();
        send_event(
            &app,
            &json!({"event_id": bad, "message": "far future", "timestamp": "+262142-12-31T23:59:59.9999999"}),
        )
        .await;
        app.process().await;
        let good = new_id();
        send_event(&app, &json!({"event_id": good, "message": "next event"})).await;
        app.process().await;

        let stored = app.payload(&bad.clone()).await;
        assert_eq!(stored["timestamp"], stored["received_at"]);
        assert_eq!(app.payload(&good.clone()).await["message"]["formatted"], "next event");
        assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 2);
    }
}

/// The app reads the database times with a type that ends at 9999-12-30T22:00:00Z. An event after
/// that time made the page of its issue and the API answer 500. Now it gets the time when the
/// server received it.
#[laravel::test]
async fn an_event_after_the_last_time_of_the_app_does_not_break_its_issue(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let event_id = new_id();
        send_event(
            &app,
            &json!({"event_id": event_id, "message": "far future", "timestamp": "9999-12-31T23:59:59Z"}),
        )
        .await;
        app.process().await;

        let stored = app.payload(&event_id.clone()).await;
        assert_eq!(stored["timestamp"], stored["received_at"]);
        let event = Event::query().first().await.expect("the app reads the event").unwrap();
        assert!(event.occurred_at.is_some());
    }
}

/// The tags of an event go in with one INSERT for each 100 tags. An event with 150 tags needs
/// two statements, and each tag must be in `event_tags`.
#[laravel::test]
async fn an_event_with_150_tags_stores_each_tag(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let mut event = error_event(&new_id(), "E", "f", 1);
    let tags: serde_json::Map<String, Value> = (0..150)
        .map(|n| (format!("tag{n}"), json!(format!("value{n}"))))
        .collect();
    event["tags"] = Value::Object(tags);
    assert_eq!(send_event(&app, &event).await.status, StatusCode::ACCEPTED);
    assert_eq!(app.process().await, 1);

    assert_eq!(app.count("SELECT COUNT(*) FROM event_tags").await, 150);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM event_tags WHERE \"key\" = 'tag149' AND \"value\" = 'value149'")
            .await,
        1
    );
}

/// The HTTP call of a server key comes from the SDK, so its user agent is not the visitor.
#[laravel::test]
async fn a_server_event_does_not_get_the_user_agent_of_the_sdk(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let event = error_event(&new_id(), "E", "f", 1);
    let mut request = batch_request(INGEST_KEY, std::slice::from_ref(&event));
    request
        .headers_mut()
        .insert("user-agent", "curl/8.5.0".parse().unwrap());
    assert_eq!(app.send(request).await.status, StatusCode::ACCEPTED);
    assert_eq!(app.process().await, 1);

    let id = event["event_id"].as_str().unwrap();
    assert!(app.payload(id).await.get("request").is_none());
}

const IPHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Mobile/15E148 Safari/604.1";

/// An event of the visitor with this user agent.
fn visitor_event(user_agent: &str) -> Value {
    let mut event = error_event(&new_id(), "E", "f", 1);
    event["request"] = json!({ "headers": { "User-Agent": user_agent } });
    event
}

/// Chrome on an Android phone of this model.
fn phone(model: &str) -> Value {
    visitor_event(&format!(
        "Mozilla/5.0 (Linux; Android 15; {model}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36"
    ))
}

/// The rows of a query with one text column.
async fn texts(sql: &str) -> Vec<String> {
    let rows = laravel::db::default_connection()
        .expect("a connection")
        .query(laravel::db::AssertSqlSafe(sql.to_owned()))
        .select_as::<(String,)>()
        .await;
    rows.expect("the rows").into_iter().map(|row| row.0).collect()
}

const EVENT_CLIENTS: &str =
    "SELECT COALESCE(browser, '-') || ' ' || COALESCE(os, '-') || ' ' || COALESCE(device, '-') FROM events ORDER BY id";
const CLIENT_PAIRS: &str =
    "SELECT \"key\" || '=' || \"value\" || ' ' || CAST(last_seen_day AS TEXT) FROM issue_clients ORDER BY 1";
const DEVICES: &str = "SELECT COUNT(*) FROM issue_clients WHERE \"key\" = 'device'";
const TAG_ROWS: &str = "SELECT \"key\" || '=' || \"value\" FROM event_tags ORDER BY 1";

#[laravel::test]
async fn the_browser_the_system_and_the_device_go_to_the_event_and_to_the_pairs(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let day = "2026-12-11 00:00:00";
    let (first, second) = (visitor_event(IPHONE), visitor_event(IPHONE));
    for event in [&first, &second, &visitor_event("something else")] {
        send_event(&app, event).await;
    }
    assert_eq!(app.process().await, 3);

    assert_eq!(
        texts(EVENT_CLIENTS).await,
        ["Safari iOS iPhone", "Safari iOS iPhone", "- - -"]
    );
    let pairs = [
        format!("browser=Safari {day}"),
        format!("device=iPhone {day}"),
        format!("os=iOS {day}"),
    ];
    assert_eq!(texts(CLIENT_PAIRS).await, pairs);
    assert_eq!(texts(TAG_ROWS).await, ["tenant=acme"; 3]);
    // The payload has only the tags of the app.
    let id = first["event_id"].as_str().unwrap();
    assert_eq!(app.payload(id).await["tags"], json!({ "tenant": "acme" }));
}

#[laravel::test]
async fn a_tag_of_the_app_wins_over_the_name_from_the_user_agent(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let mut event = visitor_event(IPHONE);
    event["tags"] = json!({ "browser": "kiosk", "os": "" });
    send_event(&app, &event).await;
    assert_eq!(app.process().await, 1);

    assert_eq!(texts(EVENT_CLIENTS).await, ["- - iPhone"]);
    assert_eq!(texts(TAG_ROWS).await, ["browser=kiosk", "os="]);
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_clients").await, 1);
}

/// Anyone with the public browser key can invent a model, so an issue keeps at most 100 of them.
#[laravel::test]
async fn an_issue_keeps_at_most_100_devices(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    app.exec("UPDATE projects SET issue_limit_per_minute = NULL, updated_at = '2026-12-11 09:30:00' WHERE id = 1")
        .await;
    app.reload().await;

    for models in [0..60, 40..130, 130..150] {
        let events: Vec<Value> = models.map(|n| phone(&format!("Model {n}"))).collect();
        for part in events.chunks(100) {
            assert_eq!(
                app.send(batch_request(INGEST_KEY, part)).await.status,
                StatusCode::ACCEPTED
            );
        }
        assert_eq!(app.process().await, events.len());
    }
    assert_eq!(app.count(DEVICES).await, 100);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM issue_clients WHERE \"key\" = 'browser'")
            .await,
        1
    );
    // The event keeps its device.
    assert_eq!(
        app.count("SELECT COUNT(*) FROM events WHERE device IS NOT NULL").await,
        170
    );

    // Another issue has its own limit.
    let mut other = phone("Pixel 9");
    other["fingerprint"] = json!(["other"]);
    send_event(&app, &other).await;
    assert_eq!(app.process().await, 1);
    assert_eq!(app.count(DEVICES).await, 101);
}

/// Each tag is a row, and the public browser key can send any number of them.
#[laravel::test]
async fn an_event_writes_at_most_200_tags(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let mut event = error_event(&new_id(), "E", "f", 1);
    let mut plain = error_event(&new_id(), "E", "f", 1);
    plain["tags"] = json!({ "t1": "v" });
    event["tags"] = (0..5_000)
        .map(|n| (format!("t{n}"), json!("v")))
        .chain([("release".to_owned(), json!("tag"))])
        .collect::<serde_json::Map<_, _>>()
        .into();

    send_event(&app, &event).await;
    send_event(&app, &plain).await;
    assert_eq!(app.process().await, 2);

    assert_eq!(app.count("SELECT COUNT(*) FROM event_tags").await, 201);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM event_tags WHERE key = 'release'").await,
        1
    );
    // The tags do not change the group.
    assert_eq!(app.count("SELECT COUNT(*) FROM issues").await, 1);
}

/// The worker remembers the names of the day, so a batch with known names adds no query.
#[laravel::test]
async fn a_known_name_costs_no_query(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let queries = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&queries);
    laravel::db::listen(move |query| {
        if query.sql.contains("issue_clients") {
            count.fetch_add(1, Ordering::Relaxed);
        }
    });

    for (event, expected) in [
        // The lookup, the count and the insert.
        (visitor_event("curl/8.5.0"), 3),
        (visitor_event("curl/8.5.0"), 0),
        (visitor_event("Wget/1.21.4"), 3),
        (visitor_event("curl/8.5.0"), 0),
    ] {
        queries.store(0, Ordering::Relaxed);
        send_event(&app, &event).await;
        assert_eq!(app.process().await, 1);
        assert_eq!(queries.load(Ordering::Relaxed), expected);
    }
    assert_eq!(app.count("SELECT COUNT(*) FROM issue_clients").await, 2);
}

/// The retention reads the last day of a pair.
#[laravel::test]
async fn a_pair_keeps_the_day_of_its_newest_event(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    for (now, day) in [
        ("2026-12-11T10:00:00Z", "2026-12-11 00:00:00"),
        ("2026-12-13T10:00:00Z", "2026-12-13 00:00:00"),
        ("2026-12-12T10:00:00Z", "2026-12-13 00:00:00"),
    ] {
        app.set_time(now);
        send_event(&app, &visitor_event("curl/8.5.0")).await;
        assert_eq!(app.process().await, 1);
        assert_eq!(texts(CLIENT_PAIRS).await, [format!("browser=curl {day}")]);
    }
}

/// The ingest reads the first index entry from a user and an issue. The collation of the database
/// gives that order, so ids that are almost the same must stay different users.
#[laravel::test]
async fn the_user_count_keeps_ids_that_are_almost_the_same_apart(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let users = [
        "b", "B", "a", "ána", "ana", "Ana", "an-a", "an a", "10", "9", "a", "Ana", "an-a", "9",
    ];
    let mut events: Vec<Value> = Vec::new();
    for (function, ids) in [("pay", &users[..]), ("refund", &["Ana", "zoe", "Ana"][..])] {
        for id in ids {
            let mut event = error_event(&new_id(), "UserError", function, 1);
            event["user"]["id"] = json!(id);
            events.push(event);
        }
        let mut event = error_event(&new_id(), "UserError", function, 1);
        event.as_object_mut().unwrap().remove("user");
        events.push(event);
    }

    // One record for each event: the ingest reads the users of the records before it.
    for event in &events {
        assert_eq!(send_event(&app, event).await.status, StatusCode::ACCEPTED);
        app.process().await;
    }

    let users_seen = "SELECT users_seen FROM issues WHERE culprit LIKE";
    assert_eq!(app.count(&format!("{users_seen} '%pay%'")).await, 10);
    assert_eq!(app.count(&format!("{users_seen} '%refund%'")).await, 2);
}

/// The search finds the users and the path of each issue. The key of a user is its id, else its
/// username, else its email, and `users_seen` counts it one time.
#[laravel::test]
async fn the_worker_stores_the_users_and_the_path_of_each_issue(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let event = |user: Value| {
            let mut event = error_event(&new_id(), "KeyError", "refund", 10);
            event["user"] = user;
            event["request"] = json!({"url": "https://shop.example.com/orders/5531?page=2"});
            event
        };
        for user in [
            json!({"email": "Ana@example.com"}),
            json!({"email": "ana@example.com"}),
            json!({"username": "Bo", "email": "bo@example.com"}),
        ] {
            send_event(&app, &event(user)).await;
        }
        app.process().await;
        send_event(&app, &event(json!({"email": "ana@example.com"}))).await;
        app.process().await;

        assert_eq!(app.count("SELECT users_seen FROM issues").await, 2);
        for value in ["ana@example.com", "bo", "bo@example.com"] {
            let rows = format!("SELECT COUNT(*) FROM issue_terms WHERE kind = 'user' AND value = '{value}'");
            assert_eq!(app.count(&rows).await, 1, "{value}");
        }
        assert_eq!(
            app.text("SELECT value FROM issue_terms WHERE kind = 'path'")
                .await
                .as_deref(),
            Some("/orders/{id}")
        );
        // The tag filter of Postgres reads `event_tags`, so the table has no tag there.
        assert_eq!(
            app.text("SELECT value FROM issue_terms WHERE kind = 't:tenant'")
                .await
                .as_deref(),
            (app.backend != Backend::Postgres).then_some("acme")
        );
    }
}

/// A browser key is public, so the names of one issue have a limit: the environments that it has
/// stay, and its newest releases stay.
#[laravel::test]
async fn an_issue_keeps_a_limited_number_of_environments_and_releases(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let event = |environment: String, release: &str| {
            let mut event = error_event(&new_id(), "KeyError", "refund", 10);
            event["environment"] = json!(environment);
            event["release"] = json!(release);
            event
        };
        send_event(&app, &event("production".to_owned(), "shop@1")).await;
        app.process().await;
        let events: Vec<Value> = (0..105).map(|n| event(format!("env-{n}"), "shop@1")).collect();
        for event in &events {
            send_event(&app, event).await;
        }
        app.process().await;
        assert_eq!(app.count("SELECT COUNT(*) FROM issue_environments").await, 100);
        assert_eq!(
            app.count("SELECT COUNT(*) FROM issue_environments WHERE environment = 'production'")
                .await,
            1
        );

        app.exec(
            "INSERT INTO issue_releases (project_id, issue_id, \"release\") \
             WITH RECURSIVE n(i) AS (SELECT 2 UNION ALL SELECT i + 1 FROM n WHERE i < 1000) \
             SELECT 1, (SELECT id FROM issues), 'old-' || i FROM n",
        )
        .await;
        send_event(&app, &event("production".to_owned(), "shop@2")).await;
        app.process().await;
        assert_eq!(app.count("SELECT COUNT(*) FROM issue_releases").await, 1000);
        assert_eq!(
            app.count("SELECT COUNT(*) FROM issue_releases WHERE \"release\" = 'shop@2'")
                .await,
            1
        );
    }
}

/// A person can send 1,000 invented releases with a browser key. The releases of the app stay: a
/// release with a deploy or a source map never goes, and of the other ones the newest goes first.
#[laravel::test]
async fn invented_releases_do_not_remove_the_releases_of_the_app(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let event = |release: &str| {
            let mut event = error_event(&new_id(), "KeyError", "refund", 10);
            event["release"] = json!(release);
            event
        };
        for release in ["shop@deployed", "shop@mapped", "shop@plain"] {
            send_event(&app, &event(release)).await;
        }
        app.process().await;
        app.exec(
            "INSERT INTO deploys (project_id, release_id, client_id, environment, deployed_at, created_at) \
             SELECT 1, id, '00000000-0000-7000-8000-000000000001', 'production', CURRENT_TIMESTAMP, \
             CURRENT_TIMESTAMP FROM releases WHERE version = 'shop@deployed'",
        )
        .await;
        app.exec(
            "INSERT INTO source_maps (project_id, release_id, name, source_file, sha256, size, created_at, updated_at) \
             SELECT 1, id, 'app.js', 'app.js', 'x', 1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP FROM releases \
             WHERE version = 'shop@mapped'",
        )
        .await;

        // 997 invented releases fill the issue to its limit. The events would pass the rate limit.
        app.exec(
            "INSERT INTO releases (project_id, version, created_at, updated_at) \
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 997) \
             SELECT 1, 'fake-' || i, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP FROM n",
        )
        .await;
        app.exec(
            "INSERT INTO issue_releases (project_id, issue_id, \"release\") \
             SELECT 1, (SELECT id FROM issues), version FROM releases WHERE version LIKE 'fake-%'",
        )
        .await;
        for release in ["fake-a", "fake-b", "shop@now"] {
            send_event(&app, &event(release)).await;
            app.process().await;
        }

        assert_eq!(app.count("SELECT COUNT(*) FROM issue_releases").await, 1000);
        for release in ["shop@deployed", "shop@mapped", "shop@plain", "shop@now"] {
            let rows = format!("SELECT COUNT(*) FROM issue_releases WHERE \"release\" = '{release}'");
            assert_eq!(app.count(&rows).await, 1, "{release}");
        }
    }
}

/// One issue with the releases `<prefix>1` to `<prefix><count>`, in the order of their numbers.
async fn issue_with_releases(app: &mut TestApp, prefix: &str, count: u32) {
    let mut first = error_event(&new_id(), "KeyError", "refund", 10);
    first.as_object_mut().expect("an object").remove("release");
    send_event(app, &first).await;
    app.process().await;
    add_releases(app, prefix, count).await;
}

/// Adds releases to the issue with SQL, up to the limit of an issue.
async fn add_releases(app: &TestApp, prefix: &str, count: u32) {
    app.exec(&format!(
        "INSERT INTO releases (project_id, version, created_at, updated_at) \
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {count}) \
         SELECT 1, '{prefix}' || i, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP FROM n ORDER BY i"
    ))
    .await;
    app.exec(&format!(
        "INSERT INTO issue_releases (project_id, issue_id, \"release\") \
         SELECT 1, (SELECT id FROM issues), version FROM releases WHERE version LIKE '{prefix}%'"
    ))
    .await;
}

/// Sends one event of the issue for each release, in order.
async fn send_releases(app: &mut TestApp, releases: impl IntoIterator<Item = String>) {
    for release in releases {
        let mut event = error_event(&new_id(), "KeyError", "refund", 10);
        event["release"] = json!(release);
        assert_eq!(send_event(app, &event).await.status, StatusCode::ACCEPTED);
    }
    app.process().await;
}

/// How many of the releases `<prefix><first>` to `<prefix><last>` the issue has.
async fn releases_of_issue(app: &TestApp, prefix: &str, first: u32, last: u32) -> i64 {
    let names: Vec<String> = (first..=last).map(|n| format!("'{prefix}{n}'")).collect();
    app.count(&format!(
        "SELECT COUNT(*) FROM issue_releases WHERE \"release\" IN ({})",
        names.join(", ")
    ))
    .await
}

/// A long normal life: the issue keeps its oldest 500 releases and its newest 500.
#[laravel::test]
async fn an_issue_keeps_its_oldest_and_its_newest_releases(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        issue_with_releases(&mut app, "r-", 1000).await;

        send_releases(&mut app, (1001..=1200).map(|n| format!("r-{n}"))).await;

        assert_eq!(app.count("SELECT COUNT(*) FROM issue_releases").await, 1000);
        assert_eq!(releases_of_issue(&app, "r-", 1, 500).await, 500);
        assert_eq!(releases_of_issue(&app, "r-", 501, 700).await, 0);
        assert_eq!(releases_of_issue(&app, "r-", 701, 1200).await, 500);
    }
}

/// A browser key is public. 1,500 invented releases do not remove the releases that the issue had,
/// and a real release that comes after them is still there after 100 more.
#[laravel::test]
async fn a_flood_of_releases_does_not_remove_the_old_and_the_next_releases(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        issue_with_releases(&mut app, "real-", 100).await;
        add_releases(&app, "fake-", 900).await;

        send_releases(&mut app, (901..=1500).map(|n| format!("fake-{n}"))).await;

        assert_eq!(releases_of_issue(&app, "real-", 1, 100).await, 100);

        send_releases(&mut app, ["today-1".to_owned()]).await;
        send_releases(&mut app, (1501..=1600).map(|n| format!("fake-{n}"))).await;

        assert_eq!(releases_of_issue(&app, "today-", 1, 1).await, 1);
        assert_eq!(releases_of_issue(&app, "real-", 1, 100).await, 100);
        assert_eq!(app.count("SELECT COUNT(*) FROM issue_releases").await, 1000);
    }
}

/// **Hide email addresses** keeps `user.email` (docs/event-model.md, "Email addresses"), so the search
/// finds the user by it, in a new event and in an old one.
#[laravel::test]
async fn the_search_finds_the_email_of_a_user_when_the_project_hides_addresses(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        app.exec("UPDATE projects SET hide_emails = TRUE WHERE id = 1").await;
        app.reload().await;
        let mut event = error_event(&new_id(), "KeyError", "refund", 10);
        event["user"] = json!({"email": "ana@example.com"});
        send_event(&app, &event).await;
        app.process().await;

        assert_eq!(issues_of_user("ana@example.com").await, 1, "a new event");
        // The job that adds the old events reads the same event.
        app.exec("DELETE FROM issue_terms").await;
        app.exec(
            "UPDATE search_backfill SET first_event_id = 0, end_event_id = 0, before_event_id = 0, finished_at = NULL",
        )
        .await;
        index_old_events(10).await.expect("the job reads the event");
        assert_eq!(issues_of_user("ana@example.com").await, 1, "an old event");
    }
}

/// The issues of project 1 that the search finds by this user.
async fn issues_of_user(user: &str) -> u64 {
    let query = QueryParams::parse(Some(&format!("user={user}")));
    let filters = IssueFilters::from_params(&query).expect("valid filters");

    issue_search::search(ProjectId::from(1), &filters)
        .await
        .expect("the search")
        .count()
        .await
        .expect("the count")
}
