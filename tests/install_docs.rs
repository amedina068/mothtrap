//! The facts of README.md and INSTALL.md that the dogfood of 2026-12-15 found wrong or missing
//! (D1 to D5). The SDK snippets have their own test in `tests/sdk_snippets.rs`.

mod docs_support;
mod install_support;

use install_support::{Sandbox, stderr, stdout};

const README: &str = include_str!("../README.md");
const INSTALL: &str = include_str!("../INSTALL.md");

/// The text of the section from `heading` to the next heading of the same level or higher.
fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let level = heading.split(' ').next().unwrap_or_default();
    let rest = text
        .split(&format!("\n{heading}\n"))
        .nth(1)
        .unwrap_or_else(|| panic!("the section {heading} exists"));
    let mut end = rest.len();
    for marker in (2..=level.len()).map(|count| format!("\n{} ", "#".repeat(count))) {
        if let Some(position) = rest.find(&marker) {
            end = end.min(position);
        }
    }

    &rest[..end]
}

/// The first fenced block with the info string `lang`.
fn fenced<'a>(text: &'a str, lang: &str) -> &'a str {
    let open = format!("```{lang}\n");
    let start = text.find(&open).unwrap_or_else(|| panic!("a {lang} block exists")) + open.len();
    let end = text[start..].find("```").expect("the block ends") + start;

    &text[start..end]
}

/// The path of these links holds a secret that works until its end time. The access log of nginx
/// and Apache has the full path by default.
#[test]
fn the_proxy_configs_keep_the_secret_links_out_of_the_access_log() {
    let proxies = section(README, "### Behind nginx, Apache or Caddy");
    let nginx = fenced(section(proxies, "#### nginx"), "nginx");
    for path in [
        "setup",
        "invitations/",
        "reset-password/",
        "login/link/",
        "auth/oidc/callback",
    ] {
        let pattern = nginx.lines().find(|line| line.trim_start().starts_with("~^/("));
        assert!(pattern.is_some_and(|line| line.contains(path)), "{path}: {nginx}");
    }
    assert!(nginx.contains("access_log /var/log/nginx/access.log mothtrap if=$mothtrap_log;"));
    // The Referer of an asset is the full link of its page.
    assert!(nginx.contains("log_format mothtrap"));
    assert!(!nginx.contains("$http_referer"));

    let apache = fenced(section(proxies, "#### Apache"), "apache");
    assert!(apache.contains("CustomLog /dev/null common"));
}

/// The README shows the config and the commands of `install.sh --proxy` for errors.example.com
/// and port 8080. The test runs the installer with the fake docker and compares the text.
#[test]
fn the_readme_proxy_configs_are_the_output_of_the_installer() {
    let proxies = section(README, "### Behind nginx, Apache or Caddy");

    for (proxy, heading, lang, file) in [
        ("nginx", "#### nginx", "nginx", "mothtrap-nginx.conf"),
        ("apache", "#### Apache", "apache", "mothtrap-apache.conf"),
        ("caddy", "#### Caddy", "caddy", "mothtrap-caddy.conf"),
    ] {
        let sandbox = Sandbox::new();
        let output = sandbox.install(
            &[
                "--non-interactive",
                "--domain=errors.example.com",
                &format!("--proxy={proxy}"),
            ],
            &[("MOTHTRAP_HTTP_PORT", "8080"), ("MOTHTRAP_WAIT_SECONDS", "5")],
        );
        assert_eq!(output.status.code(), Some(0), "{}{}", stdout(&output), stderr(&output));

        let docs = section(proxies, heading);
        let config = sandbox.file(file).expect("the installer wrote the config");
        assert_eq!(
            fenced(docs, lang),
            config,
            "The {proxy} config in README.md is not the output of install.sh."
        );

        let folder = sandbox.path("").display().to_string();
        let commands: Vec<String> = stdout(&output)
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("sudo ") || line.starts_with("grep "))
            .map(|line| line.replace(&folder, ""))
            .collect();
        assert!(commands.len() >= 3, "{proxy}: {commands:#?}");
        for command in commands {
            assert!(
                docs.contains(&format!("\n{command}\n")),
                "README.md has no {proxy} command \"{command}\" of install.sh."
            );
        }
    }
}

/// `mothtrap install` gives no DSN by default, so the test event of INSTALL.md uses the ingest
/// protocol v1 with the server key, as the README does.
#[test]
fn install_md_sends_the_test_event_with_the_v1_batch() {
    let step = section(INSTALL, "## 6. Send a test event");
    let readme = section(README, "### Send a test error with curl");

    assert!(!step.contains("/envelope/"), "{step}");
    assert!(!step.contains("X-Sentry-Auth"), "{step}");
    let command = fenced(step, "bash").replace("https://errors.example.com", "https://mothtrap.example.com");
    assert_eq!(command, fenced(readme, "bash"));
}

#[test]
fn install_md_tells_the_agent_to_use_the_proxy_mode() {
    assert!(INSTALL.contains("| `MOTHTRAP_PROXY` |"));
    assert!(INSTALL.contains("--proxy=nginx"));
    assert!(INSTALL.contains("ss -ltnp"));
    assert!(INSTALL.contains("(README.md#behind-nginx-apache-or-caddy)"));
}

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
        "MOTHTRAP_VERSION",
        "MOTHTRAP_HTTP_PORT",
        "MOTHTRAP_CONTAINER",
        "MOTHTRAP_VOLUME",
    ] {
        assert!(INSTALL.contains(&format!("| `{variable}` |")), "{variable}");
    }
    assert!(!INSTALL.contains("the container listens on `127.0.0.1:8080` of the server only"));
}

#[test]
fn the_docs_name_the_variables_of_each_mailer() {
    for variable in [
        "MAIL_FROM_ADDRESS",
        "MAIL_MAILER=ses",
        "AWS_DEFAULT_REGION",
        "MAIL_MAILER=resend",
        "RESEND_API_KEY",
    ] {
        assert!(README.contains(variable), "{variable}");
        assert!(app::services::mail_health::SETUP.contains(variable), "{variable}");
    }
}

#[test]
fn install_md_lists_the_app_variables_of_v0_6() {
    for variable in [
        "MOTHTRAP_ISSUE_PREFIX",
        "MOTHTRAP_SOURCE_MAP_DIR",
        "MOTHTRAP_SOURCE_MAP_PROJECT_MB",
        "MOTHTRAP_SOURCE_MAP_CACHE_MB",
    ] {
        assert!(INSTALL.contains(&format!("| `{variable}` |")), "{variable}");
    }
    assert!(INSTALL.contains("### A public URL for the GitHub webhook"));
    assert!(INSTALL.contains("APP_URL/api/integrations/github/webhook"));
}

#[test]
fn the_github_guide_has_each_scan_state_and_delivery_result() {
    use app::integrations::github::webhook::Outcome;
    use app::jobs::scan_release_commits::{NO_PREVIOUS, NO_REPOSITORY, ROLLBACK, TOO_LARGE, TOO_OLD};

    let guide = include_str!("../docs/integrations/github.md");

    for state in [
        "queued",
        "done",
        "no_repository",
        "repository_mismatch",
        "no_previous",
        "rollback",
        "no_access",
        "no_commit",
        "too_large",
        "failed",
        "skipped",
    ] {
        assert!(guide.contains(&format!("| `{state}` |")), "{state}");
    }

    for text in [NO_REPOSITORY, NO_PREVIOUS, ROLLBACK, TOO_LARGE, TOO_OLD] {
        assert!(guide.contains(text), "{text}");
    }

    for outcome in [Outcome::Handled, Outcome::Queued, Outcome::Unclaimed, Outcome::Ignored] {
        assert!(guide.contains(&format!("| `{}` |", outcome.as_str())), "{outcome:?}");
    }
}

#[test]
fn the_readme_links_the_guides_and_plans_no_shipped_feature() {
    assert!(README.contains("(docs/integrations/github.md)"));
    assert!(README.contains("(docs/integrations/linear.md)"));
    assert!(README.contains("(docs/integrations/shortcut.md)"));
    assert!(README.contains("(docs/integrations/jira.md)"));

    let planned = README
        .split("### Planned")
        .nth(1)
        .and_then(|rest| rest.split("\n## ").next())
        .expect("the Planned section exists");

    for shipped in [
        "GitHub",
        "Linear",
        "deploy",
        "allowed origins",
        "Telegram",
        "Microsoft Teams",
    ] {
        assert!(!planned.contains(shipped), "{shipped}");
    }
}

/// INSTALL.md and README.md have a server part and a client part. The client part shows no server
/// command without `docker exec`, and shows the commands of the client CLI.
#[test]
fn install_md_and_the_readme_have_a_server_part_and_a_client_part() {
    use app::services::agent_docs::{CLIENT_HEADING, CLIENT_REPOSITORY, SERVER_HEADING};

    let (install_client, install_server) = docs_support::both_parts(INSTALL, "");
    let readme_client = docs_support::part(README, CLIENT_HEADING);
    let readme_server = docs_support::part(README, &format!("#{SERVER_HEADING}"));

    for (doc, server) in [("INSTALL.md", install_server), ("README.md", readme_server)] {
        assert!(server.contains("docker exec mothtrap mothtrap "), "{doc}: {server}");
    }

    for (doc, client) in [("INSTALL.md", install_client), ("README.md", readme_client)] {
        assert!(client.contains("export MOTHTRAP_URL="), "{doc}");
        assert!(client.contains("export MOTHTRAP_TOKEN="), "{doc}");
        assert!(client.contains(&format!("]({CLIENT_REPOSITORY})")), "{doc}");
        docs_support::assert_client_install(client, doc);

        // Each command is in the client CLI now, so the part has no planned list.
        assert!(!client.contains("planned"), "{doc}");
        for command in [
            "`mothtrap auth login --with-token` reads the token from the standard input",
            "mothtrap auth status\n",
            "mothtrap doctor\n",
            "mothtrap deploys new --release ",
            "mothtrap skills install\n",
            "mothtrap mcp connect --client claude\n",
        ] {
            assert!(client.contains(command), "{doc}: {command}");
        }

        assert_eq!(
            docs_support::bare_server_commands(client),
            Vec::<String>::new(),
            "{doc}"
        );
    }

    // The client CLI has a release, so no doc tells the reader to wait for it.
    docs_support::assert_released(INSTALL, "INSTALL.md");
    docs_support::assert_released(README, "README.md");

    assert!(INSTALL.contains("(#client-cli-on-your-computer)"));
    assert!(README.contains("(#client-cli-on-your-computer)"));

    // The client CLI v0.2.0 has the device login, and the client part links its section.
    let device = docs_support::part(README, "#### Device login");
    assert!(
        device.contains("The client CLI v0.2.0 and later versions have the device login"),
        "{device}"
    );
    assert!(device.contains("mothtrap auth login --url "), "{device}");
    assert!(readme_client.contains("(#device-login)"), "README.md");

    // "Send a deploy" shows the client CLI command next to the REST route.
    let deploy = docs_support::part(README, "### Send a deploy");
    assert!(deploy.contains("#### With the client CLI"), "{deploy}");
    assert!(deploy.contains("mothtrap deploys new --release "), "{deploy}");
    assert!(!deploy.contains("planned"), "{deploy}");
}

/// The docs name the API token `MOTHTRAP_TOKEN`, or the variable of an agent, and no other name.
#[test]
fn the_docs_name_one_token_variable() {
    for (doc, text) in [
        ("README.md", README),
        ("INSTALL.md", INSTALL),
        ("docs/ingest-v1.md", include_str!("../docs/ingest-v1.md")),
        (
            "resources/js/pages/settings/Tokens.tsx",
            include_str!("../resources/js/pages/settings/Tokens.tsx"),
        ),
    ] {
        docs_support::assert_one_token_env(text, doc);
    }

    let uploads = section(README, "### Upload source maps");
    assert!(uploads.contains("Bearer $MOTHTRAP_TOKEN"), "{uploads}");
}

/// The README tells that the `{release}` segment of the deploy route is the version on `POST`
/// and the numeric id on `GET`.
#[test]
fn the_readme_tells_what_the_release_segment_of_the_deploy_route_holds() {
    let deploys = section(README, "### Send a deploy");

    assert!(
        deploys.contains(
            "On `POST`, the `{release}` segment takes the version string of the release, not its numeric id."
        )
    );
    assert!(deploys.contains("For `GET`, `{release}` is the numeric id of the release, not its version."));
}
