//! A global middleware that skips the ingest routes.

use laravel::http::{Middleware, Next, Request, Response};

/// Runs the inner global middleware on each request except the requests of the ingest routes.
///
/// The SDKs send events with the host of their URL, so `TrustHosts` must not refuse them. Their
/// bodies are compressed or are not forms, so `SpoofMethods` must not read them. Global
/// middleware runs before routing, so a route group cannot remove it.
///
/// To change a wrapped middleware, replace the wrapper, for example
/// `middleware.replace(ExceptIngest(TrustHosts::only(["errors.example.com"])))`.
#[derive(Debug, Clone, Default)]
pub struct ExceptIngest<M>(pub M);

impl<M: Middleware> Middleware for ExceptIngest<M> {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if is_ingest_path(request.path()) {
            return Ok(next.run(request).await);
        }
        self.0.handle(request, next).await
    }
}

/// Whether the path is one of the ingest routes: `/api/ingest/{version}/batch` (with or with no
/// end slash) or `/healthz`.
pub fn is_ingest_path(path: &str) -> bool {
    if path == "/healthz" {
        return true;
    }
    let Some(rest) = path.strip_prefix("/api/ingest/") else {
        return false;
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    rest.split_once('/')
        .is_some_and(|(version, endpoint)| !version.is_empty() && !version.contains('/') && endpoint == "batch")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_ingest_paths_skip_the_middleware() {
        for path in [
            "/api/ingest/v1/batch",
            "/api/ingest/v1/batch/",
            "/api/ingest/v2/batch",
            "/healthz",
        ] {
            assert!(is_ingest_path(path), "{path}");
        }
        for path in [
            "/api/1/envelope/",
            "/api/42/store/",
            "/api/1/item/",
            "/api/1/envelope",
            "/api/v1/projects",
            "/api//store/",
            "/api/1/2/store/",
            "/api/1/items/",
            "/api/ingest/v1",
            "/api/ingest//batch",
            "/api/ingest/v1/x/batch",
            "/api/ingest/v1/batches",
            "/login",
            "/",
        ] {
            assert!(!is_ingest_path(path), "{path}");
        }
    }
}
