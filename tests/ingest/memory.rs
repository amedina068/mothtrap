//! The memory of the worker for a backlog of large events. A server can have 1 GB of memory, and a
//! person with the browser key of a project can send such events. Linux only: it reads `/proc`.

use std::process::Command;

use crate::ingest_support::*;
use laravel::testing::prelude::*;

/// Tells the test process that it is the child, which has its own memory.
const CHILD: &str = "MOTHTRAP_INGEST_MEMORY_CHILD";

/// The most memory that the worker adds for the batch, in MiB. On 1 CPU, the worker adds 100 to
/// 185 MiB. Before it prepared a batch in groups, it added 290 to 365 MiB.
const MOST_MIB: u64 = 230;

/// A value of `/proc/self/status`, in MiB.
fn status_mib(name: &str) -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("the status of the process");
    let line = status.lines().find(|line| line.starts_with(name)).expect("the value");
    let kib: u64 = line
        .split_whitespace()
        .nth(1)
        .and_then(|number| number.parse().ok())
        .expect("a number");

    kib / 1024
}

/// A batch of one event with 120,000 objects of one key, about 1 MB. It is one of the worst shapes:
/// the parsed tree is about 40 times larger than the text.
fn worst_batch(index: usize) -> String {
    let objects = vec![r#"{"":1}"#; 120_000].join(",");

    format!(
        r#"{{"sdk":{{"name":"mothtrap.test","version":"1.0.0"}},"items":[{{"type":"event","id":"{id}","data":{{"platform":"python","level":"error","exceptions":[{{"type":"Error{index}","message":"m"}}],"extra":{{"v":[{objects}]}}}}}}]}}"#,
        id = new_id(),
    )
}

/// Eight worst events fill one read of the spool. The worker prepares them in groups, so their
/// parsed trees do not stay in memory together.
#[laravel::test]
async fn a_backlog_of_large_events_does_not_keep_all_their_trees(laravel: Application) -> laravel::Result<()> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }

    if std::env::var_os(CHILD).is_none() {
        let name = "memory::a_backlog_of_large_events_does_not_keep_all_their_trees";
        let output = Command::new(std::env::current_exe()?)
            .args(["--exact", name, "--nocapture"])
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

    let mut app = TestApp::new(&laravel).await;
    for index in 0..8 {
        let request = post_with(
            BATCH_URI,
            &[
                ("content-type", "application/json"),
                ("authorization", &format!("Bearer {INGEST_KEY}")),
            ],
            worst_batch(index),
        );
        let answer = app.send(request).await;
        assert!(answer.status.is_success(), "{}", answer.text);
    }

    // The peak starts again from the present size.
    std::fs::write("/proc/self/clear_refs", "5")?;
    let before = status_mib("VmRSS:");
    assert_eq!(app.process().await, 8);
    let used = status_mib("VmHWM:").saturating_sub(before);

    println!("the worker used {used} MiB more for the batch");
    assert!(used < MOST_MIB, "the worker used {used} MiB more for the batch");
    assert_eq!(app.count("SELECT COUNT(*) FROM events").await, 8);

    Ok(())
}
