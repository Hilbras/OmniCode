//! Builtin tool catalog route (spec 0025d R39): the registry the CLI's
//! `omnicode tools list` prints, with each tool's parameter schema.

use std::sync::Arc;

use axum::Extension;
use axum::extract::State;
use axum::response::Response;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::models::{ToolView, ToolsResponse};
use crate::routes::require;
use crate::state::DaemonState;

/// `GET /api/v1/tools` (read): every builtin tool with its metadata.
pub async fn list(
    State(_state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let registry = omnicode_sdk::tools::builtins::registry();
    let tools = registry
        .list()
        .iter()
        .map(|entry| {
            let meta = &entry.meta;
            ToolView {
                name: meta.name.clone(),
                description: meta.description.clone(),
                parameters: meta.parameters.clone(),
                read_only: meta.read_only,
                destructive: meta.destructive,
                concurrent_safe: meta.concurrent_safe,
                source: source_name(&meta.source),
            }
        })
        .collect();
    envelope::ok(ToolsResponse { tools }, &req_id.0)
}

fn source_name(source: &omnicode_sdk::tools::ToolSource) -> String {
    match source {
        omnicode_sdk::tools::ToolSource::Builtin => "builtin".into(),
        omnicode_sdk::tools::ToolSource::User => "user".into(),
        omnicode_sdk::tools::ToolSource::Mcp { server } => format!("mcp:{server}"),
        omnicode_sdk::tools::ToolSource::Plugin { id } => format!("plugin:{id}"),
    }
}
