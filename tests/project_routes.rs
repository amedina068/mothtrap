//! A sweep of the route table: each `/projects/{project}` route of the web and each project or
//! issue route of the REST API answers 404 to a user of another organization, and to a member of the
//! organization who is not in a team of the restricted project. The API sweep sends
//! each path form: the project id, slug and `organization%2Fslug`, and the issue id and short id. A
//! new route that forgets the access check fails this test.

mod support;

use app::actions::teams;
use app::models::{AlertRule, Environment, IssueTicket, Organization, Project, ProjectKey, Release, Role, User};
use app::services::api_tokens::{
    self, ISSUES_DELETE, ISSUES_READ, ISSUES_WRITE, PROJECTS_READ, PROJECTS_WRITE, RELEASES_READ, RELEASES_WRITE,
};
use laravel::db::{self, values};
use laravel::http::Method;
use laravel::model::create;
use laravel::testing::prelude::*;
use support::{
    NewIssue, add_environment, create_discarded_group, create_event, create_issue, fixture, member_of, workspace,
};

/// The routes that the sweep must find, so a change of the route prefix cannot make the sweep
/// test nothing.
const MIN_PROJECT_ROUTES: usize = 25;

/// The project and issue routes of the REST API that the sweep must find.
const MIN_API_ROUTES: usize = 20;

#[laravel::test]
async fn each_project_route_answers_404_to_another_organization(app: Application) -> laravel::Result<()> {
    // The outsider is an owner, so a role that is too low is never the cause of the answer.
    let (outsider, _, _) = workspace(Role::Owner).await?;
    let (_, _, project) = workspace(Role::Owner).await?;

    sweep_the_web(&app, &outsider, &project).await
}

#[laravel::test]
async fn each_project_route_answers_404_to_a_member_of_another_team(app: Application) -> laravel::Result<()> {
    let (_, organization, project) = workspace(Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;
    restrict_to_another_team(&organization, &project).await?;

    sweep_the_web(&app, &member, &project).await
}

/// Restricts the project to a team with one other member.
async fn restrict_to_another_team(organization: &Organization, project: &Project) -> laravel::Result<()> {
    let other = member_of(organization, Role::Member).await?;
    let team = teams::create(organization, "Payments", &[other.id]).await?;

    teams::set_project_access(project, true, &[team.id]).await
}

/// Each `/projects/{project}` route answers 404 to the outsider.
async fn sweep_the_web(app: &Application, outsider: &User, project: &Project) -> laravel::Result<()> {
    let issue = create_issue(project.id, NewIssue::default()).await?;
    add_environment(project.id, "production", false).await?;
    let key = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id))
        .first()
        .await?
        .expect("a new project has keys");
    let rule = AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id))
        .first()
        .await?
        .expect("a new project has an alert rule");
    let environment = Environment::query()
        .filter(Environment::project_id.eq(project.id))
        .first()
        .await?
        .expect("the environment exists");
    let ticket = create!(IssueTicket {
        issue_id: issue,
        project_id: project.id,
        provider: "github",
        external_id: "github.com/acme/shop#1",
        external_key: "acme/shop#1",
        url: "https://github.com/acme/shop/issues/1",
        title: "acme/shop#1",
        linked: true,
    })
    .await?;
    let release = create!(Release {
        project_id: project.id,
        version: "1.0.0",
    })
    .await?;
    let group = create_discarded_group(project.id, "Error: poll").await?;
    let confirmed_at = laravel::now().timestamp().as_second();

    let mut checked = Vec::new();

    for route in app.routes().iter() {
        if !route.uri.starts_with("/projects/{project}") {
            continue;
        }

        let uri = route
            .uri
            .replace("{project}", &project.id.to_string())
            .replace("{issue}", &issue.to_string())
            .replace("{key}", &key.id.to_string())
            .replace("{environment}", &environment.id.to_string())
            .replace("{rule}", &rule.id.to_string())
            .replace("{channel}", "1")
            .replace("{ticket}", &ticket.id.to_string())
            .replace("{release}", &release.id.to_string())
            .replace("{group}", &group.to_string());
        assert!(
            !uri.contains('{'),
            "{uri}: the sweep has no value for a parameter of this route. Add one."
        );

        for method in route
            .methods
            .iter()
            .filter(|method| !matches!(method.as_str(), "HEAD" | "OPTIONS"))
        {
            let method = Method::from_bytes(method.as_bytes()).expect("a route method");
            let request = app
                .request(method.clone(), &uri)
                .acting_as(outsider)
                .with_session(json!({ "auth.password_confirmed_at": confirmed_at }));
            let request = if method == Method::GET {
                request
            } else {
                request.json(json!({}))
            };
            let response = request.await;

            assert_eq!(
                response.status(),
                StatusCode::NOT_FOUND,
                "{method} {uri} must answer 404 to a user with no access"
            );
            checked.push(format!("{method} {}", route.uri));
        }
    }

    assert!(
        checked.len() >= MIN_PROJECT_ROUTES,
        "the sweep found only {} project routes: {checked:?}",
        checked.len()
    );

    Ok(())
}

#[laravel::test]
async fn each_api_project_and_issue_route_answers_404_to_another_organization(app: Application) -> laravel::Result<()> {
    // The organization of the outsider has no project, so the slug of the project is unique.
    let outsider_organization = create!(Organization {
        name: "Outsider",
        slug: "outsider",
    })
    .await?;
    let outsider = member_of(&outsider_organization, Role::Owner).await?;
    let (_, organization, project) = workspace(Role::Owner).await?;

    sweep_the_api(&app, &outsider, &organization, &project).await
}

#[laravel::test]
async fn each_api_project_and_issue_route_answers_404_to_a_member_of_another_team(
    app: Application,
) -> laravel::Result<()> {
    let (_, organization, project) = workspace(Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;
    restrict_to_another_team(&organization, &project).await?;

    sweep_the_api(&app, &member, &organization, &project).await
}

/// Each project and issue route of the REST API answers 404 to a token of the outsider.
async fn sweep_the_api(
    app: &Application,
    outsider: &User,
    organization: &Organization,
    project: &Project,
) -> laravel::Result<()> {
    let abilities = [
        ISSUES_READ,
        ISSUES_WRITE,
        ISSUES_DELETE,
        PROJECTS_READ,
        PROJECTS_WRITE,
        RELEASES_READ,
        RELEASES_WRITE,
    ]
    .map(str::to_owned);
    let token = api_tokens::create_token(outsider, "sweep", &abilities, None)
        .await?
        .expect("a valid token request")
        .plain_text;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let (_, event) = create_event(issue, fixture("message-only")).await?;
    let release = create!(Release {
        project_id: project.id,
        version: "1.0.0",
    })
    .await?;
    let group = create_discarded_group(project.id, "Error: poll").await?;
    let rule = AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id))
        .first()
        .await?
        .expect("a new project has an alert rule");
    let source_map = db::table("source_maps")
        .insert_get_id(
            values! {
                project_id: project.id,
                release_id: release.id,
                name: "~/app.js.map",
                source_file: "~/app.js",
                sha256: "0".repeat(64),
                size: 10,
            },
            "id",
        )
        .await?;

    let mut checked = Vec::new();

    for route in app.routes().iter() {
        if !route.uri.starts_with("/api/v1/projects/{project}") && !route.uri.starts_with("/api/v1/issues/{issue}") {
            continue;
        }

        let forms = [
            (project.id.to_string(), issue.to_string()),
            (project.slug.clone(), format!("MOTH-{issue}")),
            (
                format!("{}%2F{}", organization.slug, project.slug),
                format!("moth-{issue}"),
            ),
        ];

        for (project_form, issue_form) in forms {
            let uri = route
                .uri
                .replace("{project}", &project_form)
                .replace("{issue}", &issue_form)
                .replace("{event}", &event)
                .replace("{release}", &release.id.to_string())
                .replace("{rule}", &rule.id.to_string())
                .replace("{source_map}", &source_map.to_string())
                .replace("{group}", &group.to_string());
            assert!(
                !uri.contains('{'),
                "{uri}: the sweep has no value for a parameter of this route. Add one."
            );

            for method in route
                .methods
                .iter()
                .filter(|method| !matches!(method.as_str(), "HEAD" | "OPTIONS"))
            {
                let method = Method::from_bytes(method.as_bytes()).expect("a route method");
                let request = app.request(method.clone(), &uri).token(&token);
                let request = if method == Method::GET {
                    request
                } else {
                    request.json(json!({}))
                };
                let response = request.await;

                assert_eq!(
                    response.status(),
                    StatusCode::NOT_FOUND,
                    "{method} {uri} must answer 404 to a token with no access"
                );
                checked.push(format!("{method} {uri}"));
            }
        }
    }

    assert!(
        checked.len() >= MIN_API_ROUTES,
        "the sweep found only {} API routes: {checked:?}",
        checked.len()
    );

    Ok(())
}
