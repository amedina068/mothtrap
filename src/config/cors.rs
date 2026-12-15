use laravel::config;
use laravel::config::cors::{Allowed, Cors};
use laravel::time::ToSpan;

/// The REST API. The ingest routes of the SDKs (`/api/{id}/envelope/`, `/api/{id}/store/`,
/// `/api/1/item/`) give their own CORS answers (`crate::ingest::http::cors`), so they are not in
/// `paths`.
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
