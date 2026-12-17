//! A sweep of the route table: each `/projects/{project}` route answers 404 to a user of another
//! organization. A new project route that forgets the access check fails this test.

mod support;

use app::models::{AlertRule, Environment, ProjectKey, Role};
use laravel::http::Method;
use laravel::testing::prelude::*;
use support::{NewIssue, add_environment, create_issue, workspace};

/// The routes that the sweep must find, so a change of the route prefix cannot make the sweep
/// test nothing.
const MIN_PROJECT_ROUTES: usize = 22;

#[laravel::test]
async fn each_project_route_answers_404_to_another_organization(app: Application) -> laravel::Result<()> {
    // The outsider is an owner, so a role that is too low is never the cause of the answer.
    let (outsider, _, _) = workspace(Role::Owner).await?;
    let (_, _, project) = workspace(Role::Owner).await?;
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
            .replace("{rule}", &rule.id.to_string());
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
                .acting_as(&outsider)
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
                "{method} {uri} must answer 404 to a user of another organization"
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
