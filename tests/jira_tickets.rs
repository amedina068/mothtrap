//! The Jira tickets: the site, the email and the API token on the Integrations page, the project and
//! the type, the create with the link back, the link by URL and the error texts. Each Jira call goes to
//! the fake client.

mod support;

use std::sync::Arc;

use app::integrations::tracker_http::{FakeAnswer, TrackerHttp};
use app::models::{
    IssueId, IssueTicket, JiraConfig, JiraSettings, Organization, OrganizationId, OrganizationIntegration, Project,
    Role, TicketProvider, User,
};
use laravel::db::{self, Json};
use laravel::http::Method;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::*;

/// The token of the tests. Its last 4 characters are `wxyz`.
const TOKEN: &str = "ATATT-test-0123456789wxyz";

/// `ana@example.com:<TOKEN>` in base64.
const BASIC: &str = "Basic YW5hQGV4YW1wbGUuY29tOkFUQVRULXRlc3QtMDEyMzQ1Njc4OXd4eXo=";

const INTEGRATION: &str = "/integrations/jira";

fn public_app() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "https://errors.example.com")
        .create()
}

fn fake_jira(app: &Application) -> Arc<TrackerHttp> {
    app.swap(TrackerHttp::fake())
}

fn issue_url(project: &Project, issue: IssueId) -> String {
    format!("/projects/{}/issues/{issue}", project.id)
}

fn tickets_url(project: &Project, issue: IssueId) -> String {
    format!("{}/tickets", issue_url(project, issue))
}

fn myself_answer() -> FakeAnswer {
    FakeAnswer::json(200, &json!({ "accountId": "a1", "displayName": "Ana Ruiz" }))
}

fn projects_answer(projects: &Value) -> FakeAnswer {
    FakeAnswer::json(200, &json!({ "isLast": true, "startAt": 0, "values": projects }))
}

fn two_projects() -> Value {
    json!([
        { "id": "10001", "key": "SHOP", "name": "Shop", "projectTypeKey": "software" },
        { "id": "10000", "key": "OPS", "name": "Operations", "projectTypeKey": "business" },
    ])
}

fn types_answer() -> FakeAnswer {
    FakeAnswer::json(
        200,
        &json!({ "startAt": 0, "maxResults": 200, "total": 4, "issueTypes": [
            { "id": "1", "name": "Task", "subtask": false, "hierarchyLevel": 0 },
            { "id": "2", "name": "Bug", "subtask": false, "hierarchyLevel": 0 },
            { "id": "3", "name": "Epic", "subtask": false, "hierarchyLevel": 1 },
            { "id": "4", "name": "Subtask", "subtask": true, "hierarchyLevel": -1 },
        ] }),
    )
}

fn unauthorized() -> FakeAnswer {
    FakeAnswer::json(
        401,
        &json!({ "message": "Client must be authenticated to access this resource." }),
    )
}

fn connect_form(site: &str) -> Value {
    json!({ "site": site, "email": "ana@example.com", "api_token": format!(" {TOKEN} ") })
}

fn ticket_form() -> Value {
    json!({ "provider": "jira", "title": "RuntimeException: Card declined", "body": "**Error:** `Card declined`" })
}

async fn row(organization_id: OrganizationId) -> laravel::Result<Option<OrganizationIntegration>> {
    OrganizationIntegration::for_provider(organization_id, TicketProvider::Jira).await
}

async fn settings(organization_id: OrganizationId) -> laravel::Result<JiraSettings> {
    Ok(row(organization_id).await?.expect("a row").read_settings())
}

/// A Jira connection of the organization, with the project SHOP and the type Bug.
async fn connected(organization: &Organization) -> laravel::Result<OrganizationIntegration> {
    create!(OrganizationIntegration {
        organization_id: organization.id,
        provider: "jira",
        config: OrganizationIntegration::encrypt_config(&JiraConfig {
            site: "acme.atlassian.net".to_owned(),
            email: "ana@example.com".to_owned(),
            api_token: TOKEN.to_owned(),
        })?,
        display_name: "acme.atlassian.net",
        settings: Json(json!({
            "site": "acme.atlassian.net",
            "member_name": "Ana Ruiz",
            "token_last4": "wxyz",
            "project_id": "10001",
            "projects": [
                { "id": "10000", "key": "OPS", "name": "Operations" },
                { "id": "10001", "key": "SHOP", "name": "Shop" },
            ],
            "issue_type_id": "2",
            "issue_types": [{ "id": "1", "name": "Task" }, { "id": "2", "name": "Bug" }],
        })),
    })
    .await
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
        .expect("the providers prop")["providers"]
        .clone()
}

#[laravel::test]
async fn an_admin_connects_a_site_and_picks_the_project(app: Application) -> laravel::Result<()> {
    let http = fake_jira(&app);
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    http.on("Myself", myself_answer())
        .on("Projects", projects_answer(&two_projects()))
        .on("IssueTypes", types_answer());

    app.post(INTEGRATION)
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(connect_form("https://Acme.atlassian.net/jira/your-work"))
        .await
        .assert_redirect();

    let urls: Vec<String> = http.sent().iter().map(|request| request.url.to_string()).collect();
    assert_eq!(
        urls,
        [
            "https://acme.atlassian.net/rest/api/3/myself",
            "https://acme.atlassian.net/rest/api/3/project/search?action=create&orderBy=key&maxResults=100&startAt=0",
        ]
    );
    for request in http.sent() {
        assert_eq!(request.header("authorization"), Some(BASIC));
    }

    let row = row(organization.id).await?.expect("the connection is saved");
    assert_eq!(row.display_name, "acme.atlassian.net");
    assert_eq!(row.created_by_user_id, Some(admin.id));
    assert_eq!(row.read_config::<JiraConfig>().expect("a token").api_token, TOKEN);
    let raw: String = db::table("organization_integrations")
        .value("config")
        .await?
        .expect("a row");
    assert!(!raw.contains(TOKEN), "the raw column holds the token");

    // With two projects, an admin must pick one before the first ticket.
    assert_eq!(
        providers(&app, &admin, &project, issue).await,
        json!([{
            "provider": "jira",
            "label": "Finish the Jira setup",
            "target": null,
            "available": false,
            "reason": "Pick a Jira project on the Integrations page.",
        }])
    );
    assert_eq!(providers(&app, &member, &project, issue).await, json!([]));

    app.patch(INTEGRATION)
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "api_token": "", "project_id": "10001", "issue_type_id": "" }))
        .await
        .assert_redirect();

    assert_eq!(
        http.sent_to("IssueTypes")[0].url.as_str(),
        "https://acme.atlassian.net/rest/api/3/issue/createmeta/10001/issuetypes?maxResults=200"
    );
    let page = app
        .get("/integrations")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("jira.site", "acme.atlassian.net")
        .equals("jira.member_name", "Ana Ruiz")
        .equals("jira.token_last4", "wxyz")
        .equals("jira.project_id", "10001")
        .equals(
            "jira.projects.0",
            json!({ "id": "10000", "key": "OPS", "name": "Operations" }),
        )
        .equals("jira.issue_type_id", "2")
        .equals(
            "jira.issue_types",
            json!([{ "id": "1", "name": "Task" }, { "id": "2", "name": "Bug" }]),
        )
        .equals("jira.last_error", Value::Null);
    let props = serde_json::to_string(&page.page().props)?;
    assert!(!props.contains(TOKEN), "a prop holds the token");
    assert!(
        !props.contains("ana@example.com"),
        "a prop holds the email of the account"
    );

    Ok(())
}

#[laravel::test]
async fn the_only_project_needs_no_pick_and_each_page_counts(app: Application) -> laravel::Result<()> {
    let http = fake_jira(&app);
    let (admin, organization, _) = workspace(Role::Admin).await?;
    http.on("Myself", myself_answer())
        .on("Projects", projects_answer(&json!([two_projects()[0]])))
        .on("IssueTypes", types_answer());

    app.post(INTEGRATION)
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(connect_form("acme"))
        .await
        .assert_redirect();
    let saved = settings(organization.id).await?;
    assert_eq!(saved.project_id.as_deref(), Some("10001"));
    assert_eq!(saved.issue_type_id.as_deref(), Some("2"));

    // A second site with two pages of projects.
    let http = fake_jira(&app);
    http.on("Myself", myself_answer())
        .on(
            "Projects",
            FakeAnswer::json(200, &json!({ "isLast": false, "values": [two_projects()[0]] })),
        )
        .on("Projects", projects_answer(&json!([two_projects()[1]])));
    app.post(INTEGRATION)
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(connect_form("other"))
        .await
        .assert_redirect();
    let saved = settings(organization.id).await?;
    let keys: Vec<&str> = saved.projects.iter().map(|project| project.key.as_str()).collect();
    assert_eq!(keys, ["OPS", "SHOP"]);
    assert_eq!(saved.project_id, None, "the project of another site does not count");
    assert!(http.sent_to("Projects")[1].url.as_str().ends_with("startAt=100"));
    assert_eq!(OrganizationIntegration::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_connection_that_does_not_work_saves_nothing(app: Application) -> laravel::Result<()> {
    let http = fake_jira(&app);
    let (admin, organization, _) = workspace(Role::Owner).await?;

    for site in ["jira.example.com", "http://acme.atlassian.net", "127.0.0.1"] {
        app.post(INTEGRATION)
            .acting_as(&admin)
            .json(connect_form(site))
            .await
            .assert_invalid_messages(&[(
                "site",
                "Type the address of a Jira Cloud site, for example acme.atlassian.net.",
            )]);
    }
    assert!(http.sent().is_empty(), "no call goes to another host");

    http.on("Myself", unauthorized())
        .on("Myself", FakeAnswer::json(404, &json!({})))
        .on("Myself", FakeAnswer::ConnectionError)
        .on("Myself", myself_answer())
        .on("Projects", projects_answer(&json!([])));

    for (field, message) in [
        (
            "api_token",
            "Jira refused the email or the token. Use the email of the account that made the token, and a token with \
             no scopes.",
        ),
        ("site", "Atlassian has no Jira site at acme.atlassian.net."),
        ("api_token", "Jira did not answer in 10 seconds."),
        (
            "api_token",
            "This Jira account cannot create issues in any project. Give it the permission to create issues, or use \
             another account.",
        ),
    ] {
        app.post(INTEGRATION)
            .acting_as(&admin)
            .json(connect_form("acme"))
            .await
            .assert_invalid_messages(&[(field, message)]);
    }

    app.post(INTEGRATION)
        .acting_as(&admin)
        .from("/integrations")
        .form([
            ("site", "x.example.com"),
            ("email", "ana@example.com"),
            ("api_token", TOKEN),
        ])
        .await
        .assert_invalid(&["site"])
        .assert_session_missing_input("api_token");

    assert!(row(organization.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn a_member_gets_403_on_the_jira_routes(app: Application) -> laravel::Result<()> {
    let http = fake_jira(&app);
    let (_, organization, _) = workspace(Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;
    connected(&organization).await?;

    for (method, body) in [
        (Method::POST, connect_form("acme")),
        (Method::PATCH, json!({ "project_id": "10000" })),
        (Method::DELETE, json!({})),
    ] {
        app.request(method, INTEGRATION)
            .acting_as(&member)
            .json(body)
            .await
            .assert_forbidden();
    }

    assert!(http.sent().is_empty());
    assert_eq!(settings(organization.id).await?.project_id.as_deref(), Some("10001"));

    Ok(())
}

#[laravel::test]
async fn an_update_saves_the_type_and_refuses_an_unknown_project(app: Application) -> laravel::Result<()> {
    let http = fake_jira(&app);
    let (admin, organization, _) = workspace(Role::Admin).await?;
    connected(&organization).await?;
    http.on("Myself", myself_answer())
        .on("Projects", projects_answer(&two_projects()))
        .on("IssueTypes", types_answer());

    // A type of another project gives the bug type.
    for (sent, saved) in [("1", "1"), ("999", "2")] {
        app.patch(INTEGRATION)
            .acting_as(&admin)
            .header("x-inertia", "true")
            .json(json!({ "api_token": "", "project_id": "10001", "issue_type_id": sent }))
            .await
            .assert_redirect();
        assert_eq!(settings(organization.id).await?.issue_type_id.as_deref(), Some(saved));
    }

    app.patch(INTEGRATION)
        .acting_as(&admin)
        .json(json!({ "api_token": "", "project_id": "10999" }))
        .await
        .assert_invalid_messages(&[(
            "project_id",
            "This Jira account cannot create issues in this project. Pick a project from the list.",
        )]);

    // A new token replaces the stored token and keeps the site and the email.
    app.patch(INTEGRATION)
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "api_token": "ATATT-new-9876", "project_id": "10000" }))
        .await
        .assert_redirect();
    let config: JiraConfig = row(organization.id)
        .await?
        .expect("a row")
        .read_config()
        .expect("a token");
    assert_eq!(config.api_token, "ATATT-new-9876");
    assert_eq!(config.email, "ana@example.com");
    assert_eq!(config.site, "acme.atlassian.net");
    assert_eq!(settings(organization.id).await?.token_last4, "9876");

    Ok(())
}

#[laravel::test(app = public_app)]
async fn a_create_makes_a_jira_issue_with_the_link_back(app: Application) -> laravel::Result<()> {
    let http = fake_jira(&app);
    let (member, organization, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization).await?;
    http.on(
        "CreateIssue",
        FakeAnswer::json(
            201,
            &json!({ "id": "5", "key": "SHOP-42", "self": "https://acme.atlassian.net/rest/api/3/issue/5" }),
        ),
    )
    // A failed link back keeps the ticket, because the issue exists in Jira.
    .on("RemoteLink", FakeAnswer::json(403, &json!({})));

    assert_eq!(
        providers(&app, &member, &project, issue).await,
        json!([{
            "provider": "jira",
            "label": "Jira issue",
            "target": "Shop (SHOP), Bug",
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

    let created = http.sent_to("CreateIssue");
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].method, Method::POST);
    assert_eq!(created[0].url.as_str(), "https://acme.atlassian.net/rest/api/3/issue");
    assert_eq!(created[0].header("authorization"), Some(BASIC));
    assert_eq!(
        created[0].json(),
        &json!({ "fields": {
            "project": { "id": "10001" },
            "issuetype": { "id": "2" },
            "summary": "RuntimeException: Card declined",
            "description": { "type": "doc", "version": 1, "content": [{ "type": "paragraph", "content": [
                { "type": "text", "text": "Error:", "marks": [{ "type": "strong" }] },
                { "type": "text", "text": " " },
                { "type": "text", "text": "Card declined", "marks": [{ "type": "code" }] },
            ] }] },
        } })
    );
    let linked = http.sent_to("RemoteLink");
    assert_eq!(
        linked[0].url.as_str(),
        "https://acme.atlassian.net/rest/api/3/issue/SHOP-42/remotelink"
    );
    assert_eq!(
        linked[0].json(),
        &json!({ "object": {
            "url": format!("https://errors.example.com/projects/{}/issues/{issue}", project.id),
            "title": format!("MOTH-{issue}"),
        } })
    );

    let ticket = IssueTicket::query().first().await?.expect("the ticket is saved");
    assert_eq!(ticket.provider, "jira");
    assert_eq!(ticket.external_key, "SHOP-42");
    assert_eq!(ticket.external_id, "acme.atlassian.net/browse/shop-42");
    assert_eq!(ticket.url, "https://acme.atlassian.net/browse/SHOP-42");
    assert!(!ticket.linked);
    assert_eq!(activity_types(issue).await?, ["ticket_created"]);

    Ok(())
}

/// Jira answers a create with a revoked token as an anonymous call: `400` and a text about the
/// project. Mothtrap must ask for a new token, not for another project.
#[laravel::test]
async fn a_400_with_a_revoked_token_asks_an_admin_to_reconnect(app: Application) -> laravel::Result<()> {
    let http = fake_jira(&app);
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization).await?;
    http.on(
        "CreateIssue",
        FakeAnswer::json(
            400,
            &json!({ "errorMessages": [], "errors": { "project": "Specify a valid project ID or key" } }),
        ),
    )
    .on("Myself", unauthorized());

    app.post(tickets_url(&project, issue))
        .acting_as(&admin)
        .json(ticket_form())
        .await
        .assert_invalid_messages(&[(
            "provider",
            "Jira refused the token (401). Ask an admin to reconnect Jira on the Integrations page.",
        )]);

    assert_eq!(IssueTicket::query().count().await?, 0);
    assert_eq!(
        row(organization.id).await?.expect("a row").last_error.as_deref(),
        Some("Jira refused the token (401).")
    );
    assert_eq!(
        providers(&app, &admin, &project, issue).await[0]["label"],
        "Reconnect Jira"
    );

    Ok(())
}

#[laravel::test]
async fn a_failed_create_saves_nothing_and_gives_the_reason_of_jira(app: Application) -> laravel::Result<()> {
    let http = fake_jira(&app);
    let (member, organization, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization).await?;
    http.on("Myself", myself_answer())
        .on(
            "CreateIssue",
            FakeAnswer::json(
                400,
                &json!({ "errorMessages": [], "errors": { "customfield_10010": "Team is required." } }),
            ),
        )
        .on("CreateIssue", FakeAnswer::json(404, &json!({})))
        .on("CreateIssue", FakeAnswer::json(429, &json!({})))
        .on("CreateIssue", FakeAnswer::ConnectionError)
        .on("CreateIssue", FakeAnswer::json(500, &json!({})))
        .on("CreateIssue", FakeAnswer::json(201, &json!({ "key": "../x" })));

    for message in [
        "Jira did not accept the issue: Team is required.",
        "Jira refused the request (404).",
        "Jira limits the requests of this token (429). Try again later.",
        "Jira did not answer in 10 seconds.",
        "Jira refused the request (500).",
        "Jira sent an answer that Mothtrap cannot read.",
    ] {
        app.post(tickets_url(&project, issue))
            .acting_as(&member)
            .json(ticket_form())
            .await
            .assert_invalid_messages(&[("provider", message)]);
    }

    assert_eq!(IssueTicket::query().count().await?, 0);
    assert!(http.sent_to("RemoteLink").is_empty());
    assert_eq!(row(organization.id).await?.expect("a row").last_error, None);

    Ok(())
}

/// The title of an issue is the error message, which can have more than one line. Jira refuses a summary
/// with a line break.
#[laravel::test]
async fn a_title_with_two_lines_becomes_a_summary_of_one_line(app: Application) -> laravel::Result<()> {
    let http = fake_jira(&app);
    let (member, organization, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization).await?;
    http.on("CreateIssue", FakeAnswer::json(201, &json!({ "key": "SHOP-43" })))
        .on("RemoteLink", FakeAnswer::json(201, &json!({})));

    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .header("x-inertia", "true")
        .json(json!({ "provider": "jira", "title": "Card declined\r\n  by the bank\tagain", "body": "" }))
        .await
        .assert_redirect();

    assert_eq!(
        http.sent_to("CreateIssue")[0].json()["fields"]["summary"],
        "Card declined by the bank again"
    );

    Ok(())
}

#[laravel::test]
async fn a_link_saves_the_url_of_a_jira_issue(app: Application) -> laravel::Result<()> {
    let http = fake_jira(&app);
    let (member, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let link_url = format!("{}/link", tickets_url(&project, issue));

    app.post(&link_url)
        .acting_as(&member)
        .header("x-inertia", "true")
        .json(json!({
            "url": "https://acme.atlassian.net/jira/software/projects/SHOP/boards/1?selectedIssue=SHOP-42"
        }))
        .await
        .assert_redirect();

    let ticket = IssueTicket::query().first().await?.expect("the ticket is saved");
    assert_eq!(ticket.provider, "jira");
    assert_eq!(ticket.external_key, "SHOP-42");
    assert_eq!(ticket.url, "https://acme.atlassian.net/browse/SHOP-42");
    assert!(ticket.linked);
    assert!(http.sent().is_empty(), "a link calls no API");

    app.post(&link_url)
        .acting_as(&member)
        .json(json!({ "url": "https://acme.atlassian.net/browse/shop-42" }))
        .await
        .assert_invalid_messages(&[("url", "This ticket is already linked to the issue.")]);

    Ok(())
}

#[laravel::test]
async fn a_delete_removes_the_jira_connection(app: Application) -> laravel::Result<()> {
    let (admin, organization, _) = workspace(Role::Admin).await?;
    connected(&organization).await?;

    app.delete(INTEGRATION)
        .acting_as(&admin)
        .header("x-inertia", "true")
        .await
        .assert_redirect();
    assert!(row(organization.id).await?.is_none());

    app.delete(INTEGRATION).acting_as(&admin).await.assert_not_found();

    Ok(())
}
