//! The deprecation notice of a project that still sends Sentry or Rollbar payloads, the hide of
//! 7 days, the "Legacy SDK" badge of the Projects page, and the `/docs/migrate` page.

mod support;

use app::models::{KeyKind, KeyScope, ProjectKey, Role};
use app::support::utc;
use laravel::db::{self, col, values};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use support::{key, member_of, workspace};

/// Sets `last_used_at` of the key to `ago` before now, in the format of the ingest.
async fn used(key: &ProjectKey, ago: laravel::time::Span) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let at: Timestamp = now.checked_sub(ago)?;
    db::table("project_keys")
        .filter(col("id").eq(key.id))
        .update(values! { last_used_at: utc::civil(at) })
        .await?;

    Ok(())
}

#[laravel::test]
async fn a_project_page_shows_the_notice_of_a_recent_legacy_use(app: Application) -> laravel::Result<()> {
    // Stop the clock at a whole second. Then the stored `last_used_at` and the expected value
    // come from the same time, also when the test crosses a second boundary.
    app.freeze_second();
    let (user, _, project) = workspace(Role::Member).await?;
    let issues = format!("/projects/{}/issues", project.id);

    // A new project has only Mothtrap keys: no notice.
    app.get(&issues)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("legacy_notice", json!(null));

    // A Sentry key that was used 8 days ago: no notice.
    let sentry = key(&project, "Sentry", KeyKind::Sentry, None).await?;
    used(&sentry, 192.hours()).await?;
    app.get(&issues)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("legacy_notice", json!(null));

    // A use in the last 7 days: the notice names the protocol, the last use and the link.
    used(&sentry, 2.hours()).await?;
    let rollbar = key(&project, "Server", KeyKind::Rollbar, Some(KeyScope::PostServerItem)).await?;
    used(&rollbar, 72.hours()).await?;
    let sentry_at = utc::iso(laravel::now().timestamp().checked_sub(2.hours())?);
    let rollbar_at = utc::iso(laravel::now().timestamp().checked_sub(72.hours())?);
    let notice = json!({
        "project_id": project.id,
        "protocols": [
            { "protocol": "rollbar", "label": "Rollbar", "last_used_at": rollbar_at },
            { "protocol": "sentry", "label": "Sentry", "last_used_at": sentry_at },
        ],
        "migrate_url": "http://localhost/docs/migrate",
    });

    for page in [
        issues.clone(),
        format!("/projects/{}/releases", project.id),
        format!("/projects/{}/keys", project.id),
        format!("/projects/{}/alerts", project.id),
    ] {
        app.get(&page)
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("legacy_notice", notice.clone());
    }

    // A page outside of a project has no notice.
    app.get("/projects")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("legacy_notice", json!(null));

    Ok(())
}

#[laravel::test]
async fn a_mothtrap_key_gives_no_notice(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let keys = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id))
        .get()
        .await?;
    assert!(keys.iter().all(|key| key.kind == KeyKind::Rustybar));
    for key in &keys {
        used(key, 1.hour()).await?;
    }

    app.get(format!("/projects/{}/issues", project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("legacy_notice", json!(null));

    Ok(())
}

#[laravel::test]
async fn a_member_hides_the_notice_for_7_days(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Member).await?;
    let other = member_of(&organization, Role::Member).await?;
    let issues = format!("/projects/{}/issues", project.id);
    let sentry = key(&project, "Sentry", KeyKind::Sentry, None).await?;
    used(&sentry, 1.hour()).await?;

    app.delete(format!("/projects/{}/legacy-notice", project.id))
        .acting_as(&user)
        .from(&issues)
        .header("x-inertia", "true")
        .await
        .assert_redirect_to(&issues);

    app.get(&issues)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("legacy_notice", json!(null));
    // The hide is for one user.
    app.get(&issues)
        .acting_as(&other)
        .await
        .assert_inertia()
        .has("legacy_notice.protocols");

    // Six days later, the hide still lasts.
    app.travel(6.days());
    used(&sentry, 1.hour()).await?;
    app.get(&issues)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("legacy_notice", json!(null));

    // After 7 days, the notice shows again.
    app.travel(1.day());
    app.travel(1.second());
    used(&sentry, 1.hour()).await?;
    app.get(&issues)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("legacy_notice.protocols.0.label", "Sentry");

    Ok(())
}

#[laravel::test]
async fn the_projects_page_marks_each_project_with_a_legacy_use(app: Application) -> laravel::Result<()> {
    let (user, organization, legacy) = workspace(Role::Member).await?;
    let fresh = app::actions::create_project::create_project(&organization, "Api", None).await?;
    let old = app::actions::create_project::create_project(&organization, "Worker", None).await?;
    let sentry = key(&legacy, "Sentry", KeyKind::Sentry, None).await?;
    used(&sentry, 24.hours()).await?;
    let rollbar = key(&old, "Server", KeyKind::Rollbar, Some(KeyScope::PostServerItem)).await?;
    used(&rollbar, 240.hours()).await?;

    app.get("/projects")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("projects.0.id", fresh.id)
        .equals("projects.0.legacy_sdk", false)
        .equals("projects.1.id", legacy.id)
        .equals("projects.1.legacy_sdk", true)
        .equals("projects.2.id", old.id)
        .equals("projects.2.legacy_sdk", false);

    Ok(())
}

#[laravel::test]
async fn the_migrate_page_links_to_the_guides(app: Application) {
    let html = app.get("/docs/migrate").await.assert_ok().text();

    assert!(html.contains("<h1>Move to the Mothtrap SDKs</h1>"), "{html}");
    assert!(html.contains("docs/migrate/from-rollbar.md"), "{html}");
    assert!(html.contains("docs/migrate/from-sentry.md"), "{html}");
}

#[test]
fn each_migration_guide_link_names_a_file_of_the_repo() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let prefix = "https://github.com/amedina068/mothtrap/blob/main/";

    for (title, url) in app::http::handlers::agent_docs::MIGRATION_GUIDES {
        let path = url
            .strip_prefix(prefix)
            .expect("the guide is on the main branch of the repo");
        assert!(root.join(path).is_file(), "{title}: {path} is not a file");
    }
}
