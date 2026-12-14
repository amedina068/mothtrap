//! The demo data and the hidden e2e commands. The commands run `migrate:fresh` in a child
//! process, so the tests check the guard and the parts the seed uses: the demo rows, the reset
//! token entry and the long login link.

use app::console::e2e;
use app::models::{Issue, Organization, Project, User};
use app::services::{demo_data, login_link};
use laravel::hash;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_demo_seeds_two_projects_thirty_issues_and_their_events(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let totals = demo_data::seed("ana@example.com", "demo-password").await?;

    assert_eq!((totals.projects, totals.issues, totals.events), (2, 30, 334));
    assert!(totals.owner_created);
    assert_eq!(totals.organization.slug, demo_data::ORGANIZATION_SLUG);
    assert_eq!(Project::query().count().await?, 2);
    assert_eq!(Issue::query().count().await?, 30);
    assert_eq!(
        Issue::query()
            .filter(Issue::status.eq(app::models::IssueStatus::Muted))
            .count()
            .await?,
        3
    );
    assert!(hash::check("demo-password", &totals.owner.password).await);

    Ok(())
}

#[laravel::test]
async fn the_demo_reuses_a_user_with_the_same_email(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let user = create!(User::factory() { email: "ana@example.com" }).await?;

    let totals = demo_data::seed("ana@example.com", "unused").await?;

    assert!(!totals.owner_created);
    assert_eq!(totals.owner.id, user.id);
    assert_eq!(Organization::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_demo_issue_pages_render(app: Application) -> laravel::Result<()> {
    let totals = demo_data::seed("ana@example.com", "demo-password").await?;
    let issue = Issue::query().order_by(Issue::id).first().await?.expect("a demo issue");

    app.get(format!("/projects/{}/issues/{}", issue.project_id, issue.id))
        .acting_as(&totals.owner)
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
