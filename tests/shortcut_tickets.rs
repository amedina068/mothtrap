//! The Shortcut tickets: the API token on the Integrations page, the team, the create with the link
//! back, the link by URL and the error texts. Each Shortcut call goes to the fake client.

mod support;

use std::sync::Arc;

use app::integrations::tracker_http::{FakeAnswer, TrackerHttp};
use app::models::{
    IssueId, IssueTicket, Organization, OrganizationId, OrganizationIntegration, Project, Role, ShortcutConfig,
    ShortcutSettings, TicketProvider, User,
};
use laravel::db::{self, Json};
use laravel::http::Method;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::*;

/// The token of the tests. Its last 4 characters are `wxyz`.
const TOKEN: &str = "00000000-1111-2222-3333-44445555wxyz";

fn public_app() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "https://errors.example.com")
        .create()
}

fn fake_shortcut(app: &Application) -> Arc<TrackerHttp> {
    app.swap(TrackerHttp::fake())
}

fn issue_url(project: &Project, issue: IssueId) -> String {
    format!("/projects/{}/issues/{issue}", project.id)
}

fn tickets_url(project: &Project, issue: IssueId) -> String {
    format!("{}/tickets", issue_url(project, issue))
}

/// The answers to a good token. The workflow 500 is the default of the workspace.
fn workspace_answers(http: &TrackerHttp, groups: &Value) {
    http.on(
        "Member",
        FakeAnswer::json(
            200,
            &json!({
                "id": "member-1",
                "name": "Ana Ruiz",
                "workspace2": { "name": "Acme Inc", "url_slug": "acme", "default_workflow_id": 500 },
            }),
        ),
    )
    .on("Groups", FakeAnswer::json(200, groups))
    .on(
        "Workflows",
        FakeAnswer::json(
            200,
            &json!([
                { "id": 400, "name": "Payments", "default_state_id": 401 },
                { "id": 500, "name": "Engineering", "default_state_id": 501 },
            ]),
        ),
    );
}

fn two_teams() -> Value {
    json!([
        { "id": "team-web", "name": "Web", "archived": false, "workflow_ids": [], "default_workflow_id": null },
        { "id": "team-old", "name": "Old", "archived": true, "workflow_ids": [500], "default_workflow_id": 500 },
        { "id": "team-pay", "name": "Payments", "archived": false, "workflow_ids": [400], "default_workflow_id": null },
    ])
}

fn unauthorized() -> FakeAnswer {
    FakeAnswer::json(401, &json!({ "message": "Unauthorized", "tag": "unauthorized" }))
}

fn ticket_form() -> Value {
    json!({ "provider": "shortcut", "title": "RuntimeException: Card declined", "body": "The body." })
}

async fn row(organization_id: OrganizationId) -> laravel::Result<Option<OrganizationIntegration>> {
    OrganizationIntegration::for_provider(organization_id, TicketProvider::Shortcut).await
}

/// A Shortcut connection of the organization with the team.
async fn connected(organization: &Organization, team_id: Option<&str>) -> laravel::Result<OrganizationIntegration> {
    create!(OrganizationIntegration {
        organization_id: organization.id,
        provider: "shortcut",
        config: OrganizationIntegration::encrypt_config(&ShortcutConfig {
            api_token: TOKEN.to_owned()
        })?,
        display_name: "Acme Inc",
        settings: Json(json!({
            "url_slug": "acme",
            "member_name": "Ana Ruiz",
            "token_last4": "wxyz",
            "default_team_id": team_id,
            "workflow_state_id": 501,
            "teams": [
                { "id": "team-pay", "name": "Payments", "workflow_state_id": 401 },
                { "id": "team-web", "name": "Web", "workflow_state_id": 501 },
            ],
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
        .expect("the providers prop")
}

#[laravel::test]
async fn an_admin_saves_a_token_that_shortcut_accepts(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (admin, organization, _) = workspace(Role::Admin).await?;
    workspace_answers(&http, &two_teams());

    app.post("/integrations/shortcut")
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "api_token": format!("  {TOKEN}  ") }))
        .await
        .assert_redirect();

    let urls: Vec<String> = http.sent().iter().map(|request| request.url.to_string()).collect();
    assert_eq!(
        urls,
        [
            "https://api.app.shortcut.com/api/v3/member",
            "https://api.app.shortcut.com/api/v3/groups",
            "https://api.app.shortcut.com/api/v3/workflows",
        ]
    );
    for request in http.sent() {
        assert_eq!(request.method, Method::GET);
        assert_eq!(request.header("shortcut-token"), Some(TOKEN));
    }

    let row = row(organization.id).await?.expect("the connection is saved");
    assert_eq!(row.display_name, "Acme Inc");
    assert_eq!(row.created_by_user_id, Some(admin.id));
    assert_eq!(
        row.read_config::<ShortcutConfig>().expect("a readable token").api_token,
        TOKEN
    );
    let settings: ShortcutSettings = row.read_settings();
    assert_eq!(settings.url_slug, "acme");
    assert_eq!(settings.workflow_state_id, 501);
    assert_eq!(settings.default_team_id, None, "with two teams, an admin picks");
    let teams: Vec<(&str, i64)> = settings
        .teams
        .iter()
        .map(|team| (team.name.as_str(), team.workflow_state_id))
        .collect();
    assert_eq!(
        teams,
        [("Payments", 401), ("Web", 501)],
        "no archived team, sorted by name"
    );

    let raw: String = db::table("organization_integrations")
        .value("config")
        .await?
        .expect("a row");
    assert!(!raw.contains(TOKEN), "the raw column holds the token");

    let page = app
        .get("/integrations")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.equals("linear", Value::Null)
        .equals("shortcut.workspace", "Acme Inc")
        .equals("shortcut.member_name", "Ana Ruiz")
        .equals("shortcut.token_last4", "wxyz")
        .equals("shortcut.default_team_id", Value::Null)
        .equals("shortcut.last_error", Value::Null)
        .equals("shortcut.teams.0", json!({ "id": "team-pay", "name": "Payments" }));
    let props = serde_json::to_string(&page.page().props)?;
    assert!(!props.contains(TOKEN), "a prop holds the token");

    Ok(())
}

#[laravel::test]
async fn the_only_team_of_a_workspace_gets_the_new_stories(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (admin, organization, _) = workspace(Role::Admin).await?;
    workspace_answers(
        &http,
        &json!([{ "id": "team-pay", "name": "Payments", "archived": false, "workflow_ids": [400] }]),
    );

    app.post("/integrations/shortcut")
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "api_token": TOKEN }))
        .await
        .assert_redirect();

    let settings: ShortcutSettings = row(organization.id).await?.expect("a row").read_settings();
    assert_eq!(settings.default_team_id.as_deref(), Some("team-pay"));

    Ok(())
}

#[laravel::test]
async fn a_token_that_shortcut_refuses_saves_nothing(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (admin, organization, _) = workspace(Role::Owner).await?;
    http.on("Member", unauthorized())
        .on("Member", FakeAnswer::ConnectionError)
        .on("Member", FakeAnswer::json(200, &json!({ "name": "Ana Ruiz" })))
        .on("Member", FakeAnswer::json(422, &json!({})));

    for message in [
        "Shortcut refused the token.",
        "Shortcut did not answer in 10 seconds.",
        "Shortcut sent an answer that Mothtrap cannot read.",
        "Shortcut refused the request (422).",
    ] {
        app.post("/integrations/shortcut")
            .acting_as(&admin)
            .json(json!({ "api_token": TOKEN }))
            .await
            .assert_invalid_messages(&[("api_token", message)]);
    }

    app.post("/integrations/shortcut")
        .acting_as(&admin)
        .json(json!({ "api_token": "two words" }))
        .await
        .assert_invalid(&["api_token"]);

    // A refused token does not go into the session as old input.
    app.post("/integrations/shortcut")
        .acting_as(&admin)
        .from("/integrations")
        .form([("api_token", TOKEN)])
        .await
        .assert_invalid(&["api_token"])
        .assert_session_missing_input("api_token");

    assert!(row(organization.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn a_member_gets_403_and_an_absent_connection_gets_404(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (owner, organization, _) = workspace(Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;
    let settings = json!({ "api_token": "", "default_team_id": "team-web" });

    app.patch("/integrations/shortcut")
        .acting_as(&owner)
        .json(settings.clone())
        .await
        .assert_not_found();
    app.delete("/integrations/shortcut")
        .acting_as(&owner)
        .await
        .assert_not_found();

    connected(&organization, Some("team-pay")).await?;

    for (method, body) in [
        (Method::POST, json!({ "api_token": TOKEN })),
        (Method::PATCH, settings),
        (Method::DELETE, json!({})),
    ] {
        app.request(method, "/integrations/shortcut")
            .acting_as(&member)
            .json(body)
            .await
            .assert_forbidden();
    }

    assert!(http.sent().is_empty());
    let settings: ShortcutSettings = row(organization.id).await?.expect("the row stays").read_settings();
    assert_eq!(settings.default_team_id.as_deref(), Some("team-pay"));

    Ok(())
}

#[laravel::test]
async fn an_update_saves_the_team_and_keeps_the_stored_token(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (admin, organization, _) = workspace(Role::Admin).await?;
    connected(&organization, None).await?;
    workspace_answers(&http, &two_teams());

    for (sent, saved) in [("team-pay", Some("team-pay")), ("", None)] {
        app.patch("/integrations/shortcut")
            .acting_as(&admin)
            .header("x-inertia", "true")
            .json(json!({ "api_token": "", "default_team_id": sent }))
            .await
            .assert_redirect();

        let row = row(organization.id).await?.expect("a row");
        assert_eq!(row.read_config::<ShortcutConfig>().expect("a token").api_token, TOKEN);
        assert_eq!(
            row.read_settings::<ShortcutSettings>().default_team_id.as_deref(),
            saved
        );
    }
    assert_eq!(http.sent_to("Member")[0].header("shortcut-token"), Some(TOKEN));

    // An archived team is not in the list.
    app.patch("/integrations/shortcut")
        .acting_as(&admin)
        .json(json!({ "api_token": "", "default_team_id": "team-old" }))
        .await
        .assert_invalid_messages(&[(
            "default_team_id",
            "Shortcut has no team with this id for this token. Pick a team from the list.",
        )]);

    Ok(())
}

#[laravel::test(app = public_app)]
async fn a_create_makes_a_bug_with_the_link_back(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (member, organization, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization, Some("team-pay")).await?;
    http.on(
        "CreateStory",
        FakeAnswer::json(
            201,
            &json!({ "id": 42, "app_url": "https://app.shortcut.com/acme/story/42/runtimeexception-card-declined" }),
        ),
    );

    assert_eq!(
        providers(&app, &member, &project, issue).await["providers"],
        json!([{
            "provider": "shortcut",
            "label": "Shortcut story",
            "target": "Payments",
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

    let sent = http.sent_to("CreateStory");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].method, Method::POST);
    assert_eq!(sent[0].url.as_str(), "https://api.app.shortcut.com/api/v3/stories");
    assert_eq!(sent[0].header("shortcut-token"), Some(TOKEN));
    assert_eq!(
        sent[0].json(),
        &json!({
            "name": "RuntimeException: Card declined",
            "description": "The body.",
            "story_type": "bug",
            "workflow_state_id": 401,
            "group_id": "team-pay",
            "external_links": [format!("https://errors.example.com/projects/{}/issues/{issue}", project.id)],
        })
    );

    let ticket = IssueTicket::query().first().await?.expect("the ticket is saved");
    assert_eq!(ticket.provider, "shortcut");
    assert_eq!(ticket.external_key, "sc-42");
    assert_eq!(ticket.external_id, "app.shortcut.com/acme/story/42");
    assert_eq!(ticket.url, "https://app.shortcut.com/acme/story/42");
    assert_eq!(ticket.title, "RuntimeException: Card declined");
    assert_eq!(ticket.created_by_user_id, Some(member.id));
    assert!(!ticket.linked);
    assert_eq!(activity_types(issue).await?, ["ticket_created"]);

    Ok(())
}

/// The story exists, so Mothtrap keeps it. It never saves a URL of another host.
#[laravel::test]
async fn an_unknown_story_url_gives_the_url_of_the_workspace(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (member, organization, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization, None).await?;
    http.on(
        "CreateStory",
        FakeAnswer::json(201, &json!({ "id": 9, "app_url": "https://evil.example/acme/story/1" })),
    );

    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .header("x-inertia", "true")
        .json(ticket_form())
        .await
        .assert_redirect();

    let ticket = IssueTicket::query().first().await?.expect("the ticket is saved");
    assert_eq!(ticket.url, "https://app.shortcut.com/acme/story/9");

    Ok(())
}

#[laravel::test]
async fn a_story_with_no_team_uses_the_default_workflow(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (member, organization, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization, None).await?;
    http.on(
        "CreateStory",
        FakeAnswer::json(
            201,
            &json!({ "id": 7, "app_url": "https://app.shortcut.com/acme/story/7" }),
        ),
    );

    assert_eq!(
        providers(&app, &member, &project, issue).await["providers"][0]["target"],
        "No team"
    );
    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .header("x-inertia", "true")
        .json(ticket_form())
        .await
        .assert_redirect();

    let sent = http.sent_to("CreateStory");
    assert_eq!(sent[0].json()["workflow_state_id"], 501);
    assert_eq!(sent[0].json().get("group_id"), None);

    Ok(())
}

#[laravel::test]
async fn a_401_from_shortcut_asks_an_admin_to_reconnect(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    connected(&organization, None).await?;
    http.on("CreateStory", unauthorized());

    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .json(ticket_form())
        .await
        .assert_invalid_messages(&[(
            "provider",
            "Shortcut refused the token (401). Ask an admin to reconnect Shortcut on the Integrations page.",
        )]);

    assert_eq!(IssueTicket::query().count().await?, 0);
    assert_eq!(
        row(organization.id).await?.expect("a row").last_error.as_deref(),
        Some("Shortcut refused the token (401).")
    );
    assert_eq!(
        providers(&app, &admin, &project, issue).await["providers"],
        json!([{
            "provider": "shortcut",
            "label": "Reconnect Shortcut",
            "target": null,
            "available": false,
            "reason": "Shortcut refused the token. Paste a new token on the Integrations page.",
        }])
    );
    assert_eq!(providers(&app, &member, &project, issue).await["providers"], json!([]));

    // A second create calls no API.
    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .json(ticket_form())
        .await
        .assert_invalid_messages(&[(
            "provider",
            "Shortcut is not ready. Ask an admin to reconnect Shortcut on the Integrations page.",
        )]);
    assert_eq!(http.sent_to("CreateStory").len(), 1);

    // A save of a token that Shortcut accepts clears the error.
    workspace_answers(&http, &two_teams());
    app.patch("/integrations/shortcut")
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "api_token": "", "default_team_id": "" }))
        .await
        .assert_redirect();
    assert_eq!(row(organization.id).await?.expect("a row").last_error, None);

    Ok(())
}

#[laravel::test]
async fn a_failed_create_saves_nothing_and_says_why(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (member, organization, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    app.post(tickets_url(&project, issue))
        .acting_as(&member)
        .json(ticket_form())
        .await
        .assert_invalid_messages(&[("provider", "Connect a ticket tracker on the Integrations page.")]);

    connected(&organization, Some("team-pay")).await?;
    http.on("CreateStory", FakeAnswer::json(429, &json!({})))
        .on("CreateStory", FakeAnswer::ConnectionError)
        .on(
            "CreateStory",
            FakeAnswer::json(422, &json!({ "message": "The group does not exist." })),
        )
        .on("CreateStory", FakeAnswer::json(500, &json!({})))
        .on("CreateStory", FakeAnswer::json(201, &json!({ "message": "ok" })));

    for message in [
        "Shortcut limits the requests of this token (429). Try again later.",
        "Shortcut did not answer in 10 seconds.",
        "Shortcut did not accept the story (422). Ask an admin to save the Shortcut settings again on the Integrations \
         page.",
        "Shortcut refused the request (500).",
        "Shortcut sent an answer that Mothtrap cannot read.",
    ] {
        app.post(tickets_url(&project, issue))
            .acting_as(&member)
            .json(ticket_form())
            .await
            .assert_invalid_messages(&[("provider", message)]);
    }

    assert_eq!(IssueTicket::query().count().await?, 0);
    assert_eq!(row(organization.id).await?.expect("a row").last_error, None);

    Ok(())
}

#[laravel::test]
async fn a_link_saves_the_url_of_a_story(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (member, _, project) = workspace(Role::Member).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let link_url = format!("{}/link", tickets_url(&project, issue));

    app.post(&link_url)
        .acting_as(&member)
        .header("x-inertia", "true")
        .json(json!({ "url": "https://app.shortcut.com/acme/story/42/card-declined" }))
        .await
        .assert_redirect();

    let ticket = IssueTicket::query().first().await?.expect("the ticket is saved");
    assert_eq!(ticket.provider, "shortcut");
    assert_eq!(ticket.external_key, "sc-42");
    assert_eq!(ticket.url, "https://app.shortcut.com/acme/story/42");
    assert!(ticket.linked);
    assert_eq!(activity_types(issue).await?, ["ticket_linked"]);
    assert!(http.sent().is_empty(), "a link calls no API");

    // The same story with another slug.
    app.post(&link_url)
        .acting_as(&member)
        .json(json!({ "url": "https://app.shortcut.com/ACME/story/42" }))
        .await
        .assert_invalid_messages(&[("url", "This ticket is already linked to the issue.")]);

    Ok(())
}

#[laravel::test]
async fn a_delete_removes_the_connection_and_keeps_linear(app: Application) -> laravel::Result<()> {
    let http = fake_shortcut(&app);
    let (admin, organization, _) = workspace(Role::Admin).await?;
    connected(&organization, None).await?;
    create!(OrganizationIntegration {
        organization_id: organization.id,
        provider: "linear",
        config: "x",
        display_name: "Acme Inc",
        settings: Json(json!({})),
    })
    .await?;

    app.delete("/integrations/shortcut")
        .acting_as(&admin)
        .header("x-inertia", "true")
        .await
        .assert_redirect();

    assert!(row(organization.id).await?.is_none());
    assert_eq!(OrganizationIntegration::query().count().await?, 1);
    assert!(http.sent().is_empty());

    Ok(())
}
