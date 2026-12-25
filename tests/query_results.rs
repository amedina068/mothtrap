//! The results of the event queries with equal receive times and with late events. The spool can
//! give the database an event after newer events, so the order of the ids is not the order of the
//! receive times.

mod support;

use app::models::{Issue, IssueId, ProjectId, Role};
use app::queries::{issue_detail, keyset_pages};
use laravel::db::{self, Values};
use laravel::str::Uuid;
use laravel::testing::prelude::*;
use laravel::time::civil;
use support::*;

/// An event of the issue with this receive time. Returns the event id.
async fn event_at(project_id: ProjectId, issue_id: IssueId, received_at: civil::DateTime) -> laravel::Result<String> {
    let event_id: Uuid = laravel::str::uuid();
    let row = Values::new()
        .set("project_id", project_id)
        .set("issue_id", issue_id)
        .set("event_id", event_id)
        .set("received_at", received_at)
        .set("level", "error")
        .set("payload", Vec::<u8>::new())
        .set("payload_size", 0);
    db::table("events").insert(vec![row]).await?;

    Ok(event_id.to_string())
}

/// Seven events in the order of their ids: three of one second, two later ones, and two late
/// events with an old time. Returns the ids in the order of the receive time, then of the id.
async fn events_out_of_order(project_id: ProjectId, issue_id: IssueId) -> laravel::Result<Vec<String>> {
    let times = [
        "2026-12-10 10:00:00",
        "2026-12-10 10:00:00",
        "2026-12-10 10:00:00",
        "2026-12-10 12:00:00",
        "2026-12-10 13:00:00",
        "2026-12-10 09:00:00",
        "2026-12-10 10:00:00",
    ];
    let mut events = Vec::new();

    for time in times {
        events.push((time, event_at(project_id, issue_id, at(time)).await?));
    }

    // A stable sort, so two events of one second stay in the order of their ids.
    events.sort_by_key(|(time, _)| *time);

    Ok(events.into_iter().map(|(_, id)| id).collect())
}

async fn setup() -> laravel::Result<(ProjectId, Issue)> {
    let (_, _, project) = workspace(Role::Owner).await?;
    let issue_id = create_issue(project.id, NewIssue::default()).await?;
    let issue = Issue::find(issue_id).await?.expect("the issue");

    Ok((project.id, issue))
}

#[laravel::test]
async fn the_navigation_follows_the_receive_time(_app: Application) -> laravel::Result<()> {
    let (project_id, issue) = setup().await?;
    let ids = events_out_of_order(project_id, issue.id).await?;

    for (position, id) in ids.iter().enumerate() {
        let event = issue_detail::selected_event(&issue, id).await?;
        let navigation = issue_detail::for_issue(&issue, Some(event)).await?["navigation"].clone();

        assert_eq!(
            navigation["older"].as_str(),
            position.checked_sub(1).map(|older| ids[older].as_str()),
            "older of {position}"
        );
        assert_eq!(
            navigation["newer"].as_str(),
            ids.get(position + 1).map(String::as_str),
            "newer of {position}"
        );
        assert_eq!(navigation["oldest"].as_str(), Some(ids[0].as_str()));
        assert_eq!(navigation["latest"].as_str(), Some(ids[ids.len() - 1].as_str()));
    }

    Ok(())
}

#[laravel::test]
async fn the_event_pages_have_each_event_one_time_in_order(_app: Application) -> laravel::Result<()> {
    let (project_id, issue) = setup().await?;
    let mut ids = events_out_of_order(project_id, issue.id).await?;
    ids.reverse();

    let mut forward = Vec::new();
    let mut pages = Vec::new();
    let mut cursor: Option<String> = None;

    loop {
        let page = keyset_pages::issue_events(issue.id, None, None, 2, cursor.as_deref())
            .await?
            .expect("a cursor of this app");
        forward.extend(page.items.iter().map(|event| event.event_id.to_string()));
        pages.push(page.prev_cursor.clone());

        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }

    assert_eq!(forward, ids);

    // The previous page of the last page is the page before it.
    let previous = pages.last().cloned().flatten().expect("a previous page");
    let page = keyset_pages::issue_events(issue.id, None, None, 2, Some(&previous))
        .await?
        .expect("a cursor of this app");
    let got: Vec<String> = page.items.iter().map(|event| event.event_id.to_string()).collect();

    assert_eq!(got, ids[4..6]);

    Ok(())
}

/// The tag summary reads the newest events by receive time. An event that came last with an old
/// time is not one of them.
#[laravel::test]
async fn the_tag_summary_reads_the_newest_events_by_receive_time(_app: Application) -> laravel::Result<()> {
    let (project_id, issue) = setup().await?;
    let sample = issue_detail::TAG_SAMPLE_EVENTS;
    let now = at("2026-12-10 10:00:00");

    for chunk in (0..sample).collect::<Vec<_>>().chunks(500) {
        let rows: Vec<Values> = chunk
            .iter()
            .map(|_| {
                Values::new()
                    .set("project_id", project_id)
                    .set("issue_id", issue.id)
                    .set("event_id", laravel::str::uuid())
                    .set("received_at", now)
                    .set("environment", "production")
                    .set("level", "error")
                    .set("payload", Vec::<u8>::new())
                    .set("payload_size", 0)
            })
            .collect();
        db::table("events").insert(rows).await?;
    }

    let late = event_at(project_id, issue.id, at("2026-12-01 10:00:00")).await?;
    let late: i64 = db::table("events")
        .filter(db::col("event_id").eq(late.parse::<Uuid>().expect("a uuid")))
        .value("id")
        .await?
        .expect("the late event");
    add_tag(late, "late", "yes").await?;
    let newest: i64 = db::table("events")
        .filter(db::col("received_at").eq(now))
        .order_by(db::col("id").asc())
        .value("id")
        .await?
        .expect("an event");
    add_tag(newest, "browser", "Firefox").await?;

    let tags = issue_detail::for_issue(&issue, None).await?["tags"].clone();
    let total = |key: &str| {
        tags.as_array()
            .expect("the tags")
            .iter()
            .find(|tag| tag["key"] == key)
            .map(|tag| tag["total"].as_i64().expect("a total"))
    };

    assert_eq!(total("late"), None);
    assert_eq!(total("browser"), Some(1));
    // No event has an environment tag, so the counts come from the event column.
    assert_eq!(total("environment"), Some(sample));

    Ok(())
}
