//! The public docs for agents and API clients: `/llms.txt`, `/skill.md`, the `OpenAPI` document at
//! `/docs/api.json` and its reference page at `/docs/api`. The PHP app served these four with no
//! login, so they stay public. The `OpenAPI` document of the ingest protocol v1 at
//! `/docs/ingest-v1.json` and the Postman collection at `/docs/postman.json` are public too. They
//! hold no secret.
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

/// The committed `OpenAPI` document of the ingest protocol v1. `docs/api/ingest-v1.openapi.yaml`
/// is the source.
static INGEST_OPENAPI: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../docs/api/ingest-v1.openapi.json"))
        .expect("docs/api/ingest-v1.openapi.json is JSON")
});

/// The JSON Schema of a batch. The ingest document refers to it as a file.
static BATCH_SCHEMA: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../docs/ingest-v1.schema.json"))
        .expect("docs/ingest-v1.schema.json is JSON")
});

/// The committed Postman collection. `scripts/postman.mjs` makes it from the two documents.
static POSTMAN: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../docs/api/mothtrap.postman_collection.json"))
        .expect("docs/api/mothtrap.postman_collection.json is JSON")
});

/// The reference of the batch schema in the ingest document, relative to `docs/api/`.
pub const BATCH_SCHEMA_FILE: &str = "../ingest-v1.schema.json";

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

/// The `OpenAPI` document of the ingest protocol v1, with the URL of this instance. A client
/// cannot open the schema file of the repo, so the batch schema goes into the document: the
/// schema is `components.schemas.Batch`, and each of its `$defs` is a schema next to it.
pub fn ingest_document() -> Value {
    let mut document = INGEST_OPENAPI.clone();
    document["servers"] =
        json!([{ "url": format!("{}/api/ingest/v1", app_url::root()), "description": "This instance" }]);

    let mut batch = BATCH_SCHEMA.clone();
    let definitions = batch
        .as_object_mut()
        .map(|schema| {
            // `$id` would make the URL of the protocol repo the base of each `$ref` in the schema.
            schema.remove("$id");
            schema.remove("$schema");
            schema.remove("$defs")
        })
        .unwrap_or_default();

    let schemas = &mut document["components"]["schemas"];
    for (name, definition) in definitions.as_ref().and_then(Value::as_object).into_iter().flatten() {
        schemas[name] = definition.clone();
    }
    schemas["Batch"] = batch;

    move_references(&mut document);

    document
}

/// Points each reference to the schema file or to its `$defs` at the copy in `components`.
fn move_references(node: &mut Value) {
    match node {
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                if key == "$ref"
                    && let Value::String(reference) = value
                {
                    if reference == BATCH_SCHEMA_FILE {
                        "#/components/schemas/Batch".clone_into(reference);
                    } else if let Some(name) = reference.strip_prefix("#/$defs/") {
                        *reference = format!("#/components/schemas/{name}");
                    }
                } else {
                    move_references(value);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(move_references),
        _ => {}
    }
}

/// `GET /docs/ingest-v1.json`.
pub async fn ingest_openapi() -> Response {
    Json(ingest_document()).into_response()
}

/// The Postman collection with the URL of this instance in `baseUrl`.
pub fn postman_collection() -> Value {
    let mut collection = POSTMAN.clone();

    for variable in collection["variable"].as_array_mut().into_iter().flatten() {
        if variable["key"] == "baseUrl" {
            variable["value"] = json!(app_url::root());
        }
    }

    collection
}

/// `GET /docs/postman.json`.
pub async fn postman() -> Response {
    Json(postman_collection()).into_response()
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
