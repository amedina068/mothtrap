//! "Event too large": the worker removes parts of an event until its JSON
//! is 1 MiB or smaller.

use crate::limits::MAX_EVENT_BYTES;
use crate::model::{Event, Frame};
use crate::normalize::mothtrap::SERVER_CONTEXT;

/// The breadcrumbs that step 4 keeps.
const KEEP_BREADCRUMBS: usize = 10;

/// Removes parts of the event in the order of the document. Returns false
/// when the event is still too large, and the worker must drop it.
pub fn fit(event: &mut Event) -> bool {
    let steps: [fn(&mut Event); 7] = [
        |e| for_each_frame(e, |f| f.vars = None),
        |e| {
            e.raw_stacktrace = None;
            for value in e.exception.iter_mut().flat_map(|list| list.values.iter_mut()) {
                value.raw_stacktrace = None;
            }
        },
        |e| {
            if let Some(request) = e.request.as_mut() {
                request.data = None;
            }
        },
        |e| e.extra = None,
        |e| {
            if let Some(crumbs) = e.breadcrumbs.as_mut()
                && crumbs.len() > KEEP_BREADCRUMBS
            {
                crumbs.drain(..crumbs.len() - KEEP_BREADCRUMBS);
            }
        },
        |e| {
            for_each_frame(e, |f| {
                f.pre_context = None;
                f.post_context = None;
            });
        },
        |e| {
            if let Some(contexts) = e.contexts.as_mut() {
                // The facts of the server are small, and say what the event does not have.
                contexts.other.retain(|name, _| name == SERVER_CONTEXT);
            }
        },
    ];

    if size(event) <= MAX_EVENT_BYTES {
        return true;
    }
    for step in steps {
        step(event);
        if size(event) <= MAX_EVENT_BYTES {
            return true;
        }
    }
    false
}

/// The size of the event JSON in bytes. It counts the bytes and keeps no
/// copy of the JSON.
pub fn size(event: &Event) -> usize {
    let mut counter = ByteCounter(0);
    match serde_json::to_writer(&mut counter, event) {
        Ok(()) => counter.0,
        Err(_) => usize::MAX,
    }
}

/// A writer that only counts the bytes.
struct ByteCounter(usize);

impl std::io::Write for ByteCounter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(bytes.len());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn for_each_frame(event: &mut Event, mut change: impl FnMut(&mut Frame)) {
    if let Some(list) = event.exception.as_mut() {
        for value in &mut list.values {
            if let Some(stacktrace) = value.stacktrace.as_mut() {
                stacktrace.frames.iter_mut().for_each(&mut change);
            }
        }
    }
    if let Some(stacktrace) = event.stacktrace.as_mut() {
        stacktrace.frames.iter_mut().for_each(&mut change);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(extra_bytes: usize, vars_bytes: usize) -> Event {
        serde_json::from_value(json!({
            "event_id": "f0e1d2c3-b4a5-4968-8776-655443322110",
            "timestamp": "2026-12-11T10:40:00.000000Z",
            "received_at": "2026-12-11T10:40:00.120000Z",
            "platform": "php",
            "level": "error",
            "exception": {"values": [{"type": "E", "stacktrace": {"frames": [
                {"in_app": true, "vars": {"big": "v".repeat(vars_bytes)}}
            ]}}]},
            "extra": {"big": "x".repeat(extra_bytes)},
            "source": {"protocol": "sentry", "endpoint": "envelope"},
        }))
        .unwrap()
    }

    #[test]
    fn a_small_event_does_not_change() {
        let mut small = event(10, 10);
        let before = small.clone();
        assert!(fit(&mut small));
        assert_eq!(small, before);
    }

    #[test]
    fn the_steps_run_in_order_until_the_event_fits() {
        let mut large = event(600_000, 600_000);
        assert!(fit(&mut large));
        let json = serde_json::to_value(&large).unwrap();
        assert!(json["exception"]["values"][0]["stacktrace"]["frames"][0]["vars"].is_null());
        // The vars were enough, so extra stays.
        assert_eq!(json["extra"]["big"].as_str().map(str::len), Some(600_000));
    }

    /// The facts of the server say what the event does not have, for example
    /// the number of the tags over the limit.
    #[test]
    fn the_last_step_keeps_the_facts_of_the_server() {
        let mut large = event(0, 0);
        large.contexts = serde_json::from_value(json!({
            "mothtrap": {"tags_omitted": 7},
            "cart": {"big": "c".repeat(1_100_000)},
        }))
        .unwrap();
        assert!(fit(&mut large));

        let contexts = serde_json::to_value(&large.contexts).unwrap();
        assert_eq!(contexts, json!({"mothtrap": {"tags_omitted": 7}}));
    }

    #[test]
    fn an_event_that_stays_too_large_is_refused() {
        let mut large = event(0, 0);
        large.exception.as_mut().unwrap().values[0].value = Some("v".repeat(2_000_000));
        assert!(!fit(&mut large));
    }

    #[test]
    fn size_is_the_length_of_the_json() {
        let event = event(1234, 56);
        assert_eq!(size(&event), serde_json::to_vec(&event).unwrap().len());
    }
}
