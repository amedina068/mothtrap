//! Runs `install.sh` against a fake `docker`, a fake `ss` and a fake `pgrep`. The fake `docker`
//! records each call, so the tests prove that a dry run changes nothing. The fake `ss` and `pgrep`
//! make the ports and the processes of the host the same on each machine.

#![allow(dead_code, reason = "each test binary uses only a part of these helpers")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops on the first failure"
)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The fake docker answers the read-only calls of the script. With `FAKE_EXISTING=1` the container
/// exists, as in an upgrade. With `FAKE_OLD_INSTALL=1` only the container and the volume `rustybar`
/// of v0.4.0 exist. With `FAKE_OWNER=1` an owner exists, so `setup-url` prints no URL.
/// With `FAKE_NO_NETWORK=1` no Docker network exists. The gateway of the network `bridge` is
/// `172.17.0.1`, and the gateway of each other network is `172.20.0.1`. `FAKE_PORT_LINES` is the
/// output of `docker port`, for example `8080/tcp -> 127.0.0.1:48371`.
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
    "network inspect --format "*" bridge") echo "172.17.0.1 " ;;
    "network inspect --format "*) echo "172.20.0.1 " ;;
    "network inspect "*) [ "${FAKE_NO_NETWORK:-0}" != "1" ] ;;
    "inspect -f {{.State.Running}} "*) echo "${FAKE_RUNNING:-true}" ;;
    "port "*) [ -z "${FAKE_PORT_LINES:-}" ] || printf '%s\n' "$FAKE_PORT_LINES" ;;
    "exec "*"mothtrap setup-url"*) [ "${FAKE_OWNER:-0}" = "1" ] || echo "http://localhost:8080/setup?token=0123456789abcdef0123456789abcdef" ;;
    "logs "*) echo "→ Open http://localhost:8080/setup?token=0123456789abcdef0123456789abcdef" ;;
    *) exit 0 ;;
esac
"#;

/// The fake ss: `ss -ltnH "sport = :<port>"` prints a line for each port in `FAKE_PORTS_IN_USE`.
/// With `-p`, the line names the process `FAKE_PORT_OWNER`, as `ss` does for root.
const FAKE_SS: &str = r#"#!/usr/bin/env bash
args="$*"
port="${args##*:}"
for busy in ${FAKE_PORTS_IN_USE:-}; do
    if [ "$busy" = "$port" ]; then
        users=""
        case "$1" in
            *p*) [ -z "${FAKE_PORT_OWNER:-}" ] || users=" users:((\"$FAKE_PORT_OWNER\",pid=4242,fd=6))" ;;
        esac
        echo "LISTEN 0 511 0.0.0.0:$port 0.0.0.0:*$users"
    fi
done
exit 0
"#;

/// The fake pgrep: `pgrep -x <name>` finds each process in `FAKE_PROCESSES`.
const FAKE_PGREP: &str = r#"#!/usr/bin/env bash
name="${*: -1}"
for process in ${FAKE_PROCESSES:-}; do
    [ "$process" = "$name" ] && echo 4242 && exit 0
done
exit 1
"#;

pub const TOKEN: &str = "0123456789abcdef0123456789abcdef";

pub struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        for (name, script) in [("docker", FAKE_DOCKER), ("ss", FAKE_SS), ("pgrep", FAKE_PGREP)] {
            let path = bin.join(name);
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        Self { dir }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Runs the script in the folder of the sandbox, so a proxy config goes into that folder.
    pub fn install(&self, arguments: &[&str], env: &[(&str, &str)]) -> Output {
        self.install_from(self.dir.path(), arguments, env)
    }

    /// Runs the script in another current folder. `/proc` of the script is the folder `proc` of
    /// the sandbox, so the fake processes of `pgrep` have the cgroup files that a test writes.
    pub fn install_from(&self, folder: &Path, arguments: &[&str], env: &[(&str, &str)]) -> Output {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh");
        let path = format!("{}:{}", self.path("bin").display(), std::env::var("PATH").unwrap());
        let mut command = Command::new("bash");
        command
            .arg(script)
            .args(arguments)
            .current_dir(folder)
            .env("PATH", path)
            .env("MOTHTRAP_PROC_ROOT", self.path("proc"))
            .env("MOTHTRAP_LOG_FILE", self.path("install.log"))
            .env("MOTHTRAP_HTTP_PORT", "48360")
            .env("APP_DOMAIN", "")
            .env_remove("MOTHTRAP_PROXY")
            .env_remove("MOTHTRAP_NETWORK")
            .env_remove("MOTHTRAP_ENV_FILE")
            .env("NO_COLOR", "1");
        for (key, value) in env {
            command.env(key, value);
        }

        command.output().unwrap()
    }

    pub fn docker_calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.path("docker-calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.path("install.log")).unwrap_or_default()
    }

    /// The file in the folder of the sandbox, or `None` when it does not exist.
    pub fn file(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.path(name)).ok()
    }
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}
