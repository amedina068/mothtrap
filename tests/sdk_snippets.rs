//! The SDK snippets. Ports `tests/Unit/SdkSnippetsTest.php` of the PHP app.

use std::collections::{BTreeMap, BTreeSet};

use app::services::sdk_snippets;

#[test]
fn the_data_file_has_the_sdks_of_the_plan() {
    let data = sdk_snippets::data().expect("the data file is valid");
    let ids: Vec<String> = data
        .groups
        .iter()
        .flat_map(|group| {
            group
                .snippets
                .iter()
                .map(move |snippet| format!("{}/{}", group.id, snippet.id))
        })
        .collect();

    assert_eq!(
        ids,
        [
            "sentry/laravel",
            "sentry/php",
            "sentry/javascript",
            "sentry/vue",
            "sentry/react",
            "sentry/node",
            "sentry/python",
            "rollbar/rollbar-laravel",
            "rollbar/rollbar-php",
            "rollbar/rollbar-js",
            "rollbar/rollbar-node",
            "rollbar/rollbar-python",
        ]
    );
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
        ("DSN", "http://abc@localhost:8080/7".to_owned()),
        ("ROLLBAR_TOKEN", "server-token".to_owned()),
        ("ROLLBAR_CLIENT_TOKEN", "client-token".to_owned()),
        ("ROLLBAR_ENDPOINT", "http://localhost:8080/api/1/".to_owned()),
        ("ROLLBAR_ITEM_URL", "http://localhost:8080/api/1/item/".to_owned()),
        ("ENVELOPE_URL", "http://localhost:8080/api/7/envelope/".to_owned()),
        ("SENTRY_KEY", "abc".to_owned()),
    ]);

    let rendered = sdk_snippets::render(&values).expect("the snippets render");
    let json = serde_json::to_string(&rendered).expect("the snippets serialize");

    assert!(!json.contains("{{"));
    assert_eq!(
        rendered.groups[0].snippets[0].steps[1].code,
        "SENTRY_LARAVEL_DSN=http://abc@localhost:8080/7"
    );
    assert!(
        rendered
            .test_event
            .code
            .contains("'http://localhost:8080/api/7/envelope/'")
    );
    assert!(rendered.test_event.code.contains("sentry_key=abc,"));
}

#[test]
fn the_rollbar_laravel_snippet_adds_the_channel_to_the_log_stack() {
    // Without this step, the rollbar channel exists but Laravel does not write to it, so no item
    // reaches rustybar.
    let data = sdk_snippets::data().expect("the data file is valid");
    let rollbar = data
        .groups
        .iter()
        .find(|group| group.id == "rollbar")
        .expect("the rollbar group");
    let snippet = &rollbar.snippets[0];
    let code: Vec<&str> = snippet.steps.iter().map(|step| step.code.as_str()).collect();

    assert_eq!(snippet.id, "rollbar-laravel");
    assert!(code.join("\n").contains("LOG_STACK=single,rollbar"));
}

#[test]
fn the_rollbar_laravel_snippet_reads_the_endpoint_from_env_and_sends_the_user_and_the_release() {
    // The dogfood of 2026-12-15: 3 of 4 apps sent no person and 0 of 4 sent a release.
    let data = sdk_snippets::data().expect("the data file is valid");
    let rollbar = data
        .groups
        .iter()
        .find(|group| group.id == "rollbar")
        .expect("the rollbar group");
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
