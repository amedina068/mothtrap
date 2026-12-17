//! The public docs for agents and API clients: `/llms.txt`, `/skill.md`, the `OpenAPI` document at
//! `/docs/api.json` and its reference page at `/docs/api`. The PHP app served all four with no
//! login, so they stay public. They hold no secret.
//!
//! `/docs/migrate` is public too. The `Link` header of the deprecated Sentry and Rollbar routes
//! points to it, and it links to the migration guides.

use std::fmt::Write as _;
use std::sync::LazyLock;

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::services::{agent_docs, app_url};
use crate::support::html::escape;

/// The committed `OpenAPI` document. `docs/api/openapi.yaml` is the source, and a test checks that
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

/// The `OpenAPI` document with the API URL of this instance.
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

            let _ = writeln!(
                rows,
                "<section><h2><code>{} /api/v1{}</code> {}</h2><p>{}</p></section>",
                escape(&method.to_uppercase()),
                escape(path),
                escape(summary),
                escape(description).replace('\n', "<br>"),
            );
        }
    }

    let description = document["info"]["description"].as_str().unwrap_or_default();
    let page = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>rustybar API reference</title>\n</head>\n<body>\n<header><h1>rustybar API reference</h1></header>\n<main>\n<p>{}</p>\n<p><a href=\"/docs/api.json\">OpenAPI document (JSON)</a></p>\n{rows}</main>\n</body>\n</html>\n",
        escape(description).replace('\n', "<br>"),
    );

    (StatusCode::OK, [("content-type", "text/html; charset=UTF-8")], page).into_response()
}

/// The migration guides in the repository. The page at `/docs/migrate` links to them.
pub const MIGRATION_GUIDES: [(&str, &str); 2] = [
    (
        "Move from Rollbar",
        "https://github.com/amedina068/rustybar/blob/main/docs/migrate/from-rollbar.md",
    ),
    (
        "Move from Sentry",
        "https://github.com/amedina068/rustybar/blob/main/docs/migrate/from-sentry.md",
    ),
];

/// `GET /docs/migrate`: the page of the `Link` header of the deprecated routes, with a link to
/// each migration guide.
pub async fn migrate() -> Response {
    let mut links = String::new();
    for (title, url) in MIGRATION_GUIDES {
        let _ = writeln!(links, "<li><a href=\"{}\">{}</a></li>", escape(url), escape(title));
    }
    let page = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>Move to the rustybar SDKs</title>\n</head>\n<body>\n<header><h1>Move to the rustybar SDKs</h1></header>\n<main>\n<p>The Sentry and Rollbar SDKs are deprecated. v1.0.0 removes the Sentry and Rollbar routes. Move each app to a rustybar SDK before you upgrade to v1.0.0.</p>\n<ul>\n{links}</ul>\n</main>\n</body>\n</html>\n"
    );

    (StatusCode::OK, [("content-type", "text/html; charset=UTF-8")], page).into_response()
}
