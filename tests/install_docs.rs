//! The facts of README.md and INSTALL.md that the dogfood of 2026-12-15 found wrong or missing
//! (D1 to D5). The SDK snippets have their own test in `tests/sdk_snippets.rs`.

const README: &str = include_str!("../README.md");
const INSTALL: &str = include_str!("../INSTALL.md");

#[test]
fn the_health_check_uses_the_port_of_the_container() {
    // The container serves 8080. Port 8000 is the port of `laravel dev` only.
    assert!(!README.contains("localhost:8000/healthz"));
    assert!(README.contains("curl http://localhost:8080/healthz"));
}

#[test]
fn the_feature_list_has_no_old_version_in_its_heading() {
    assert!(README.contains("\n## Features\n"));
    assert!(!README.contains("Features of v0.1"));
}

#[test]
fn install_md_lists_the_variables_that_pin_an_instance() {
    for variable in [
        "RUSTYBAR_VERSION",
        "RUSTYBAR_HTTP_PORT",
        "RUSTYBAR_CONTAINER",
        "RUSTYBAR_VOLUME",
    ] {
        assert!(INSTALL.contains(&format!("| `{variable}` |")), "{variable}");
    }
    assert!(!INSTALL.contains("the container listens on `127.0.0.1:8080` of the server only"));
}

#[test]
fn the_mail_notes_say_that_localhost_is_the_container() {
    assert!(README.contains("`MAIL_HOST=localhost` or `127.0.0.1` is the container itself"));
    assert!(INSTALL.contains("`MAIL_HOST=localhost` and `127.0.0.1` are the container itself"));
}

#[test]
fn move_from_rollbar_names_person_fn_and_code_version() {
    // The steps to keep a Rollbar SDK until v1.0.0 moved from the README to the migration guide.
    let guide = include_str!("../docs/migrate/from-rollbar.md");
    let section = guide
        .split("## Keep a Rollbar SDK until v1.0.0")
        .nth(1)
        .expect("the section exists");

    assert!(section.contains("env('ROLLBAR_ENDPOINT')"));
    assert!(section.contains("`person_fn`"));
    assert!(section.contains("`code_version`"));
    assert!(README.contains("[docs/migrate/from-rollbar.md](docs/migrate/from-rollbar.md)"));
}
