//! Connection status view (spec 0025e R52): one read-only summary of what
//! the daemon is connected to — providers with credentials, MCP servers and
//! the managed account — composed from the existing provider/MCP/account
//! readers so it can never disagree with them.

use std::path::Path;

use omnicode_config::layered::Layered;
use serde_json::{Value, json};

use super::{mcp, providers};

/// Providers, MCP servers and the managed account in one object.
pub fn status(layered: &Layered, home: &Path) -> Value {
    let provider_list = providers::list(layered, home);
    let provider_rows: Vec<Value> = provider_list
        .providers
        .iter()
        .filter(|provider| provider.configured || provider.has_key)
        .map(|provider| {
            json!({
                "id": provider.id,
                "label": provider.label,
                "configured": provider.configured,
                "has_key": provider.has_key,
                "denied": provider.denied,
                "base_url": provider.base_url,
            })
        })
        .collect();
    let mcp_rows: Vec<Value> = mcp::list(home)
        .map(|list| {
            list.servers
                .iter()
                .map(|server| {
                    json!({
                        "name": server.name,
                        "transport": server.transport,
                        "enabled": server.enabled,
                        "auth": server.auth,
                        "oauth": server.oauth,
                        "pending": server.pending,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let account = omnicode_auth::ManagedAccount::new(home)
        .status()
        .ok()
        .map(|status| {
            json!({
                "region": status.region.as_str(),
                "base_url": status.base_url,
                "has_token": status.has_token,
                "has_api_key": status.has_api_key,
            })
        });
    json!({
        "providers": provider_rows,
        "mcp": mcp_rows,
        "account": account,
    })
}
