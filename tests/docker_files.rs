//! The Docker image reads names, paths and defaults that the app also holds. These tests fail when
//! the two sides are different. They read the files only. `scripts/test-image.sh` runs the image.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test stops on the first failure"
)]

use std::path::Path;

const SERVICES: [&str; 6] = [
    "mothtrap-web",
    "mothtrap-queue",
    "mothtrap-scheduler",
    "mothtrap-alerts",
    "mothtrap-caddy",
    "mothtrap-ready",
];

fn file(path: &str) -> String {
    let full = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|error| panic!("{}: {error}", full.display()))
}

fn exists(path: &str) -> bool {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path).exists()
}

#[test]
fn the_image_sets_the_defaults_of_v0_2_0() {
    let dockerfile = file("Dockerfile");

    for default in [
        "APP_ENV=production",
        "APP_BASE_PATH=/app",
        "APP_KEY_FILE=/data/.secrets/app_key",
        "SERVER_HOST=0.0.0.0",
        "LOG_CHANNEL=stderr",
        "DB_CONNECTION=sqlite",
        "DB_DATABASE=/data/database.sqlite",
        "QUEUE_CONNECTION=database",
        "CACHE_STORE=database",
        "SESSION_DRIVER=file",
        "S6_CMD_WAIT_FOR_SERVICES_MAXTIME=0",
        "S6_BEHAVIOUR_IF_STAGE2_FAILS=2",
    ] {
        assert!(
            dockerfile
                .lines()
                .any(|line| line.trim().trim_end_matches('\\').trim_end() == default),
            "the Dockerfile has no ENV line {default}"
        );
    }
    assert!(dockerfile.contains("EXPOSE 8080 80 443"));
    assert!(dockerfile.contains("VOLUME [\"/data\"]"));
}

#[test]
fn the_image_runs_as_the_uid_of_www_data_in_v0_2_0() {
    let dockerfile = file("Dockerfile");

    assert!(dockerfile.contains("addgroup -S -g 33 mothtrap"));
    assert!(dockerfile.contains("adduser -S -D -H -u 33 -G mothtrap"));
    assert!(dockerfile.contains("USER mothtrap"));
}

#[test]
fn the_environment_maps_the_variables_of_v0_2_0() {
    let env = file("deploy/docker/mothtrap/env.sh");

    assert!(env.contains(r#"APP_KEY="$(tr -d '\r\n' < "$APP_KEY_FILE")""#));
    assert!(env.contains(r#"APP_URL="https://${APP_DOMAIN}""#));
    assert!(env.contains(r#"APP_URL="http://localhost:8080""#));
    assert!(env.contains(r#"SERVER_PORT="${SERVER_PORT:-${NGINX_HTTP_PORT:-8080}}""#));
    assert!(env.contains(r#"if [ "${CACHE_STORE:-}" = "file" ]; then"#));
    assert!(env.contains("    CACHE_STORE=database"));
    assert!(env.contains(r#"DATABASE_URL="$DB_URL""#));
}

/// The spool stays in /data/spool, and each variable of the scripts also reads its old
/// `RUSTYBAR_*` name.
#[test]
fn the_environment_reads_the_old_variable_names() {
    let env = file("deploy/docker/mothtrap/env.sh");

    assert!(env.contains(r#"MOTHTRAP_SPOOL_DIR="${MOTHTRAP_SPOOL_DIR:-${RUSTYBAR_SPOOL_DIR:-/data/spool}}""#));
    assert!(env.contains(
        "for mothtrap_name in DATA_DIR DB_WAIT_SECONDS MIGRATE ALERTS QUEUE_WORKER QUEUE_VERBOSE SCHEDULER; do"
    ));
    for name in [
        "DATA_DIR",
        "DB_WAIT_SECONDS",
        "MIGRATE",
        "ALERTS",
        "QUEUE_WORKER",
        "QUEUE_VERBOSE",
        "SCHEDULER",
    ] {
        assert!(
            app::config::env_names::NAMES.contains(&format!("MOTHTRAP_{name}").as_str()),
            "env_names::NAMES has no MOTHTRAP_{name}"
        );
    }
}

/// The app reads the spool folder and the key file that the image sets. The `pgsql` connection
/// is the name of `DB_CONNECTION=pgsql` in v0.2.0.
#[test]
fn the_app_reads_the_names_that_the_image_sets() {
    assert!(file("src/ingest/config.rs").contains(r#"spool_dir => "MOTHTRAP_SPOOL_DIR","#));
    assert!(file("src/config/mothtrap.rs").contains(r#"#[env("APP_KEY_FILE")]"#));
    assert!(file("src/config/database.rs").contains(r#".add_connection("pgsql", "#));
}

#[test]
fn the_image_registers_each_service_after_the_start_script() {
    for service in SERVICES {
        let folder = format!("deploy/docker/s6-rc.d/{service}");

        assert_eq!(file(&format!("{folder}/type")).trim(), "longrun", "{service}");
        assert!(exists(&format!("{folder}/run")), "{service} has no run script");
        assert!(exists(&format!("{folder}/dependencies.d/mothtrap-init")), "{service}");
        assert!(
            exists(&format!("deploy/docker/s6-rc.d/user/contents.d/{service}")),
            "{service}"
        );
        assert!(
            file(&format!("{folder}/run")).contains(". /etc/mothtrap/env.sh"),
            "{service} does not read the environment of the image"
        );
    }

    assert_eq!(file("deploy/docker/s6-rc.d/mothtrap-init/type").trim(), "oneshot");
    assert_eq!(
        file("deploy/docker/s6-rc.d/mothtrap-init/up").trim(),
        "/etc/mothtrap/init.sh"
    );
    assert!(exists("deploy/docker/s6-rc.d/user/contents.d/mothtrap-init"));
    assert!(exists(
        "deploy/docker/s6-rc.d/mothtrap-ready/dependencies.d/mothtrap-web"
    ));
}

#[test]
fn each_service_has_an_opt_out_variable() {
    for (service, variable) in [
        ("mothtrap-queue", "MOTHTRAP_QUEUE_WORKER"),
        ("mothtrap-scheduler", "MOTHTRAP_SCHEDULER"),
        ("mothtrap-alerts", "MOTHTRAP_ALERTS"),
        ("mothtrap-caddy", "CADDY_ENABLED"),
    ] {
        let run = file(&format!("deploy/docker/s6-rc.d/{service}/run"));

        assert!(run.contains(&format!("${{{variable}:-true}}")), "{service}");
        assert!(run.contains("exec s6-pause"), "{service}");
    }
}

#[test]
fn the_services_run_the_commands_of_the_binary() {
    let run = |service: &str| file(&format!("deploy/docker/s6-rc.d/{service}/run"));

    assert!(run("mothtrap-web").contains("exec /app/mothtrap\n"));
    assert!(run("mothtrap-queue").contains("exec /app/mothtrap queue:work"));
    assert!(run("mothtrap-scheduler").contains("exec /app/mothtrap schedule:work"));
    assert!(run("mothtrap-alerts").contains("exec /app/mothtrap alerts:dispatch --loop"));
    assert!(run("mothtrap-ready").contains("/app/mothtrap setup-url"));
}

/// The commands that the services and the start script run must exist in the app.
#[test]
fn the_commands_of_the_image_exist_in_the_app() {
    assert!(file("src/console/alerts_dispatch.rs").contains(r#"#[command("alerts:dispatch""#));
    assert!(file("src/console/setup_url.rs").contains(r#"#[command("setup-url")]"#));
    assert!(file("src/console/setup_url.rs").contains("rotate: bool"));
}

/// The start script keeps the app key rules: a key file only for an empty database, and a stop
/// for a database with data and no key. The rotation of the setup token runs after the
/// migrations.
#[test]
fn the_start_script_makes_a_key_only_for_an_empty_database() {
    let init = file("deploy/docker/mothtrap/init.sh");

    let refuse = init
        .find("The database has data, but Mothtrap has no app key.")
        .unwrap();
    let make = init.find(r#"printf '%s\n' "$key" > "$APP_KEY_FILE.tmp""#).unwrap();
    let migrate = init.find("/app/mothtrap migrate --force --no-interaction").unwrap();
    let rotate = init.find("/app/mothtrap setup-url --rotate").unwrap();

    assert!(refuse < make, "the script checks the database before it makes a key");
    assert!(make < migrate, "the script makes the key before the migrations");
    assert!(
        migrate < rotate,
        "the script rotates the setup token after the migrations"
    );
    assert!(init.contains("umask 077"));
    assert!(init.contains("CACHE_STORE=file is not supported"));
}

/// The start script must not wait for a DNS server that does not answer. On SQLite, it looks up
/// the Compose service `postgres` only on a Docker network with the Docker DNS server, and with a
/// time limit of 1 second.
#[test]
fn the_start_script_does_not_wait_for_a_slow_dns_lookup() {
    let init = file("deploy/docker/mothtrap/init.sh");

    let lookups: Vec<&str> = init.lines().filter(|line| line.contains("getent hosts")).collect();
    assert_eq!(lookups.len(), 1, "the script has one DNS lookup");
    assert!(
        lookups[0].contains("timeout 1 getent hosts postgres"),
        "the DNS lookup has a time limit of 1 second: {}",
        lookups[0]
    );
    let resolver = init.find("^nameserver 127\\.0\\.0\\.11").unwrap();
    let lookup = init.find("timeout 1 getent hosts postgres").unwrap();
    assert!(
        resolver < lookup,
        "the script looks up the name only with the Docker DNS server"
    );
}

#[test]
fn the_health_check_reads_up_and_waits_for_the_start_script() {
    let dockerfile = file("Dockerfile");
    let init = file("deploy/docker/mothtrap/init.sh");

    assert!(dockerfile.contains("/up && exit 0; [ -e /run/mothtrap/starting ] || exit 1;"));
    assert!(init.contains(r#"touch "$run_dir/starting""#));
    assert!(init.contains(r#"rm -f "$run_dir/starting""#));
    assert!(file("src/app.rs").contains(r#".health("/up")"#));
}

/// The Rust stage runs on the build platform and cross-compiles a static musl binary, so a
/// multi-arch build does not run Rust under QEMU. The image builds with the minimum Rust version.
#[test]
fn the_rust_stage_cross_compiles_with_the_minimum_toolchain() {
    let dockerfile = file("Dockerfile");
    let cargo = file("Cargo.toml");
    let minimum = cargo
        .lines()
        .find_map(|line| line.strip_prefix("rust-version = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap();

    assert!(dockerfile.contains(&format!("ARG RUST_IMAGE=rust:{minimum}.")));
    assert!(dockerfile.contains("FROM --platform=$BUILDPLATFORM ${RUST_IMAGE} AS binary"));
    assert!(dockerfile.contains("FROM --platform=$BUILDPLATFORM ${NODE_IMAGE} AS assets"));
    assert!(dockerfile.contains("x86_64-unknown-linux-musl"));
    assert!(dockerfile.contains("aarch64-unknown-linux-musl"));
    assert!(dockerfile.contains("cargo zigbuild --release --locked"));
    assert!(dockerfile.contains("COPY --from=binary /mothtrap /app/mothtrap"));
}

/// The amd64 and the arm64 builds run the Rust stage at the same time and use the same cargo
/// cache. Each cargo cache mount must lock, or the two builds unpack a crate at the same time and
/// cargo stops with "File exists (os error 17)".
#[test]
fn each_cargo_cache_mount_locks() {
    let dockerfile = file("Dockerfile");
    let mounts: Vec<&str> = dockerfile
        .lines()
        .filter(|line| line.contains("--mount=type=cache") && line.contains("/usr/local/cargo"))
        .collect();

    assert!(!mounts.is_empty(), "the Dockerfile has no cargo cache mount");
    for mount in mounts {
        assert!(
            mount.contains("sharing=locked"),
            "this cargo cache mount does not lock: {mount}"
        );
    }
}

#[test]
fn the_compose_files_offer_postgres_17_behind_a_profile() {
    for name in ["docker-compose.yml", "docker-compose.image.yml"] {
        let compose = file(name);

        assert!(
            compose.contains("  postgres:\n    image: postgres:17-alpine\n    profiles: [\"postgres\"]\n"),
            "{name}"
        );
        assert!(compose.contains("DB_HOST: postgres"), "{name}");
        // The setup page shows `docker exec <container> mothtrap setup-url` with this name.
        assert!(
            compose.contains("container_name: ${MOTHTRAP_CONTAINER:-${RUSTYBAR_CONTAINER:-mothtrap}}"),
            "{name}"
        );
        assert!(compose.contains("- data:/data"), "{name}");
    }

    assert!(
        file("docker-compose.image.yml")
            .contains("image: ${MOTHTRAP_IMAGE:-${RUSTYBAR_IMAGE:-ghcr.io/amedina068/mothtrap}}:${MOTHTRAP_VERSION:-${RUSTYBAR_VERSION:-latest}}")
    );
}

#[test]
fn the_build_context_has_no_build_output_and_no_agent_files() {
    let ignore = file(".dockerignore");

    for path in ["target", "node_modules", "storage", "tests", "AGENTS.md", "CLAUDE.md"] {
        assert!(
            ignore.lines().any(|line| line == path),
            ".dockerignore has no line {path}"
        );
    }
}

/// The old command form of the PHP app. The tests build it from two words, so a search of the
/// repo for the old form finds only the changelog and the upgrade note.
fn old_form() -> String {
    ["php", "artisan"].join(" ")
}

/// The image has no PHP. The installer, the docs and the scripts run the commands with the
/// `mothtrap` wrapper.
#[test]
fn the_installer_and_the_docs_use_the_mothtrap_command() {
    for name in [
        "install.sh",
        "INSTALL.md",
        "docker-compose.yml",
        "docker-compose.image.yml",
        "scripts/test-image.sh",
    ] {
        let text = file(name);

        assert!(
            !text.contains(&format!("{} rustybar:", old_form())),
            "{name} still runs the PHP form"
        );
        assert!(!text.contains("\"php\", \"artisan\""), "{name} still runs the PHP form");
    }
}

/// The image has no `php` command. The Dockerfile installs no PHP and copies no file to a
/// `php` path.
#[test]
fn the_image_has_no_php_command() {
    assert!(!exists("deploy/docker/mothtrap/php"));
    assert!(!file("Dockerfile").contains("/bin/php"));
}

/// A database host that drops the packets never answers. Each attempt of the start script has a
/// time limit of 5 seconds, so the wait ends after `MOTHTRAP_DB_WAIT_SECONDS`.
#[test]
fn each_database_attempt_of_the_start_script_has_a_time_limit() {
    let init = file("deploy/docker/mothtrap/init.sh");

    assert!(init.contains("timeout 5 /app/mothtrap migrate:status --no-interaction"));
    assert!(init.contains("waited=$(($(date +%s) - wait_start))"));
}

/// The product and its docs show the `mothtrap <command>` form. The old form stays only in the
/// changelog, in the INSTALL upgrade note about old MCP configs, in `mothtrap:test` of a customer
/// Laravel app, and in the upgrade test, which starts the v0.2.0 PHP image. `docs/ingest-v1.md` is
/// a copy of the protocol repo. Its old-form commands are commands of a customer Laravel app.
#[test]
fn the_product_shows_no_php_artisan_command() {
    const ALLOWED_FILES: [&str; 3] = ["CHANGELOG.md", "docs/ingest-v1.md", "scripts/test-upgrade.sh"];
    const ALLOWED_LINES: [(&str, &str); 7] = [
        ("INSTALL.md", "Change the MCP config command from"),
        ("README.md", "artisan mothtrap:test"),
        // The deploy command of the Laravel SDK runs in the app, not in the Mothtrap image.
        ("README.md", "artisan mothtrap:deploy"),
        ("resources/data/sdk-snippets.json", "artisan mothtrap:test"),
        ("tests/sdk_snippets.rs", "artisan mothtrap:test"),
        // The cache of the config of the Laravel app that has the SDK.
        ("README.md", "artisan config:cache"),
        ("resources/data/sdk-snippets.json", "artisan config:cache"),
    ];
    const ROOTS: [&str; 22] = [
        "src",
        "resources",
        "docs",
        "qa",
        "scripts",
        "deploy",
        "tests",
        "crates",
        "database",
        "README.md",
        "INSTALL.md",
        "CONTRIBUTING.md",
        "ARCHITECTURE.md",
        "SUPPORT.md",
        "SECURITY.md",
        "AGENTS.md",
        "CLAUDE.md",
        "CHANGELOG.md",
        "install.sh",
        "Dockerfile",
        "docker-compose.yml",
        "docker-compose.image.yml",
    ];

    fn walk(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
        if dir.is_file() {
            found.push(dir.to_path_buf());
            return;
        }
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path
                .file_name()
                .is_some_and(|name| name == "node_modules" || name == "target")
            {
                continue;
            }
            walk(&path, found);
        }
    }

    let old_form = old_form();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut paths = Vec::new();
    for name in ROOTS {
        walk(&root.join(name), &mut paths);
    }

    let mut offenders = Vec::new();
    for path in paths {
        let relative = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        if ALLOWED_FILES.contains(&relative.as_str()) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            let allowed = ALLOWED_LINES
                .iter()
                .any(|(file, needle)| *file == relative && line.contains(needle));
            if line.contains(&old_form) && !allowed {
                offenders.push(format!("{relative}:{}", number + 1));
            }
        }
    }

    assert!(offenders.is_empty(), "use `mothtrap <command>`: {offenders:?}");
}

/// The names of the commands before v0.3.1, without the prefix. The test builds each old name from
/// the prefix and this list, so the test file holds no old name.
const OLD_COMMAND_NAMES: [&str; 18] = [
    "alerts:dispatch",
    "demo",
    "doctor",
    "install",
    "issues:unmute",
    "mcp:connect",
    "openapi",
    "project:create",
    "project:keys",
    "project:list",
    "prune",
    "setup-url",
    "status",
    "token:create",
    "token:list",
    "token:revoke",
    "user:list",
    "user:password",
];

/// True when `line` holds the old name `prefix:name` as a whole word, so `rustybar:prune-x` does
/// not count.
fn holds_old_name(line: &str, old: &str) -> bool {
    line.match_indices(old).any(|(start, _)| {
        line[start + old.len()..]
            .chars()
            .next()
            .is_none_or(|next| !(next.is_ascii_alphanumeric() || next == '-' || next == '_'))
    })
}

/// v0.3.1 removed the `rustybar:` prefix of the commands, with no alias. An old name stays only in
/// the changelog, and in the upgrade test, which runs the v0.2.0 image that knows only the old
/// names.
#[test]
fn no_file_names_an_old_command() {
    const ALLOWED_FILES: [&str; 2] = ["CHANGELOG.md", "scripts/test-upgrade.sh"];

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let listing = std::process::Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(root)
        .output()
        .expect("git lists the files of the repo");
    assert!(listing.status.success(), "git ls-files failed");

    let prefix = ["rustybar", ":"].concat();
    let old_names: Vec<String> = OLD_COMMAND_NAMES.iter().map(|name| format!("{prefix}{name}")).collect();
    let wrapper_with_prefix = format!("rustybar {prefix}");

    let mut offenders = Vec::new();
    for relative in String::from_utf8(listing.stdout).unwrap().split('\0') {
        if relative.is_empty() || ALLOWED_FILES.contains(&relative) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(root.join(relative)) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            let old = old_names.iter().any(|old| holds_old_name(line, old));
            if old || line.contains(&wrapper_with_prefix) {
                offenders.push(format!("{relative}:{}", number + 1));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "use the command name with no prefix: {offenders:?}"
    );
}
