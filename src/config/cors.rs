use laravel::config;
use laravel::config::cors::{Allowed, Cors};
use laravel::time::ToSpan;

/// The REST API. The ingest route of the SDKs (`/api/ingest/v1/batch`) gives its own CORS answers
/// (`crate::ingest::http::cors`), so it is not in `paths`.
#[config::section]
fn cors() -> Cors {
    Cors {
        paths: vec!["api/v1".to_owned(), "api/v1/*".to_owned()],
        methods: Allowed::Any,
        origins: Allowed::Any,
        origin_patterns: Vec::new(),
        headers: Allowed::Any,
        exposed_headers: Vec::new(),
        max_age: Some(0.seconds().into()),
        credentials: false,
    }
}
