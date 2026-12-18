//! Runs `install.sh` against a fake `docker` command. The fake command records each call, so the
//! tests prove that a dry run changes nothing. The image has no PHP, so the script runs the
//! commands of the app with the `mothtrap` wrapper.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops on the first failure"
)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

/// The fake docker answers the read-only calls of the script. With `FAKE_EXISTING=1` the container
/// exists, as in an upgrade. With `FAKE_OLD_INSTALL=1` only the container and the volume `rustybar`
/// of v0.4.0 exist. With `FAKE_OWNER=1` an owner exists, so `setup-url` prints no URL.
/// With `FAKE_NO_NETWORK=1` no Docker network exists.
const FAKE_DOCKER: &str = r#"#!/usr/bin/env bash
echo "$*" >> "$(dirname "$0")/../docker-calls"
case "$*" in
    "info --format {{.ServerVersion}}") echo "27.3.1" ;;
    "compose version --short") echo "2.29.7" ;;
    "container inspect rustybar") [ "${FAKE_EXISTING:-0}" = "1" ] || [ "${FAKE_OLD_INSTALL:-0}" = "1" ] || exit 1 ;;
    "container inspect "*) [ "${FAKE_EXISTING:-0}" = "1" ] || exit 1 ;;
    "volume inspect rustybar") [ "${FAKE_OLD_INSTALL:-0}" = "1" ] || exit 1 ;;
    "volume inspect "*) [ "${FAKE_OLD_INSTALL:-0}" != "1" ] ;;
    "image inspect "*) exit 1 ;;
    "network inspect "*) [ "${FAKE_NO_NETWORK:-0}" != "1" ] ;;
    "inspect -f {{.State.Running}} "*) echo "${FAKE_RUNNING:-true}" ;;
    "exec "*"mothtrap setup-url"*) [ "${FAKE_OWNER:-0}" = "1" ] || echo "http://localhost:8080/setup?token=0123456789abcdef0123456789abcdef" ;;
    "logs "*) echo "→ Open http://localhost:8080/setup?token=0123456789abcdef0123456789abcdef" ;;
    *) exit 0 ;;
esac
"#;

struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        let docker = bin.join("docker");
        std::fs::write(&docker, FAKE_DOCKER).unwrap();
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();

        Self { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn install(&self, arguments: &[&str], env: &[(&str, &str)]) -> Output {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh");
        let path = format!("{}:{}", self.path("bin").display(), std::env::var("PATH").unwrap());
        let mut command = Command::new("bash");
        command
            .arg(script)
            .args(arguments)
            .env("PATH", path)
            .env("MOTHTRAP_LOG_FILE", self.path("install.log"))
            .env("MOTHTRAP_HTTP_PORT", "48360")
            .env("APP_DOMAIN", "")
            .env("NO_COLOR", "1");
        for (key, value) in env {
            command.env(key, value);
        }

        command.output().unwrap()
    }

    fn docker_calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.path("docker-calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.path("install.log")).unwrap_or_default()
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn the_help_lists_the_options_and_runs_no_docker_command() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(&["--help"], &[]);

    assert_eq!(output.status.code(), Some(0));
    for option in [
        "--domain=<host>",
        "--non-interactive",
        "--env-file=<path>",
        "--network=<name>",
        "--dry-run",
        "MOTHTRAP_IMAGE",
        "MOTHTRAP_NETWORK",
    ] {
        assert!(stdout(&output).contains(option), "{option}");
    }
    assert_eq!(sandbox.docker_calls(), [] as [String; 0]);
}

#[test]
fn a_dry_run_on_localhost_prints_the_docker_commands_and_changes_nothing() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(&["--dry-run", "--non-interactive"], &[]);
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(text.contains("$ docker pull ghcr.io/amedina068/mothtrap:latest"));
    assert!(text.contains(
        "$ docker run -d --name mothtrap --restart unless-stopped -p 127.0.0.1:48360:8080 -v mothtrap:/data -e MOTHTRAP_CONTAINER=mothtrap -e APP_URL=http://localhost:48360 ghcr.io/amedina068/mothtrap:latest"
    ));
    assert!(text.contains("$ docker exec mothtrap mothtrap setup-url"));
    assert!(text.contains("Setup URL:  http://localhost:48360/setup?token=<token>"));
    assert!(text.contains("docker exec mothtrap mothtrap mcp:connect --client=claude"));
    for call in sandbox.docker_calls() {
        assert!(
            [
                "info ",
                "compose version",
                "container inspect ",
                "volume inspect ",
                "image inspect ",
                "port "
            ]
            .iter()
            .any(|read| call.starts_with(read)),
            "the dry run called docker {call}"
        );
    }
}

#[test]
fn a_dry_run_with_a_domain_publishes_the_https_ports() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(&["--dry-run", "--domain=Errors.Example.com"], &[]);
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(text.contains(
        "-p 80:80 -p 443:443 -p 443:443/udp -v mothtrap:/data -e MOTHTRAP_CONTAINER=mothtrap -e APP_DOMAIN=errors.example.com ghcr.io/amedina068/mothtrap:latest"
    ));
}

#[test]
fn the_setup_url_goes_to_the_terminal_and_never_to_the_log() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(&["--non-interactive"], &[("MOTHTRAP_WAIT_SECONDS", "5")]);

    assert_eq!(output.status.code(), Some(0), "{}{}", stdout(&output), stderr(&output));
    assert!(stdout(&output).contains(&format!("Setup URL:  http://localhost:48360/setup?token={TOKEN}")));
    assert!(
        sandbox
            .log()
            .contains("docker run -d --name mothtrap --restart unless-stopped")
    );
    assert!(!sandbox.log().contains(TOKEN));
    assert!(
        sandbox
            .docker_calls()
            .iter()
            .any(|call| call == "exec mothtrap mothtrap setup-url --no-interaction")
    );
}

#[test]
fn the_container_log_in_the_install_log_has_no_setup_token() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--non-interactive"],
        &[("FAKE_RUNNING", "false"), ("MOTHTRAP_WAIT_SECONDS", "5")],
    );

    assert_eq!(output.status.code(), Some(1));
    assert!(sandbox.log().contains("/setup?token=<hidden>"));
    assert!(!sandbox.log().contains(TOKEN));
}

/// An upgrade, also from v0.2.0: the script replaces the container and keeps the volume.
#[test]
fn an_upgrade_replaces_the_container_and_keeps_the_volume() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--non-interactive"],
        &[("FAKE_EXISTING", "1"), ("MOTHTRAP_WAIT_SECONDS", "5")],
    );
    let calls = sandbox.docker_calls();

    assert_eq!(output.status.code(), Some(0), "{}{}", stdout(&output), stderr(&output));
    assert!(stdout(&output).contains("The new container keeps the volume. It runs the new migrations first."));
    assert!(calls.iter().any(|call| call == "rm -f mothtrap"));
    assert!(
        calls
            .iter()
            .any(|call| call.starts_with("run -d --name mothtrap") && call.contains("-v mothtrap:/data"))
    );
    assert!(!calls.iter().any(|call| call.starts_with("volume rm")));
}

/// An install of v0.4.0 has the container and the volume `rustybar`. The script replaces the old
/// container with the container `mothtrap`, and keeps the old volume.
#[test]
fn an_upgrade_of_an_old_install_keeps_the_old_volume() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--non-interactive"],
        &[("FAKE_OLD_INSTALL", "1"), ("MOTHTRAP_WAIT_SECONDS", "5")],
    );
    let calls = sandbox.docker_calls();
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(
        text.contains("The volume \"rustybar\" of an older install exists. The script keeps it."),
        "{text}"
    );
    assert!(
        text.contains(
            "The container \"rustybar\" of an older install exists. The script replaces it with \"mothtrap\"."
        ),
        "{text}"
    );
    assert!(text.contains("The new container keeps the volume. It runs the new migrations first."));
    assert!(calls.iter().any(|call| call == "rm -f rustybar"), "{calls:#?}");
    assert!(calls.iter().any(|call| call == "port rustybar"), "{calls:#?}");
    assert!(
        calls.iter().any(|call| call.starts_with("run -d --name mothtrap")
            && call.contains("-v rustybar:/data")
            && call.contains("-e MOTHTRAP_CONTAINER=mothtrap")),
        "{calls:#?}"
    );
    assert!(text.contains("Back up the /data volume (\"rustybar\")."), "{text}");
}

/// A volume that a variable names stays, also when the volume `rustybar` of an old install exists.
#[test]
fn a_named_volume_skips_the_old_install() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--dry-run", "--non-interactive"],
        &[("FAKE_OLD_INSTALL", "1"), ("MOTHTRAP_VOLUME", "errors")],
    );
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(!text.contains("The volume \"rustybar\""), "{text}");
    assert!(text.contains("-v errors:/data"), "{text}");
}

/// A second run on an instance that has an owner: the summary says to log in, not to open the
/// setup URL.
#[test]
fn a_second_run_with_an_owner_says_to_log_in() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--non-interactive"],
        &[
            ("FAKE_EXISTING", "1"),
            ("FAKE_OWNER", "1"),
            ("MOTHTRAP_WAIT_SECONDS", "5"),
        ],
    );
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(text.contains("An owner account exists. Log in with it."), "{text}");
    assert!(text.contains("Log in:     http://localhost:48360/login"), "{text}");
    assert!(!text.contains("open the setup URL"), "{text}");
    assert!(!text.contains("Setup URL:"), "{text}");
}

/// The container gets its own name, so the app prints it in mcp:connect.
#[test]
fn the_container_knows_its_name() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--non-interactive"],
        &[
            ("MOTHTRAP_CONTAINER", "mothtrap-dogfood"),
            ("MOTHTRAP_WAIT_SECONDS", "5"),
        ],
    );
    let calls = sandbox.docker_calls();

    assert_eq!(output.status.code(), Some(0), "{}{}", stdout(&output), stderr(&output));
    assert!(
        calls
            .iter()
            .any(|call| call.starts_with("run -d --name mothtrap-dogfood")
                && call.contains("-e MOTHTRAP_CONTAINER=mothtrap-dogfood")),
        "{calls:#?}"
    );
    assert!(stdout(&output).contains("docker exec mothtrap-dogfood mothtrap mcp:connect --client=claude"));
}

#[test]
fn bad_input_stops_the_script_with_a_fix() {
    let sandbox = Sandbox::new();

    let unknown = sandbox.install(&["--color"], &[]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(stderr(&unknown).contains("Unknown option: --color"));
    assert!(stderr(&unknown).contains("Fix:"));

    let domain = sandbox.install(&["--dry-run", "--domain=not a domain"], &[]);
    assert_eq!(domain.status.code(), Some(1));
    assert!(stderr(&domain).contains("is not a valid domain"));
}

/// Each run makes a new container. `MOTHTRAP_NETWORK` attaches each new container to the network,
/// so a second run keeps the mail server and the webhooks on the network (dogfood N3).
#[test]
fn each_run_attaches_the_container_to_the_network() {
    for existing in ["0", "1"] {
        let sandbox = Sandbox::new();

        let output = sandbox.install(
            &["--non-interactive"],
            &[
                ("MOTHTRAP_NETWORK", "mail-net"),
                ("FAKE_EXISTING", existing),
                ("MOTHTRAP_WAIT_SECONDS", "5"),
            ],
        );
        let calls = sandbox.docker_calls();

        assert_eq!(output.status.code(), Some(0), "{}{}", stdout(&output), stderr(&output));
        assert!(
            calls.iter().any(|call| call == "network inspect mail-net"),
            "{calls:#?}"
        );
        assert!(
            calls
                .iter()
                .any(|call| call.starts_with("run -d --name mothtrap --restart unless-stopped --network mail-net -p")),
            "{calls:#?}"
        );
    }
}

#[test]
fn the_network_option_is_the_same_as_the_variable() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(&["--dry-run", "--network=mail-net"], &[]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stdout(&output).contains("$ docker run -d --name mothtrap --restart unless-stopped --network mail-net -p"));
}

#[test]
fn a_missing_or_bad_network_stops_the_script_with_a_fix() {
    let sandbox = Sandbox::new();

    let missing = sandbox.install(
        &["--non-interactive"],
        &[("MOTHTRAP_NETWORK", "mail-net"), ("FAKE_NO_NETWORK", "1")],
    );
    assert_eq!(missing.status.code(), Some(1));
    assert!(stderr(&missing).contains("The Docker network mail-net does not exist."));
    assert!(stderr(&missing).contains("docker network create mail-net"));
    assert!(!sandbox.docker_calls().iter().any(|call| call.starts_with("run ")));

    let bad = sandbox.install(&["--network=mail net"], &[]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(stderr(&bad).contains("is not a valid Docker network name"));
}
