//! The issue list: filters, rows, deferred props, the cached total, the fresh count and the
//! throttle of the live poll.

mod support;

use app::models::{IssueId, ProjectId, Role, User};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use support::*;

const NOW: &str = "2026-12-13T10:00:00Z";
const AS_OF: &str = "2026-12-13T09:59:59Z";

fn list(project_id: ProjectId, query: &str) -> String {
    if query.is_empty() {
        format!("/projects/{project_id}/issues")
    } else {
        format!("/projects/{project_id}/issues?{query}")
    }
}

async fn ids(app: &Application, user: &User, url: &str) -> Vec<IssueId> {
    let page = app.get(url).acting_as(user).await.assert_inertia();

    page.prop("issues.data")
        .and_then(|rows| rows.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|row| IssueId::new(row["id"].as_i64().unwrap()))
        .collect()
}

async fn total(app: &Application, user: &User, url: &str) -> i64 {
    let page = app
        .get(url)
        .acting_as(user)
        .await
        .assert_inertia()
        .load_deferred_groups(&["total"])
        .await;

    page.prop("issues_total").and_then(serde_json::Value::as_i64).unwrap()
}

async fn status_counts(app: &Application, user: &User, url: &str) -> serde_json::Value {
    let page = app
        .get(url)
        .acting_as(user)
        .await
        .assert_inertia()
        .load_deferred_groups(&["counts"])
        .await;

    page.prop("statusCounts").cloned().unwrap()
}

async fn fresh(app: &Application, user: &User, url: &str) -> i64 {
    let page = app
        .get(url)
        .acting_as(user)
        .await
        .assert_inertia()
        .reload_only(&["fresh"])
        .await;

    page.prop("fresh").and_then(serde_json::Value::as_i64).unwrap()
}

#[laravel::test]
async fn the_list_with_the_default_filters(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    create_issue(
        project.id,
        NewIssue {
            assigned_user_id: Some(user.id),
            ..NewIssue::titled("Open one")
        },
    )
    .await?;
    create_issue(
        project.id,
        NewIssue {
            status: "resolved",
            ..NewIssue::titled("Fixed one")
        },
    )
    .await?;
    add_environment(project.id, "production", false).await?;
    add_release(project.id, "2026.12.1").await?;

    let page = app
        .get(list(project.id, ""))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia();

    page.component("issues/Index")
        .equals("filters.status", "unresolved")
        .equals("filters.sort", "last_seen")
        .has_count("issues.data", 1)
        .equals("issues.data.0.title", "Open one")
        .equals("issues.data.0.assignee.name", user.name.clone())
        .has_count("issues.data.0.sparkline", 24)
        .equals("issues.meta.total", json!(null))
        .equals("issues.meta.per_page", 50)
        .equals("workspace.project.id", project.id)
        .equals("can", json!({ "update": true, "manage": false }))
        .has("as_of")
        .missing("fresh")
        .missing("issues_total")
        .missing("statusCounts")
        .missing("filters_options")
        .missing("members")
        .deferred("total", &["issues_total"])
        .deferred("counts", &["statusCounts"])
        .deferred("options", &["filters_options", "members"]);

    page.load_deferred_props()
        .await
        .equals("statusCounts", json!({ "unresolved": 1, "resolved": 1, "muted": 0 }))
        .equals(
            "filters_options",
            json!({ "environments": ["production"], "releases": ["2026.12.1"] }),
        )
        .equals("members", json!([{ "id": user.id, "name": user.name }]))
        .equals("issues_total", 1);

    Ok(())
}

#[laravel::test]
async fn a_row_has_the_state_that_the_bulk_undo_needs(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    create_issue(
        project.id,
        NewIssue {
            status: "muted",
            muted_until: Some(at("2030-01-01 10:00:00")),
            ..NewIssue::default()
        },
    )
    .await?;
    create_issue(
        project.id,
        NewIssue {
            status: "resolved",
            resolved_in_release: Some("2026.12.1".into()),
            ..NewIssue::default()
        },
    )
    .await?;

    let page = app
        .get(list(project.id, "status=all"))
        .acting_as(&user)
        .await
        .assert_inertia();
    let rows = page.prop("issues.data").unwrap().to_string();

    assert!(rows.contains("\"muted_until\":\"2030-01-01T10:00:00Z\""), "{rows}");
    assert!(rows.contains("\"resolved_in_release\":\"2026.12.1\""), "{rows}");

    Ok(())
}

#[laravel::test]
async fn the_filters_come_from_the_query(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    create_issue(
        project.id,
        NewIssue {
            status: "resolved",
            ..NewIssue::titled("Invoice mailer broke")
        },
    )
    .await?;
    create_issue(
        project.id,
        NewIssue {
            status: "resolved",
            culprit: Some("app.js".into()),
            ..NewIssue::titled("Other")
        },
    )
    .await?;

    app.get(list(project.id, "status=resolved&query=INVOICE&sort=events"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("filters.status", "resolved")
        .equals("filters.query", "INVOICE")
        .equals("filters.sort", "events")
        .has_count("issues.data", 1);

    Ok(())
}

#[laravel::test]
async fn a_bad_filter_redirects_to_the_default_list_with_a_notice(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;

    app.get(list(project.id, "status=closed"))
        .acting_as(&user)
        .await
        .assert_redirect_to(list(project.id, ""));

    for (query, filter) in [
        ("status=closed", "status"),
        ("level[]=error&level[]=loud", "level"),
        ("tag=browser", "tag"),
        ("sort=price", "sort"),
    ] {
        app.get(list(project.id, query))
            .acting_as(&user)
            .follow_redirects()
            .await
            .assert_inertia()
            .flash("toast.type", "warning")
            .flash(
                "toast.message",
                format!("The {filter} filter is not valid. The list shows the unresolved issues."),
            );
    }

    let long_query = format!("query={}", "q".repeat(201));
    app.get(list(project.id, &long_query))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast.message",
            "The query filter is not valid. The list shows the unresolved issues.",
        );

    Ok(())
}

#[laravel::test]
async fn the_status_level_and_sort_filters(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let old = create_issue(
        project.id,
        NewIssue {
            last_seen: Some(at("2026-12-10 10:00:00")),
            times_seen: 9,
            level: "warning",
            ..NewIssue::titled("Old")
        },
    )
    .await?;
    let new = create_issue(
        project.id,
        NewIssue {
            last_seen: Some(at("2026-12-12 10:00:00")),
            times_seen: 2,
            ..NewIssue::titled("New")
        },
    )
    .await?;
    let muted = create_issue(
        project.id,
        NewIssue {
            status: "muted",
            ..NewIssue::titled("Muted")
        },
    )
    .await?;

    assert_eq!(ids(&app, &user, &list(project.id, "")).await, vec![new, old]);
    assert_eq!(ids(&app, &user, &list(project.id, "sort=events")).await, vec![old, new]);
    assert_eq!(ids(&app, &user, &list(project.id, "level=warning")).await, vec![old]);
    assert_eq!(
        ids(&app, &user, &list(project.id, "level[]=warning&level[]=error")).await,
        vec![new, old]
    );
    assert_eq!(ids(&app, &user, &list(project.id, "status=muted")).await, vec![muted]);
    assert_eq!(ids(&app, &user, &list(project.id, "status=all")).await.len(), 3);

    Ok(())
}

#[laravel::test]
async fn the_text_query_reads_percent_underscore_and_exclamation_mark_as_text(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    create_issue(project.id, NewIssue::titled("Disk 100% full!")).await?;
    create_issue(project.id, NewIssue::titled("Disk 1000 full")).await?;
    create_issue(project.id, NewIssue::titled("snake_case key")).await?;
    create_issue(project.id, NewIssue::titled("snakeXcase key")).await?;

    for (query, count) in [
        ("query=100%25", 1),
        ("query=snake_case", 1),
        ("query=full!", 1),
        ("query=DISK", 2),
    ] {
        assert_eq!(ids(&app, &user, &list(project.id, query)).await.len(), count, "{query}");
    }

    Ok(())
}

#[laravel::test]
async fn the_environment_release_and_tag_filters(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let chrome = create_issue(project.id, NewIssue::titled("Checkout failed")).await?;
    let (event, _) = create_event_in(chrome, fixture("laravel-queue-job"), Some("staging"), Some("2026.12.2")).await?;
    add_tag(event, "browser", "Chrome 120").await?;
    add_tag(event, "os", "Linux").await?;
    let other = create_issue(project.id, NewIssue::titled("Import failed")).await?;
    let (event, _) = create_event(other, fixture("laravel-queue-job")).await?;
    add_tag(event, "browser", "Firefox").await?;

    for (query, expected) in [
        ("environment=staging", vec![chrome]),
        ("environment=production", vec![other]),
        ("release=2026.12.2", vec![chrome]),
        ("tag=browser:Chrome%20120", vec![chrome]),
        ("tag[]=browser:Chrome%20120&tag[]=os:Linux", vec![chrome]),
        ("tag[]=browser:Firefox&tag[]=os:Linux", vec![]),
        ("tag=browser:Chrome%25", vec![]),
    ] {
        assert_eq!(ids(&app, &user, &list(project.id, query)).await, expected, "{query}");
    }

    app.get(list(
        project.id,
        "tag[]=%20browser%20:%20Chrome%20120%20&tag[]=browser:Chrome%20120",
    ))
    .acting_as(&user)
    .await
    .assert_inertia()
    .equals("filters.tag", json!(["browser:Chrome 120"]))
    .has_count("issues.data", 1);

    Ok(())
}

/// The filter finds the names from the user agent and the tags that an app sent. An issue with the
/// two is in the list one time.
#[laravel::test]
async fn the_tag_filter_finds_the_browser_the_system_and_the_device(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    let safari = create_issue(project.id, NewIssue::titled("Checkout failed")).await?;
    let (event, _) = create_event(safari, fixture("message-only")).await?;
    for (key, value) in [("browser", "Safari"), ("os", "iOS"), ("device", "iPhone")] {
        add_client(event, key, value).await?;
    }
    let tagged = create_issue(project.id, NewIssue::titled("Import failed")).await?;
    let (event, _) = create_event(tagged, fixture("message-only")).await?;
    add_tag(event, "browser", "Chrome").await?;
    let (event, _) = create_event(tagged, fixture("message-only")).await?;
    add_client(event, "browser", "Chrome").await?;
    add_tag(event, "tenant", "Safari").await?;
    let other = app::actions::create_project::create_project(&organization, "Other", None).await?;
    let foreign = create_issue(other.id, NewIssue::default()).await?;
    let (event, _) = create_event(foreign, fixture("message-only")).await?;
    add_client(event, "browser", "Safari").await?;

    for (query, expected) in [
        ("tag=browser:Safari", vec![safari]),
        ("tag=os:iOS", vec![safari]),
        ("tag=device:iPhone", vec![safari]),
        ("tag=browser:Chrome", vec![tagged]),
        ("tag[]=browser:Safari&tag[]=os:iOS", vec![safari]),
        ("tag[]=browser:Safari&tag[]=os:Windows", vec![]),
        ("tag=browser:iOS", vec![]),
        ("tag=browser:safari", vec![]),
    ] {
        assert_eq!(ids(&app, &user, &list(project.id, query)).await, expected, "{query}");
    }

    Ok(())
}

#[laravel::test]
async fn the_tags_of_another_project_do_not_match(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    let other = app::actions::create_project::create_project(&organization, "Other", None).await?;
    let foreign = create_issue(other.id, NewIssue::default()).await?;
    let (event, _) = create_event(foreign, fixture("laravel-queue-job")).await?;
    add_tag(event, "browser", "Chrome").await?;

    assert_eq!(
        ids(&app, &user, &list(project.id, "tag=browser:Chrome&status=all")).await,
        [] as [IssueId; 0]
    );

    Ok(())
}

#[laravel::test]
async fn the_list_pages_with_the_page_number_and_caps_the_offset(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;

    for number in 0..51 {
        create_issue(project.id, NewIssue::titled(&format!("Issue {number}"))).await?;
    }

    app.get(list(project.id, ""))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("issues.data", 50)
        .equals("issues.meta.next_cursor", "2")
        .equals("issues.meta.prev_cursor", json!(null))
        .equals("issues.meta.from", 1)
        .equals("issues.meta.to", 50);

    app.get(list(project.id, "page=2"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("issues.data", 1)
        .equals("issues.meta.next_cursor", json!(null))
        .equals("issues.meta.prev_cursor", "1")
        .equals("issues.meta.from", 51);

    // A bad page is page 1, and a page past the cap is the last page of the cap.
    app.get(list(project.id, "page=abc"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("issues.meta.from", 1);
    app.get(list(project.id, "page=100000"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("issues.data", 0)
        .equals("issues.meta.prev_cursor", "199");

    Ok(())
}

#[laravel::test]
async fn the_active_release_and_environment_stay_in_the_options(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    add_environment(project.id, "production", false).await?;
    add_environment(project.id, "staging", true).await?;
    add_release(project.id, "2025.01.0").await?;

    for number in 1..=50 {
        add_release(project.id, &format!("2026.12.{number}")).await?;
    }

    app.get(list(project.id, "release=2025.01.0&environment=staging"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("filters.release", "2025.01.0")
        .load_deferred_props()
        .await
        .equals("filters_options.environments", json!(["production", "staging"]))
        .has_count("filters_options.releases", 51)
        .equals("filters_options.releases.50", "2025.01.0");

    app.get(list(project.id, ""))
        .acting_as(&user)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("filters_options.environments", json!(["production"]))
        .has_count("filters_options.releases", 50);

    Ok(())
}

#[laravel::test]
async fn the_total_is_cached_for_30_seconds_for_each_filter_set(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    create_issue(project.id, NewIssue::titled("Checkout failed")).await?;
    let url = list(project.id, "");

    assert_eq!(total(&app, &user, &url).await, 1);
    create_issue(project.id, NewIssue::titled("Zebra import failed")).await?;

    // The sort and the page do not change the total. Other filters get their own total.
    assert_eq!(total(&app, &user, &list(project.id, "sort=events&page=2")).await, 1);
    assert_eq!(total(&app, &user, &list(project.id, "query=zebra")).await, 1);

    app.travel(31.seconds());
    assert_eq!(total(&app, &user, &url).await, 2);

    Ok(())
}

/// The status counts read each issue of the project, so they stay in the cache for 30 seconds, as
/// the total does. A state change from the dashboard counts them again at once.
#[laravel::test]
async fn the_status_counts_are_cached_until_a_state_change(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::titled("Checkout failed")).await?;
    let url = list(project.id, "");

    assert_eq!(status_counts(&app, &user, &url).await["unresolved"], 1);
    create_issue(project.id, NewIssue::titled("Zebra import failed")).await?;
    assert_eq!(status_counts(&app, &user, &url).await["unresolved"], 1);

    app.travel(31.seconds());
    assert_eq!(status_counts(&app, &user, &url).await["unresolved"], 2);

    app.post(format!("/projects/{}/issues/bulk", project.id))
        .acting_as(&user)
        .json(json!({ "ids": [issue], "status": "resolved" }))
        .await
        .assert_redirect();

    let counts = status_counts(&app, &user, &url).await;
    assert_eq!(counts["unresolved"], 1);
    assert_eq!(counts["resolved"], 1);

    Ok(())
}

#[laravel::test]
async fn the_same_tags_in_another_form_or_order_share_one_total(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let (event, _) = create_event(issue, fixture("laravel-queue-job")).await?;
    add_tag(event, "a", "1").await?;
    add_tag(event, "b", "2").await?;

    assert_eq!(total(&app, &user, &list(project.id, "tag[]=a:1&tag[]=b:2")).await, 1);
    db::table("event_tags").delete().await?;
    db::table("issue_terms").delete().await?;
    assert_eq!(total(&app, &user, &list(project.id, "tag[1]=b:2&tag[0]=a:1")).await, 1);
    assert_eq!(total(&app, &user, &list(project.id, "tag=a:1")).await, 0);

    Ok(())
}

#[laravel::test]
async fn a_state_change_counts_the_total_again(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    let other = app::actions::create_project::create_project(&organization, "Other", None).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    create_issue(other.id, NewIssue::default()).await?;
    create_issue(other.id, NewIssue::default()).await?;

    assert_eq!(total(&app, &user, &list(project.id, "")).await, 1);
    assert_eq!(total(&app, &user, &list(other.id, "")).await, 2);

    app.post(format!("/projects/{}/issues/bulk", project.id))
        .acting_as(&user)
        .json(json!({ "ids": [issue], "status": "resolved" }))
        .await
        .assert_redirect();

    assert_eq!(total(&app, &user, &list(project.id, "")).await, 0);
    assert_eq!(total(&app, &user, &list(other.id, "")).await, 2);

    Ok(())
}

#[laravel::test]
async fn the_fresh_count_after_as_of(app: Application) -> laravel::Result<()> {
    app.travel_to(NOW.parse::<Timestamp>()?);
    let (user, _, project) = workspace(Role::Owner).await?;
    create_issue(
        project.id,
        NewIssue {
            last_seen: Some(at("2026-12-13 09:00:00")),
            ..NewIssue::default()
        },
    )
    .await?;

    app.get(list(project.id, ""))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("as_of", AS_OF)
        .missing("fresh");

    let since = format!("since={AS_OF}");
    assert_eq!(fresh(&app, &user, &list(project.id, &since)).await, 0);

    // An event in the same second as the page load counts.
    create_issue(
        project.id,
        NewIssue {
            last_seen: Some(at("2026-12-13 10:00:00")),
            ..NewIssue::default()
        },
    )
    .await?;
    assert_eq!(fresh(&app, &user, &list(project.id, &since)).await, 1);
    // An issue last seen at `since` does not count.
    assert_eq!(fresh(&app, &user, &list(project.id, &format!("since={NOW}"))).await, 0);

    for bad in [
        "",
        "since=",
        "since=yesterday",
        "since[]=2026-12-13T09:00:00Z",
        "since=2026-12-13T09:00:00",
        "since=2026-13-45T09:00:00Z",
    ] {
        assert_eq!(fresh(&app, &user, &list(project.id, bad)).await, 0, "{bad}");
    }

    // A week back is clamped to 24 hours back.
    create_issue(
        project.id,
        NewIssue {
            last_seen: Some(at("2026-12-11 10:00:00")),
            ..NewIssue::default()
        },
    )
    .await?;
    assert_eq!(
        fresh(&app, &user, &list(project.id, "since=2026-12-06T10:00:00Z")).await,
        2
    );

    Ok(())
}

#[laravel::test]
async fn the_fresh_count_stops_at_101_and_reads_the_filters(app: Application) -> laravel::Result<()> {
    app.travel_to(NOW.parse::<Timestamp>()?);
    let (user, _, project) = workspace(Role::Owner).await?;
    let since = "since=2026-12-13T09:00:00Z";

    for _ in 0..101 {
        create_issue(project.id, NewIssue::default()).await?;
    }

    assert_eq!(fresh(&app, &user, &list(project.id, since)).await, 101);
    create_issue(project.id, NewIssue::default()).await?;
    assert_eq!(fresh(&app, &user, &list(project.id, since)).await, 101);

    create_issue(
        project.id,
        NewIssue {
            status: "muted",
            level: "warning",
            ..NewIssue::titled("Checkout failed")
        },
    )
    .await?;
    assert_eq!(
        fresh(&app, &user, &list(project.id, &format!("{since}&status=muted"))).await,
        1
    );
    assert_eq!(
        fresh(
            &app,
            &user,
            &list(project.id, &format!("{since}&status=muted&query=import"))
        )
        .await,
        0
    );
    assert_eq!(
        fresh(
            &app,
            &user,
            &list(project.id, &format!("{since}&level=warning&status=all"))
        )
        .await,
        1
    );

    Ok(())
}

#[laravel::test]
async fn the_fresh_reload_allows_60_requests_a_minute_for_each_user(app: Application) -> laravel::Result<()> {
    // The clock stands still, so the bucket does not refill during a slow run.
    app.travel_to(NOW.parse::<Timestamp>()?);
    let (user, organization, project) = workspace(Role::Owner).await?;
    let url = list(project.id, &format!("since={AS_OF}"));
    let page = app.get(&url).acting_as(&user).await.assert_inertia();
    let version = page.page().version.clone();
    let partial = |data: &'static str| {
        app.get(&url)
            .acting_as(&user)
            .header("x-inertia", "true")
            .header("x-inertia-version", version.clone())
            .header("x-inertia-partial-component", "issues/Index")
            .header("x-inertia-partial-data", data)
    };

    // A reload of another prop is not counted.
    for _ in 0..61 {
        partial("issues").await.assert_ok();
    }

    for _ in 0..60 {
        partial("fresh").await.assert_ok();
    }

    partial("fresh")
        .await
        .assert_too_many_requests()
        .assert_header("x-ratelimit-limit", "60");

    // The list itself and another user are not blocked.
    app.get(&url).acting_as(&user).await.assert_ok();
    let other = member_of(&organization, Role::Member).await?;
    assert_eq!(fresh(&app, &other, &url).await, 0);

    Ok(())
}

#[laravel::test]
async fn a_user_of_another_organization_gets_404(app: Application) -> laravel::Result<()> {
    let (_, _, project) = workspace(Role::Owner).await?;
    let (stranger, _, _) = workspace(Role::Owner).await?;

    app.get(list(project.id, ""))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.get("/projects/abc/issues")
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.get(list(project.id, "")).await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn an_unverified_user_must_verify_the_email_first(app: Application) -> laravel::Result<()> {
    let (_, organization, project) = workspace(Role::Owner).await?;
    let user = User::factory().unverified().create().await?;
    laravel::model::create!(app::models::OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role: Role::Owner,
    })
    .await?;

    app.get(list(project.id, ""))
        .acting_as(&user)
        .await
        .assert_redirect_to("/email/verify");

    Ok(())
}

#[laravel::test]
async fn find_issue_hides_the_issues_that_the_user_cannot_see(app: Application) -> laravel::Result<()> {
    use app::services::project_access;

    let (user, _, project) = workspace(Role::Member).await?;
    let (_, _, other_project) = workspace(Role::Owner).await?;
    let mine = create_issue(project.id, NewIssue::default()).await?;
    let theirs = create_issue(other_project.id, NewIssue::default()).await?;

    let found = project_access::find_issue(&user, mine)
        .await?
        .expect("the issue of the user");
    assert_eq!((found.0.id, found.1.id, found.2), (mine, project.id, Role::Member));
    assert!(project_access::find_issue(&user, theirs).await?.is_none());
    assert!(
        project_access::find_issue(&user, IssueId::new(i64::MAX))
            .await?
            .is_none()
    );

    db::table("projects")
        .filter(db::col("id").eq(project.id))
        .update(db::values! { deleted_at: app::support::utc::civil(laravel::now().timestamp()) })
        .await?;
    assert!(project_access::find_issue(&user, mine).await?.is_none());
    let _ = app;

    Ok(())
}

#[laravel::test]
async fn each_row_has_the_short_id(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    app.get(list(project.id, ""))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("issues.data.0.short_id", format!("MOTH-{issue}"));

    Ok(())
}

#[laravel::test]
async fn a_search_for_the_short_id_opens_the_issue(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    create_issue(project.id, NewIssue::titled("Other")).await?;
    // The list shows the unresolved issues, but the short id opens a resolved issue too.
    let issue = create_issue(
        project.id,
        NewIssue {
            status: "resolved",
            ..NewIssue::default()
        },
    )
    .await?;
    let page = format!("/projects/{}/issues/{issue}", project.id);

    for query in [
        format!("MOTH-{issue}"),
        format!("moth-{issue}"),
        format!("%20MOTH-{issue}%20"),
    ] {
        app.get(list(project.id, &format!("query={query}")))
            .acting_as(&user)
            .await
            .assert_redirect_to(&page);
    }

    // A reload of the rows does not leave the list. It shows the issue as a row.
    let list_page = app
        .get(list(project.id, "status=all"))
        .acting_as(&user)
        .await
        .assert_inertia();
    let version = list_page.page().version.clone();
    let partial = app
        .get(list(project.id, &format!("status=all&query=MOTH-{issue}")))
        .acting_as(&user)
        .header("x-inertia", "true")
        .header("x-inertia-version", version)
        .header("x-inertia-partial-component", "issues/Index")
        .header("x-inertia-partial-data", "issues")
        .await
        .assert_ok()
        .json();
    let ids: Vec<i64> = partial["props"]["issues"]["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, [issue.get()]);

    Ok(())
}

#[laravel::test]
async fn a_search_for_the_short_id_of_another_project_shows_no_result(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    create_issue(project.id, NewIssue::default()).await?;
    let other = app::actions::create_project::create_project(&organization, "Other", None).await?;
    let foreign = create_issue(other.id, NewIssue::default()).await?;

    for query in [
        format!("query=MOTH-{foreign}"),
        format!("status=all&query=MOTH-{foreign}"),
    ] {
        app.get(list(project.id, &query))
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_inertia()
            .has_count("issues.data", 0);
    }

    // A short id with another prefix is text.
    app.get(list(project.id, "query=SHOP-1"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("issues.data", 0);

    Ok(())
}

async fn lose(project_id: ProjectId, hour: &str, reason: &str, count: i64) -> laravel::Result<()> {
    db::table("project_event_losses")
        .insert(db::values! {
            project_id: project_id,
            hour: hour.parse::<laravel::time::civil::DateTime>().unwrap(),
            reason: reason,
            count: count,
            last_at: hour.parse::<laravel::time::civil::DateTime>().unwrap() + 90.seconds(),
        })
        .await?;

    Ok(())
}

/// The notice has the losses of the last 24 hours, one count for each reason, and nothing of another
/// project.
#[laravel::test]
async fn the_list_shows_the_events_that_the_server_lost_lately(app: Application) -> laravel::Result<()> {
    let (owner, _, project) = workspace(Role::Owner).await?;
    let other = other_project().await?;
    app.travel_to(NOW.parse::<Timestamp>().unwrap());

    app.get(list(project.id, ""))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("losses", json!([]))
        .equals("can.manage", true);

    lose(project.id, "2026-12-13 09:00:00", "invalid", 3).await?;
    lose(project.id, "2026-12-13 09:00:00", "project_limit", 40).await?;
    lose(project.id, "2026-12-12 11:00:00", "project_limit", 2).await?;
    lose(project.id, "2026-12-12 09:00:00", "project_limit", 1000).await?;
    lose(other.id, "2026-12-13 09:00:00", "key_limit", 9).await?;

    app.get(list(project.id, ""))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals(
            "losses",
            json!([
                { "reason": "project_limit", "count": 42, "last_at": "2026-12-13T09:01:30Z", "fix": "Fix the errors that repeat, or increase the limit." },
                { "reason": "invalid", "count": 3, "last_at": "2026-12-13T09:01:30Z", "fix": "Update the SDK of the app." },
            ]),
        );

    Ok(())
}
