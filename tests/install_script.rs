//! Runs `install.sh` against a fake `docker` command (`tests/install_support`). The fake command
//! records each call, so the tests prove that a dry run changes nothing. The image has no PHP, so
//! the script runs the commands of the app with the `mothtrap` wrapper.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops on the first failure"
)]

mod install_support;

use std::os::unix::fs::PermissionsExt;

use install_support::{Sandbox, TOKEN, stderr, stdout};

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
        "--proxy=<server>",
        "--dry-run",
        "MOTHTRAP_IMAGE",
        "MOTHTRAP_NETWORK",
        "MOTHTRAP_PROXY",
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

const DOMAIN: &str = "--domain=errors.example.com";

/// The `docker run` call of the install.
fn run_call(calls: &[String]) -> String {
    calls
        .iter()
        .find(|call| call.starts_with("run -d "))
        .cloned()
        .unwrap_or_default()
}

/// Behind a web server on the host, the container listens on the loopback only. The bundled Caddy
/// stays off (no `APP_DOMAIN`), the URL is the https URL of the domain, and the app trusts the
/// forwarded headers of the gateway of the Docker network.
#[test]
fn a_proxy_install_listens_on_the_loopback_with_the_https_url() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(&["--dry-run", DOMAIN, "--proxy=nginx"], &[]);
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(
        text.contains(
            "$ docker run -d --name mothtrap --restart unless-stopped -p 127.0.0.1:48360:8080 -v mothtrap:/data -e MOTHTRAP_CONTAINER=mothtrap -e APP_URL=https://errors.example.com -e TRUSTED_PROXIES=172.17.0.1 ghcr.io/amedina068/mothtrap:latest"
        ),
        "{text}"
    );
    assert!(!text.contains("APP_DOMAIN="), "{text}");
    assert!(!text.contains("-p 80:80"), "{text}");
    assert!(
        text.contains("Setup URL:  https://errors.example.com/setup?token=<token>"),
        "{text}"
    );
    for call in sandbox.docker_calls() {
        assert!(
            [
                "info ",
                "compose version",
                "container inspect ",
                "volume inspect ",
                "image inspect ",
                "network inspect "
            ]
            .iter()
            .any(|read| call.starts_with(read)),
            "the dry run called docker {call}"
        );
    }
}

#[test]
fn a_proxy_install_takes_the_next_free_port() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--dry-run", DOMAIN, "--proxy=caddy"],
        &[("FAKE_PORTS_IN_USE", "80 443 48360")],
    );
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(
        text.contains("Port 48360 is in use. The script uses port 48361."),
        "{text}"
    );
    assert!(
        text.contains(
            "-p 127.0.0.1:48361:8080 -v mothtrap:/data -e MOTHTRAP_CONTAINER=mothtrap -e APP_URL=https://errors.example.com "
        ),
        "{text}"
    );
    assert!(text.contains("reverse_proxy 127.0.0.1:48361"), "{text}");
}

/// The variable `MOTHTRAP_PROXY` is the same as the option. With `MOTHTRAP_NETWORK`, the container
/// is only on that network, so the published port reaches it from the gateway of that network,
/// and the app trusts only that gateway.
#[test]
fn the_proxy_variable_trusts_the_gateway_of_the_network_of_the_container() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--dry-run", DOMAIN],
        &[("MOTHTRAP_PROXY", "apache"), ("MOTHTRAP_NETWORK", "mail-net")],
    );
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(text.contains("-e TRUSTED_PROXIES=172.20.0.1 "), "{text}");
    assert!(
        !sandbox
            .docker_calls()
            .iter()
            .any(|call| call.starts_with("network inspect --format") && call.ends_with(" bridge")),
        "{:#?}",
        sandbox.docker_calls()
    );
    assert!(text.contains("ProxyPass / http://127.0.0.1:48360/"), "{text}");
}

/// An upgrade keeps the port of the old container, so the config of the web server stays right.
/// The default port 8080 is free, but the old container listens on 48371.
#[test]
fn an_upgrade_keeps_the_port_of_the_old_container() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--dry-run", DOMAIN, "--proxy=nginx"],
        &[
            ("MOTHTRAP_HTTP_PORT", ""),
            ("FAKE_EXISTING", "1"),
            ("FAKE_PORT_LINES", "8080/tcp -> 127.0.0.1:48371"),
        ],
    );
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(text.contains("-p 127.0.0.1:48371:8080"), "{text}");
    assert!(text.contains("proxy_pass http://127.0.0.1:48371;"), "{text}");
    assert!(!text.contains("The port changed"), "{text}");
}

/// When the port of the old container changes, the script says that the config of the web server
/// must change too.
#[test]
fn a_new_port_on_an_upgrade_tells_to_change_the_web_server_config() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--dry-run", DOMAIN, "--proxy=nginx"],
        &[
            ("FAKE_EXISTING", "1"),
            ("FAKE_PORT_LINES", "8080/tcp -> 127.0.0.1:48371"),
        ],
    );
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(text.contains("-p 127.0.0.1:48360:8080"), "{text}");
    assert!(
        text.contains("The port changed from 48371 to 48360. Install the new nginx config, and reload nginx."),
        "{text}"
    );
}

/// `TRUSTED_PROXIES=*` or a network of all addresses in the env file lets each client forge its
/// address.
#[test]
fn a_star_in_the_trusted_proxies_of_the_env_file_shows_a_warning() {
    for value in ["*", "172.17.0.1,0.0.0.0/0", "::/0"] {
        let sandbox = Sandbox::new();
        std::fs::write(sandbox.path("mothtrap.env"), format!("TRUSTED_PROXIES={value}\n")).unwrap();
        let env_file = format!("--env-file={}", sandbox.path("mothtrap.env").display());

        let output = sandbox.install(&["--dry-run", DOMAIN, "--proxy=caddy", &env_file], &[]);
        let text = stdout(&output);

        assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
        assert!(
            text.contains("TRUSTED_PROXIES in the env file trusts each address."),
            "{value}: {text}"
        );
    }
}

/// With no terminal, `docker-proxy` on port 80 is a container. `pgrep -x nginx` also finds nginx
/// in a container, so `--proxy=auto` does not use it.
#[test]
fn the_auto_proxy_does_not_guess_for_a_container_on_port_80() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--dry-run", DOMAIN, "--proxy=auto"],
        &[
            ("FAKE_PORTS_IN_USE", "80 443"),
            ("FAKE_PORT_OWNER", "docker-proxy"),
            ("FAKE_PROCESSES", "nginx"),
        ],
    );

    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert!(stderr(&output).contains("docker-proxy"), "{}", stderr(&output));
    assert!(stderr(&output).contains("--proxy=nginx"), "{}", stderr(&output));
}

/// When `ss` shows no process (not root), the script looks for the process names. An nginx in a
/// container does not count.
#[test]
fn an_nginx_in_a_container_is_not_the_web_server_of_the_host() {
    let sandbox = Sandbox::new();
    std::fs::create_dir_all(sandbox.path("proc/4242")).unwrap();
    std::fs::write(
        sandbox.path("proc/4242/cgroup"),
        "0::/system.slice/docker-0123456789abcdef.scope\n",
    )
    .unwrap();

    let output = sandbox.install(
        &["--non-interactive"],
        &[
            ("APP_DOMAIN", "errors.example.com"),
            ("FAKE_PORTS_IN_USE", "80"),
            ("FAKE_PROCESSES", "nginx"),
        ],
    );

    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert!(stderr(&output).contains("Port 80 is in use."), "{}", stderr(&output));
    assert!(!sandbox.docker_calls().iter().any(|call| call.starts_with("run ")));
}

/// The script checks the folder of the config before it removes the old container.
#[test]
fn a_folder_that_is_not_writable_stops_the_script_before_any_change() {
    let sandbox = Sandbox::new();
    let locked = sandbox.path("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(locked.join("probe"), "").is_ok() {
        // root can write to each folder, so the test has nothing to prove.
        return;
    }

    let output = sandbox.install_from(
        &locked,
        &["--non-interactive", DOMAIN, "--proxy=nginx"],
        &[("HOME", locked.to_str().unwrap()), ("FAKE_EXISTING", "1")],
    );

    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert!(
        stderr(&output).contains("cannot write the nginx config"),
        "{}",
        stderr(&output)
    );
    let calls = sandbox.docker_calls();
    assert!(
        !calls
            .iter()
            .any(|call| call.starts_with("rm ") || call.starts_with("run ")),
        "{calls:#?}"
    );
}

/// The printed commands quote the path of the config, so a folder with a space works.
#[test]
fn the_commands_quote_the_path_of_the_config() {
    let sandbox = Sandbox::new();
    let folder = sandbox.path("my folder");
    std::fs::create_dir(&folder).unwrap();

    let output = sandbox.install_from(
        &folder,
        &["--non-interactive", DOMAIN, "--proxy=caddy"],
        &[("MOTHTRAP_WAIT_SECONDS", "5")],
    );
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    let quoted = format!(
        "{}/my\\ folder/mothtrap-caddy.conf",
        sandbox.path("").display().to_string().trim_end_matches('/')
    );
    assert!(
        text.contains(&format!("sudo install -m 644 {quoted} /etc/caddy/sites/mothtrap.caddy")),
        "{text}"
    );
}

/// `-e` wins over `--env-file` in docker, so the script passes no `-e APP_URL` when the env file
/// sets `APP_URL`.
#[test]
fn the_app_url_of_the_env_file_wins_on_localhost() {
    let sandbox = Sandbox::new();
    std::fs::write(
        sandbox.path("mothtrap.env"),
        "MAIL_MAILER=ses\nAPP_URL=http://192.168.1.50:48360\n",
    )
    .unwrap();
    let env_file = format!("--env-file={}", sandbox.path("mothtrap.env").display());

    let output = sandbox.install(&["--dry-run", "--non-interactive", &env_file], &[]);
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(text.contains("-p 127.0.0.1:48360:8080"), "{text}");
    assert!(!text.contains("-e APP_URL="), "{text}");
    assert!(text.contains("App:        http://192.168.1.50:48360"), "{text}");
}

#[test]
fn the_app_url_and_the_proxies_of_the_env_file_win_behind_a_proxy() {
    let sandbox = Sandbox::new();
    std::fs::write(
        sandbox.path("mothtrap.env"),
        "APP_URL=https://errors.example.com\n  TRUSTED_PROXIES=10.0.0.5\n",
    )
    .unwrap();
    let env_file = format!("--env-file={}", sandbox.path("mothtrap.env").display());

    let output = sandbox.install(&["--dry-run", DOMAIN, "--proxy=nginx", &env_file], &[]);
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(text.contains("-p 127.0.0.1:48360:8080"), "{text}");
    assert!(!text.contains("-e APP_URL="), "{text}");
    assert!(!text.contains("-e TRUSTED_PROXIES="), "{text}");
}

/// With no terminal, a web server on port 80 switches the install to proxy mode. The script finds
/// the server with `ss -p`, or with the process names when `ss` shows no process.
#[test]
fn a_web_server_on_port_80_switches_to_proxy_mode_without_a_terminal() {
    for (owner, processes, server, line) in [
        ("nginx", "", "nginx", "proxy_pass http://127.0.0.1:48360;"),
        ("", "apache2", "Apache", "ProxyPass / http://127.0.0.1:48360/"),
        ("caddy", "", "Caddy", "reverse_proxy 127.0.0.1:48360"),
    ] {
        let sandbox = Sandbox::new();

        let output = sandbox.install(
            &["--dry-run", "--non-interactive"],
            &[
                ("APP_DOMAIN", "errors.example.com"),
                ("FAKE_PORTS_IN_USE", "80 443"),
                ("FAKE_PORT_OWNER", owner),
                ("FAKE_PROCESSES", processes),
            ],
        );
        let text = stdout(&output);

        assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
        assert!(
            text.contains(&format!(
                "Port 80 is in use by {server}. The script installs Mothtrap behind {server}."
            )),
            "{text}"
        );
        assert!(text.contains("-p 127.0.0.1:48360:8080"), "{text}");
        assert!(text.contains("-e APP_URL=https://errors.example.com"), "{text}");
        assert!(text.contains(line), "{text}");
    }
}

/// An unknown process on port 80 does not switch the mode with no terminal: the script stops and
/// names the option.
#[test]
fn an_unknown_process_on_port_80_stops_the_script_with_a_fix() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(
        &["--non-interactive"],
        &[
            ("APP_DOMAIN", "errors.example.com"),
            ("FAKE_PORTS_IN_USE", "80"),
            ("FAKE_PORT_OWNER", "docker-proxy"),
        ],
    );

    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert!(stderr(&output).contains("Port 80 is in use."), "{}", stderr(&output));
    assert!(stderr(&output).contains("--proxy=nginx"), "{}", stderr(&output));
    assert!(!sandbox.docker_calls().iter().any(|call| call.starts_with("run ")));
}

/// The install writes the config of the web server into the current folder and prints the
/// commands that install it.
#[test]
fn a_proxy_install_writes_the_config_and_prints_the_commands() {
    for (proxy, file, lines, commands) in [
        (
            "nginx",
            "mothtrap-nginx.conf",
            &[
                "server_name errors.example.com;",
                "client_max_body_size 50m;",
                "proxy_pass http://127.0.0.1:48360;",
                "proxy_set_header Host $host;",
                "proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;",
                "proxy_set_header X-Forwarded-Proto $scheme;",
                "proxy_set_header X-Real-IP $remote_addr;",
            ][..],
            &[
                "/etc/nginx/sites-available/mothtrap.conf",
                "/etc/nginx/conf.d/mothtrap.conf",
                "sudo nginx -t",
                "sudo systemctl reload nginx",
                "sudo certbot --nginx -d errors.example.com",
            ][..],
        ),
        (
            "apache",
            "mothtrap-apache.conf",
            &[
                "ServerName errors.example.com",
                "ProxyPreserveHost On",
                // Apache answers 404 for %2F by default. The {project} form
                // organization-slug%2Fproject-slug and a release version with a slash have %2F.
                "AllowEncodedSlashes NoDecode",
                // certbot --apache answers the challenge from a file, so this path stays local.
                // nocanon sends the path with %2F to the app with no change.
                "ProxyPass /.well-known/acme-challenge/ !\n    ProxyPass / http://127.0.0.1:48360/ nocanon\n",
                "RequestHeader set X-Forwarded-Proto expr=%{REQUEST_SCHEME}",
                "LimitRequestBody 52428800",
                "<If \"%{HTTP:Content-Length} -gt 52428800\">\n        Redirect 413\n    </If>",
            ][..],
            &[
                "sudo a2enmod proxy proxy_http headers",
                "sudo a2ensite mothtrap",
                "sudo apache2ctl configtest",
                // a2enmod enables new modules, and a2enmod says to restart.
                "sudo systemctl restart apache2",
                "/etc/httpd/conf.d/mothtrap.conf",
                "sudo certbot --apache -d errors.example.com",
            ][..],
        ),
        (
            "caddy",
            "mothtrap-caddy.conf",
            &["errors.example.com {", "reverse_proxy 127.0.0.1:48360"][..],
            &[
                "/etc/caddy/sites/mothtrap.caddy",
                "sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile",
                "sudo systemctl reload caddy",
            ][..],
        ),
    ] {
        let sandbox = Sandbox::new();

        let output = sandbox.install(
            &["--non-interactive", DOMAIN, &format!("--proxy={proxy}")],
            &[("MOTHTRAP_WAIT_SECONDS", "5")],
        );
        let text = stdout(&output);

        assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
        let config = sandbox.file(file).unwrap_or_else(|| panic!("{file} exists\n{text}"));
        for line in lines {
            assert!(config.contains(line), "{proxy}: {line}\n{config}");
        }
        assert!(text.contains(&sandbox.path(file).display().to_string()), "{text}");
        for command in commands {
            assert!(text.contains(command), "{proxy}: {command}\n{text}");
        }
        assert!(text.contains("docker exec mothtrap mothtrap doctor"), "{text}");
        assert!(!run_call(&sandbox.docker_calls()).contains("APP_DOMAIN"));
    }
}

#[test]
fn a_dry_run_prints_the_proxy_config_and_writes_no_file() {
    let sandbox = Sandbox::new();

    let output = sandbox.install(&["--dry-run", DOMAIN, "--proxy=nginx"], &[]);
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert!(text.contains("proxy_pass http://127.0.0.1:48360;"), "{text}");
    assert!(text.contains("Dry run complete. The script changed nothing."), "{text}");
    assert!(sandbox.file("mothtrap-nginx.conf").is_none());
}

#[test]
fn a_bad_proxy_value_or_no_domain_stops_the_script_with_a_fix() {
    let sandbox = Sandbox::new();

    let bad = sandbox.install(&["--dry-run", DOMAIN, "--proxy=iis"], &[]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(
        stderr(&bad).contains("\"iis\" is not a valid value for --proxy."),
        "{}",
        stderr(&bad)
    );
    assert!(stderr(&bad).contains("Fix:   Use --proxy=nginx, --proxy=apache, --proxy=caddy or --proxy=auto."));

    let no_domain = sandbox.install(&["--dry-run", "--non-interactive", "--proxy=nginx"], &[]);
    assert_eq!(no_domain.status.code(), Some(1));
    assert!(
        stderr(&no_domain).contains("The option --proxy needs a domain."),
        "{}",
        stderr(&no_domain)
    );
    assert_eq!(sandbox.docker_calls(), [] as [String; 0]);
}

/// `--proxy=auto` uses the web server that runs on the host, and stops when it finds none.
#[test]
fn the_auto_proxy_finds_the_running_web_server_or_stops() {
    let sandbox = Sandbox::new();

    let found = sandbox.install(&["--dry-run", DOMAIN, "--proxy=auto"], &[("FAKE_PROCESSES", "caddy")]);
    let text = stdout(&found);
    assert_eq!(found.status.code(), Some(0), "{text}{}", stderr(&found));
    assert!(text.contains("Web server: Caddy"), "{text}");
    assert!(text.contains("reverse_proxy 127.0.0.1:48360"), "{text}");

    let none = sandbox.install(&["--dry-run", DOMAIN, "--proxy=auto"], &[]);
    assert_eq!(none.status.code(), Some(1), "{}", stdout(&none));
    assert!(
        stderr(&none).contains("The script found no nginx, Apache or Caddy on this server."),
        "{}",
        stderr(&none)
    );
}
