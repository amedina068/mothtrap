//! The Linear tickets of slice G8 (`.council/github-integration/PLAN.md`, sections 8 and 10): the
//! Linear key on the Integrations page, the team, create with the link back, link by URL and the
//! error texts. Each Linear call goes to the fake client.

mod support;

use std::sync::Arc;

use app::integrations::tracker_http::{FakeAnswer, TrackerHttp};
use app::models::{
    IssueId, IssueTicket, LinearConfig, LinearSettings, OrganizationIntegration, Project, Role, TicketProvider, User,
};
use laravel::db::{self, Json, col};
use laravel::http::Method;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::*;

/// The key of the tests. Its last 4 characters are `wxyz`.
const KEY: &str = "lin_api_test_0123456789abcdefwxyz";

fn public_app() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "https://errors.example.com")
        .create()
}

fn fake_linear(app: &Application) -> Arc<TrackerHttp> {
    app.swap(TrackerHttp::fake())
}

fn issue_url(project: &Project, issue: IssueId) -> String {
    format!("/projects/{}/issues/{issue}", project.id)
}

fn tickets_url(project: &Project, issue: IssueId) -> String {
    format!("{}/tickets", issue_url(project, issue))
}

fn viewer_answer() -> FakeAnswer {
    FakeAnswer::json(
        200,
        &json!({ "data": {
            "viewer": { "id": "user-1", "name": "Ana Ruiz" },
            "organization": { "name": "Acme Inc", "urlKey": "acme" },
            "teams": { "nodes": [
                { "id": "team-ops", "key": "OPS", "name": "Operations" },
                { "id": "team-eng", "key": "ENG", "name": "Engineering" },
            ] },
        } }),
    )
}

fn auth_error(status: u16) -> FakeAnswer {
    FakeAnswer::json(
        status,
        &json!({ "errors": [{
            "message": "Authentication required, not authenticated",
            "extensions": { "type": "authentication error", "code": "AUTHENTICATION_ERROR" },
        }] }),
    )
}

fn created_answer() -> FakeAnswer {
    FakeAnswer::json(
        200,
        &json!({ "data": { "issueCreate": { "success": true, "issue": {
            "id": "issue-uuid-42",
            "identifier": "ENG-42",
            "url": "https://linear.app/acme/issue/ENG-42/runtimeexception-card-declined",
        } } } }),
    )
}

fn attachment_answer() -> FakeAnswer {
    FakeAnswer::json(200, &json!({ "data": { "attachmentLinkURL": { "success": true } } }))
}

fn ticket_form() -> Value {
    json!({ "provider": "linear", "title": "RuntimeException: Card declined", "body": "The body." })
}

/// A Linear connection of the organization, with the team ENG as the default team.
async fn connected(organization: &app::models::Organization) -> laravel::Result<OrganizationIntegration> {
    create!(OrganizationIntegration {
        organization_id: organization.id,
        provider: "linear",
        config: OrganizationIntegration::encrypt_config(&LinearConfig {
            api_key: KEY.to_owned()
        })?,
        display_name: "Acme Inc",
        settings: Json(json!({
            "url_key": "acme",
            "viewer_name": "Ana Ruiz",
            "key_last4": "wxyz",
            "default_team_id": "team-eng",
            "teams": [
                { "id": "team-eng", "key": "ENG", "name": "Engineering" },
                { "id": "team-ops", "key": "OPS", "name": "Operations" },
            ],
        })),
    })
    .await
}

async fn raw_config() -> laravel::Result<String> {
    Ok(db::table("organization_integrations")
        .value("config")
        .await?
        .expect("a row"))
}

/// The `ticketProviders` prop of the issue page, after the deferred group loads.
async fn providers(app: &Application, user: &User, project: &Project, issue: IssueId) -> Value {
    app.get(issue_url(project, issue))
        .acting_as(user)
        .await
        .assert_ok()
        .assert_inertia()
        .load_deferred_groups(&["tickets"])
        .await
        .prop("ticketProviders")
        .cloned()
        .expect("the providers prop")
}

#[laravel::test]
async fn an_admin_saves_a_key_that_linear_accepts(app: Application) -> laravel::Result<()> {
    let http = fake_linear(&app);
    let (admin, organization, _) = workspace(Role::Admin).await?;
    http.on("Viewer", viewer_answer());

    app.post("/integrations/linear")
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "api_key": format!("  {KEY}  ") }))
        .await
        .assert_redirect();

    let sent = http.sent_to("Viewer");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].url.as_str(), "https://api.linear.app/graphql");
    assert_eq!(sent[0].header("authorization"), Some(KEY));

    let row = OrganizationIntegration::for_provider(organization.id, TicketProvider::Linear)
        .await?
        .expect("the connection is saved");
    assert_eq!(row.display_name, "Acme Inc");
    assert_eq!(row.created_by_user_id, Some(admin.id));
    assert_eq!(row.read_config::<LinearConfig>().expect("a readable key").api_key, KEY);
    let settings = row.read_settings::<LinearSettings>();
    assert_eq!(settings.default_team_id.as_deref(), Some("team-eng"));
    assert_eq!(settings.url_key, "acme");
    assert_eq!(settings.teams.len(), 2);
    assert_eq!(settings.teams[0].key, "ENG", "the teams are sorted by name");

    let raw = raw_config().await?;
    assert!(!raw.contains(KEY), "the raw column holds the key");
    assert!(!raw.contains("lin_api"), "the raw column holds the key");

    let page = app
        .get("/integrations")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("linear.workspace", "Acme Inc")
        .equals("linear.key_last4", "wxyz")
        .equals("linear.viewer_name", "Ana Ruiz")
        .equals("linear.default_team_id", "team-eng")
        .equals("linear.last_error", Value::Null)
        .equals(
            "linear.teams.0",
            json!({ "id": "team-eng", "key": "ENG", "name": "Engineering" }),
        );
    let props = serde_json::to_string(&page.page().props)?;
    assert!(!props.contains(KEY), "a prop holds the key");
    assert!(!props.contains("lin_api"), "a prop holds the key");

    Ok(())
}

#[laravel::test]
async fn a_key_that_linear_refuses_saves_nothing(app: Application) -> laravel::Result<()> {
    let http = fake_linear(&app);
    let (admin, organization, _) = workspace(Role::Owner).await?;
    http.on("Viewer", auth_error(400))
        .on("Viewer", auth_error(401))
        .on("Viewer", FakeAnswer::ConnectionError);

    for message in [
        "Linear refused the key.",
        "Linear refused the key.",
        "Linear did not answer in 10 seconds.",
    ] {
        app.post("/integrations/linear")
            .acting_as(&admin)
            .json(json!({ "api_key": KEY }))
            .await
            .assert_invalid_messages(&[("api_key", message)]);
    }

    // A refused key does not go into the session as old input.
    http.on("Viewer", auth_error(401));
    app.post("/integrations/linear")
        .acting_as(&admin)
        .from("/integrations")
        .form([("api_key", KEY)])
        .await
        .assert_invalid(&["api_key"])
        .assert_session_missing_input("api_key");
    app.patch("/integrations/linear")
        .acting_as(&admin)
        .from("/integrations")
        .form([("api_key", KEY), ("default_team_id", "")])
        .await
        .assert_invalid(&["default_team_id"])
        .assert_session_missing_input("api_key");

    assert!(
        OrganizationIntegration::for_provider(organization.id, TicketProvider::Linear)
            .await?
            .is_none()
    );
    app.get("/integrations")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("linear", Value::Null);

    Ok(())
}

#[laravel::test]
async fn a_member_gets_403_on_the_linear_routes(app: Application) -> laravel::Result<()> {
    let http = fake_linear(&app);
    let (_, organization, _) = workspace(Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;
    connected(&organization).await?;
    http.on("Viewer", viewer_answer());

    let routes = [
        (Method::POST, json!({ "api_key": KEY })),
        (Method::PATCH, json!({ "api_key": "", "default_team_id": "team-ops" })),
        (Method::DELETE, json!({})),
    ];

    for (method, body) in routes {
        app.request(method, "/integrations/linear")
            .acting_as(&member)
            .json(body)
            .await
            .assert_forbidden();
    }

    assert!(http.sent().is_empty());
    let row = OrganizationIntegration::for_provider(organization.id, TicketProvider::Linear)
        .await?
        .expect("the row stays");
    assert_eq!(
        row.read_settings::<LinearSettings>().default_team_id.as_deref(),
        Some("team-eng")
    );

    // A member reads the state, with no form.
    app.get("/integrations")
        .acting_as(&member)
        .await
        .assert_inertia()
        .equals("can.connect", false)
        .equals("linear.workspace", "Acme Inc");

    Ok(())
}

#[laravel::test]
async fn an_update_with_an_empty_key_keeps_the_stored_key(app: Application) -> laravel::Result<()> {
    let http = fake_linear(&app);
    let (admin, organization, _) = workspace(Role::Admin).await?;
    connected(&organization).await?;
    http.on("Viewer", viewer_answer());

    app.patch("/integrations/linear")
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "api_key": "", "default_team_id": "team-ops" }))
        .await
        .assert_redirect();

    assert_eq!(http.sent_to("Viewer")[0].header("authorization"), Some(KEY));
    let row = OrganizationIntegration::for_provider(organization.id, TicketProvider::Linear)
        .await?
        .expect("a row");
    assert_eq!(row.read_config::<LinearConfig>().expect("a key").api_key, KEY);
    assert_eq!(
        row.read_settings::<LinearSettings>().default_team_id.as_deref(),
        Some("team-ops")
    );

    // A team that Linear does not list.
    app.patch("/integrations/linear")
        .acting_as(&admin)
        .json(json!({ "api_key": "", "default_team_id": "team-gone" }))
        .await
        .assert_invalid_messages(&[(
            "default_team_id",
            "Linear has no team with this id for this key. Pick a team from the list.",
        )]);

    // A new key replaces the stored key.
    let new_key = "lin_api_new_key_0000000000000009876";
    app.patch("/integrations/linear")
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "api_key": new_key, "default_team_id": "team-eng" }))
        .await
        .assert_redirect();
    let row = OrganizationIntegration::for_provider(organization.id, TicketProvider::Linear)
        .await?
        .expect("a row");
    assert_eq!(row.read_config::<LinearConfig>().expect("a key").api_key, new_key);
    assert_eq!(row.read_settings::<LinearSettings>().key_last4, "9876");
    assert!(!raw_config().await?.contains(new_key));

    Ok(())
}

#[laravel::test]
async fn a_delete_removes_the_connection_and_keeps_the_tickets(app: Application) -> laravel::Result<()> {
    let http = fake_linear(&app);
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization).await?;
    app.post(format!("{}/link", tickets_url(&project, issue)))
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "url": "https://linear.app/acme/issue/ENG-7" }))
        .await
        .assert_redirect();

    app.delete("/integrations/linear")
        .acting_as(&admin)
        .header("x-inertia", "true")
        .await
        .assert_redirect();

    assert!(
        OrganizationIntegration::for_provider(organization.id, TicketProvider::Linear)
            .await?
            .is_none()
    );
    assert_eq!(IssueTicket::query().count().await?, 1);
    assert!(http.sent().is_empty());

    Ok(())
}

#[laravel::test(app = public_app)]
async fn a_create_calls_issue_create_and_attachment_link_url(app: Application) -> laravel::Result<()> {
    let http = fake_linear(&app);
    let (member, organization, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization).await?;
    http.on("IssueCreate", created_answer())
        .on("AttachmentLinkURL", attachment_answer());

    let providers = providers(&app, &member, &project, issue).await;
    assert_eq!(
        providers["providers"],
        json!([{
            "provider": "linear",
            "label": "Linear issue",
            "target": "Engineering (ENG)",
            "available": true,
            "reason": null,
        }])
    );

    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .header("x-inertia", "true")
        .json(ticket_form())
        .await
        .assert_redirect();

    let created = http.sent_to("IssueCreate");
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].header("authorization"), Some(KEY));
    assert_eq!(
        created[0].json()["variables"],
        json!({ "input": {
            "teamId": "team-eng",
            "title": "RuntimeException: Card declined",
            "description": "The body.",
        } })
    );
    let linked = http.sent_to("AttachmentLinkURL");
    assert_eq!(linked.len(), 1);
    assert_eq!(
        linked[0].json()["variables"],
        json!({
            "issueId": "issue-uuid-42",
            "url": format!("https://errors.example.com/projects/{}/issues/{issue}", project.id),
            "title": format!("MOTH-{issue}"),
        })
    );

    let ticket = IssueTicket::query().first().await?.expect("the ticket is saved");
    assert_eq!(ticket.provider, "linear");
    assert_eq!(ticket.external_key, "ENG-42");
    assert_eq!(ticket.external_id, "linear.app/acme/eng-42");
    assert_eq!(ticket.url, "https://linear.app/acme/issue/ENG-42");
    assert_eq!(ticket.created_by_user_id, Some(member.id));
    assert!(!ticket.linked);
    assert_eq!(activity_types(issue).await?, ["ticket_created"]);

    app.get(issue_url(&project, issue))
        .acting_as(&member)
        .await
        .assert_inertia()
        .equals("tickets.0.external_key", "ENG-42")
        .equals("tickets.0.provider", "linear")
        .equals("activity.0.data.provider", "linear");

    Ok(())
}

#[laravel::test]
async fn a_failed_link_back_keeps_the_ticket(app: Application) -> laravel::Result<()> {
    let http = fake_linear(&app);
    let (member, organization, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization).await?;
    http.on("IssueCreate", created_answer())
        .on("AttachmentLinkURL", FakeAnswer::ConnectionError);

    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .header("x-inertia", "true")
        .json(ticket_form())
        .await
        .assert_redirect();

    assert_eq!(IssueTicket::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_401_from_linear_sets_last_error_and_hides_the_item_from_members(app: Application) -> laravel::Result<()> {
    let http = fake_linear(&app);
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization).await?;
    http.on("IssueCreate", auth_error(401));

    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .json(ticket_form())
        .await
        .assert_invalid_messages(&[(
            "provider",
            "Linear refused the key (401). Ask an admin to reconnect Linear on the Integrations page.",
        )]);

    assert_eq!(IssueTicket::query().count().await?, 0);
    let row = OrganizationIntegration::for_provider(organization.id, TicketProvider::Linear)
        .await?
        .expect("a row");
    assert_eq!(row.last_error.as_deref(), Some("Linear refused the key (401)."));

    let for_admin = providers(&app, &admin, &project, issue).await;
    assert_eq!(
        for_admin["providers"],
        json!([{
            "provider": "linear",
            "label": "Reconnect Linear",
            "target": null,
            "available": false,
            "reason": "Linear refused the key. Paste a new key on the Integrations page.",
        }])
    );
    let for_member = providers(&app, &member, &project, issue).await;
    assert_eq!(for_member["providers"], json!([]));

    // A second create calls no API.
    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .json(ticket_form())
        .await
        .assert_invalid(&["provider"]);
    assert_eq!(http.sent_to("IssueCreate").len(), 1);

    // The admin sees the error. A check of the stored key that passes clears it.
    app.get("/integrations")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("linear.last_error", "Linear refused the key (401).");
    http.on("Viewer", viewer_answer());
    app.patch("/integrations/linear")
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "api_key": "", "default_team_id": "team-eng" }))
        .await
        .assert_redirect();
    let row = OrganizationIntegration::for_provider(organization.id, TicketProvider::Linear)
        .await?
        .expect("a row");
    assert_eq!(row.last_error, None);

    Ok(())
}

#[laravel::test]
async fn a_rate_limit_a_timeout_and_an_unknown_team_save_nothing(app: Application) -> laravel::Result<()> {
    let http = fake_linear(&app);
    let (member, organization, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization).await?;
    http.on(
        "IssueCreate",
        FakeAnswer::json(
            400,
            &json!({ "errors": [{ "message": "Rate limit exceeded", "extensions": { "code": "RATELIMITED" } }] }),
        ),
    )
    .on("IssueCreate", FakeAnswer::ConnectionError)
    .on(
        "IssueCreate",
        FakeAnswer::json(
            200,
            &json!({ "errors": [{
                "message": "Entity not found: Team",
                "extensions": { "code": "INVALID_INPUT", "userPresentableMessage": "Could not find referenced Team." },
            }] }),
        ),
    )
    .on("IssueCreate", FakeAnswer::json(500, &json!({})));

    for message in [
        "Linear limits the requests of this key (429). Try again later.",
        "Linear did not answer in 10 seconds.",
        "Linear has no team `ENG` for this key. Pick another team on the Integrations page.",
        "Linear refused the request (500).",
    ] {
        app.post(tickets_url(&project, issue))
            .acting_as(&member)
            .json(ticket_form())
            .await
            .assert_invalid_messages(&[("provider", message)]);
    }

    assert_eq!(IssueTicket::query().count().await?, 0);
    assert!(http.sent_to("AttachmentLinkURL").is_empty());
    let row = OrganizationIntegration::for_provider(organization.id, TicketProvider::Linear)
        .await?
        .expect("a row");
    assert_eq!(row.last_error, None);

    Ok(())
}

#[laravel::test]
async fn a_create_with_no_linear_connection_is_refused(app: Application) -> laravel::Result<()> {
    let http = fake_linear(&app);
    let (member, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .json(ticket_form())
        .await
        .assert_invalid_messages(&[("provider", "Connect a ticket tracker on the Integrations page.")]);
    assert!(http.sent().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_link_saves_a_linear_issue_url(app: Application) -> laravel::Result<()> {
    let http = fake_linear(&app);
    let (member, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let link_url = format!("{}/link", tickets_url(&project, issue));

    app.post(&link_url)
        .acting_as(&member)
        .header("x-inertia", "true")
        .json(json!({ "url": "https://linear.app/acme/issue/ENG-42" }))
        .await
        .assert_redirect();

    let ticket = IssueTicket::query().first().await?.expect("the ticket is saved");
    assert_eq!(ticket.provider, "linear");
    assert_eq!(ticket.external_key, "ENG-42");
    assert_eq!(ticket.external_id, "linear.app/acme/eng-42");
    assert_eq!(ticket.url, "https://linear.app/acme/issue/ENG-42");
    assert!(ticket.linked);
    assert_eq!(activity_types(issue).await?, ["ticket_linked"]);
    assert!(http.sent().is_empty(), "a link calls no API");

    // The same issue with a slug and another case.
    app.post(&link_url)
        .acting_as(&member)
        .json(json!({ "url": "https://linear.app/ACME/issue/eng-42/card-declined" }))
        .await
        .assert_invalid_messages(&[("url", "This ticket is already linked to the issue.")]);

    for url in [
        "http://linear.app/acme/issue/ENG-43",
        "https://linear.app.evil.example/acme/issue/ENG-44",
        "https://linear.app/acme/project/ENG-45",
        "https://linear.app/acme/issue/ENG",
    ] {
        app.post(&link_url)
            .acting_as(&member)
            .json(json!({ "url": url }))
            .await
            .assert_invalid_messages(&[(
                "url",
                "Paste the URL of a ticket in GitHub, Linear, Shortcut or Jira, for example https://github.com/acme/shop/issues/57.",
            )]);
    }

    assert_eq!(IssueTicket::query().count().await?, 1);
    assert_eq!(
        db::table("issue_tickets")
            .filter(col("provider").eq("linear"))
            .count()
            .await?,
        1
    );

    Ok(())
}
