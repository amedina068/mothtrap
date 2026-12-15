//! The discovery files for agents and the API reference. Ported from `AgentDocsTest` and
//! `ApiDocsAccessTest` (php-final). `llms.txt` and `skill.md` must be the text that the PHP app
//! rendered for the same URL. The command lines in them use the `rustybar <command>` form.

use app::models::{Organization, OrganizationUser, Role, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/mcp/{name}", env!("CARGO_MANIFEST_DIR")))
        .expect("the fixture exists")
}

#[laravel::test]
async fn llms_txt_is_the_text_of_the_fixture(app: Application) {
    let response = app.get("/llms.txt").await;

    response
        .assert_ok()
        .assert_header("content-type", "text/plain; charset=UTF-8");
    assert_eq!(response.text(), fixture("golden-llms.txt"));
}

#[laravel::test]
async fn llms_txt_lists_every_tool_every_ability_and_the_install_line(app: Application) {
    let text = app.get("/llms.txt").await.text();

    assert!(text.starts_with("# rustybar"));

    for server in [app::mcp::ServerKind::Product, app::mcp::ServerKind::Admin] {
        for tool in server.definitions() {
            let name = tool["name"].as_str().unwrap_or_default();
            assert!(text.contains(&format!("`{name}`")), "{name}");
        }
    }

    for ability in app::services::api_tokens::PRODUCT.iter().chain([&"instance_admin"]) {
        assert!(text.contains(&format!("`{ability}`")), "{ability}");
    }

    for line in [
        "rustybar:install --name=\"Your Name\" --email=you@example.com --with-token=agent --json",
        "http://localhost/mcp",
        "mcp:start rustybar-admin",
        "http://localhost/skill.md",
        "[API reference](http://localhost/docs/api)",
        "Only an owner can get it, it must be the only ability of the token, and it expires in 7 days or less.",
        "Each call adds a new comment.",
    ] {
        assert!(text.contains(line), "{line}");
    }
}

#[laravel::test]
async fn llms_txt_lists_only_commands_that_exist(app: Application) {
    let listed = app.command("list").await;

    for (name, _) in app::services::agent_docs::COMMANDS {
        listed.assert_output_contains(name);
    }
}

#[laravel::test]
async fn skill_md_is_an_agent_skill_with_the_server_workflow(app: Application) {
    let response = app.get("/skill.md").await;

    response
        .assert_ok()
        .assert_header("content-type", "text/markdown; charset=UTF-8");

    let text = response.text();
    assert_eq!(text, fixture("golden-skill.md"));
    assert!(text.starts_with("---\nname: rustybar\ndescription: "));
    assert!(text.contains(app::mcp::ServerKind::Product.instructions()));
    assert!(text.contains("claude mcp add --transport http rustybar http://localhost/mcp"));
}

#[laravel::test]
async fn a_guest_an_owner_and_a_member_can_read_the_api_reference(app: Application) -> laravel::Result<()> {
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await?;
    let owner = User::factory().create().await?;
    let member = User::factory().create().await?;

    for (user, role) in [(&owner, Role::Owner), (&member, Role::Member)] {
        create!(OrganizationUser {
            organization_id: organization.id,
            user_id: user.id,
            role,
        })
        .await?;
    }

    for url in ["/docs/api", "/docs/api.json"] {
        app.get(url).await.assert_ok();
        app.get(url).acting_as(&owner).await.assert_ok();
        app.get(url).acting_as(&member).await.assert_ok();
    }

    Ok(())
}

#[laravel::test]
async fn the_openapi_document_is_the_committed_file_with_the_url_of_this_instance(app: Application) {
    let document: Value = app.get("/docs/api.json").await.assert_ok().json();

    assert_eq!(document["servers"][0]["url"], "http://localhost/api/v1");

    // `openapi.yaml` is the source. The JSON copy must list the same paths in the same order.
    let yaml =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/api/openapi.yaml")).expect("the YAML file");
    let yaml_paths: Vec<&str> = yaml
        .lines()
        .filter(|line| (line.starts_with("  /") || line.starts_with("  '/")) && line.ends_with(':'))
        .map(|line| line.trim().trim_end_matches(':').trim_matches('\''))
        .collect();
    let json_paths: Vec<&str> = document["paths"]
        .as_object()
        .expect("paths")
        .keys()
        .map(String::as_str)
        .collect();

    assert_eq!(json_paths, yaml_paths);
    assert!(yaml.contains("Each request adds a new comment."));
}

#[laravel::test]
async fn each_link_in_llms_txt_and_skill_md_opens(app: Application) {
    let text = format!(
        "{}{}",
        app.get("/llms.txt").await.text(),
        app.get("/skill.md").await.text()
    );
    let links: Vec<&str> = text
        .split("](")
        .skip(1)
        .filter_map(|rest| rest.split(')').next())
        .filter(|link| link.starts_with("http"))
        .collect();

    assert!(links.contains(&"http://localhost/docs/api"));

    for link in links {
        let path = link.trim_start_matches("http://localhost");
        app.get(path).await.assert_ok();
    }
}
