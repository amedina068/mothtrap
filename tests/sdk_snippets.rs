//! The SDK snippets. Ports `tests/Unit/SdkSnippetsTest.php` of the PHP app. v0.9.0 removed the
//! group `legacy` of the Sentry and Rollbar SDKs, so only the Mothtrap group stays.

use std::collections::{BTreeMap, BTreeSet};

use app::services::sdk_snippets::{self, Group};

/// The ids of each snippet, as `group/snippet` or `group/child group/snippet`.
fn ids(groups: &[Group], prefix: &str) -> Vec<String> {
    groups
        .iter()
        .flat_map(|group| {
            let path = format!("{prefix}{}/", group.id);
            let mut ids: Vec<String> = group
                .snippets
                .iter()
                .map(|snippet| format!("{path}{}", snippet.id))
                .collect();
            ids.extend(self::ids(&group.groups, &path));
            ids
        })
        .collect()
}

/// The group at the path of ids, for example `["mothtrap"]`.
fn group<'a>(groups: &'a [Group], path: &[&str]) -> &'a Group {
    let (first, rest) = path.split_first().expect("a path");
    let group = groups
        .iter()
        .find(|group| group.id == *first)
        .unwrap_or_else(|| panic!("the group {first}"));

    if rest.is_empty() {
        group
    } else {
        self::group(&group.groups, rest)
    }
}

#[test]
fn the_data_file_has_the_sdks_of_the_plan() {
    let data = sdk_snippets::data().expect("the data file is valid");

    assert_eq!(
        ids(&data.groups, ""),
        [
            "mothtrap/laravel",
            "mothtrap/php",
            "mothtrap/vue",
            "mothtrap/vue-inertia",
            "mothtrap/react",
            "mothtrap/browser",
            "mothtrap/node",
            "mothtrap/python",
            "mothtrap/django",
            "mothtrap/fastapi",
        ]
    );
}

#[test]
fn the_mothtrap_group_is_the_only_group() {
    let data = sdk_snippets::data().expect("the data file is valid");

    assert_eq!(data.groups.len(), 1);
    assert_eq!(data.groups[0].id, "mothtrap");
    assert!(data.groups[0].groups.is_empty());
    for name in [
        "DSN",
        "ROLLBAR_TOKEN",
        "ROLLBAR_CLIENT_TOKEN",
        "ROLLBAR_ENDPOINT",
        "ROLLBAR_ITEM_URL",
    ] {
        assert!(!data.placeholders.contains_key(name), "{name}");
    }
}

/// The code of each step of a snippet.
fn code<'a>(groups: &'a [Group], id: &str) -> Vec<(&'a str, &'a str)> {
    group(groups, &["mothtrap"])
        .snippets
        .iter()
        .find(|snippet| snippet.id == id)
        .unwrap_or_else(|| panic!("the snippet {id}"))
        .steps
        .iter()
        .map(|step| (step.language.as_str(), step.code.as_str()))
        .collect()
}

const FRONT_END: [&str; 4] = ["vue", "vue-inertia", "react", "browser"];

const BACK_END: [(&str, &str, &str); 6] = [
    (
        "laravel",
        "composer require mothtrap/mothtrap-laravel",
        "php artisan mothtrap:test",
    ),
    (
        "php",
        "composer require mothtrap/mothtrap-php",
        "Mothtrap\\Mothtrap::init();",
    ),
    (
        "node",
        "npm install @mothtrap/node",
        "import * as Mothtrap from \"@mothtrap/node\"",
    ),
    ("python", "pip install mothtrap", "mothtrap.init();"),
    ("django", "pip install mothtrap", "mothtrap.init();"),
    ("fastapi", "pip install mothtrap", "mothtrap.init();"),
];

/// Step 1 of a back end is one block: it installs the SDK, writes the values and sends a test.
#[test]
fn one_block_sets_up_a_back_end() {
    let data = sdk_snippets::data().expect("the data file is valid");

    for (id, install, test) in BACK_END {
        let (language, block) = code(&data.groups, id)[0];
        assert_eq!(language, "bash", "{id}");
        for part in [
            install,
            // The block removes the old lines first, so a second run adds no second line.
            "awk '!/^MOTHTRAP_(URL|KEY)=/' .env > .env.new &&",
            "'{{MOTHTRAP_URL}}' '{{SERVER_KEY}}' >> .env.new &&",
            "cp .env.new .env && rm .env.new &&",
            test,
        ] {
            assert!(block.contains(part), "{id}: {part}\n{block}");
        }
    }
}

/// The server key is a secret. It goes into .env and the environment, never into a source file.
#[test]
fn the_server_key_is_never_in_code() {
    let data = sdk_snippets::data().expect("the data file is valid");

    for (id, _, _) in BACK_END {
        for (language, code) in code(&data.groups, id) {
            assert!(!code.contains("BROWSER_KEY"), "{id}: {code}");
            if code.contains("SERVER_KEY") {
                assert!(["bash", "dotenv"].contains(&language), "{id}: {code}");
                assert!(!code.contains("export "), "{id}: {code}");
            }
        }
    }
    for id in FRONT_END {
        for (_, code) in code(&data.groups, id) {
            assert!(!code.contains("SERVER_KEY"), "{id}: {code}");
        }
    }
}

/// The test error of a browser is a line for the console, so no app keeps it.
#[test]
fn a_browser_app_sends_the_test_error_from_the_console() {
    let data = sdk_snippets::data().expect("the data file is valid");

    for id in FRONT_END {
        let steps = code(&data.groups, id);
        assert!(steps[0].1.starts_with("npm install @mothtrap/browser"), "{id}");
        assert!(steps[1].1.contains("url: '{{MOTHTRAP_URL}}',"), "{id}");
        assert!(steps[1].1.contains("key: '{{MOTHTRAP_BROWSER_KEY}}',"), "{id}");
        assert!(!steps[1].1.contains("throw"), "{id}");
        assert_eq!(
            steps[2].1, "setTimeout(() => { throw new Error('Mothtrap test') })",
            "{id}"
        );
    }
}

/// A fixed release or version is wrong for each app. Only the integrity hash of the script tag
/// needs an exact version.
#[test]
fn no_snippet_has_a_fixed_release() {
    let data = sdk_snippets::data().expect("the data file is valid");

    for snippet in &group(&data.groups, &["mothtrap"]).snippets {
        for step in &snippet.steps {
            assert!(!step.code.contains("release: \""), "{}: {}", snippet.id, step.code);
            assert!(!step.code.contains("release: '"), "{}: {}", snippet.id, step.code);
            assert_eq!(
                step.code.contains("integrity="),
                step.code.contains("@mothtrap/browser@"),
                "{}: {}",
                snippet.id,
                step.code
            );
            // The server SDKs read a commit of 7 characters. The browser needs the same text.
            if step.code.contains("rev-parse") {
                assert!(step.code.contains("rev-parse --short=7 HEAD"), "{}", step.code);
            }
        }
    }
}

#[test]
fn the_test_event_sends_a_v1_batch_with_the_server_key() {
    let data = sdk_snippets::data().expect("the data file is valid");
    let code = &data.test_event.code;

    assert!(code.contains("'{{MOTHTRAP_URL}}/api/ingest/v1/batch'"), "{code}");
    assert!(code.contains("-H 'Authorization: Bearer {{SERVER_KEY}}'"), "{code}");
    assert!(code.contains("\"items\":[{\"type\":\"event\""), "{code}");
    assert!(!code.contains("envelope"), "{code}");
}

#[test]
fn each_placeholder_in_the_snippets_is_defined() {
    let json = include_str!("../resources/data/sdk-snippets.json");
    let used: BTreeSet<&str> = json
        .split("{{")
        .skip(1)
        .filter_map(|rest| rest.split_once("}}").map(|(name, _)| name))
        .filter(|name| {
            name.chars()
                .all(|character| character.is_ascii_uppercase() || character == '_')
        })
        .collect();
    let data = sdk_snippets::data().expect("the data file is valid");

    assert!(!used.is_empty());
    for name in used {
        assert!(data.placeholders.contains_key(name), "{name} is defined");
    }
}

#[test]
fn render_replaces_each_placeholder() {
    let values = BTreeMap::from([
        ("MOTHTRAP_URL", "http://localhost:8080".to_owned()),
        ("SERVER_KEY", "mts_...".to_owned()),
        (
            "MOTHTRAP_BROWSER_KEY",
            "rbp_0123456789abcdef0123456789abcdef".to_owned(),
        ),
    ]);

    let rendered = sdk_snippets::render(&values).expect("the snippets render");
    let json = serde_json::to_string(&rendered).expect("the snippets serialize");

    assert!(!json.contains("{{"));
    assert!(
        code(&rendered.groups, "laravel")
            .iter()
            .any(|(_, code)| *code == "MOTHTRAP_URL=http://localhost:8080\nMOTHTRAP_KEY=mts_...")
    );
    for id in FRONT_END {
        assert!(
            code(&rendered.groups, id)[1]
                .1
                .contains("key: 'rbp_0123456789abcdef0123456789abcdef',"),
            "{id}"
        );
    }
    assert!(
        rendered
            .test_event
            .code
            .contains("'http://localhost:8080/api/ingest/v1/batch'")
    );
    assert!(rendered.test_event.code.contains("Bearer mts_..."));
}

#[test]
fn the_readme_shows_the_same_snippets_as_the_data_file() {
    let readme = include_str!("../README.md");
    let block = sdk_snippets::readme_block().expect("the README block renders");

    assert!(
        readme.contains(&block),
        "The SDK snippets in README.md are not the same as resources/data/sdk-snippets.json."
    );
}

#[test]
fn the_readme_shows_only_the_mothtrap_snippets() {
    let block = sdk_snippets::readme_block().expect("the README block renders");

    assert!(block.contains("### Mothtrap SDKs"), "{block}");
    assert!(block.contains("composer require mothtrap/mothtrap-laravel"), "{block}");
    assert!(!block.contains("Legacy SDKs"), "{block}");
    assert!(!block.contains("sentry/sentry-laravel"), "{block}");
    assert!(!block.contains("rollbar/rollbar-laravel"), "{block}");
}
