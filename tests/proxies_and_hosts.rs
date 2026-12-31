//! The bundled Caddy sends each request from 127.0.0.1 with `X-Forwarded-For`. The app trusts that
//! proxy, so the IP-keyed limits see the client (N4). The app answers only for its own hosts (N5),
//! and a forged host never reaches a generated link (N6). Port of `ProxyAndHostTest.php`.
//!
//! The host check is on in the `testing` environment, as in the PHP app, so these tests need no
//! special environment. The framework `TrustHosts` is off in `testing`, which is one reason the app
//! has its own middleware. A test app cannot use `APP_ENV=local`, so a unit test in
//! `src/http/middleware/security.rs` covers the local environment.

mod support;

use app::actions::invitations;
use app::http::handlers::session;
use app::models::{Organization, Role};
use app::services::app_url;
use laravel::model::create;
use laravel::testing::prelude::*;
use support::taylor;

/// The app with three probe routes in the `web` group.
fn configure() -> laravel::foundation::ApplicationBuilder {
    app::testing::configure().with_routing(|routing, _| {
        routing.web(probes);
    })
}

fn probes(route: &mut Router) {
    route.get("/_test/ip", async |request: Request| request.ip().to_string());
    route.get("/_test/links", async || -> laravel::Result<String> {
        let organization = create!(Organization {
            name: "Acme",
            slug: "acme"
        })
        .await?;
        let invitation = invitations::invite(organization.id, "new@example.com", Role::Member, None).await?;

        Ok(format!(
            "{} {}",
            app_url::to(&laravel::url::route(session::create, ())?),
            invitation.url
        ))
    });
    route.get("/_test/bad", async || laravel::abort(400));
}

fn probe_app() -> Application {
    configure().create()
}

fn production_like() -> Application {
    configure().with_env("APP_DEBUG", "false").create()
}

fn behind_a_docker_proxy() -> Application {
    configure().with_env("TRUSTED_PROXIES", "172.16.0.0/12").create()
}

fn behind_any_proxy() -> Application {
    configure().with_env("TRUSTED_PROXIES", "*").create()
}

fn with_trusted_hosts() -> Application {
    configure()
        .with_env("TRUSTED_HOSTS", "errors.example.com, 192.168.1.50")
        .create()
}

/// Post a wrong password from `peer` with `X-Forwarded-For: forwarded_for`, and return the error
/// on the email field.
async fn fail_login(app: &Application, peer: [u8; 4], forwarded_for: &str) -> String {
    let response = app
        .post("/login")
        .with_ip(peer)
        .header("x-forwarded-for", forwarded_for)
        .json(json!({ "email": "taylor@example.com", "password": "wrong-password" }))
        .await;
    response.assert_unprocessable();

    response.json()["errors"]["email"][0]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

fn assert_locked_out(error: &str) {
    assert!(error.starts_with("Too many login attempts."), "{error}");
}

fn assert_not_locked_out(error: &str) {
    assert_eq!(error, "These credentials do not match our records.");
}

#[laravel::test]
async fn the_login_limit_of_one_client_behind_the_proxy_does_not_lock_out_another_client(
    app: Application,
) -> laravel::Result<()> {
    taylor().await?;

    for _ in 0..5 {
        fail_login(&app, [127, 0, 0, 1], "203.0.113.10").await;
    }

    assert_locked_out(&fail_login(&app, [127, 0, 0, 1], "203.0.113.10").await);
    assert_not_locked_out(&fail_login(&app, [127, 0, 0, 1], "198.51.100.20").await);

    Ok(())
}

#[laravel::test]
async fn x_forwarded_for_from_an_untrusted_address_is_ignored(app: Application) -> laravel::Result<()> {
    taylor().await?;

    for i in 0..5 {
        fail_login(&app, [198, 51, 100, 7], &format!("203.0.113.{i}")).await;
    }

    // A new forged value does not give the attacker a new limit.
    assert_locked_out(&fail_login(&app, [198, 51, 100, 7], "203.0.113.99").await);

    Ok(())
}

#[laravel::test(app = probe_app)]
async fn an_untrusted_address_is_the_client(app: Application) {
    app.get("/_test/ip")
        .with_ip([172, 18, 0, 1])
        .header("x-forwarded-for", "203.0.113.10")
        .await
        .assert_ok()
        .assert_see("172.18.0.1");
}

#[laravel::test(app = behind_a_docker_proxy)]
async fn trusted_proxies_comes_from_the_environment(app: Application) {
    app.get("/_test/ip")
        .with_ip([172, 18, 0, 1])
        .header("x-forwarded-for", "203.0.113.10")
        .await
        .assert_ok()
        .assert_see("203.0.113.10");

    // The loopback proxy stays trusted.
    app.get("/_test/ip")
        .header("x-forwarded-for", "203.0.113.11")
        .await
        .assert_see("203.0.113.11");
}

#[laravel::test(app = behind_any_proxy)]
async fn a_star_trusts_each_proxy(app: Application) {
    app.get("/_test/ip")
        .with_ip([198, 51, 100, 1])
        .header("x-forwarded-for", "203.0.113.10")
        .await
        .assert_ok()
        .assert_see("203.0.113.10");
}

#[laravel::test]
async fn a_forged_host_is_refused(app: Application) -> laravel::Result<()> {
    taylor().await?;

    app.post("http://evil.example.com/login")
        .form([("email", "taylor@example.com"), ("password", "secret-password")])
        .await
        .assert_status(400)
        // No session starts, so nobody is logged in.
        .assert_header_missing("set-cookie");

    Ok(())
}

#[laravel::test(app = production_like)]
async fn the_page_for_an_unknown_host_tells_the_user_what_to_set(app: Application) {
    // A user opens the app with the IP address of the server, and APP_DOMAIN is not set.
    app.get("http://192.168.1.50:48500/setup")
        .await
        .assert_status(400)
        .assert_see("This address is not set up")
        .assert_see("192.168.1.50")
        .assert_see("APP_DOMAIN")
        .assert_see("APP_URL=http://192.168.1.50:48500")
        .assert_see("TRUSTED_HOSTS=192.168.1.50")
        .assert_see("http://localhost");
}

#[laravel::test(app = production_like)]
async fn an_api_client_gets_a_json_answer_for_an_unknown_host(app: Application) {
    app.get("http://192.168.1.50:48500/setup")
        .header("accept", "application/json")
        .await
        .assert_status(400)
        .assert_exact_json(json!({
            "message": "This instance does not answer at 192.168.1.50. For a domain name with HTTPS, set \
                        APP_DOMAIN. For this address, set APP_URL=http://192.168.1.50:48500. To also accept \
                        this address and keep the current URL, set TRUSTED_HOSTS=192.168.1.50. Then start the \
                        container again."
        }));
}

#[laravel::test(app = production_like)]
async fn another_bad_request_of_an_api_client_has_no_host_help(app: Application) {
    app.get("/_test/bad")
        .header("accept", "application/json")
        .await
        .assert_status(400)
        .assert_exact_json(json!({ "message": "Bad Request" }));
}

#[laravel::test(app = production_like)]
async fn another_bad_request_does_not_show_the_host_help(app: Application) {
    app.get("/_test/bad")
        .await
        .assert_status(400)
        .assert_see("The request is not correct")
        .assert_dont_see("TRUSTED_HOSTS");
}

#[laravel::test(app = with_trusted_hosts)]
async fn trusted_hosts_comes_from_the_environment(app: Application) {
    app.get("http://errors.example.com/setup").await.assert_ok();
    app.get("http://192.168.1.50:48500/setup").await.assert_ok();
    app.get("http://[::1]:8000/setup").await.assert_ok();
    app.get("http://evil.example.com/setup").await.assert_status(400);
}

#[laravel::test(app = probe_app)]
async fn forwarded_headers_from_the_proxy_do_not_change_the_links(app: Application) {
    // 127.0.0.1 is a trusted host (the health check uses it), but a link still uses APP_URL.
    app.get("http://127.0.0.1:9999/_test/links")
        .header("x-forwarded-proto", "https")
        .header("x-forwarded-port", "8443")
        .await
        .assert_ok()
        .assert_see("http://localhost/login http://localhost/invitations/");

    // A forwarded host is checked like the Host header.
    app.get("http://127.0.0.1/_test/links")
        .header("x-forwarded-host", "evil.example.com")
        .await
        .assert_status(400);
}
