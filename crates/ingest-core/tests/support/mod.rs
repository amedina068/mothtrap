//! The events of the grouping tests: the events that the published SDKs sent
//! (`tests/fixtures/grouping`), and random events from a fixed seed.

#![allow(dead_code, reason = "each test file uses a part of the helpers")]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ingest_core::model::{Endpoint, Event};
use ingest_core::normalize::Received;
use ingest_core::normalize::mothtrap::{self, Batch};
use ingest_core::symbolicate::{self, Maps, NoMaps, SourceMap};
use ingest_core::time;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// The files of `tests/fixtures/grouping` with events, one JSON object on each line.
pub const FILES: [&str; 6] = ["browser", "builds", "laravel", "node", "php", "python"];

/// One event of an SDK. Two events with the same `case` and the same `cause` must be one issue.
#[derive(Debug, Clone, Deserialize)]
pub struct Sent {
    pub case: String,
    pub cause: String,
    pub sdk: Value,
    pub data: Value,
}

pub fn fixtures(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

pub fn sent(file: &str) -> Vec<Sent> {
    let text = std::fs::read_to_string(fixtures("grouping").join(format!("{file}.jsonl"))).expect("the fixture file");
    text.lines()
        .map(|line| serde_json::from_str(line).expect("an event of the fixture"))
        .collect()
}

pub fn received() -> Received {
    Received {
        event_id: "0198c6b2-3f7a-7e2b-9b57-0c8e4a1d2f35".into(),
        received_at: time::parse_text("2026-12-24T12:00:00Z").expect("a time"),
        client_ip: None,
        user_agent: None,
        endpoint: Endpoint::Batch,
    }
}

pub fn batch(sdk: &Value) -> Batch {
    Batch {
        sdk: Some(sdk.clone()),
        sent_at: None,
    }
}

/// The source maps of the three builds of `browser.jsonl`, by the release and the file name.
pub struct Builds(HashMap<String, Arc<SourceMap>>);

impl Builds {
    pub fn load() -> Self {
        let folder = std::fs::read_dir(fixtures("grouping/maps")).expect("the maps");
        Self(
            folder
                .map(|entry| {
                    let entry = entry.expect("a map");
                    let map = symbolicate::parse(&std::fs::read(entry.path()).expect("a map")).expect("a source map");
                    (entry.file_name().to_string_lossy().into_owned(), Arc::new(map))
                })
                .collect(),
        )
    }
}

struct OfRelease<'a>(&'a Builds, String);

impl Maps for OfRelease<'_> {
    fn map_for(&mut self, url: &str, _debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
        let file = url.rsplit('/').next()?;
        self.0.0.get(&format!("{}~{file}.map", self.1)).cloned()
    }
}

/// The event as the worker has it before the PII rules, with the source maps when `builds` has them.
pub fn event(data: &Value, sdk: &Value, builds: Option<&Builds>) -> Option<Event> {
    event_from(data, sdk, builds, &received())
}

pub fn event_from(data: &Value, sdk: &Value, builds: Option<&Builds>, received: &Received) -> Option<Event> {
    let mut event = mothtrap::normalize(data, &batch(sdk), received).ok()?;
    match builds {
        Some(builds) => {
            let release = event.release.clone().unwrap_or_default();
            symbolicate::symbolicate(&mut event, &mut OfRelease(builds, release))
        }
        None => symbolicate::symbolicate(&mut event, &mut NoMaps),
    };
    Some(event)
}

/// Random numbers from a seed (xorshift), so each run has the same events.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from((self.0 >> 16) % (limit as u64)).expect("a small number")
    }

    fn pick<T: Copy>(&mut self, list: &[T]) -> T {
        list[self.below(list.len())]
    }
}

const TYPES: [Option<&str>; 7] = [
    None,
    Some("Error"),
    Some("RuntimeException"),
    Some("RuntimeException@anonymous"),
    Some("RuntimeException@anonymous/srv/app/releases/7/routes/web.php:22$b1"),
    Some("ExceptionGroup"),
    Some("E_ERROR"),
];

const MESSAGES: [Option<&str>; 22] = [
    None,
    Some(""),
    Some("The order 145 failed"),
    Some("The order 982 failed"),
    Some("User 'ana' has no role"),
    Some("User 'luis' has no role"),
    Some("Undefined array key \"a\""),
    Some("Undefined array key \"b\" in `x`"),
    Some("The user's cart isn't valid"),
    Some("The user's bag isn't valid"),
    Some("The mail to ana@example.com bounced"),
    Some("The mail to luis@mail.example.org bounced"),
    Some("GET https://api.example.com/v1?a='b' failed"),
    Some("GET https://pay.example.net failed"),
    Some("getaddrinfo ENOTFOUND db-1.internal.example.com"),
    Some("getaddrinfo ENOTFOUND cache.example.net:6379"),
    Some("The job took 350ms"),
    Some("The job took 2 minutes and 1.4 s"),
    Some("Cannot read properties of undefined (reading 'price')"),
    Some("Cannot read properties of undefined (reading 'name')"),
    Some("Ünïcode \u{2019}quote\u{2019} \"open 0xff 10.0.0.1 550e8400-e29b-41d4-a716-446655440000"),
    Some("Line one 'a\nLine two' b"),
];

const FILES_OF_FRAMES: [Option<&str>; 18] = [
    None,
    Some("artisan"),
    Some("/srv/app/artisan"),
    Some("public/index.php"),
    Some("manage.py"),
    Some("shop/wsgi.py"),
    Some("routes/web.php"),
    Some("routes/orders/index.mjs"),
    Some("routes/users/index.mjs"),
    Some("/srv/app/releases/1/src/pay.php"),
    Some("/srv/app/releases/2/src/pay.php"),
    Some("vendor/laravel/framework/src/Worker.php"),
    Some("/srv/app/vendor/laravel/framework/src/Worker.php"),
    Some("node:internal/timers"),
    Some("C:\\app\\src\\pay.py"),
    Some("https://shop.example.com/assets/app-BSAFX8RB.js"),
    Some("https://shop.example.com/assets/app-BSAFX8RB.js"),
    Some("https://shop.example.com/assets/app-BmrlHBbd.js"),
];

const FUNCTIONS: [Option<&str>; 20] = [
    None,
    Some("?"),
    Some("pay"),
    Some("App\\Svc::pay"),
    Some("<anonymous>"),
    Some("Object.<anonymous>"),
    Some("Timeout._onTimeout"),
    Some("JSON.parse"),
    Some("<lambda>"),
    Some("<module>"),
    Some("main"),
    Some("require_once"),
    Some("App\\Svc::{closure}"),
    Some("App\\Svc::App\\{closure}"),
    Some("App\\Svc::{closure:App\\Svc::pay():9}"),
    Some("App\\Svc::{closure:/srv/app/releases/1/routes/web.php:9}"),
    Some("Rule@anonymous::check"),
    Some("Rule@anonymous/srv/app/releases/1/a.php:3$0::check"),
    Some("r"),
    Some("i"),
];

const LINES: [Option<&str>; 7] = [
    None,
    Some(""),
    Some("  throw new Error('a');"),
    Some("  throw new Error('b');"),
    Some("app.get('/', () => { throw 1 })"),
    Some("}"),
    Some("\tpay();"),
];

fn random_frame(random: &mut Random) -> Value {
    let mut frame = Map::new();
    let mut set = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            frame.insert(key.into(), value);
        }
    };
    set("file", random.pick(&FILES_OF_FRAMES).map(Value::from));
    set("function", random.pick(&FUNCTIONS).map(Value::from));
    set(
        "module",
        random
            .pick(&[None, None, None, Some("shop.pay"), Some("__main__")])
            .map(Value::from),
    );
    set(
        "in_app",
        random
            .pick(&[None, None, None, Some(true), Some(false)])
            .map(Value::from),
    );
    set("line", Some(json!(random.pick(&[1, 1, 1, 9, 40]))));
    set("column", Some(json!(random.pick(&[1, 80, 130, 240, 400, 640]))));
    if random.below(3) > 0 {
        let pre: Vec<&str> = (0..random.below(4)).filter_map(|_| random.pick(&LINES)).collect();
        set(
            "context",
            Some(json!({ "pre": pre, "line": random.pick(&LINES), "post": [] })),
        );
    }
    Value::Object(frame)
}

/// One random event in the shape of the protocol.
pub fn random_event(random: &mut Random) -> Value {
    let mut data = json!({
        "timestamp": "2026-12-24T12:00:00Z",
        "level": "error",
        "platform": random.pick(&["php", "javascript", "node", "python", "other"]),
    });
    if random.below(5) == 0 {
        data["fingerprint"] = random
            .pick(&[
                &["checkout"][..],
                &["{{ default }}", "checkout"][..],
                &["{{default}}"][..],
            ])
            .into();
    }
    if random.below(2) == 0 {
        data["transaction"] = random.pick(&["GET /orders/{id}", "App\\Jobs\\MailJob"]).into();
    }
    if random.below(2) == 0 {
        data["release"] = random.pick(&["shop@1", "shop@2"]).into();
    }
    if random.below(6) == 0 {
        data["message"] = match random.below(2) {
            0 => json!({ "formatted": random.pick(&MESSAGES).unwrap_or("x") }),
            _ => json!({ "formatted": random.pick(&MESSAGES).unwrap_or("x"), "template": random.pick(&MESSAGES) }),
        };
        return data;
    }
    let exceptions: Vec<Value> = (0..=random.below(3))
        .map(|index| {
            let frames: Vec<Value> = (0..random.below(6)).map(|_| random_frame(random)).collect();
            let mut exception = json!({
                "type": random.pick(&TYPES),
                "message": random.pick(&MESSAGES),
                "mechanism": {
                    "type": random.pick(&["generic", "generic", "php.shutdown"]),
                    "exception_id": index,
                    "is_exception_group": random.below(4) == 0,
                },
                "frames": frames,
            });
            if random.below(4) == 0 {
                exception.as_object_mut().map(|exception| exception.remove("mechanism"));
            }
            exception
        })
        .collect();
    data["exceptions"] = exceptions.into();
    data
}
