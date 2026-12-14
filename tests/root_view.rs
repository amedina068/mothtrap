use laravel::testing::prelude::*;

#[laravel::test]
async fn the_root_view_carries_the_page_and_the_theme(app: Application) {
    app.get("/setup")
        .cookie("appearance", "dark")
        .await
        .assert_ok()
        .assert_see_html(r#"<html lang="en" class="dark">"#)
        .assert_see_html(r#"<script data-page="app" type="application/json">"#)
        .assert_see_html(r#"const appearance = "dark";"#);
}

#[laravel::test]
async fn the_history_is_encrypted_when_the_browser_can_decrypt_it(app: Application) {
    app.get("/setup").await.assert_see_html(r#""encryptHistory":true"#);
}

#[laravel::test]
async fn the_history_is_not_encrypted_on_a_plain_http_lan_address(app: Application) {
    app.get("/setup")
        .header("host", "192.168.1.20:8000")
        .await
        .assert_dont_see_html(r#""encryptHistory":true"#);
}
