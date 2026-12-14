//! The public docs for agents and API clients: `/llms.txt`, `/skill.md`, the OpenAPI document at
//! `/docs/api.json` and its reference page at `/docs/api`. The PHP app served all four with no
//! login, so they stay public. They hold no secret.

use std::sync::LazyLock;

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::services::{agent_docs, app_url};

/// The committed OpenAPI document. `docs/api/openapi.yaml` is the source, and a test checks that
/// both files list the same paths.
static OPENAPI: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../docs/api/openapi.json")).expect("docs/api/openapi.json is JSON")
});

/// `GET /llms.txt`.
pub async fn llms() -> Response {
    text(agent_docs::llms_txt(&app_url::root()), "text/plain; charset=UTF-8")
}

/// `GET /skill.md`.
pub async fn skill() -> Response {
    text(agent_docs::skill_md(&app_url::root()), "text/markdown; charset=UTF-8")
}

fn text(body: String, content_type: &'static str) -> Response {
    (StatusCode::OK, [("content-type", content_type)], body).into_response()
}

/// The OpenAPI document with the API URL of this instance.
pub fn document() -> Value {
    let mut document = OPENAPI.clone();
    document["servers"] = json!([{ "url": format!("{}/api/v1", app_url::root()), "description": "This instance" }]);

    document
}

/// `GET /docs/api.json`.
pub async fn openapi() -> Response {
    Json(document()).into_response()
}

/// `GET /docs/api`: each operation of the REST API with its summary, and a link to the document.
pub async fn reference() -> Response {
    let document = document();
    let mut rows = String::new();

    for (path, operations) in document["paths"].as_object().into_iter().flatten() {
        for (method, operation) in operations.as_object().into_iter().flatten() {
            let summary = operation["summary"].as_str().unwrap_or_default();
            let description = operation["description"].as_str().unwrap_or_default();

            rows.push_str(&format!(
                "<section><h2><code>{} /api/v1{}</code> {}</h2><p>{}</p></section>\n",
                escape(&method.to_uppercase()),
                escape(path),
                escape(summary),
                escape(description).replace('\n', "<br>"),
            ));
        }
    }

    let description = document["info"]["description"].as_str().unwrap_or_default();
    let page = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>rustybar API reference</title>\n</head>\n<body>\n<header><h1>rustybar API reference</h1></header>\n<main>\n<p>{}</p>\n<p><a href=\"/docs/api.json\">OpenAPI document (JSON)</a></p>\n{rows}</main>\n</body>\n</html>\n",
        escape(description).replace('\n', "<br>"),
    );

    (StatusCode::OK, [("content-type", "text/html; charset=UTF-8")], page).into_response()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
