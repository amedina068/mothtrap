//! The frontend writes the cookies `appearance` and `sidebar_state`, so they stay plain text. All
//! other cookies are encrypted (E4).

use laravel::prelude::Router;
use laravel::testing::prelude::*;

fn probe_app() -> Application {
    app::testing::configure()
        .with_routing(|routing, _| {
            routing.web(probes);
        })
        .create()
}

/// Shows a cookie as the `web` group decrypts it: a cookie that fails to decrypt is `none`.
fn probes(route: &mut Router) {
    route.get(
        "/_test/cookie/{name}",
        async |Params(name): Params<String>, request: Request| {
            request.cookie(&name).unwrap_or_else(|| "none".to_owned())
        },
    );
}

#[laravel::test(app = probe_app)]
async fn the_frontend_cookies_are_read_as_plain_text(app: Application) {
    for (name, value) in [("appearance", "dark"), ("sidebar_state", "false")] {
        app.get(format!("/_test/cookie/{name}"))
            .header("cookie", format!("{name}={value}"))
            .await
            .assert_ok()
            .assert_see(value);
    }
}

#[laravel::test(app = probe_app)]
async fn another_plain_text_cookie_is_refused(app: Application) {
    app.get("/_test/cookie/theme")
        .header("cookie", "theme=dark")
        .await
        .assert_ok()
        .assert_see("none")
        .assert_dont_see("dark");
}

#[laravel::test]
async fn a_cookie_of_the_app_is_encrypted(app: Application) {
    let response = app.get("/setup").await;
    response.assert_ok();

    let set_cookie = response.header("set-cookie").unwrap_or_default().to_owned();
    let (name, rest) = set_cookie.split_once('=').expect("the page sets a cookie");
    let value = rest.split(';').next().unwrap_or_default();

    // An encrypted value is the base64 of a JSON payload that starts with `{"iv":`.
    assert_eq!(name, "XSRF-TOKEN", "{set_cookie}");
    assert!(value.starts_with("eyJpdiI6"), "{set_cookie}");
}
