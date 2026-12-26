//! `debug_meta` of protocol 1.4: the debug ids of the JavaScript files in the stack. The ids come from
//! a public browser key, so a bad value never refuses the event and never costs much.

#![expect(clippy::unwrap_used, reason = "the test helpers stop the test on the first failure")]

use ingest_core::model::{Endpoint, Event};
use ingest_core::normalize::Received;
use ingest_core::normalize::mothtrap::{Batch, normalize};
use ingest_core::scrub::Scrubber;
use ingest_core::{finish, symbolicate, time, values};
use serde_json::{Value, json};

const URL: &str = "https://shop.example.com/build/assets/app-3f9c2a1b.js";
const ID: &str = "4243120c-7acc-5cbc-86b7-c8a07c9c045b";
const OTHER_ID: &str = "85314830-023f-4cf1-a267-535f4e37bb17";

fn event(debug_meta: &Value) -> Event {
    let data = json!({
        "platform": "javascript",
        "exceptions": [{ "type": "Error", "message": "m", "frames": [
            { "function": "e", "file": URL, "abs_path": URL, "line": 1, "column": 48 },
        ]}],
        "debug_meta": debug_meta,
    });
    let received = Received {
        event_id: "f0e1d2c3-b4a5-4968-8776-655443322110".into(),
        received_at: time::parse_text("2026-12-26T10:00:00Z").unwrap(),
        endpoint: Endpoint::Batch,
        client_ip: None,
        user_agent: None,
    };
    normalize(&data, &Batch::default(), &received).unwrap()
}

fn image(code_file: &str, debug_id: &str) -> Value {
    json!({ "type": "sourcemap", "code_file": code_file, "debug_id": debug_id })
}

/// The images of the model as (`code_file`, `debug_id`).
fn images(debug_meta: &Value) -> Vec<(String, String)> {
    let images = event(debug_meta).debug_meta.map(|meta| meta.images).unwrap_or_default();
    images
        .into_iter()
        .map(|image| (image.code_file, image.debug_id))
        .collect()
}

#[test]
fn an_event_keeps_the_debug_id_of_a_file() {
    let kept = images(&json!({ "images": [image(URL, "4243120C7ACC5CBC86B7C8A07C9C045B")] }));

    assert_eq!(kept, [(URL.to_owned(), ID.to_owned())], "the id is a lowercase UUID");
}

#[test]
fn a_bad_image_goes_and_the_good_image_stays() {
    let kept = images(&json!({ "images": [
        null,
        "text",
        {},
        { "type": "macho", "code_file": URL, "debug_id": OTHER_ID },
        { "code_file": URL, "debug_id": OTHER_ID },
        { "type": "sourcemap", "debug_id": OTHER_ID },
        { "type": "sourcemap", "code_file": 7, "debug_id": OTHER_ID },
        image("", OTHER_ID),
        image(&format!("https://a.example/{}.js", "a".repeat(1_024)), OTHER_ID),
        image(URL, "not-a-uuid"),
        { "type": "sourcemap", "code_file": URL, "debug_id": 7 },
        image(URL, ID),
    ]}));

    assert_eq!(kept, [(URL.to_owned(), ID.to_owned())]);
}

#[test]
fn a_bad_debug_meta_is_no_debug_meta() {
    for bad in [
        json!(null),
        json!(1),
        json!("x"),
        json!([image(URL, ID)]),
        json!({}),
        json!({ "images": {} }),
        json!({ "images": [] }),
        json!({ "images": [image(URL, "x")] }),
    ] {
        assert_eq!(event(&bad).debug_meta, None, "{bad}");
    }
}

#[test]
fn the_first_image_of_a_file_wins() {
    let kept = images(&json!({ "images": [image(URL, ID), image(URL, OTHER_ID)] }));

    assert_eq!(kept, [(URL.to_owned(), ID.to_owned())]);
}

/// The lookup of a frame does not read the query, and a query can have a token.
#[test]
fn a_file_has_no_query_and_no_fragment() {
    let kept = images(&json!({ "images": [
        image(&format!("{URL}?token=CanaryZq91xx#a"), ID),
        image(URL, OTHER_ID),
        image("?v=1", OTHER_ID),
    ]}));

    assert_eq!(kept, [(URL.to_owned(), ID.to_owned())]);
}

/// 100 is the limit of the protocol. The server does not read the images after them.
#[test]
fn an_event_keeps_the_first_100_images() {
    let many: Vec<Value> = (0..5_000)
        .map(|n| image(&format!("https://a.example/{n}.js"), ID))
        .collect();

    let kept = images(&json!({ "images": many }));

    assert_eq!(kept.len(), symbolicate::MAX_DEBUG_IMAGES);
    assert_eq!(kept[99].0, "https://a.example/99.js");
}

/// The worker asks the database only for the files that the stack has.
#[test]
fn only_the_files_of_the_stack_need_a_map() {
    let event = event(&json!({ "images": [image("https://a.example/other.js", OTHER_ID), image(URL, ID)] }));

    assert_eq!(symbolicate::needed_debug_ids(&event), [ID]);
    assert!(symbolicate::can_change(&event), "a debug id is enough, with no release");
}

#[test]
fn an_event_with_no_image_of_its_stack_needs_no_map() {
    let event = event(&json!({ "images": [image("https://a.example/other.js", OTHER_ID)] }));

    assert_eq!(symbolicate::needed_debug_ids(&event), [] as [String; 0]);
    assert!(!symbolicate::can_change(&event));
}

/// The ids do not change the issue. The scrubber keeps them.
#[test]
fn the_ids_do_not_change_the_issue() {
    let scrubber = Scrubber::defaults();
    let (with, with_hashes) = finish::finish(event(&json!({ "images": [image(URL, ID)] })), &scrubber).unwrap();
    let (_, without_hashes) = finish::finish(event(&json!(null)), &scrubber).unwrap();

    assert_eq!(with_hashes, without_hashes);
    assert_eq!(with.debug_meta.unwrap().images[0].debug_id, ID);
}

/// A read of a stored event cuts nothing that the ingest kept, also when the event is full.
#[test]
fn a_read_of_a_full_event_keeps_the_images() {
    let images: Vec<Value> = (0..100)
        .map(|n| image(&format!("https://a.example/{n}.js"), ID))
        .collect();
    let mut event = event(&json!({ "images": images }));
    event.extra = json!({ "rows": vec![1; 49_990] }).as_object().cloned();
    values::limit(&mut event);

    let json = serde_json::to_vec(&event).unwrap();
    let (read, omitted) = values::read(&json).unwrap();

    assert_eq!(omitted, 0);
    assert_eq!(read["debug_meta"]["images"].as_array().unwrap().len(), 100);
}
