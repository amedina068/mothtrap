use laravel::prelude::*;

use crate::http::handlers::mcp;
use crate::http::middleware::mcp::{ensure_instance_admin, ensure_product_token, validate_mcp_headers, validate_origin};
use crate::http::middleware::{authenticate_mcp_token, throttle_token};

/// The MCP routes, as `routes/ai.php` of the PHP app. They have no session, no CSRF check and no
/// security headers group. `/mcp/admin` exists only when `MCP_ADMIN_ENABLED=true`.
pub fn routes(route: &mut Router, admin_enabled: bool) {
    server(route, "/mcp", false);

    if admin_enabled {
        server(route, "/mcp/admin", true);
    }
}

fn server(route: &mut Router, path: &'static str, admin: bool) {
    route.middleware(validate_origin).group(|route| {
        route.get(path, mcp::method_not_allowed);
        route.delete(path, mcp::method_not_allowed);

        let post = route.middleware((validate_mcp_headers, authenticate_mcp_token));

        if admin {
            post.middleware((ensure_instance_admin, throttle_token(60, "mcp-admin")))
                .group(|route| {
                    route.post(path, mcp::admin);
                });
        } else {
            post.middleware((ensure_product_token, throttle_token(120, "mcp")))
                .group(|route| {
                    route.post(path, mcp::product);
                });
        }
    });
}
