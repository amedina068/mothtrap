//! The size of the answers of the product tools, with a typical event and with the largest text.

use crate::support::*;
use app::mcp::Caller;
use app::mcp::ToolOutput;
use app::models::Role;
use app::services::api_tokens;
use laravel::testing::prelude::*;
use serde_json::Value;

/// An event of a framework app: 60 frames (12 of the app), each with 11 source lines and 6
/// variables, and 60 breadcrumbs with SQL.
fn typical_event() -> Value {
    let frames: Vec<Value> = (0..60)
        .map(|index| {
            let in_app = index % 5 == 0;
            let folder = if in_app { "app/Services" } else { "vendor/acme/framework/src/Pipeline" };
            let line = format!("        return $this->handler{index}->process($request, fn ($next) => $next($request));");

            json!({
                "filename": format!("{folder}/Handler{index}.php"),
                "abs_path": format!("/var/www/html/{folder}/Handler{index}.php"),
                "module": format!("App\\Services\\Handler{index}"),
                "function": format!("App\\Services\\Handler{index}::process"),
                "lineno": 40 + index,
                "in_app": in_app,
                "pre_context": vec![line.clone(); 5],
                "context_line": line,
                "post_context": vec![line.clone(); 5],
                "vars": { "request": "Illuminate\\Http\\Request", "next": "Closure", "id": index, "email": "[Filtered]" },
            })
        })
        .collect();
    let breadcrumbs: Vec<Value> = (0..60)
        .map(|index| {
            json!({
                "timestamp": "2026-12-24T10:00:00Z",
                "type": "query",
                "category": "db.sql.query",
                "level": "info",
                "message": format!("select * from \"orders\" where \"orders\".\"customer_id\" = ? and \"orders\".\"id\" = {index} limit 1"),
                "data": { "connection": "pgsql", "time_ms": 1.25 },
            })
        })
        .collect();
    let mut event = fixture("message-only");
    event["exception"] = json!({ "values": [{
        "type": "RuntimeException",
        "value": "Invoice 1042 has no customer email.",
        "stacktrace": { "frames": frames },
    }] });
    event["breadcrumbs"] = json!(breadcrumbs);
    event["request"] = json!({
        "method": "POST",
        "url": "https://shop.example.com/checkout",
        "headers": { "Accept": "application/json", "User-Agent": "Mozilla/5.0 (X11; Linux x86_64)" },
        "data": { "cart": 7 },
    });

    event
}

#[laravel::test]
async fn a_typical_issue_is_at_most_24000_characters(_app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    create_event(issue, typical_event()).await?;
    let token = api_tokens::create_token(&user, "agent", &["issues:read".to_owned()], None)
        .await?
        .expect("a valid token request")
        .plain_text;
    let caller = Caller::http(api_tokens::authenticate(&token).await?.expect("the token works"));
    let arguments = json!({ "issue_id": issue });
    let output = app::mcp::product::call(&caller, "get-issue", arguments.as_object().expect("an object")).await;
    let ToolOutput::Structured(answer) = output else {
        panic!("a result: {output:?}");
    };
    let size = answer.to_string().chars().count();
    println!("get-issue of a typical event: {size} characters");
    for (key, value) in answer["untrusted_event_data"].as_object().expect("an object") {
        println!("  {key}: {}", value.to_string().chars().count());
    }

    assert!(size <= 24_000, "{size} characters");

    Ok(())
}
