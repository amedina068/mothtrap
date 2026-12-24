//! Version 2 of the grouping: one cause is one issue. The events come from the published SDKs
//! (`tests/fixtures/grouping/README.md`).

#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "the test helpers stop the test on the first failure"
)]

mod support;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use ingest_core::finish::finish;
use ingest_core::grouping::{Grouping, Old, Version};
use ingest_core::scrub::Scrubber;
use ingest_core::signature::{Signature, sign};
use serde_json::{Value, json};
use support::{Builds, FILES, Random, Sent, batch, event, random_event, received, sent};

/// The scrubber compiles its patterns, so the tests make it one time.
static SCRUBBER: LazyLock<Scrubber> = LazyLock::new(|| Scrubber::new(true, None));

fn grouping(data: &Value, builds: Option<&Builds>, version: Version) -> Grouping {
    let event = event(data, &json!({ "name": "test" }), builds).expect("the event has a valid form");
    let (event, grouping) = finish(event, &SCRUBBER).expect("the event has a row");
    if version == Version::CURRENT {
        return grouping;
    }
    let (fingerprint, secondary_hash) = Old::new(event).hashes();
    Grouping {
        fingerprint,
        secondary_hash,
        ..grouping
    }
}

/// The issues of a project, as the worker finds them: the fingerprint, then the second hash.
#[derive(Default)]
struct Issues(Vec<Grouping>);

impl Issues {
    /// The number of the issue that gets the event.
    fn add(&mut self, new: Grouping) -> usize {
        let same = |issue: &Grouping| issue.fingerprint == new.fingerprint;
        let second = |issue: &Grouping| new.secondary_hash.is_some() && issue.secondary_hash == new.secondary_hash;
        if let Some(index) = self.0.iter().position(same).or_else(|| self.0.iter().position(second)) {
            return index;
        }
        self.0.push(new);
        self.0.len() - 1
    }
}

/// What is wrong in one case: a cause with two issues, or an issue with two causes.
fn faults(events: &[Sent], builds: Option<&Builds>, version: Version) -> Vec<String> {
    let mut issues = Issues::default();
    let mut of_cause: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    let mut of_issue: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
    for sent in events {
        let issue = issues.add(grouping(&sent.data, builds, version));
        of_cause.entry(&sent.cause).or_default().insert(issue);
        of_issue.entry(issue).or_default().insert(&sent.cause);
    }
    let split = of_cause
        .iter()
        .filter(|(_, issues)| issues.len() > 1)
        .map(|(cause, issues)| format!("{cause} has {} issues", issues.len()));
    let hidden = of_issue
        .values()
        .filter(|causes| causes.len() > 1)
        .map(|causes| format!("one issue has the causes {causes:?}"));
    split.chain(hidden).collect()
}

/// The events of each case, in the order of the files.
fn cases() -> Vec<(String, Vec<Sent>)> {
    let mut cases: Vec<(String, Vec<Sent>)> = Vec::new();
    for sent in FILES.iter().flat_map(|file| sent(file)) {
        match cases.iter_mut().find(|(name, _)| *name == sent.case) {
            Some((_, events)) => events.push(sent),
            None => cases.push((sent.case.clone(), vec![sent])),
        }
    }
    cases
}

#[test]
#[expect(clippy::print_stdout, reason = "the test prints the result of the two versions")]
fn each_cause_of_the_sdk_events_is_one_issue() {
    let builds = Builds::load();
    let mut wrong = Vec::new();
    for (name, events) in cases() {
        let before = faults(&events, Some(&builds), Version::One);
        let after = faults(&events, Some(&builds), Version::Two);
        println!("{name}\n  version 1: {before:?}\n  version 2: {after:?}");
        wrong.extend(after.into_iter().map(|fault| format!("{name}: {fault}")));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// One PHP or JavaScript error with these frames, newest first.
fn error(platform: &str, message: &str, frames: &Value) -> Value {
    json!({ "platform": platform, "exceptions": [{ "type": "Error", "message": message, "frames": frames }] })
}

fn version_2(data: &Value) -> Grouping {
    grouping(data, None, Version::Two)
}

fn same_issue(a: &Value, b: &Value) -> bool {
    let mut issues = Issues::default();
    issues.add(version_2(a)) == issues.add(version_2(b))
}

#[test]
fn a_bundle_with_no_source_map_separates_the_messages() {
    let mut issues = Issues::default();
    let events = sent("browser");
    let numbers = |cause: &str, issues: &mut Issues| -> BTreeSet<usize> {
        let of_cause = events.iter().filter(|sent| sent.cause == cause);
        of_cause.map(|sent| issues.add(version_2(&sent.data))).collect()
    };
    // The listeners have no name, so three builds with three bundle names give one issue.
    assert_eq!(numbers("coupon", &mut issues).len(), 1);
    assert_eq!(numbers("map", &mut issues).len(), 1);
    // With no map, the server cannot know that `r`, `f` and `x` are one function.
    assert_eq!(numbers("pay", &mut issues).len(), 3);
    assert_eq!(issues.0.len(), 5);
}

/// The names of a compiler are real names, and a bundler keeps the names of the methods.
#[test]
fn two_methods_with_one_line_are_two_issues_also_with_no_source_map() {
    let events = sent("builds");
    for (case, count) in [("built by a compiler", 2), ("built by a bundler", 2)] {
        let mut issues = Issues::default();
        for sent in events.iter().filter(|sent| sent.case.ends_with(case)) {
            issues.add(version_2(&sent.data));
        }
        assert_eq!(issues.0.len(), count, "{case}");
    }
}

/// A server file keeps its name in each deploy, so its name has no hash of a build.
#[test]
fn a_file_name_of_a_server_counts_in_full() {
    let run = |file: &str, message: &str| {
        error(
            "node",
            message,
            &json!([{ "file": file, "function": "run", "line": 3, "column": 5, "context": {
                "pre": ["export async function run() {"], "line": "  const rows = await load();" } }]),
        )
    };
    for (a, b) in [
        ("jobs/sync-users-v2.js", "jobs/sync-items-v2.js"),
        ("jobs/backfill-20241201.mjs", "jobs/backfill-20241215.mjs"),
        ("src/handlers/user-SignedUp.js", "src/handlers/user-LoggedIn.js"),
        ("src/routes/api.v1Orders.js", "src/routes/api.v1Events.js"),
        ("file:///srv/jobs/user-SignedUp.js", "file:///srv/jobs/user-LoggedIn.js"),
    ] {
        assert!(!same_issue(&run(a, "x"), &run(b, "x")), "{a}");
    }
    let bundle = |hash: &str| run(&format!("https://shop.example.com/assets/app-{hash}.js"), "x");
    assert!(same_issue(&bundle("BSAFX8RB"), &bundle("BmrlHBbd")));
}

#[test]
fn the_same_line_in_two_functions_is_two_issues() {
    let route = |path: &str| {
        error(
            "node",
            "x is not defined",
            &json!([{ "file": "app.mjs", "line": 9, "context": {
                "pre": [format!("app.get('{path}', async (req, res) => {{"), "  const id = 1;", "", "  if (id) {"],
                "line": "    res.json(await load(id));",
            }}]),
        )
    };
    assert!(same_issue(&route("/a"), &route("/a")));
    assert!(!same_issue(&route("/a"), &route("/b")));
}

#[test]
fn a_message_counts_only_when_the_code_does_not_tell_the_fault() {
    let with = |message: &str, function: Option<&str>, line: Option<&str>| {
        error(
            "node",
            message,
            &json!([{ "file": "app.mjs", "function": function, "line": 1, "context": { "line": line } }]),
        )
    };
    let (a, b) = ("No stock", "No price");
    assert!(same_issue(&with(a, Some("pay"), None), &with(b, Some("pay"), None)));
    assert!(same_issue(
        &with(a, None, Some("load()")),
        &with(b, None, Some("load()"))
    ));
    assert!(!same_issue(&with(a, None, None), &with(b, None, None)));
    // One line of a bundle has the code of many functions.
    let bundle = "a();".repeat(100);
    assert!(!same_issue(
        &with(a, None, Some(&bundle)),
        &with(b, None, Some(&bundle))
    ));
}

/// PHP stops at the line that runs at that time, so two limits can stop one line.
#[test]
fn a_memory_limit_and_a_time_limit_at_one_line_are_two_issues() {
    let stop = |message: &str| {
        json!({ "platform": "php", "exceptions": [{
            "type": "E_ERROR",
            "message": message,
            "mechanism": { "type": "php.shutdown", "handled": false, "synthetic": true },
            "frames": [{ "file": "app/report.php", "line": 9, "context": { "line": "$rows[] = load();" } }],
        }]})
    };
    let memory = stop("Allowed memory size of 134217728 bytes exhausted (tried to allocate 20480 bytes)");
    let other_size = stop("Allowed memory size of 268435456 bytes exhausted (tried to allocate 4096 bytes)");
    let time = stop("Maximum execution time of 30 seconds exceeded");
    assert!(same_issue(&memory, &other_size));
    assert!(!same_issue(&memory, &time));
}

#[test]
fn library_frames_do_not_join_two_faults() {
    let failed = |message: &str, line: u64| {
        error(
            "php",
            message,
            &json!([
                { "file": "vendor/lib/src/Worker.php", "abs_path": "/srv/app/vendor/lib/src/Worker.php", "function": "Worker::run", "line": line },
                { "file": "artisan", "abs_path": "/srv/app/artisan", "line": 16 },
            ]),
        )
    };
    let job = version_2(&failed("App\\Jobs\\MailJob failed", 9));
    assert_eq!(job.secondary_hash, None);
    assert!(same_issue(&failed("Job 7 failed", 9), &failed("Job 8 failed", 12)));
    assert!(!same_issue(
        &failed("App\\Jobs\\MailJob failed", 9),
        &failed("App\\Jobs\\ImportJob failed", 9)
    ));
}

/// Each Laravel query error has the same newest frame, so the other frames tell the cause.
#[test]
fn library_frames_of_two_paths_are_two_issues() {
    let frame = |file: &str, function: &str, line: u64| {
        json!({ "file": format!("vendor/laravel/framework/src/{file}"), "abs_path": format!("/srv/shop/vendor/laravel/framework/src/{file}"),
            "function": function, "line": line, "context": { "line": format!("line {line}") } })
    };
    let query = |caller: &Value, line: u64| {
        error(
            "php",
            "SQLSTATE[HY000]: database is locked",
            &json!([
                frame("Database/Connection.php", "Connection::run", line),
                caller,
                caller
            ]),
        )
    };
    let batch = frame("Bus/DatabaseBatchRepository.php", "DatabaseBatchRepository::find", 4);
    let session = frame("Session/DatabaseSessionHandler.php", "DatabaseSessionHandler::read", 4);
    assert!(!same_issue(&query(&batch, 9), &query(&session, 9)));
    // An update of the library moves the lines.
    assert!(same_issue(&query(&batch, 9), &query(&batch, 12)));
}

#[test]
fn a_script_of_a_child_process_has_its_file() {
    let run = |module: &str, file: &str| {
        error(
            "python",
            "x",
            &json!([{ "module": module, "file": file, "function": "main", "line": 3 }]),
        )
    };
    assert!(!same_issue(
        &run("__mp_main__", "imports.py"),
        &run("__mp_main__", "exports.py")
    ));
    assert!(same_issue(
        &run("__main__", "imports.py"),
        &run("__mp_main__", "imports.py")
    ));
}

/// The message is the only fact of these events.
#[test]
fn a_word_of_a_message_can_be_the_cause() {
    let message = |text: &str| json!({ "platform": "php", "message": { "formatted": text } });
    for (a, b) in [
        (
            r#"Unhandled webhook "invoice.payment_failed""#,
            r#"Unhandled webhook "charge.dispute.created""#,
        ),
        (
            r#"Sync failed: column "price" does not exist"#,
            r#"Sync failed: column "stock" does not exist"#,
        ),
        (
            "Health check failed for db.prod.internal",
            "Health check failed for redis.prod.internal",
        ),
        (
            r#"Payment refused: {"error":"card_declined"}"#,
            r#"Payment refused: {"error":"api_key_expired"}"#,
        ),
        ("Cannot open 'config/payments.yml'", "Cannot open 'config/mail.yml'"),
        (
            "undefined is not an object (evaluating 'order.total')",
            "undefined is not an object (evaluating 'user.name')",
        ),
        (
            r#"can't access property "total", t is undefined"#,
            r#"can't access property "name", t is undefined"#,
        ),
        (
            "Cannot read properties of undefined (reading 'total')",
            "Cannot read properties of undefined (reading 'name')",
        ),
        (
            "Cannot load settings shop.settings.test",
            "Cannot load settings billing.settings.local",
        ),
        ("base64_decode() failed", "base32_decode() failed"),
        ("SQLSTATE[42S02]", "SQLSTATE[42S22]"),
        (r"App\Jobs\SyncS3Files failed", r"App\Jobs\SyncFtpFiles failed"),
    ] {
        assert!(!same_issue(&message(a), &message(b)), "{a}");
    }
    for (a, b) in [
        ("Order ord_9fKxQm not found", "Order ord_Zt4LpaB not found"),
        (
            "No such customer: 'cus_NffrFeUfNV2Hib'",
            "No such customer: 'cus_OabTrWqZLc9Xyz'",
        ),
        (
            "No order 01JGK4A9QZ7M2XW3R8TNVB5CDE",
            "No order 01JGK4BHF2P9SDK6Y1MQZ3AXWT",
        ),
        ("No file V1StGXR8_Z5jdHi6B-myT", "No file 3k-QQbLJ8d_wfRw7aXv2P"),
        (
            "The mail to 'ana@example.com' bounced",
            "The mail to 'luis@example.org' bounced",
        ),
        ("No product 'Blue Shirt'", "No product 'Red Hat'"),
    ] {
        assert!(same_issue(&message(a), &message(b)), "{a}");
    }
}

#[test]
fn an_event_joins_its_issue_when_only_the_in_app_rules_change() {
    let with = |in_app: bool| {
        error(
            "php",
            "No stock",
            &json!([
                { "file": "src/Stock.php", "function": "Stock::take", "line": 4 },
                { "file": "packages/base/Job.php", "function": "Job::run", "line": 9, "in_app": in_app },
            ]),
        )
    };
    assert_ne!(version_2(&with(true)).fingerprint, version_2(&with(false)).fingerprint);
    assert!(same_issue(&with(true), &with(false)));
}

#[test]
fn a_release_folder_is_not_a_part_of_the_place() {
    let at = |path: &str| error("php", "x", &json!([{ "abs_path": path, "function": "pay", "line": 1 }]));
    let first = at("/srv/shop/releases/20261224093000/src/pay.php");
    assert!(same_issue(&first, &at("/srv/shop/releases/20261225/src/pay.php")));
    assert!(same_issue(&first, &at("/srv/shop/releases/6a4544b6/src/pay.php")));
    assert!(!same_issue(
        &at("src/releases/v1/pay.php"),
        &at("src/releases/v2/pay.php")
    ));
    assert!(!same_issue(&at("src/orders/pay.php"), &at("src/users/pay.php")));
}

/// The package managers put the version of a library into its path.
#[test]
fn the_version_of_a_library_is_not_a_part_of_the_place() {
    let at = |path: &str| {
        error(
            "node",
            "boom",
            &json!([{ "file": path, "function": "Client.end", "line": 3, "in_app": false }]),
        )
    };
    let first = at("node_modules/.pnpm/pg@8.11.3/node_modules/pg/lib/client.js");
    for path in [
        "node_modules/.pnpm/pg@8.11.5_pg-native@3.0.1/node_modules/pg/lib/client.js",
        "node_modules/pg/lib/client.js",
        ".yarn/cache/pg-npm-8.11.5-6f2ab1.zip/node_modules/pg/lib/client.js",
    ] {
        assert!(same_issue(&first, &at(path)), "{path}");
    }
    let other = at("node_modules/.pnpm/pg@8.11.3/node_modules/pg/lib/query.js");
    assert!(!same_issue(&first, &other));
}

/// A build gives the name `t` to many functions, so the message tells the fault.
#[test]
fn a_short_name_of_a_bundle_needs_the_message() {
    let with = |file: &str, function: &str, message: &str| {
        error(
            "javascript",
            message,
            &json!([{ "file": file, "function": function, "line": 1, "column": 9 }]),
        )
    };
    let bundle = "https://shop.example.com/assets/app-BSAFX8RB.js";
    let (a, b) = ("e.map is not a function", "e.pop is not a function");
    assert!(!same_issue(&with(bundle, "t", a), &with(bundle, "t", b)));
    assert!(same_issue(&with(bundle, "load", a), &with(bundle, "load", b)));
    // The code of a server has the names that a person gave.
    assert!(same_issue(&with("src/db.js", "up", a), &with("src/db.js", "up", b)));
}

#[test]
fn an_anonymous_class_of_an_old_sdk_has_no_path() {
    let class = |folder: &str| {
        let path = format!("/srv/shop/{folder}/a.php");
        json!({ "platform": "php", "exceptions": [{
            "type": format!("RuntimeException@anonymous{path}:22$b1"),
            "message": "x",
            "frames": [{ "file": "a.php", "abs_path": path, "function": format!("Rule@anonymous{path}:3$0::check"), "line": 3,
                "context": { "line": "throw $error;" } }],
        }]})
    };
    assert!(same_issue(&class("blue"), &class("green")));
}

#[test]
fn the_fingerprint_of_the_app_wins() {
    let with = |fingerprint: Value, function: &str| {
        let mut data = error(
            "php",
            "x",
            &json!([{ "file": "src/pay.php", "function": function, "line": 1 }]),
        );
        data["fingerprint"] = fingerprint;
        data
    };
    let own = |function: &str, version| grouping(&with(json!(["checkout"]), function), None, version);
    assert_eq!(
        own("pay", Version::Two).fingerprint,
        own("refund", Version::Two).fingerprint
    );
    // An issue of version 1 with a fingerprint of the app needs no new hash.
    assert_eq!(
        own("pay", Version::One).fingerprint,
        own("pay", Version::Two).fingerprint
    );
    assert_eq!(own("pay", Version::Two).secondary_hash, None);

    let marked = |function: &str| version_2(&with(json!(["{{ default }}", "checkout"]), function)).fingerprint;
    assert_ne!(marked("pay"), marked("refund"));
}

#[test]
fn no_hash_of_version_2_is_a_hash_of_version_1() {
    let mut random = Random::new(3);
    let mut one = HashSet::new();
    let mut two = HashSet::new();
    for _ in 0..3_000 {
        let mut data = random_event(&mut random);
        data["fingerprint"].take();
        for (version, hashes) in [(Version::One, &mut one), (Version::Two, &mut two)] {
            let grouping = grouping(&data, None, version);
            hashes.insert(grouping.fingerprint);
            hashes.extend(grouping.secondary_hash);
        }
    }
    assert!(two.len() > 1_000, "{} hashes", two.len());
    assert!(one.is_disjoint(&two));
}

/// `in_app` of each frame, newest first, and the culprit.
fn app_frames(data: &Value) -> (Vec<bool>, Option<String>) {
    let event = event(data, &json!({ "name": "test" }), None).expect("a valid event");
    let mut in_app: Vec<bool> = event.frames().map(|frame| frame.in_app).collect();
    in_app.reverse();
    (in_app, version_2(data).culprit)
}

#[test]
fn an_entry_script_is_not_a_frame_of_the_app() {
    for (platform, file, function) in [
        ("php", "artisan", None),
        ("php", "/srv/app/artisan", None),
        ("php", "public/index.php", Some("require_once")),
        ("php", "public/frankenphp-worker.php", None),
        ("python", "manage.py", Some("<module>")),
        ("python", "manage.py", Some("main")),
        ("python", "shop/wsgi.py", Some("<module>")),
        ("python", "C:\\shop\\asgi.py", Some("<module>")),
    ] {
        let frames = |rule: Value| {
            let mut data = error(
                platform,
                "x",
                &json!([{ "file": file, "function": function, "line": 1, "in_app": rule }]),
            );
            data["transaction"] = json!("the transaction");
            data
        };
        assert_eq!(
            app_frames(&frames(Value::Null)),
            (vec![false], Some("the transaction".to_owned())),
            "{file}"
        );
        // The rule of the app wins.
        let name = function.unwrap_or(file);
        assert_eq!(
            app_frames(&frames(json!(true))),
            (vec![true], Some(name.to_owned())),
            "{file}"
        );
    }
    // The routes of a small app can be in the entry script, and another file can end with its name.
    for (platform, file, function) in [
        ("php", "public/index.php", "Slim\\App::{closure}"),
        ("python", "wsgi.py", "cart"),
        ("php", "src/smartisan", "require"),
        ("node", "artisan", "require"),
    ] {
        let data = error(
            platform,
            "x",
            &json!([{ "file": file, "function": function, "line": 1 }]),
        );
        assert_eq!(app_frames(&data), (vec![true], Some(function.to_owned())), "{file}");
    }
}

#[test]
fn a_native_frame_is_never_the_culprit() {
    let data = error(
        "node",
        "x",
        &json!([
            { "function": "JSON.parse" },
            { "file": "cart.mjs", "function": "readCart", "line": 4 },
        ]),
    );
    assert_eq!(app_frames(&data), (vec![false, true], Some("readCart".to_owned())));
    // A frame with a module has a place, so it is not native code.
    let module = error("other", "x", &json!([{ "module": "shop.cart", "function": "read" }]));
    assert_eq!(app_frames(&module).0, [true]);
}

#[test]
fn the_title_of_an_exception_group_is_a_cause() {
    let groups = sent("python")
        .into_iter()
        .filter(|sent| sent.case == "Exception groups");
    let names: Vec<[String; 2]> = groups
        .map(|sent| {
            let grouping = version_2(&sent.data);
            [grouping.title, grouping.culprit.expect("a culprit")]
        })
        .collect();
    assert_eq!(names[0], ["ValueError: The price is not a number", "price"]);
    assert_eq!(names[1], ["ValueError: The stock is less than zero", "stock"]);
}

#[test]
fn a_short_name_of_a_build_is_not_the_culprit() {
    let builds = Builds::load();
    let pay = &sent("browser")[0].data;
    let culprit = grouping(pay, Some(&builds), Version::Two).culprit;
    assert_eq!(culprit.as_deref(), Some("pay"));
}

/// A random event with one exception and at most two frames, so many events share a signature.
fn small_event(random: &mut Random) -> Value {
    let mut data = random_event(random);
    if let Some(first) = data["exceptions"].get(0).cloned() {
        let frames: Vec<Value> = first["frames"]
            .as_array()
            .into_iter()
            .flatten()
            .take(2)
            .cloned()
            .collect();
        data["exceptions"] = json!([first]);
        data["exceptions"][0]["frames"] = frames.into();
    }
    data
}

/// 10,000 events, or the number in `GROUPING_RANDOM_EVENTS` for a longer proof.
fn random_events() -> usize {
    let number = std::env::var("GROUPING_RANDOM_EVENTS").ok();
    number.and_then(|number| number.parse().ok()).unwrap_or(10_000)
}

/// The rule of the door: one signature is always one issue. The random events have the values that
/// the rules of version 2 read, and each event also runs with the source maps of its release.
#[test]
#[expect(clippy::print_stdout, reason = "the test prints the size of the proof")]
fn random_events_with_one_signature_have_one_hash() {
    let builds = Builds::load();
    let sdk = json!({ "name": "test" });
    let mut random = Random::new(4);
    let mut seen: HashMap<Signature, ([Grouping; 2], Value)> = HashMap::new();
    let mut shared = 0;
    for _ in 0..random_events() {
        let data = small_event(&mut random);
        let bytes = data.to_string();
        let signature = sign(bytes.as_bytes(), &batch(&sdk), &received(), &SCRUBBER).expect("a signature");
        let issues = [version_2(&data), grouping(&data, Some(&builds), Version::Two)];
        let Some((first, other)) = seen.get(&signature) else {
            seen.insert(signature, (issues, data));
            continue;
        };
        shared += 1;
        for (a, b) in first.iter().zip(&issues) {
            let same = a.fingerprint == b.fingerprint && a.secondary_hash == b.secondary_hash;
            assert!(same, "one signature and two issues:\n{other}\n{data}");
        }
    }
    println!("{} signatures, {shared} events share a signature", seen.len());
    assert!(shared > 500, "{shared} events share a signature");
}
