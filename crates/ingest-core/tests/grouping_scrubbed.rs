//! The PII rules filter the message of an event before the grouping reads it, so a change of a rule
//! can move an error to a new issue. The texts for the hash keep the rules of v0.10.0
//! (`Place::Hash`). If a test here fails, the change is wrong, not the file.
//!
//! `tests/fixtures/grouping/scrubbed.jsonl` has a text for each rule that v0.11.0 changed or added,
//! and the hashes that the code of the tag v0.10.0 gave.

#![expect(clippy::expect_used, reason = "the test helpers stop the test on the first failure")]

mod support;

use ingest_core::finish::finish;
use ingest_core::grouping::Old;
use ingest_core::scrub::Scrubber;
use serde::Deserialize;
use serde_json::Value;
use support::{event, fixtures};

/// The fingerprint and the secondary hash.
type Hashes = (String, Option<String>);

#[derive(Deserialize)]
struct Scrubbed {
    /// The PII rules of the project.
    rules: Option<Value>,
    sdk: Value,
    data: Value,
    version_1: Hashes,
    version_2: Hashes,
}

#[test]
fn the_pii_rules_do_not_change_the_hashes_of_v0_10_0() {
    let text = std::fs::read_to_string(fixtures("grouping/scrubbed.jsonl")).expect("the scrubbed events");
    let mut wrong = Vec::new();
    let mut count = 0;
    for line in text.lines() {
        let scrubbed: Scrubbed = serde_json::from_str(line).expect("a scrubbed event");
        for hides_emails in [false, true] {
            let scrubber = Scrubber::new(true, scrubbed.rules.as_ref()).with_hidden_emails(hides_emails);
            let event = event(&scrubbed.data, &scrubbed.sdk, None).expect("a valid event");
            let (event, grouping) = finish(event, &scrubber).expect("the event has a row");
            let version_1 = Old::new(event).hashes();
            let version_2 = (grouping.fingerprint, grouping.secondary_hash);
            if version_1 != scrubbed.version_1 || version_2 != scrubbed.version_2 {
                wrong.push(format!("hide_emails {hides_emails}: {}", scrubbed.data));
            }
        }
        count += 1;
    }
    assert!(count >= 50, "{count} events");
    assert!(wrong.is_empty(), "{} hashes changed\n{}", wrong.len(), wrong.join("\n"));
}
