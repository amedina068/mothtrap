//! The memory of one call. An event of 1 MB can have a list of 400,000 numbers, and a server can
//! have 1 GB of memory.

use std::process::Command;

use crate::sizes::{answer, issue_and_caller};
use crate::support::*;
use laravel::testing::prelude::*;
use serde_json::{Map, Value};

/// Tells the test process that it is the child, which has its own memory.
const CHILD: &str = "MOTHTRAP_MEMORY_CHILD";

/// The most memory that an answer adds to the memory of the stored event.
const MAX_MB: u64 = 60;

/// The most memory that this process used until now.
fn peak_mb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("the status of the process");
    let line = status.lines().find(|line| line.starts_with("VmHWM:")).expect("VmHWM");
    let kilobytes: u64 = line
        .split_whitespace()
        .nth(1)
        .and_then(|number| number.parse().ok())
        .expect("a number");

    kilobytes / 1024
}

/// An event with the large value in one place.
fn event(place: &str, value: &Value) -> Value {
    let mut event = fixture("message-only");

    match place {
        "request" => event["request"] = json!({ "method": "POST", "url": "https://x.example.com", "data": value }),
        "breadcrumbs" => event["breadcrumbs"] = json!([{ "message": "a", "data": value }]),
        "exceptions" => {
            let frame = json!({ "filename": "app/pay.py", "lineno": 1, "in_app": true, "vars": value });
            event["exception"] =
                json!({ "values": [{ "type": "Error", "value": "x", "stacktrace": { "frames": [frame] } }] });
        }
        place => event[place] = value.clone(),
    }

    event
}

#[laravel::test]
async fn an_event_of_1_mb_uses_little_memory(_app: Application) -> laravel::Result<()> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }

    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe()?)
            .args(["--exact", "memory::an_event_of_1_mb_uses_little_memory", "--nocapture"])
            .env(CHILD, "1")
            .output()?;
        let text = String::from_utf8_lossy(&output.stdout);
        println!("{text}");
        assert!(
            text.contains("1 passed"),
            "{text}{}",
            String::from_utf8_lossy(&output.stderr)
        );

        return Ok(());
    }

    let (issue, caller) = issue_and_caller().await?;
    let key = |letter: &str| letter.repeat(200);
    let list = json!(vec![0; 400_000]);
    let deep = json!({ key("a"): { key("b"): { key("c"): { key("d"): list } } } });
    // Many short fields are as bad as many numbers.
    let wide: Map<String, Value> = (0..60_000).map(|index| (format!("{index}"), json!(""))).collect();
    let mut faults = Vec::new();

    for (name, value) in [("deep", deep), ("wide", json!({ "a": wide }))] {
        for (place, section) in [
            ("request", "request"),
            ("breadcrumbs", "breadcrumbs"),
            ("exceptions", "exceptions"),
            ("contexts", "contexts"),
            ("extra", "contexts"),
            ("user", "contexts"),
            ("tags", "tags"),
        ] {
            let (_, event_id) = create_event(issue, event(place, &value)).await?;
            // This section reads the event and shows none of it. Its memory is not of the answer.
            for _ in 0..2 {
                let nothing = json!({ "event_id": event_id, "section": "activity" });
                answer(&caller, "get-event", nothing).await;
            }

            for arguments in [
                json!({ "event_id": event_id }),
                json!({ "event_id": event_id, "section": section }),
                json!({ "event_id": event_id, "section": section, "offset": 1 }),
            ] {
                if section == "breadcrumbs" && arguments.get("offset").is_some() {
                    continue;
                }

                let before = peak_mb();
                answer(&caller, "get-event", arguments.clone()).await;
                let used = peak_mb() - before;
                println!("{name} {place} {}: {before} MB + {used} MB", arguments["section"]);

                if used > MAX_MB {
                    faults.push(format!("{name} {place} {}: {used} MB", arguments["section"]));
                }
            }
        }
    }

    assert_eq!(faults, Vec::<String>::new());

    Ok(())
}
