//! The page "AI agents (MCP)": `GET /settings/agents` and `POST /settings/agents`. The page has the
//! commands of `mcp:connect`, and makes a token with the abilities of `mcp:connect --token=new`.

use app::actions::create_project::create_project;
use app::models::{Organization, OrganizationUser, PersonalAccessToken, Role, User};
use app::services::password_confirmation::CONFIRMED_AT;
use app::services::{api_tokens, mcp_connect};
use laravel::model::create;
use laravel::testing::prelude::*;

const PAGE: &str = "/settings/agents";

fn confirmed() -> serde_json::Value {
    json!({ CONFIRMED_AT: laravel::now().timestamp().as_second() })
}

#[laravel::test]
async fn the_page_needs_a_user_and_a_recent_password_confirmation(app: Application) -> laravel::Result<()> {
    app.get(PAGE).await.assert_redirect_to("/login");
    app.post(PAGE)
        .form([("client", "claude")])
        .await
        .assert_redirect_to("/login");

    let user = User::factory().create().await?;
    app.get(PAGE)
        .acting_as(&user)
        .await
        .assert_redirect_to("/user/confirm-password?return=%2Fsettings%2Fagents");
    app.post(PAGE)
        .acting_as(&user)
        .json(json!({ "client": "claude" }))
        .await
        .assert_status(StatusCode::LOCKED);
    assert_eq!(PersonalAccessToken::query().count().await?, 0);

    Ok(())
}

/// The page, the CLI and the agent docs have one source, so a command cannot differ.
#[laravel::test]
async fn the_page_has_the_commands_of_mcp_connect(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let response = app.get(PAGE).acting_as(&user).with_session(confirmed()).await;
    let page = response.assert_ok().assert_inertia();
    page.component("settings/Agents")
        .has_count("clients", mcp_connect::CLIENTS.len())
        .equals("agents", json!([]))
        .equals("tokenPlace", "<token>")
        .equals("expiry", "90d")
        .missing_flash("api_token");
    let clients = page.page().props["clients"].clone();
    let skill = app.get("/skill.md").await.text();

    for (index, client) in mcp_connect::CLIENTS.into_iter().enumerate() {
        let guide = &clients[index];
        assert_eq!(guide["id"], client);
        let line = mcp_connect::token_line(client, mcp_connect::TOKEN_PLACE);
        assert_eq!(guide["steps"][0]["code"], line);
        for other in mcp_connect::CLIENTS {
            // Each agent has its own variable, so no text of an agent names another one.
            let name = mcp_connect::token_env(other);
            assert_eq!(guide.to_string().contains(name), other == client, "{client}: {name}");
        }
        assert_eq!(
            line.matches("<token>").count(),
            1,
            "the page puts the token there one time"
        );

        let code = guide["steps"][1]["code"].as_str().expect("the code of the step");
        assert!(code.contains("http://localhost/mcp"), "{code}");
        assert!(!code.contains("<token>"), "{code}");

        // The text output has the lines of the page.
        let argument = format!("--client={client}");
        let output = app.command_args(["mcp:connect", argument.as_str()]).await;
        output.assert_successful().assert_output_contains(code);
        output.assert_output_contains(&line);
        assert!(guide["help"].as_str().is_some_and(|help| !help.is_empty()), "{client}");
        let note = guide["steps"][1]["note"].as_str().expect("the note of the step");
        output.assert_output_contains(&note.replace('`', ""));

        if client == "claude" {
            assert!(code.starts_with("claude mcp add --scope user "), "{code}");
            assert!(skill.contains(code), "{skill}");
        }
    }

    Ok(())
}

/// The commands in the documents are the commands of the app.
#[test]
fn the_readme_and_install_md_have_the_command_of_the_app() {
    let command = mcp_connect::claude_line("https://errors.example.com/mcp");

    for (name, text) in [
        ("README.md", include_str!("../README.md")),
        ("INSTALL.md", include_str!("../INSTALL.md")),
    ] {
        assert!(text.replace(" \\\n  ", " ").contains(&command), "{name}");
        assert!(!text.contains("claude mcp add --transport"), "{name}");
        // The product server is in each session, so the documents do not add the admin server.
        assert!(text.contains("claude --strict-mcp-config --mcp-config '{"), "{name}");
        assert!(!text.contains("claude mcp add mothtrap-admin"), "{name}");
    }
}

#[laravel::test]
async fn a_member_makes_one_token_for_all_the_projects_of_the_member(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut slugs = Vec::new();
    for (name, slug) in [("Acme", "acme"), ("Other", "other")] {
        let organization = create!(Organization { name: name, slug: slug }).await?;
        create!(OrganizationUser {
            organization_id: organization.id,
            user_id: user.id,
            role: Role::Member,
        })
        .await?;
        slugs.push(create_project(&organization, &format!("{name} shop"), None).await?.slug);
    }

    let created = app
        .post(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .header("x-inertia", "true")
        .json(json!({ "client": "claude" }))
        .await;
    created.assert_redirect_to(PAGE);

    let response = app.get(PAGE).acting_as(&user).with_cookies_from(&created).await;
    let page = response.assert_inertia();
    page.flash("api_token.name", "Claude Code")
        .has_count("agents", 1)
        .equals("agents.0.name", "Claude Code")
        .equals("agents.0.last_used_at", json!(null))
        .missing("agents.0.value")
        .missing("agents.0.token");
    let value = page.page().flash["api_token"]["value"]
        .as_str()
        .expect("the flash has the value")
        .to_owned();

    let token = api_tokens::authenticate(&value).await?.expect("the value works");
    assert_eq!(token.user.id, user.id);
    assert_eq!(token.abilities, api_tokens::AGENT);
    for ability in ["issues:delete", "projects:write", "releases:write"] {
        assert!(!token.allows(ability), "{ability}");
    }
    let expires_at = token.token.expires_at.expect("the token expires");
    let expected = laravel::now().timestamp().checked_add((90 * 24).hours())?;
    assert!((expires_at.as_second() - expected.as_second()).abs() < 60);

    // One connection opens the projects of each organization.
    let projects = app
        .post("/mcp")
        .token(&value)
        .header("accept", "application/json, text/event-stream")
        .json(json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "list-projects", "arguments": {} },
        }))
        .await
        .text();
    for slug in &slugs {
        assert!(projects.contains(slug.as_str()), "{slug}: {projects}");
    }

    // The page shows that the agent used the token, and never shows the value again.
    let next = app.get(PAGE).acting_as(&user).with_cookies_from(&response).await;
    next.assert_inertia()
        .missing_flash("api_token")
        .has("agents.0.last_used_at");
    assert_ne!(
        next.assert_inertia().page().props["agents"][0]["last_used_at"],
        json!(null)
    );
    assert!(!next.text().contains(&value));

    Ok(())
}

#[laravel::test]
async fn the_page_lists_only_the_agent_tokens_that_work(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let agent: Vec<String> = api_tokens::AGENT.iter().map(|item| (*item).to_owned()).collect();
    let yesterday = laravel::now().timestamp().checked_sub(24.hours())?;

    for (owner, name, abilities, expires_at) in [
        (&user, "mcp-codex", agent.clone(), None),
        (&user, "ci", vec!["releases:write".to_owned()], None),
        (&other, "not mine", agent.clone(), None),
    ] {
        api_tokens::create_token(owner, name, &abilities, expires_at)
            .await?
            .expect("the token request is valid");
    }
    create!(PersonalAccessToken {
        tokenable_type: api_tokens::USER_TYPE,
        tokenable_id: user.id.get(),
        name: "old",
        token: api_tokens::hash("secret"),
        abilities: Some(serde_json::to_string(&agent)?),
        expires_at: Some(yesterday),
    })
    .await?;

    app.get(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_inertia()
        .has_count("agents", 1)
        .equals("agents.0.name", "mcp-codex");

    app.post(PAGE)
        .acting_as(&user)
        .with_session(confirmed())
        .from(PAGE)
        .header("x-inertia", "true")
        .json(json!({ "client": "vim" }))
        .await
        .assert_invalid(&["client"]);

    Ok(())
}
