//! Property tests of the normalization, the scrubber, the trim and the
//! grouping. proptest makes many random inputs for each property and
//! shrinks a failing input to a small one.

#![expect(clippy::unwrap_used, reason = "the test helpers stop the test on the first failure")]

use ingest_core::grouping::{self, Grouping, Version};
use ingest_core::limits::MAX_EVENT_BYTES;
use ingest_core::model::{Endpoint, Event, FILTERED};
use ingest_core::normalize::mothtrap::{self, Batch};
use ingest_core::normalize::{self, Received};
use ingest_core::scrub::Scrubber;
use ingest_core::{time, trim};
use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

/// The hashes of version 1, with the title and the culprit.
fn group(event: &Event) -> Grouping {
    let (fingerprint, secondary_hash) = grouping::hashes(event, Version::One);
    Grouping {
        fingerprint,
        secondary_hash,
        ..grouping::group(event)
    }
}

/// The words of the default rule 3, as in `scrub.rs`.
const SENSITIVE_WORDS: [&str; 20] = [
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "access_key",
    "auth",
    "credentials",
    "cookie",
    "session",
    "csrf",
    "xsrf",
    "private_key",
    "client_secret",
    "credit_card",
    "card_number",
    "cvv",
    "ssn",
];

/// The keys of the v1 event item, so that the random values reach the code
/// of each field.
const KEYS: [&str; 46] = [
    "exceptions",
    "type",
    "value",
    "module",
    "mechanism",
    "stacktrace",
    "frames",
    "file",
    "abs_path",
    "function",
    "line",
    "column",
    "in_app",
    "context",
    "pre",
    "post",
    "vars",
    "message",
    "template",
    "params",
    "formatted",
    "timestamp",
    "breadcrumbs",
    "category",
    "level",
    "data",
    "user",
    "ip_address",
    "request",
    "url",
    "query",
    "headers",
    "cookies",
    "env",
    "body",
    "contexts",
    "device",
    "simulator",
    "trace",
    "trace_id",
    "tags",
    "extra",
    "fingerprint",
    "sdk",
    "password",
    "X-Api-Key",
];

fn received() -> Received {
    Received {
        event_id: "7c9e6679-7425-44de-944b-e07fc1f90ae7".into(),
        received_at: time::parse_text("2026-12-11T10:00:01Z").unwrap(),
        client_ip: Some("203.0.113.9".into()),
        user_agent: None,
        endpoint: Endpoint::Batch,
    }
}

fn key() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => proptest::sample::select(&KEYS[..]).prop_map(str::to_owned),
        1 => "[a-zA-Z_ -]{0,12}",
    ]
}

fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        "\\PC{0,24}",
        Just("4111 1111 1111 1111".to_owned()),
        Just("{\"password\":\"p\",\"a\":[1,".to_owned()),
        Just("user=ana&token=t".to_owned()),
        Just("+262142-12-31T23:59:59.9999999".to_owned()),
        Just("{closure:App\\Svc::call():9}".to_owned()),
    ]
}

fn json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<f64>().prop_map(|number| json!(number)),
        text().prop_map(Value::from),
    ];
    leaf.prop_recursive(6, 96, 8, |inner| {
        prop_oneof![
            vec(inner.clone(), 0..8).prop_map(Value::Array),
            btree_map(key(), inner, 0..8).prop_map(|map| Value::Object(map.into_iter().collect())),
        ]
    })
}

/// A random v1 event item: an object with some of the known keys.
fn v1_input() -> impl Strategy<Value = Value> {
    btree_map(key(), json(), 0..10).prop_map(|map| Value::Object(map.into_iter().collect()))
}

fn v1_event(raw: &Value) -> Event {
    mothtrap::normalize(raw, &Batch::default(), &received()).unwrap()
}

/// True when the key is one of the names in `KEYS` and has a default word. A random name can have
/// the letters of a word, for example `Assnu`.
fn sensitive(key: &str) -> bool {
    let normal = key.to_lowercase().replace(['-', ' '], "_");
    KEYS.contains(&key) && SENSITIVE_WORDS.iter().any(|word| normal.contains(word))
}

/// `null`, `true`, `false` and an empty value are never a secret.
fn plain(value: &Value) -> bool {
    [json!(null), json!(true), json!(false), json!(""), json!([]), json!({})].contains(value)
}

/// Each sensitive key in the free-form value has `[Filtered]`. The walk
/// stops at a filtered value.
fn no_sensitive_value(value: &Value, path: &str) -> Result<(), String> {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let path = format!("{path}.{key}");
                if sensitive(key) {
                    if value != FILTERED && !plain(value) {
                        return Err(format!("{path} = {value}"));
                    }
                } else {
                    no_sensitive_value(value, &path)?;
                }
            }
            Ok(())
        }
        Value::Array(items) => items.iter().try_for_each(|item| no_sensitive_value(item, path)),
        _ => Ok(()),
    }
}

fn frame(function: &str, lineno: u64, in_app: bool) -> Value {
    json!({"file": "app/f.php", "abs_path": "/srv/app/app/f.php", "function": function,
           "line": lineno, "in_app": in_app})
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn the_normalization_never_panics(raw in json(), object in v1_input(), sdk in json(), sent_at in text()) {
        let batch = Batch { sdk: Some(sdk), sent_at: Some(sent_at) };
        let _ = mothtrap::normalize(&raw, &batch, &received());
        let _ = mothtrap::normalize(&object, &batch, &received());
    }

    #[test]
    fn the_scrubber_never_fails_on_a_normalized_event(object in v1_input(), words in vec(key(), 0..4)) {
        let rules = Value::Array(words.into_iter().map(Value::from).collect());
        let scrubber = Scrubber::new(true, Some(&rules));
        prop_assert!(scrubber.scrub(v1_event(&object)).is_ok());
    }

    #[test]
    fn the_scrubber_is_idempotent(object in v1_input()) {
        let scrubber = Scrubber::defaults();
        let once = scrubber.scrub(v1_event(&object)).unwrap();
        let twice = scrubber.scrub(once.clone()).unwrap();
        prop_assert_eq!(once, twice);
    }

    #[test]
    fn no_sensitive_key_keeps_its_value(
        extra in btree_map(key(), json(), 0..8),
        data in btree_map(key(), json(), 0..8),
        context in btree_map(key(), json(), 0..8),
    ) {
        let raw = json!({
            "extra": Value::Object(extra.into_iter().collect::<Map<_, _>>()),
            "request": {"body": Value::Object(data.into_iter().collect::<Map<_, _>>())},
            "contexts": {"app": Value::Object(context.into_iter().collect::<Map<_, _>>())},
        });
        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(v1_event(&raw)).unwrap()).unwrap();
        for (path, value) in [
            ("extra", &scrubbed["extra"]),
            ("request.data", &scrubbed["request"]["data"]),
            ("contexts.app", &scrubbed["contexts"]["app"]),
        ] {
            prop_assert!(no_sensitive_value(value, path).is_ok(), "{:?}", no_sensitive_value(value, path));
        }
    }

    #[test]
    fn grouping_ignores_line_numbers_and_vendor_closure_lines(
        names in vec("[A-Za-z]{1,8}", 1..6),
        lines in vec(0_u64..10_000, 6),
        in_app in vec(any::<bool>(), 6),
        closure_lines in vec(1_u32..1000, 2),
    ) {
        let frames = |lines: &[u64], closure_line: u32| -> Vec<Value> {
            names
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    let function = if index % 2 == 0 {
                        format!("App\\{name}::{{closure:App\\{name}::run():{closure_line}}}")
                    } else {
                        format!("App\\{name}::handle")
                    };
                    frame(&function, lines[index], in_app[index])
                })
                .collect()
        };
        let event = |lines: &[u64], closure_line: u32| {
            v1_event(&json!({"exceptions": [{"type": "E", "value": "v", "frames": frames(lines, closure_line)}]}))
        };
        let reversed: Vec<u64> = lines.iter().rev().copied().collect();
        let a = group(&event(&lines, closure_lines[0]));
        let b = group(&event(&reversed, closure_lines[1]));
        prop_assert_eq!(a.fingerprint, b.fingerprint);
        prop_assert_eq!(a.secondary_hash, b.secondary_hash);
    }

    #[test]
    fn cut_keeps_the_char_limit(text in "\\PC{0,64}", max in 3_usize..40) {
        let cut = normalize::cut(&text, max);
        prop_assert!(cut.chars().count() <= max);
        prop_assert_eq!(&cut, &normalize::cut_owned(text.clone(), max));
        if text.chars().count() <= max {
            prop_assert_eq!(&cut, &text);
        } else {
            prop_assert_eq!(cut.chars().count(), max);
            prop_assert!(cut.ends_with("..."));
        }
    }
}

proptest! {
    // Each case serializes events of up to 1 MiB several times, so it has fewer cases.
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn after_fit_the_event_is_at_most_1_mib(
        extra in 0_usize..700_000,
        vars in 0_usize..700_000,
        crumbs in 0_usize..120,
        value in 0_usize..1_200_000,
    ) {
        let raw = json!({
            "exceptions": [{"type": "E", "value": "v".repeat(value % 8000),
                "frames": [{"in_app": true, "vars": {"big": "x".repeat(vars % 1000)}}]}],
            "extra": (0..extra / 1000).map(|n| (format!("k{n}"), json!("e".repeat(1000)))).collect::<Map<_, _>>(),
            "breadcrumbs": (0..crumbs).map(|n| json!({"message": format!("crumb {n}")})).collect::<Vec<_>>(),
        });
        let mut event = v1_event(&raw);
        if trim::fit(&mut event) {
            prop_assert!(trim::size(&event) <= MAX_EVENT_BYTES);
        } else {
            prop_assert!(trim::size(&event) > MAX_EVENT_BYTES);
        }
    }
}
