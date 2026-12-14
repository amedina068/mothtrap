//! The bodies of the product tools.

use serde_json::{Map, Value};

use super::error;
use crate::mcp::ToolOutput;
use crate::services::api_tokens::ApiToken;

pub(super) async fn run(token: &ApiToken, name: &str, arguments: &Map<String, Value>) -> laravel::Result<ToolOutput> {
    let _ = (token, arguments);

    Ok(error("not_implemented", &format!("The tool {name} is not ready."), ""))
}
