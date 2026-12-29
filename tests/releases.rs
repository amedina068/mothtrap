//! The releases page. Ports `ProjectPagesTest::test_the_releases_page` of the PHP app, and adds
//! the page shape of `Page::fromOffset`.

mod support;

use app::models::{IssueActivity, IssueId, Project, Release, Role, UserId};
use laravel::db::{self, values};
use laravel::model::create;
use laravel::testing::prelude::*;
use support::{event, issue, other_project, project_workspace, utc};

/// Writes the pair of an issue and a release, as the ingest does.
async fn pair(project: &Project, issue_id: IssueId, version: &str) -> laravel::Result<()> {
    db::table("issue_releases")
        .insert(values! { project_id: project.id, issue_id: issue_id, release: version })
        .await?;

    Ok(())
}

#[laravel::test]
async fn the_releases_page(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    create!(Release {
        project_id: project.id,
        version: "1.0.0"
    })
    .await?;
    create!(Release {
        project_id: project.id,
        version: "1.1.0"
    })
    .await?;
    let issue_id = issue(&project, "TypeError", Some("1.1.0")).await?;
    event(&project, issue_id, Some("1.1.0"), utc(2026, 12, 10, 10)).await?;
    event(&project, issue_id, Some("1.1.0"), utc(2026, 12, 11, 10)).await?;

    app.get(format!("/projects/{}/releases", project.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("releases/Index")
        .equals("project", json!({ "id": project.id, "name": "Checkout" }))
        .has_count("releases.data", 2)
        .equals("releases.data.0.version", "1.1.0")
        .equals("releases.data.0.events", 2)
        .equals("releases.data.0.new_issues", 1)
        .equals("releases.data.0.first_event", "2026-12-10T10:00:00Z")
        .equals("releases.data.0.last_event", "2026-12-11T10:00:00Z")
        .has("releases.data.0.created_at")
        .equals("releases.data.1.version", "1.0.0")
        .equals("releases.data.1.events", 0)
        .equals("releases.data.1.new_issues", 0)
        .equals("releases.data.1.first_event", json!(null))
        .equals(
            "releases.meta",
            json!({ "per_page": 25, "total": 2, "next_cursor": null, "prev_cursor": null, "from": 1, "to": 2 }),
        );

    Ok(())
}

#[laravel::test]
async fn the_releases_come_25_on_a_page(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Owner).await?;

    for number in 1..=27 {
        create!(Release {
            project_id: project.id,
            version: format!("1.0.{number}")
        })
        .await?;
    }

    let url = format!("/projects/{}/releases", project.id);

    app.get(&url)
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("releases.data", 25)
        .equals("releases.data.0.version", "1.0.27")
        .equals(
            "releases.meta",
            json!({ "per_page": 25, "total": 27, "next_cursor": "2", "prev_cursor": null, "from": 1, "to": 25 }),
        );

    app.get(format!("{url}?page=2"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("releases.data", 2)
        .equals("releases.data.1.version", "1.0.1")
        .equals(
            "releases.meta",
            json!({ "per_page": 25, "total": 27, "next_cursor": null, "prev_cursor": "1", "from": 26, "to": 27 }),
        );

    // A page past the end is empty, and its previous page is the last page.
    app.get(format!("{url}?page=9"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("releases.data", json!([]))
        .equals("releases.meta.prev_cursor", "2")
        .equals("releases.meta.from", json!(null));

    Ok(())
}

#[laravel::test]
async fn the_releases_of_another_organization_answer_404(app: Application) -> laravel::Result<()> {
    let (user, _, _) = project_workspace(Role::Owner).await?;
    let other = other_project().await?;

    app.get(format!("/projects/{}/releases", other.id))
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_new_issue_counts_are_shared_by_the_api_and_mcp(app: Application) -> laravel::Result<()> {
    let (_, _, project) = project_workspace(Role::Owner).await?;
    let other = other_project().await?;
    issue(&project, "First", Some("1.0.0")).await?;
    issue(&project, "Second", Some("1.0.0")).await?;
    issue(&project, "Third", Some("1.1.0")).await?;
    issue(&other, "Elsewhere", Some("1.0.0")).await?;

    let counts =
        app::queries::release_summary::new_issue_counts(project.id, vec!["1.0.0".to_owned(), "2.0.0".to_owned()])
            .await?;

    assert_eq!(counts.get("1.0.0"), Some(&2));
    assert_eq!(counts.get("2.0.0"), None);
    assert!(
        app::queries::release_summary::new_issue_counts(project.id, Vec::new())
            .await?
            .is_empty()
    );
    let _ = app;

    Ok(())
}

/// The numbers of a page of releases read each event of the releases, so they stay in the cache
/// for 30 seconds.
#[laravel::test]
async fn the_release_numbers_are_cached_for_30_seconds(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    create!(Release {
        project_id: project.id,
        version: "1.0.0"
    })
    .await?;
    let issue_id = issue(&project, "TypeError", Some("1.0.0")).await?;
    event(&project, issue_id, Some("1.0.0"), utc(2026, 12, 10, 10)).await?;
    let url = format!("/projects/{}/releases", project.id);

    app.get(&url)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("releases.data.0.events", 1);

    event(&project, issue_id, Some("1.0.0"), utc(2026, 12, 11, 10)).await?;
    app.get(&url)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("releases.data.0.events", 1);

    app.travel(31.seconds());
    app.get(&url)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("releases.data.0.events", 2);

    Ok(())
}

/// A person opens a release to know if it is bad, so the page has its numbers and its new issues.
#[laravel::test]
async fn the_release_page_has_the_numbers_and_the_new_issues(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let release = create!(Release {
        project_id: project.id,
        version: "1.1.0"
    })
    .await?;

    // Seven issues start in the release, and one of them is deleted.
    let mut started = Vec::new();
    for times_seen in 1..=7_i64 {
        let id = issue(&project, &format!("Error {times_seen}"), Some("1.1.0")).await?;
        pair(&project, id, "1.1.0").await?;
        db::table("issues")
            .filter(db::col("id").eq(id))
            .update(values! { times_seen: times_seen })
            .await?;
        started.push(id);
    }
    db::table("issues")
        .filter(db::col("id").eq(started[6]))
        .update(values! { deleted_at: utc(2026, 12, 11, 10) })
        .await?;
    event(&project, started[5], Some("1.1.0"), utc(2026, 12, 11, 10)).await?;

    // One of them came back in a later release.
    db::table("issues")
        .filter(db::col("id").eq(started[4]))
        .update(values! { is_regression: true, regressed_at: utc(2026, 12, 12, 8) })
        .await?;
    create!(IssueActivity {
        issue_id: started[4],
        user_id: None::<UserId>,
        activity_type: "regressed",
        data: Some(json!({ "release": "1.2.0" })),
    })
    .await?;

    // An older issue has events of the release, but it did not start in it.
    let older = issue(&project, "Older", Some("1.0.0")).await?;
    pair(&project, older, "1.0.0").await?;
    pair(&project, older, "1.1.0").await?;
    event(&project, older, Some("1.1.0"), utc(2026, 12, 12, 10)).await?;

    // The same version of another project does not count.
    let other = other_project().await?;
    let elsewhere = issue(&other, "Elsewhere", Some("1.1.0")).await?;
    pair(&other, elsewhere, "1.1.0").await?;

    let page = app
        .get(format!("/projects/{}/releases/{}", project.id, release.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia();
    page.missing("facts").deferred("default", &["facts"]);
    page.load_deferred_props()
        .await
        .equals("facts.events", 2)
        .equals("facts.new_issues", 6)
        .equals("facts.last_event", "2026-12-12T10:00:00Z")
        .has_count("facts.first_new_issues", 5)
        .equals("facts.first_new_issues.0.id", started[5])
        .equals("facts.first_new_issues.0.short_id", format!("MOTH-{}", started[5]))
        .equals("facts.first_new_issues.0.title", "Error 6")
        .equals("facts.first_new_issues.0.times_seen", 6)
        .equals("facts.first_new_issues.0.level", "error")
        .equals("facts.first_new_issues.0.status", "unresolved")
        .equals("facts.first_new_issues.0.is_regression", false)
        .has("facts.first_new_issues.0.last_seen")
        .equals("facts.first_new_issues.0.regressed_in_release", json!(null))
        // The row of a regression has the same facts as the row of the issue list.
        .equals("facts.first_new_issues.1.id", started[4])
        .equals("facts.first_new_issues.1.is_regression", true)
        .equals("facts.first_new_issues.1.regressed_at", "2026-12-12T08:00:00Z")
        .equals("facts.first_new_issues.1.regressed_in_release", "1.2.0")
        .equals("facts.first_new_issues.4.title", "Error 2");

    Ok(())
}

/// The cache keeps the numbers, not the state of an issue. A person resolves an issue and goes back
/// to the release in less than 30 seconds.
#[laravel::test]
async fn the_new_issues_of_a_release_have_their_state_of_now(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let release = create!(Release {
        project_id: project.id,
        version: "1.1.0"
    })
    .await?;
    let mut started = Vec::new();
    for title in ["Kept", "Deleted", "Resolved"] {
        let id = issue(&project, title, Some("1.1.0")).await?;
        pair(&project, id, "1.1.0").await?;
        started.push(id);
    }
    let url = format!("/projects/{}/releases/{}", project.id, release.id);
    app.get(url.clone())
        .acting_as(&user)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("facts.new_issues", 3)
        .equals("facts.first_new_issues.0.status", "unresolved");

    db::table("issues")
        .filter(db::col("id").eq(started[2]))
        .update(values! { status: "resolved" })
        .await?;
    db::table("issues")
        .filter(db::col("id").eq(started[1]))
        .update(values! { deleted_at: utc(2026, 12, 11, 10) })
        .await?;

    app.get(url)
        .acting_as(&user)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("facts.new_issues", 2)
        .has_count("facts.first_new_issues", 2)
        .equals("facts.first_new_issues.0.title", "Resolved")
        .equals("facts.first_new_issues.0.status", "resolved")
        .equals("facts.first_new_issues.1.title", "Kept");

    Ok(())
}

#[laravel::test]
async fn a_release_with_no_event_has_zero_and_no_issue(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let release = create!(Release {
        project_id: project.id,
        version: "1.1.0"
    })
    .await?;

    app.get(format!("/projects/{}/releases/{}", project.id, release.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("facts.events", 0)
        .equals("facts.new_issues", 0)
        .equals("facts.last_event", json!(null))
        .equals("facts.first_new_issues", json!([]));

    Ok(())
}
