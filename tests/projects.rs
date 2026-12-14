use app::actions::create_project::create_project;
use app::models::{Organization, OrganizationUser, Role, User};
use laravel::model::create;
use laravel::testing::prelude::*;

async fn member(role: Role) -> laravel::Result<(User, Organization)> {
    let user = User::factory().create().await?;
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await?;

    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role,
    })
    .await?;

    Ok((user, organization))
}

#[laravel::test]
async fn the_dashboard_route_redirects_to_the_projects(app: Application) -> laravel::Result<()> {
    let (user, _) = member(Role::Owner).await?;

    app.get("/dashboard")
        .acting_as(&user)
        .await
        .assert_redirect_to("/projects");

    Ok(())
}

#[laravel::test]
async fn the_project_list_shows_the_projects_of_the_organization(app: Application) -> laravel::Result<()> {
    let (user, organization) = member(Role::Admin).await?;
    let backend = create_project(&organization, "Backend", Some("laravel")).await?;
    create_project(&organization, "API", None).await?;

    let page = app.get("/projects").acting_as(&user).await.assert_ok().assert_inertia();

    page.component("projects/Index")
        .has_count("projects", 2)
        .equals("projects.0.name", "API")
        .equals("projects.1.id", backend.id)
        .equals("projects.1.slug", "backend")
        .equals("projects.1.platform", "laravel")
        .equals("can.create", true)
        .missing("stats")
        .deferred("default", &["stats"]);

    page.load_deferred_props()
        .await
        .has_count("stats", 2)
        .equals("stats.1.id", backend.id)
        .equals("stats.1.unresolved_count", 0)
        .equals("stats.1.events_24h", 0)
        .has_count("stats.1.sparkline", 24)
        .equals("stats.1.last_seen", json!(null));

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_create_a_project(app: Application) -> laravel::Result<()> {
    let (user, _) = member(Role::Member).await?;

    app.get("/projects")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("can.create", false)
        .equals("projects", json!([]))
        .equals("stats", json!([]));

    Ok(())
}

#[laravel::test]
async fn a_user_without_an_organization_sees_an_empty_list(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/projects")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("projects", json!([]))
        .equals("stats", json!([]))
        .equals("can.create", false)
        .equals("workspace", json!(null));

    Ok(())
}

#[laravel::test]
async fn each_page_shares_the_user_and_the_workspace(app: Application) -> laravel::Result<()> {
    let (user, organization) = member(Role::Owner).await?;
    let project = create_project(&organization, "Backend", None).await?;

    app.get("/projects")
        .acting_as(&user)
        .cookie("sidebar_state", "false")
        .await
        .assert_inertia()
        .equals("name", "rustybar")
        .equals(
            "auth.user",
            json!({ "id": user.id, "name": user.name, "email": user.email, "two_factor_enabled": false }),
        )
        .equals("sidebarOpen", false)
        .equals(
            "workspace.organization",
            json!({ "id": organization.id, "name": "Acme", "role": "owner" }),
        )
        .equals(
            "workspace.projects",
            json!([{ "id": project.id, "name": "Backend", "platform": null }]),
        )
        .equals("workspace.project", json!(null))
        .has("mail_health");

    Ok(())
}
