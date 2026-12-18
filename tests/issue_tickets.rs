//! The GitHub issue tickets of slice G7 (`.council/github-integration/PLAN.md`, sections 8 and 10):
//! the ticket draft, create, link and unlink, the activity, the `tickets` field and the access
//! rules. Each GitHub call goes to the fake client.

mod github_support;
mod support;

use app::integrations::github::http::FakeAnswer;
use app::models::{IssueId, IssueTicket, Project, Role, User};
use app::services::api_tokens;
use github_support::*;
use laravel::http::Method;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;
use support::*;

fn public_app() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "https://errors.example.com")
        .create()
}

fn issue_url(project: &Project, issue: IssueId) -> String {
    format!("/projects/{}/issues/{issue}", project.id)
}

fn tickets_url(project: &Project, issue: IssueId) -> String {
    format!("{}/tickets", issue_url(project, issue))
}

/// A project linked to `acme/shop` through an active installation of its organization.
async fn linked_project(role: Role) -> laravel::Result<(User, app::models::Organization, Project)> {
    let (user, organization, project) = workspace(role).await?;
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    linked_repository(&project, Some(&installation)).await?;

    Ok((user, organization, project))
}

fn created_answer(number: i64) -> FakeAnswer {
    FakeAnswer::json(
        201,
        &json!({
            "id": 1_000 + number,
            "number": number,
            "title": "RuntimeException: Card declined",
            "html_url": format!("https://github.com/acme/shop/issues/{number}"),
        }),
    )
}

fn ticket_form() -> Value {
    json!({ "provider": "github", "title": "RuntimeException: Card declined", "body": "The body." })
}

/// The `ticketProviders` prop of the issue page, after the deferred group loads.
async fn providers(app: &Application, user: &User, project: &Project, issue: IssueId) -> Value {
    let page = app
        .get(issue_url(project, issue))
        .acting_as(user)
        .await
        .assert_ok()
        .assert_inertia();
    page.missing("ticketProviders")
        .deferred("tickets", &["ticketProviders"]);

    page.load_deferred_groups(&["tickets"])
        .await
        .prop("ticketProviders")
        .cloned()
        .expect("the providers prop")
}

#[laravel::test(app = public_app)]
async fn the_draft_has_the_link_the_short_id_and_the_app_frames_only(app: Application) -> laravel::Result<()> {
    let (member, _, project) = linked_project(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::titled("RuntimeException: Card declined")).await?;
    let mut payload = fixture("rustybar-laravel-request");
    payload["exception"]["values"][0]["stacktrace"]["frames"][2]["vars"] = json!({ "card": "4242-SECRET-VAR" });
    payload["breadcrumbs"] = json!([{ "message": "SECRET-BREADCRUMB", "category": "log" }]);
    create_event(issue, payload).await?;

    let providers = providers(&app, &member, &project, issue).await;
    let body = providers["draft"]["body"].as_str().expect("a draft body").to_owned();

    assert_eq!(providers["draft"]["title"], json!("RuntimeException: Card declined"));
    assert!(
        body.starts_with(&format!(
            "Mothtrap issue [MOTH-{issue}](https://errors.example.com/projects/{}/issues/{issue})\n",
            project.id
        )),
        "{body}"
    );
    assert!(body.contains("**Error:** `RuntimeException: Card declined`"), "{body}");
    assert!(
        body.contains("**Where:** `App\\Services\\InvoiceMailer::send`"),
        "{body}"
    );
    assert!(body.contains("**Events:** 1"), "{body}");
    assert!(body.contains("**Release:** `2026.12.1`"), "{body}");
    assert!(
        body.contains(
            "App frames (newest first):\n\n```\napp/Services/Payments.php:44  App\\Services\\Payments::charge\n\
             app/Http/Controllers/CheckoutController.php:30  App\\Http\\Controllers\\CheckoutController::store\n```"
        ),
        "{body}"
    );

    for private in [
        "vendor/laravel",
        "ana@example.com",
        "203.0.113.24",
        "Mozilla",
        "X-Request-Id",
        "shop.example.com",
        "4242-SECRET-VAR",
        "SECRET-BREADCRUMB",
        "step=pay",
    ] {
        assert!(!body.contains(private), "the draft holds {private}: {body}");
    }

    assert_eq!(
        providers["providers"],
        json!([{
            "provider": "github",
            "label": "GitHub issue",
            "target": "acme/shop",
            "available": true,
            "reason": null,
        }])
    );

    Ok(())
}

#[laravel::test]
async fn an_error_text_goes_into_a_code_span_with_no_backtick(app: Application) -> laravel::Result<()> {
    let (member, _, project) = linked_project(Role::Member).await?;
    let issue = create_issue(
        project.id,
        NewIssue {
            culprit: Some("Hook `@octocat` #12".to_owned()),
            ..NewIssue::titled("Exception: `@octocat` broke #12")
        },
    )
    .await?;

    let providers = providers(&app, &member, &project, issue).await;
    let body = providers["draft"]["body"].as_str().expect("a draft body");

    assert!(body.contains("**Error:** `Exception:  @octocat  broke #12`"), "{body}");
    assert!(body.contains("**Where:** `Hook  @octocat  #12`"), "{body}");

    for line in body
        .lines()
        .filter(|line| line.contains("@octocat") || line.contains("#12"))
    {
        let (_, span) = line.split_once(":** `").expect("a code span");
        let inner = span.strip_suffix('`').expect("the span closes at the end of the line");
        assert!(!inner.contains('`'), "{line}");
    }

    Ok(())
}

#[laravel::test]
async fn a_create_saves_the_ticket_and_the_activity(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (member, _, project) = linked_project(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    http.on("POST", &token_path(), token_answer("ghs_tickets")).on(
        "POST",
        "/repos/acme/shop/issues",
        created_answer(57),
    );

    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .header("x-inertia", "true")
        .json(ticket_form())
        .await
        .assert_redirect();

    let sent = http.sent_to("/repos/acme/shop/issues");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].json(),
        json!({ "title": "RuntimeException: Card declined", "body": "The body." })
    );
    assert_eq!(sent[0].header("authorization"), Some("Bearer ghs_tickets"));
    assert_eq!(
        http.sent_to(&token_path())[0].json(),
        json!({ "permissions": { "issues": "write" }, "repository_ids": [REPOSITORY_ID] })
    );

    let ticket = IssueTicket::query().first().await?.expect("the ticket is saved");
    assert_eq!(ticket.issue_id, issue);
    assert_eq!(ticket.project_id, project.id);
    assert_eq!(ticket.provider, "github");
    assert_eq!(ticket.external_key, "acme/shop#57");
    assert_eq!(ticket.url, "https://github.com/acme/shop/issues/57");
    assert_eq!(ticket.created_by_user_id, Some(member.id));
    assert!(!ticket.linked);

    let page = app
        .get(issue_url(&project, issue))
        .acting_as(&member)
        .await
        .assert_inertia();
    page.equals("tickets.0.external_key", "acme/shop#57")
        .equals("tickets.0.url", "https://github.com/acme/shop/issues/57")
        .equals("tickets.0.provider", "github")
        .equals("tickets.0.linked", false)
        .equals("activity.0.type", "ticket_created")
        .equals("activity.0.data.external_key", "acme/shop#57")
        .equals("activity.0.data.url", "https://github.com/acme/shop/issues/57");
    assert_eq!(activity_types(issue).await?, ["ticket_created"]);

    Ok(())
}

#[laravel::test]
async fn a_github_refusal_or_a_timeout_saves_nothing(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (member, _, project) = linked_project(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    http.on("POST", &token_path(), token_answer("ghs_tickets"))
        .on(
            "POST",
            "/repos/acme/shop/issues",
            FakeAnswer::json(403, &json!({ "message": "Resource not accessible by integration" })),
        )
        .on("POST", "/repos/acme/shop/issues", FakeAnswer::ConnectionError);

    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .json(ticket_form())
        .await
        .assert_invalid_messages(&[(
            "provider",
            "GitHub refused the request (403). Ask the instance owner to accept the Issues permission.",
        )]);
    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .json(ticket_form())
        .await
        .assert_invalid_messages(&[("provider", "GitHub did not answer in 10 seconds.")]);

    assert_eq!(IssueTicket::query().count().await?, 0);
    assert_eq!(activity_types(issue).await?, Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn a_create_with_no_access_to_the_repository_calls_nothing(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (admin, organization, project) = linked_project(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let mut link = app::models::ProjectRepository::query().first().await?.unwrap();
    update!(link {
        access_lost_at: Some(laravel::now().timestamp())
    })
    .await?;

    let providers = providers(&app, &member, &project, issue).await;
    assert_eq!(
        providers["providers"],
        json!([{
            "provider": "github",
            "label": "GitHub issue",
            "target": "acme/shop",
            "available": false,
            "reason": "The GitHub App cannot write issues in `acme/shop`.",
        }])
    );

    app.post(tickets_url(&project, issue))
        .acting_as(&admin)
        .json(ticket_form())
        .await
        .assert_invalid_messages(&[("provider", "The GitHub App cannot write issues in `acme/shop`.")]);
    assert!(http.sent().is_empty());
    assert_eq!(IssueTicket::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn with_no_provider_only_an_admin_sees_the_connect_item(app: Application) -> laravel::Result<()> {
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    let for_member = providers(&app, &member, &project, issue).await;
    assert_eq!(for_member["providers"], json!([]));
    assert_eq!(for_member["can_connect"], json!(false));

    let for_admin = providers(&app, &admin, &project, issue).await;
    assert_eq!(for_admin["providers"], json!([]));
    assert_eq!(for_admin["can_connect"], json!(true));

    Ok(())
}

#[laravel::test]
async fn a_link_saves_a_github_issue_url_and_refuses_other_hosts(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (member, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let link_url = format!("{}/link", tickets_url(&project, issue));

    app.post(&link_url)
        .acting_as(&member)
        .header("x-inertia", "true")
        .json(json!({ "url": "https://github.com/acme/shop/issues/57" }))
        .await
        .assert_redirect();

    let ticket = IssueTicket::query().first().await?.expect("the ticket is saved");
    assert_eq!(ticket.external_key, "acme/shop#57");
    assert_eq!(ticket.url, "https://github.com/acme/shop/issues/57");
    assert!(ticket.linked);
    assert_eq!(activity_types(issue).await?, ["ticket_linked"]);
    assert!(http.sent().is_empty(), "a link calls no API");

    for url in [
        "https://gitlab.com/acme/shop/issues/57",
        "https://github.com.evil.example/acme/shop/issues/57",
        "http://github.com/acme/shop/issues/58",
        "https://github.com/acme/shop/pull/59",
        "https://github.com/acme/shop/issues/abc",
        "https://user@github.com/acme/shop/issues/60",
        "javascript:alert(1)",
    ] {
        app.post(&link_url)
            .acting_as(&member)
            .json(json!({ "url": url }))
            .await
            .assert_invalid(&["url"]);
    }

    // The same ticket again, with another case and a fragment.
    app.post(&link_url)
        .acting_as(&member)
        .json(json!({ "url": "https://github.com/ACME/Shop/issues/57#issuecomment-1" }))
        .await
        .assert_invalid_messages(&[("url", "This ticket is already linked to the issue.")]);
    assert_eq!(IssueTicket::query().count().await?, 1);

    // A GitHub Enterprise host is allowed after the instance owner made an app on it.
    github_app_on("https://git.example.com", "https://git.example.com/api/v3").await?;
    app.post(&link_url)
        .acting_as(&member)
        .header("x-inertia", "true")
        .json(json!({ "url": "https://git.example.com/acme/shop/issues/3" }))
        .await
        .assert_redirect();
    assert_eq!(IssueTicket::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn an_unlink_removes_the_row_and_calls_no_api(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (member, _, project) = linked_project(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let other_issue = create_issue(project.id, NewIssue::titled("Other")).await?;
    let ticket = ticket_of(&project, issue).await?;

    app.delete(format!("{}/{}", tickets_url(&project, other_issue), ticket.id))
        .acting_as(&member)
        .await
        .assert_not_found();

    app.delete(format!("{}/{}", tickets_url(&project, issue), ticket.id))
        .acting_as(&member)
        .header("x-inertia", "true")
        .await
        .assert_redirect();

    assert_eq!(IssueTicket::query().count().await?, 0);
    assert_eq!(activity_types(issue).await?, ["ticket_unlinked"]);
    assert!(http.sent().is_empty(), "an unlink calls no API");

    Ok(())
}

#[laravel::test]
async fn the_eleventh_create_of_a_user_in_one_minute_gets_429(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (member, _, project) = linked_project(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    http.on("POST", &token_path(), token_answer("ghs_tickets"));
    for number in 1..=10 {
        http.on("POST", "/repos/acme/shop/issues", created_answer(number));
    }

    for _ in 0..10 {
        app.post(tickets_url(&project, issue))
            .acting_as(&member)
            .header("x-inertia", "true")
            .json(ticket_form())
            .await
            .assert_redirect();
    }

    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .json(ticket_form())
        .await
        .assert_status(429);
    assert_eq!(IssueTicket::query().count().await?, 10);
    assert_eq!(http.sent_to("/repos/acme/shop/issues").len(), 10);

    Ok(())
}

#[laravel::test]
async fn each_ticket_route_answers_404_to_another_organization_and_419_with_no_csrf_token(
    app: Application,
) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (member, _, project) = linked_project(Role::Member).await?;
    let (outsider, _, _) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let ticket = ticket_of(&project, issue).await?;
    let base = tickets_url(&project, issue);
    let routes = [
        (Method::POST, base.clone(), ticket_form()),
        (
            Method::POST,
            format!("{base}/link"),
            json!({ "url": "https://github.com/acme/shop/issues/9" }),
        ),
        (Method::DELETE, format!("{base}/{}", ticket.id), json!({})),
    ];

    for (method, url, body) in &routes {
        app.request(method.clone(), url)
            .acting_as(&outsider)
            .json(body.clone())
            .await
            .assert_not_found();
        app.request(method.clone(), url)
            .acting_as(&member)
            .header("sec-fetch-site", "cross-site")
            .json(body.clone())
            .await
            .assert_status(419);
    }

    assert!(http.sent().is_empty());
    assert_eq!(IssueTicket::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_rest_api_shows_the_tickets_of_an_issue(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    ticket_of(&project, issue).await?;
    let token = api_tokens::create_token(&user, "reader", &["issues:read".to_owned()], None)
        .await?
        .expect("a valid token request")
        .plain_text;

    let json = app
        .get(format!("/api/v1/issues/{issue}"))
        .token(&token)
        .await
        .assert_ok()
        .json();
    let ticket = &json["data"]["tickets"][0];
    assert_eq!(ticket["provider"], json!("github"));
    assert_eq!(ticket["external_key"], json!("acme/shop#57"));
    assert_eq!(ticket["url"], json!("https://github.com/acme/shop/issues/57"));
    assert_eq!(ticket["linked"], json!(true));
    assert!(ticket.get("created_by_user_id").is_none());

    Ok(())
}

/// A linked ticket `acme/shop#57` of the issue.
async fn ticket_of(project: &Project, issue: IssueId) -> laravel::Result<IssueTicket> {
    create!(IssueTicket {
        issue_id: issue,
        project_id: project.id,
        provider: "github",
        external_id: "github.com/acme/shop#57",
        external_key: "acme/shop#57",
        url: "https://github.com/acme/shop/issues/57",
        title: "acme/shop#57",
        linked: true,
    })
    .await
}
