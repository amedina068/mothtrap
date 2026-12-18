//! The SDK snippets. Ports `tests/Unit/SdkSnippetsTest.php` of the PHP app, with the Mothtrap group
//! of v0.4.0 first and the Sentry and Rollbar groups under the group `legacy`.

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

/// The group at the path of ids, for example `["legacy", "rollbar"]`.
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
            "mothtrap/browser",
            "legacy/sentry/laravel",
            "legacy/sentry/php",
            "legacy/sentry/javascript",
            "legacy/sentry/vue",
            "legacy/sentry/react",
            "legacy/sentry/node",
            "legacy/sentry/python",
            "legacy/rollbar/rollbar-laravel",
            "legacy/rollbar/rollbar-php",
            "legacy/rollbar/rollbar-js",
            "legacy/rollbar/rollbar-node",
            "legacy/rollbar/rollbar-python",
        ]
    );
}

#[test]
fn the_mothtrap_group_is_first_and_the_legacy_group_has_the_deprecation_text() {
    let data = sdk_snippets::data().expect("the data file is valid");

    assert_eq!(data.groups[0].id, "mothtrap");
    assert!(data.groups[0].groups.is_empty());
    assert!(data.groups[0].summary.contains("pre-1.0"));

    let legacy = group(&data.groups, &["legacy"]);
    assert!(legacy.snippets.is_empty());
    assert!(legacy.summary.contains("deprecated"), "{}", legacy.summary);
    assert!(legacy.summary.contains("v1.0.0 removes"), "{}", legacy.summary);
    assert!(legacy.summary.contains("/docs/migrate"), "{}", legacy.summary);
}

#[test]
fn the_mothtrap_snippets_use_the_env_names_and_the_init_code_of_the_sdk_readmes() {
    let data = sdk_snippets::data().expect("the data file is valid");
    let mothtrap = group(&data.groups, &["mothtrap"]);
    let code = |index: usize| -> String {
        mothtrap.snippets[index]
            .steps
            .iter()
            .map(|step| step.code.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };

    let laravel = code(0);
    assert!(
        laravel.contains("composer require mothtrap/mothtrap-laravel"),
        "{laravel}"
    );
    assert!(
        laravel.contains("MOTHTRAP_URL={{MOTHTRAP_URL}}\nMOTHTRAP_KEY={{SERVER_KEY}}"),
        "{laravel}"
    );
    assert!(laravel.contains("'driver' => 'mothtrap',"), "{laravel}");
    assert!(laravel.contains("artisan mothtrap:test"), "{laravel}");

    let php = code(1);
    assert!(php.contains("composer require mothtrap/mothtrap-php"), "{php}");
    assert!(php.contains("Mothtrap\\Mothtrap::init(["), "{php}");

    let vue = code(2);
    assert!(vue.contains("npm install @mothtrap/browser @mothtrap/vue"), "{vue}");
    assert!(
        vue.contains("VITE_MOTHTRAP_BROWSER_KEY={{MOTHTRAP_BROWSER_KEY}}"),
        "{vue}"
    );
    assert!(vue.contains("app.use(createMothtrap({"), "{vue}");
    assert!(vue.contains("instrumentInertia(router, {"), "{vue}");

    let browser = code(3);
    assert!(browser.contains("npm install @mothtrap/browser"), "{browser}");
    assert!(browser.contains("Mothtrap.init({"), "{browser}");
    assert!(browser.contains("dist/mothtrap.iife.js"), "{browser}");

    // The front-end snippets never ask for the server key.
    assert!(!vue.contains("SERVER_KEY"), "{vue}");
    assert!(!browser.contains("SERVER_KEY"), "{browser}");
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
        ("DSN", "http://abc@localhost:8080/7".to_owned()),
        ("ROLLBAR_TOKEN", "server-token".to_owned()),
        ("ROLLBAR_CLIENT_TOKEN", "client-token".to_owned()),
        ("ROLLBAR_ENDPOINT", "http://localhost:8080/api/1/".to_owned()),
        ("ROLLBAR_ITEM_URL", "http://localhost:8080/api/1/item/".to_owned()),
    ]);

    let rendered = sdk_snippets::render(&values).expect("the snippets render");
    let json = serde_json::to_string(&rendered).expect("the snippets serialize");

    assert!(!json.contains("{{"));
    assert_eq!(
        rendered.groups[0].snippets[0].steps[1].code,
        "MOTHTRAP_URL=http://localhost:8080\nMOTHTRAP_KEY=mts_..."
    );
    assert!(
        rendered.groups[0].snippets[3].steps[1]
            .code
            .contains("key: \"rbp_0123456789abcdef0123456789abcdef\",")
    );
    assert_eq!(
        group(&rendered.groups, &["legacy", "sentry"]).snippets[0].steps[1].code,
        "SENTRY_LARAVEL_DSN=http://abc@localhost:8080/7"
    );
    assert!(
        rendered
            .test_event
            .code
            .contains("'http://localhost:8080/api/ingest/v1/batch'")
    );
    assert!(rendered.test_event.code.contains("Bearer mts_..."));
}

#[test]
fn the_rollbar_laravel_snippet_adds_the_channel_to_the_log_stack() {
    // Without this step, the rollbar channel exists but Laravel does not write to it, so no item
    // reaches Mothtrap.
    let data = sdk_snippets::data().expect("the data file is valid");
    let rollbar = group(&data.groups, &["legacy", "rollbar"]);
    let snippet = &rollbar.snippets[0];
    let code: Vec<&str> = snippet.steps.iter().map(|step| step.code.as_str()).collect();

    assert_eq!(snippet.id, "rollbar-laravel");
    assert!(code.join("\n").contains("LOG_STACK=single,rollbar"));
}

#[test]
fn the_rollbar_laravel_snippet_reads_the_endpoint_from_env_and_sends_the_user_and_the_release() {
    // The dogfood of 2026-12-15: 3 of 4 apps sent no person and 0 of 4 sent a release.
    let data = sdk_snippets::data().expect("the data file is valid");
    let rollbar = group(&data.groups, &["legacy", "rollbar"]);
    let code: Vec<&str> = rollbar.snippets[0]
        .steps
        .iter()
        .map(|step| step.code.as_str())
        .collect();
    let code = code.join("\n");

    assert!(code.contains("ROLLBAR_ENDPOINT={{ROLLBAR_ENDPOINT}}"), "{code}");
    assert!(code.contains("'endpoint' => env('ROLLBAR_ENDPOINT'),"), "{code}");
    assert!(code.contains("'person_fn' => 'Auth::user',"), "{code}");
    assert!(code.contains("'code_version' => env('APP_VERSION'),"), "{code}");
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
    // The first-run page keeps the Sentry and Rollbar snippets. The README links to the migration
    // guides for them.
    let block = sdk_snippets::readme_block().expect("the README block renders");

    assert!(block.contains("### Mothtrap SDKs"), "{block}");
    assert!(block.contains("composer require mothtrap/mothtrap-laravel"), "{block}");
    assert!(!block.contains("Legacy SDKs"), "{block}");
    assert!(!block.contains("sentry/sentry-laravel"), "{block}");
    assert!(!block.contains("rollbar/rollbar-laravel"), "{block}");
}
