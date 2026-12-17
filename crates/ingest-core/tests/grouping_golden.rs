//! The golden grouping table. Each fixture in `tests/fixtures/events` gives
//! a literal fingerprint, secondary hash and legacy value. The values came
//! from `main` at aaba669, before the performance work on the crate. The
//! issues in the database store these hashes, so a change to one of them
//! splits the issues of the users. If this test fails, the change is wrong,
//! not the table.

#![expect(clippy::panic, reason = "a test helper stops the test with the name of the fixture")]

use std::fs;
use std::path::{Path, PathBuf};

use ingest_core::grouping::{Grouping, Legacy, group};
use ingest_core::model::Event;

/// One row: the file, the fingerprint, the secondary hash and the legacy
/// fingerprint and secondary hash.
type Row = (
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<(&'static str, Option<&'static str>)>,
);

/// The fixtures as they are. The `rustybar-` rows are the events of the protocol v1. The event
/// `rustybar-batch-queue-1.json` is the error of `laravel-queue-job.json`, sent by a rustybar SDK,
/// so the two rows have the same fingerprint.
const FIXTURES: [Row; 17] = [
    (
        "js-browser-breadcrumbs.json",
        "f50356f02bd8a7de9636fd0f5655cd1fe7c3d94b399485de90a0576b3d07d3e6",
        Some("3db85935431d1066a1c81cc7b2295c05e0da3a85e9114ce6ace8820c44dc4a07"),
        None,
    ),
    (
        "laravel-queue-job.json",
        "45478c7b4fed797cc6c1dba957d83cc06391680e404782276ce4354523150272",
        Some("e5b1ac06298e2adf68f1a0ffc775308561e5513317e6462e531a35bbfcf4cee5"),
        None,
    ),
    (
        "message-only.json",
        "5c60258089b8d73fd5e080a392ac0f740bac6fc53abfa952e28536e91d1136d6",
        None,
        None,
    ),
    (
        "node-unhandled-rejection.json",
        "0d51a2ff4f6e5a812ccaa3f3dae1aa1180a3700c7450cd0998d583956bfce93f",
        None,
        None,
    ),
    (
        "pii-scrubbed.json",
        "e27fff1b373ac1021c97e328c7ac1d3855e540003b9e13884b13ba178842a42f",
        Some("847e60cd4b5656a6ad1ad33efb208aa86f44a5c8ee3ae016e4ff4b1fc817e4e0"),
        None,
    ),
    (
        "python-chained-exception.json",
        "fa8cfc5d4f494c52c55a2d1156845d38c0419c1cf545be8f7ceaffb2d54ed36c",
        Some("3de23e2445b9a559574e7c0dd5af7689f944c0c014ff6222811b8ebf397cfcb7"),
        None,
    ),
    (
        "rollbar-js-trace-telemetry.json",
        "6c97731db54899d7e033c4ff6c60066a9e7db3cc8231bccf2b08010e4793e8a0",
        Some("2b9d78872c4bb9d9f2387b9f45dad2d0ef678a68da1b10e4c7bd94d1ec5f33dd"),
        None,
    ),
    (
        "rollbar-message.json",
        "456d666fae33c8a476970f98f5108e60444b8f48d61a9894b49d435cce010666",
        None,
        None,
    ),
    (
        "rollbar-trace-chain.json",
        "446d0d9f8582e334d12d8eb23baa4cdf6d7fd18e824fe8146426190389543702",
        Some("c451de517a383bd1d1d0205c600fb5ae18c5edfff7ccf1d89d5e6fc9a4ec2063"),
        None,
    ),
    (
        "rustybar-batch-queue-1.json",
        "45478c7b4fed797cc6c1dba957d83cc06391680e404782276ce4354523150272",
        Some("6049a1ac7a88bc42277689a85841f5aefb4ee9f91f64d48c17f33b15e7610d31"),
        None,
    ),
    (
        "rustybar-batch-queue-2.json",
        "8f28d51f66ff01e6fe344a7aabe4e48b32cff6a877ee2497eb505982fa4c0e2e",
        None,
        None,
    ),
    (
        "rustybar-batch-queue-3.json",
        "58fb2b48f6c8143575e92d8e25769e57f04e22665f7dd8ca25a9126c600f7859",
        None,
        None,
    ),
    (
        "rustybar-browser-minified.json",
        "f038ca9a33ca573e75c38accf5b41f5e3d3310dc82633d3cc0d16230bf76e62e",
        Some("e9dd6e6c38bc674b073da2d4bf7cc2d1d8c154b998e23c96cde21517faac95af"),
        None,
    ),
    (
        "rustybar-laravel-request.json",
        "6f270cd71c95996c9d5dfefe39bfb1bd47be91bbc1c48ef67594f3248182e635",
        Some("b63c83185329c68bc6a9979837517ed51e976fecc974a6f957a5f49c8ab57ad3"),
        None,
    ),
    (
        "rustybar-message.json",
        "9d230a11c32d4791a171483c960bf791bff4b34a20efbf38b4ec4e453fe078d9",
        None,
        None,
    ),
    (
        "rustybar-php-exception-chain.json",
        "c5ce39984356ebb80dc4e451b9610d68f2da85d625bb3c5676fb4ebe8cc54739",
        Some("ec5b939c7645d6c7f6d1967e51be8806222a87fc318b45f7723efeecd34927d1"),
        None,
    ),
    (
        "rustybar-vue-error.json",
        "98cea952eee1eb7e324a116cc35b7127350e1e815dfd3074edfa1dd3b68c72de",
        Some("825c4f4193dc3b5cdc3f5b8977c9fd20573d73996ba447ee0183aea0b8ff740c"),
        None,
    ),
];

/// The fixtures with PHP 8.4 closure names (`with_closures`). These rows
/// pin the legacy hashes of v0.3.3.
const WITH_CLOSURES: [Row; 7] = [
    (
        "js-browser-breadcrumbs.json",
        "01e4d3f021ef3d0d2271d35629b8e429887706bd981a05e7026b5fab3de2504e",
        Some("5dee6b061143fc36e647568497f48f38a7a5d454ebac6b0cd9faf41f52d6d1c0"),
        Some((
            "513c3f1501f5e853c055196c1716a24e4e850c293d01750fcabecaa0e55abc54",
            Some("95dcf0cf31761936761ccf1472d42720c0e0fa1b847ad778e58046311bc2909e"),
        )),
    ),
    (
        "laravel-queue-job.json",
        "927d93425027e1670060df26e2aff55e5146c3c7578d6a1b3db26a00cf685189",
        Some("3fb08ad3f5a7bb227270546de369092df30d052de9d921310916322ce8e58cb0"),
        Some((
            "6036bb5140ceaf14d877a06312ec2acf4c038b997bc9b4c467d1eb88f8a84b92",
            Some("0203e533abe3bc6377ac9c75005a3da0611e17a50ebc2230455456cf504ae27a"),
        )),
    ),
    (
        "node-unhandled-rejection.json",
        "22262fb780b3e5d7ee9b2c70fdde60585c4a8ee11b85ab03bebe72ab34339e74",
        None,
        Some(("c4892f8bbcafa12fb000340e0e8cbd3f2a9d42b7f1d6bde8dee06cf118b8a7d3", None)),
    ),
    (
        "pii-scrubbed.json",
        "2cdf4edc28f92a8221d5d44a3602ace55e2d741ccc5659b261850bcad324577c",
        Some("29e1b2c4053b1f9d4442e8e4ca586cae5f8ca6523ace11576d7e59fb9d079c96"),
        Some((
            "1105325ac648508979dc374d612fe6026dafbb2456f1b7db16b5a92f129a8905",
            Some("84d8803053fcdafaa04244801fc8752fa1244b5eb150c97b42737a0cd4d43850"),
        )),
    ),
    (
        "python-chained-exception.json",
        "0417d18a0f7e495aaa2de41821e66ef6824cc45419fa84af98f2e6d2a89d03d9",
        Some("a02beae6952e80f1e7f24dff667ede0c6be28a55a4d0678e39aa4c7030297b21"),
        Some((
            "a14b81e9df5139c2fc79613faac2592685f4b4d4aad164b1826c74bfb34d5685",
            Some("545f9c2d88175345d171b61d22008296ae6d2d9d6f8df2f264adda90cca3e187"),
        )),
    ),
    (
        "rollbar-js-trace-telemetry.json",
        "9bf4413af5102f7ea747be6791d43ccc8b5f84f708d8b14495a9862d670958af",
        Some("0124fab080d13d603a280737d5b8e9ec55754c299b717360b890c75ae6cfbf47"),
        Some((
            "5e88099fd4e4196d73c6da2e321031ea4a32f8826de1c0b27b9dc20a2e113fef",
            Some("d815adc9679e3c475eb4dc4cc45f20d1bcd192a3c5f48cdbf8bcfff75a5fb646"),
        )),
    ),
    (
        "rollbar-trace-chain.json",
        "bafbff1fc3ca316896b4ac1f1d2d396ba054681e3beac5ef47ae6400a56405e7",
        Some("fb7babf8dd493251575fcfa865dad1c96fd4b623720a6bcf3945802dd647961d"),
        Some((
            "9616477798ecc43c80271ab3b0fbc5a98d4574c61de877895ba8f9b1932a0ef6",
            Some("3f2055bc41fecf7ae4a8d34b9532b42b689f952e13fadc3851efed4c5629b62d"),
        )),
    ),
];

fn events_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/events")
}

fn fixture(name: &str) -> Event {
    let text = fs::read_to_string(events_folder().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// Gives each frame the PHP 8.4 closure name `{closure:App\Svc::call():N}`
/// and flips `in_app` on each second frame.
fn with_closures(mut event: Event) -> Event {
    let frames = event
        .exception
        .iter_mut()
        .flat_map(|list| list.values.iter_mut())
        .filter_map(|value| value.stacktrace.as_mut())
        .flat_map(|stacktrace| stacktrace.frames.iter_mut());
    for (index, frame) in frames.enumerate() {
        let number = index + 1;
        frame.function = Some(format!("{{closure:App\\Svc::call():{number}}}"));
        if number % 2 == 0 {
            frame.in_app = !frame.in_app;
        }
    }
    event
}

fn check(row: &Row, grouping: &Grouping) {
    let (name, fingerprint, secondary_hash, legacy) = *row;
    assert_eq!(grouping.fingerprint, fingerprint, "{name}: fingerprint");
    assert_eq!(
        grouping.secondary_hash.as_deref(),
        secondary_hash,
        "{name}: secondary hash"
    );
    let expected = legacy.map(|(fingerprint, secondary_hash)| Legacy {
        fingerprint: fingerprint.to_owned(),
        secondary_hash: secondary_hash.map(str::to_owned),
    });
    assert_eq!(grouping.legacy, expected, "{name}: legacy");
}

#[test]
fn the_table_has_a_row_for_each_fixture() {
    let mut names: Vec<String> = fs::read_dir(events_folder())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let rows: Vec<&str> = FIXTURES.iter().map(|row| row.0).collect();
    assert_eq!(names, rows);
}

#[test]
fn the_fixtures_keep_their_hashes() {
    for row in &FIXTURES {
        check(row, &group(&fixture(row.0)));
    }
}

#[test]
fn the_closure_names_keep_their_hashes() {
    for row in &WITH_CLOSURES {
        check(row, &group(&with_closures(fixture(row.0))));
    }
}

/// The fields of a v1 event that the grouping must not read: `user`,
/// `request`, `breadcrumbs`, `contexts` (with `trace` and `contexts.rustybar`)
/// and the time after the clock correction. Each `rustybar-` row keeps its
/// hashes with no such field.
#[test]
fn the_v1_context_fields_do_not_change_the_hashes() {
    let mut checked = 0;
    for row in FIXTURES.iter().filter(|row| row.0.starts_with("rustybar-")) {
        let mut event = fixture(row.0);
        event.user = None;
        event.request = None;
        event.breadcrumbs = None;
        event.contexts = None;
        event.timestamp = "2000-01-01T00:00:00.000000Z".into();
        check(row, &group(&event));
        checked += 1;
    }
    assert_eq!(checked, 8, "the 8 events of the golden batches");
}
