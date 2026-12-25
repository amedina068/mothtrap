//! A batch with large records. The worker prepares it in groups by the size of the records
//! (`pipeline::worker::PREPARE_BYTES`), so the trees of the large events do not stay in memory at
//! the same time. The result of a batch does not change with the groups: the order of the events,
//! the counts and the hashes are the same as for one event in each batch.

use crate::ingest_support::*;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// An event of about 600 KB, so two of them do not fit one group of the worker.
fn large_event(ty: &str, function: &str) -> Value {
    let mut event = error_event(&new_id(), ty, function, 10);
    event["extra"] = json!({ "numbers": vec![1; 300_000] });
    event
}

/// Small and large events, two of them with the same error, and one event that the SDK sends two
/// times.
fn events() -> Vec<Value> {
    let first = error_event(&new_id(), "KeyError", "refund", 10);

    vec![
        first.clone(),
        large_event("KeyError", "refund"),
        error_event(&new_id(), "ValueError", "pay", 20),
        large_event("TypeError", "ship"),
        large_event("ValueError", "pay"),
        first,
        error_event(&new_id(), "TypeError", "ship", 30),
    ]
}

/// The columns of each event of the project and of its issue, in the order of the rows.
async fn rows(project_id: i64) -> Vec<String> {
    db::query!(
        "SELECT CAST(e.event_id AS TEXT) || ' ' || i.title || ' ' || i.fingerprint || ' ' || CAST(e.payload_size AS TEXT) \
         || ' seen ' || CAST(i.times_seen AS TEXT) || ' users ' || CAST(i.users_seen AS TEXT) \
         FROM events e JOIN issues i ON i.id = e.issue_id WHERE e.project_id = {project_id} ORDER BY e.id"
    )
    .select_as::<String>()
    .await
    .expect("the events")
}

#[laravel::test]
async fn a_batch_with_large_events_gives_the_same_rows_as_one_event_in_each_batch(laravel: Application) {
    for mut app in TestApp::all(&laravel).await {
        let events = events();

        // Project 1: all the events in one batch.
        let answer = app.send(batch_request(INGEST_KEY, &events)).await;
        assert!(answer.status.is_success(), "{}", answer.text);
        assert_eq!(app.process().await, events.len());

        // Project 2: the same events, one event in each batch.
        for event in &events {
            let answer = app
                .send(batch_request(OTHER_PROJECT_KEY, std::slice::from_ref(event)))
                .await;
            assert!(answer.status.is_success(), "{}", answer.text);
            assert_eq!(app.process().await, 1);
        }

        let together = rows(1).await;
        assert_eq!(together.len(), 6, "{together:#?}");
        assert_eq!(together, rows(2).await);
        let sent: Vec<&str> = events
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 5)
            .map(|(_, event)| event["event_id"].as_str().expect("an id"))
            .collect();
        let stored: Vec<&str> = together.iter().map(|row| &row[..36]).collect();
        assert_eq!(stored, sent);
        let report = app.state.metrics().report(&app.state.now(), app.state.spool());
        assert_eq!(report["totals"]["duplicates"], 2);
    }
}
