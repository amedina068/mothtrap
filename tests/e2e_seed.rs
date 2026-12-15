//! The hidden e2e commands and the demo pages they use. The commands run `migrate:fresh` in a child
//! process, so the tests check the guard and the parts the seed uses: the demo rows, the reset
//! token entry and the long login link.

use app::console::e2e;
use app::models::{Issue, User};
use app::services::login_link;
use laravel::hash;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_demo_issue_pages_render(app: Application) -> laravel::Result<()> {
    app.command_args(["rustybar:demo", "--email=ana@example.com"])
        .await
        .assert_successful();
    let owner = User::query()
        .filter(User::email.eq("ana@example.com"))
        .first()
        .await?
        .expect("the demo owner");
    let issue = Issue::query().order_by(Issue::id).first().await?.expect("a demo issue");

    app.get(format!("/projects/{}/issues/{}", issue.project_id, issue.id))
        .acting_as(&owner)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_e2e_commands_refuse_to_run_without_the_e2e_variable(app: Application) -> laravel::Result<()> {
    app.command("e2e:seed").await.assert_failed();
    app.command("e2e:first-run fresh").await.assert_failed();

    Ok(())
}

#[laravel::test]
async fn the_reset_token_of_the_seed_resets_the_password(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: "rae@example.com" }).await?;
    let token = e2e::reset_token(&user).await?;

    app.post("/reset-password")
        .form([
            ("token", token.as_str()),
            ("email", "rae@example.com"),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_valid(&[])
        .assert_redirect_to("/login");

    let user = User::find_or_fail(user.id).await?;
    assert!(hash::check("new-password", &user.password).await);

    Ok(())
}

#[laravel::test]
async fn a_long_login_link_works_after_the_default_time(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let url = login_link::create_for(&user, 180).await?;
    let path = url
        .strip_prefix("http://localhost")
        .expect("the link uses APP_URL")
        .to_owned();

    app.travel(60.minutes());

    app.get(&path)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    Ok(())
}
