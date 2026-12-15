//! Each web page sends the security headers and a CSP with a nonce for each script (H1 to H6,
//! H8). The API and the health check get none of them. Port of `SecurityHeadersTest.php`.

use app::models::User;
use laravel::testing::prelude::*;

const WEB_HEADERS: [&str; 4] = [
    "x-frame-options",
    "x-content-type-options",
    "referrer-policy",
    "content-security-policy",
];

fn nonce_of(csp: &str) -> &str {
    let start = csp.find("'nonce-").expect("the CSP has a nonce") + "'nonce-".len();
    let end = start + csp[start..].find('\'').expect("the nonce ends with a quote");

    &csp[start..end]
}

#[laravel::test]
async fn a_web_page_sends_the_security_headers(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    let response = app.get("/login").await;
    response
        .assert_ok()
        .assert_header("x-frame-options", "DENY")
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("referrer-policy", "strict-origin-when-cross-origin")
        .assert_header_missing("strict-transport-security");

    let csp = response
        .header("content-security-policy")
        .unwrap_or_default()
        .to_owned();
    for directive in [
        "default-src 'self'",
        "frame-ancestors 'none'",
        "object-src 'none'",
        "base-uri 'self'",
        "form-action 'self'",
    ] {
        assert!(csp.contains(directive), "{directive} is missing in {csp}");
    }
    assert!(!csp.contains("unsafe-eval"), "{csp}");

    let script_src = csp
        .split(';')
        .find(|directive| directive.trim().starts_with("script-src"))
        .unwrap();
    assert!(!script_src.contains("'unsafe-inline'"), "{script_src}");
    assert!(
        script_src.trim().starts_with("script-src 'self' 'nonce-"),
        "{script_src}"
    );

    // The inline script of the page has the nonce of the CSP.
    let nonce = nonce_of(&csp);
    assert!(
        nonce.len() >= 32 && nonce.chars().all(|c| c.is_ascii_alphanumeric()),
        "{nonce}"
    );
    response.assert_see_html(&format!(r#"<script nonce="{nonce}">"#));

    Ok(())
}

#[laravel::test]
async fn each_request_gets_a_new_nonce(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    let first = app.get("/login").await;
    let second = app.get("/login").await;

    assert_ne!(
        nonce_of(first.header("content-security-policy").unwrap()),
        nonce_of(second.header("content-security-policy").unwrap())
    );

    Ok(())
}

#[laravel::test]
async fn the_setup_page_and_an_error_page_send_the_headers(app: Application) -> laravel::Result<()> {
    app.get("/setup")
        .await
        .assert_ok()
        .assert_header("x-frame-options", "DENY");

    let user = User::factory().create().await?;
    app.get("/register")
        .await
        .assert_not_found()
        .assert_header("x-content-type-options", "nosniff");

    app.get("/projects/999999/issues")
        .acting_as(&user)
        .await
        .assert_not_found()
        .assert_header("x-frame-options", "DENY")
        .assert_header_present("content-security-policy");

    Ok(())
}

#[laravel::test]
async fn hsts_is_sent_only_over_https(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    app.get("https://localhost:8080/login")
        .await
        .assert_ok()
        .assert_header("strict-transport-security", "max-age=31536000");

    // The bundled Caddy calls the app from 127.0.0.1 and sends the scheme of the client.
    app.get("/login")
        .header("x-forwarded-proto", "https")
        .await
        .assert_ok()
        .assert_header("strict-transport-security", "max-age=31536000");

    // An untrusted address cannot ask for HTTPS.
    app.get("/login")
        .with_ip([198, 51, 100, 7])
        .header("x-forwarded-proto", "https")
        .await
        .assert_ok()
        .assert_header_missing("strict-transport-security");

    Ok(())
}

#[laravel::test]
async fn a_signed_in_page_is_not_kept_in_the_browser_cache(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/projects")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("cache-control", "no-store, private");

    Ok(())
}

#[laravel::test]
async fn a_guest_page_is_not_marked_private(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    let response = app.get("/login").await;
    response.assert_ok();

    assert_ne!(response.header("cache-control"), Some("no-store, private"));

    Ok(())
}

#[laravel::test]
async fn the_health_check_gets_no_web_header(app: Application) {
    let response = app.get("/up").await;
    response.assert_ok();

    for header in WEB_HEADERS {
        response.assert_header_missing(header);
    }
}

#[laravel::test]
async fn the_api_gets_no_web_header(app: Application) {
    for (request, status) in [(app.get("/api/unknown"), 404), (app.get("/api/v1/projects"), 401)] {
        let response = request.await;
        response.assert_status(status);

        for header in WEB_HEADERS {
            response.assert_header_missing(header);
        }
    }
}
