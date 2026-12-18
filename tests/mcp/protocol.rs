//! The MCP wire protocol of `/mcp` and `/mcp/admin` against the transcripts of the PHP app.
//!
//! `tests/fixtures/mcp/golden-transcripts.json` holds the requests and the answers of the php-final
//! app (`laravel/mcp` v1.4.0), recorded over HTTP. The command texts in it use the
//! `Mothtrap <command>` form of the Rust app. Each case here sends the same request to the
//! Rust app and compares the status, the content type, the `WWW-Authenticate` header and the
//! body byte for byte. A few cases hold keys or times of the PHP database, so they compare the
//! shape instead.
//!
//! v0.4.0 added the `rustybar` object (`url`, `server_key`, `server_key_hint`, `browser_key`) to
//! the two project cases of the transcripts. A list has no server key (null), because the database
//! holds only its digest. The other values are zeros, because these cases compare only the shape. The project of the recording also gets the legacy keys, because a new project gets
//! only the Mothtrap keys. The objects also have `browser_key_allowed_origins`, an empty list for
//! a browser key with no allowed origins.

use std::sync::LazyLock;

use crate::support::{NewIssue, create_issue};
use app::actions::create_project::create_project;
use app::actions::project_keys;
use app::models::{Organization, OrganizationUser, PersonalAccessToken, Role, User};
use app::services::api_tokens;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

static TRANSCRIPTS: LazyLock<Value> = LazyLock::new(|| {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/mcp/golden-transcripts.json"
    );

    serde_json::from_str(&std::fs::read_to_string(path).expect("the transcripts exist")).expect("JSON")
});

/// The cases whose body holds a key or a time of the PHP database. They compare the shape only.
const SHAPE_ONLY: [&str; 2] = ["tool_list_projects", "new_protocol_tool_call"];

/// The streamed answer: PHP wrote it to stdout, so the transcript has no body.
const STREAMED: [&str; 1] = ["new_protocol_listen"];

struct Tokens {
    full: String,
    read: String,
    admin: String,
}

/// The owner, the organization, the project and the issue of `CreatesOwner`, and the three
/// tokens of the recording: `*`, `issues:read`, and `instance_admin` for one day.
async fn setup() -> laravel::Result<Tokens> {
    let mut owner = create!(User::factory() {
        name: "Olive Owner",
        email: "owner@example.com",
    })
    .await?;
    update!(owner { is_owner: true }).await?;
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await?;
    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: owner.id,
        role: Role::Owner,
    })
    .await?;
    let project = create_project(&organization, "Shop", None).await?;
    project_keys::create_legacy_keys(project.id).await?;
    create_issue(project.id, NewIssue::default()).await?;

    let secret = "golden-full-token-secret";
    let full = create!(PersonalAccessToken {
        tokenable_type: api_tokens::USER_TYPE,
        tokenable_id: owner.id.get(),
        name: "agent",
        token: api_tokens::hash(secret),
        abilities: Some("[\"*\"]".to_owned()),
    })
    .await?;
    let read = api_tokens::create_token(&owner, "reader", &["issues:read".to_owned()], None)
        .await?
        .expect("a valid token request")
        .plain_text;
    let tomorrow = laravel::now().timestamp().checked_add(24.hours())?;
    let admin = api_tokens::create_token(&owner, "admin", &["instance_admin".to_owned()], Some(tomorrow))
        .await?
        .expect("a valid token request")
        .plain_text;

    Ok(Tokens {
        full: format!("{}|{secret}", full.id),
        read,
        admin,
    })
}

fn admin_app() -> Application {
    app::testing::configure().with_env("MCP_ADMIN_ENABLED", "true").create()
}

/// The token that the recording sent for the case.
fn token_of<'a>(tokens: &'a Tokens, name: &str, request: &'a Value) -> Option<&'a str> {
    match name {
        "tools_list_read" | "hidden_tool_call" => return Some(&tokens.read),
        "admin_token_on_product" => return Some(&tokens.admin),
        "product_token_on_admin" => return Some(&tokens.full),
        _ => {}
    }

    match request["token"].as_str()? {
        "set" if request["path"] == "/mcp/admin" => Some(&tokens.admin),
        "set" => Some(&tokens.full),
        other => Some(other),
    }
}

async fn replay(app: &Application, tokens: &Tokens, name: &str) {
    let case = &TRANSCRIPTS[name];
    let request = &case["request"];
    let expected = &case["response"];
    let body = match &request["body"] {
        Value::String(raw) => raw.clone(),
        other => other.to_string(),
    };
    let mut pending = app.post(request["path"].as_str().unwrap_or("/mcp"));

    for (header, value) in request["headers"].as_object().into_iter().flatten() {
        pending = pending.header(header.as_str(), value.as_str().unwrap_or_default());
    }

    if let Some(token) = token_of(tokens, name, request) {
        pending = pending.token(token);
    }

    let response = pending.body(body).await;

    response.assert_status(expected["status"].as_u64().unwrap_or_default() as u16);

    if let Some(content_type) = expected["content_type"].as_str() {
        let media = content_type.split(';').next().unwrap_or_default();
        response.assert_header_contains("content-type", media);
    }

    if let Some(challenge) = expected["www_authenticate"].as_str() {
        response.assert_header("www-authenticate", challenge);
    }

    let text = response.text();

    if STREAMED.contains(&name) {
        assert!(
            text.contains("notifications\\/subscriptions\\/acknowledged"),
            "{name}: {text}"
        );
        assert!(text.contains("\"resultType\":\"complete\""), "{name}: {text}");
        return;
    }

    // The PHP app sent `serverInfo.version` 1.0.0. The Rust app sends its own version.
    let want = expected["body"]
        .as_str()
        .unwrap_or_default()
        .replace("{{app_version}}", env!("CARGO_PKG_VERSION"));

    if SHAPE_ONLY.contains(&name) {
        let got: Value = serde_json::from_str(&text).expect("JSON");
        let want: Value = serde_json::from_str(&want).expect("JSON");
        assert_eq!(shape(&got), shape(&want), "{name}");
        return;
    }

    assert_eq!(text, want, "{name}");
}

/// The keys and the value types, with no values. A string of JSON counts as its JSON.
fn shape(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(map.iter().map(|(key, value)| (key.clone(), shape(value))).collect()),
        Value::Array(items) => Value::Array(items.iter().map(shape).collect()),
        Value::String(text) => match serde_json::from_str::<Value>(text) {
            Ok(inner @ (Value::Object(_) | Value::Array(_))) => shape(&inner),
            _ => json!("string"),
        },
        Value::Number(_) => json!("number"),
        Value::Bool(_) => json!("bool"),
        Value::Null => Value::Null,
    }
}

macro_rules! golden {
    ($($name:ident),* $(,)?) => {
        $(
            #[laravel::test(app = admin_app)]
            async fn $name(app: Application) -> laravel::Result<()> {
                let tokens = setup().await?;
                replay(&app, &tokens, stringify!($name)).await;

                Ok(())
            }
        )*
    };
}

golden!(
    initialize,
    initialize_old_version,
    initialize_unknown_version,
    notification_initialized,
    ping,
    tools_list_full,
    tools_list_read,
    tools_list_bad_cursor,
    tools_list_per_page,
    tools_list_cursor,
    tools_list_per_page_string,
    unknown_method,
    resources_list,
    prompts_list,
    unknown_tool,
    missing_tool_name,
    arguments_not_object,
    hidden_tool_call,
    tool_invalid_arguments,
    tool_list_projects,
    tool_issue_not_found,
    tool_bad_cursor,
    invalid_json,
    batch_array,
    empty_array,
    no_jsonrpc,
    bad_id,
    null_id,
    params_list,
    notification_bad,
    discover_new_protocol,
    new_protocol_tools_list,
    new_protocol_tool_call,
    new_protocol_initialize,
    new_protocol_missing_caps,
    new_protocol_bad_version,
    new_protocol_no_headers,
    new_protocol_listen,
    header_method_mismatch,
    header_legacy_bad_version,
    header_legacy_new_version,
    origin_refused,
    origin_localhost,
    no_token,
    bad_token,
    admin_token_on_product,
    product_token_on_admin,
    admin_tools_list,
    admin_initialize,
    admin_revoke_preview,
    admin_revoke_absent,
    admin_invalid_arguments,
);

#[laravel::test]
async fn get_and_delete_answer_405_with_no_token(app: Application) -> laravel::Result<()> {
    app.get("/mcp").await.assert_status(405).assert_header("allow", "POST");
    app.delete("/mcp")
        .await
        .assert_status(405)
        .assert_header("allow", "POST");

    Ok(())
}

#[laravel::test]
async fn the_admin_route_exists_only_when_enabled(app: Application) -> laravel::Result<()> {
    let tokens = setup().await?;

    app.post("/mcp/admin")
        .token(&tokens.admin)
        .header("content-type", "application/json")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
        .await
        .assert_status(404);
    app.get("/mcp/admin").await.assert_status(404);

    Ok(())
}

#[laravel::test]
async fn a_session_alone_gets_401(app: Application) -> laravel::Result<()> {
    setup().await?;
    let owner = User::query().first().await?.expect("the owner");

    app.post("/mcp")
        .acting_as(&owner)
        .header("content-type", "application/json")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
        .await
        .assert_status(401)
        .assert_exact_json(json!({ "message": "Unauthenticated." }));

    Ok(())
}

#[laravel::test(app = admin_app)]
async fn a_long_admin_token_or_a_star_token_is_not_an_admin_token(app: Application) -> laravel::Result<()> {
    let tokens = setup().await?;
    let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

    // A `*` token answers every product ability, but it is not an admin token.
    app.post("/mcp/admin")
        .token(&tokens.full)
        .header("content-type", "application/json")
        .body(ping)
        .await
        .assert_status(403);

    // An admin token that lives longer than 7 days is refused.
    let id: i64 = tokens
        .admin
        .split('|')
        .next()
        .unwrap_or_default()
        .parse()
        .unwrap_or_default();
    let mut row = PersonalAccessToken::find(id).await?.expect("the admin token");
    let late = laravel::now().timestamp().checked_add((30 * 24).hours())?;
    update!(row { expires_at: Some(late) }).await?;

    app.post("/mcp/admin")
        .token(&tokens.admin)
        .header("content-type", "application/json")
        .body(ping)
        .await
        .assert_status(403);

    Ok(())
}

#[laravel::test]
async fn the_stdio_command_refuses_an_unknown_server(app: Application) {
    app.command("mcp:start nope")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("MCP Server with name [nope] not found.");
}

#[test]
fn a_message_escapes_slashes_as_php_does() {
    assert_eq!(app::mcp::protocol::encode(&json!({ "a": "b/c" })), r#"{"a":"b\/c"}"#);
}

#[laravel::test]
async fn the_server_reads_no_body_before_the_token_check(app: Application) -> laravel::Result<()> {
    let tokens = setup().await?;
    // A body over the 1 MiB limit of MCP: the token check answers before the body is read.
    let large = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"ping","pad":"{}"}}"#,
        "x".repeat(1536 * 1024)
    );

    app.post("/mcp")
        .header("content-type", "application/json")
        .body(large.clone())
        .await
        .assert_status(401)
        .assert_header("www-authenticate", "Bearer realm=\"mcp\", error=\"invalid_token\"");
    app.post("/mcp")
        .token("1|not-a-token")
        .header("content-type", "application/json")
        .body(large.clone())
        .await
        .assert_status(401);

    // A header that does not match the body: a caller with no token gets 401, not the header error.
    app.post("/mcp")
        .header("content-type", "application/json")
        .header("mcp-method", "tools/list")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
        .await
        .assert_status(401);

    // A valid token gets 413 over the limit, and keeps the header error of laravel/mcp.
    app.post("/mcp")
        .token(&tokens.full)
        .header("content-type", "application/json")
        .body(large)
        .await
        .assert_status(413);
    app.post("/mcp")
        .token(&tokens.full)
        .header("content-type", "application/json")
        .header("mcp-method", "tools/list")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
        .await
        .assert_status(400);

    Ok(())
}

/// The MCP servers use shared code from `services`, never from the console commands.
#[test]
fn the_mcp_code_imports_nothing_from_the_console_commands() {
    use std::fs;
    use std::path::Path;

    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mcp")];

    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();

            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let text = fs::read_to_string(&path).unwrap();

                assert!(
                    !text.contains("crate::console"),
                    "{} imports a console module",
                    path.display()
                );
            }
        }
    }
}
