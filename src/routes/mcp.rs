use laravel::prelude::*;

use crate::http::handlers::{agent_docs, mcp};
use crate::http::middleware::mcp::{
    ensure_instance_admin, ensure_product_token, validate_mcp_headers, validate_origin,
};
use crate::http::middleware::{authenticate_mcp_token, throttle_token};

/// The MCP routes, as `routes/ai.php` of the PHP app. They have no session, no CSRF check and no
/// security headers group. `/mcp/admin` exists only when `MCP_ADMIN_ENABLED=true`.
pub fn routes(route: &mut Router, admin_enabled: bool) {
    server(route, "/mcp", false);

    if admin_enabled {
        server(route, "/mcp/admin", true);
    }

    // Discovery for agents. Both files render on each request from the code.
    route.get("/llms.txt", agent_docs::llms);
    route.get("/skill.md", agent_docs::skill);
}

fn server(route: &mut Router, path: &'static str, admin: bool) {
    route.middleware(validate_origin).group(|route| {
        route.get(path, mcp::method_not_allowed);
        route.delete(path, mcp::method_not_allowed);

        // The token check runs first, so the server reads no body of a caller with no valid token.
        let post = route.middleware((authenticate_mcp_token, validate_mcp_headers));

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
