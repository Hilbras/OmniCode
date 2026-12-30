//! Managed provider config provisioning (spec 0029).

use std::path::Path;

use omnicode_config::{ProviderEntry, read_file, write_file};
use omnicode_egress::Url;

use crate::error::AuthError;
use crate::managed::{PROVIDER_ID, is_managed_provider};

/// Write `[providers."managed:omnicode"]` (base URL, bearer auth, openai-chat
/// wire) and make it the default model provider when no other provider is set.
pub fn provision_provider_config(home: &Path, base_url: &str) -> Result<(), AuthError> {
    let path = home.join("config.toml");
    let mut config = read_file(&path)
        .map_err(|error| AuthError::Config(error.to_string()))?
        .unwrap_or_default();
    let entry = config
        .providers
        .entry(PROVIDER_ID.to_string())
        .or_insert_with(ProviderEntry::default);
    entry.base_url = base_url.trim_end_matches('/').to_string();
    entry.auth = "bearer".to_string();
    entry.wire = Some("openai-chat".to_string());
    entry.allow_private_network = is_local_url(base_url);
    let current_provider = config.model.provider.trim();
    if current_provider.is_empty()
        || current_provider == "anthropic"
        || is_managed_provider(current_provider)
    {
        config.model.provider = PROVIDER_ID.to_string();
    }
    write_file(&path, &config).map_err(|error| AuthError::Config(error.to_string()))?;
    Ok(())
}

/// Remove the managed provider entry and reset the default provider when it
/// pointed at the managed account.
pub fn unprovision_provider_config(home: &Path) -> Result<bool, AuthError> {
    let path = home.join("config.toml");
    let Some(mut config) =
        read_file(&path).map_err(|error| AuthError::Config(error.to_string()))?
    else {
        return Ok(false);
    };
    let had_provider = config.providers.remove(PROVIDER_ID).is_some();
    let mut changed = had_provider;
    if is_managed_provider(config.model.provider.trim()) {
        config.model.provider = "anthropic".to_string();
        config.model.model.clear();
        changed = true;
    }
    if changed {
        write_file(&path, &config).map_err(|error| AuthError::Config(error.to_string()))?;
    }
    Ok(changed)
}

pub(crate) fn is_local_url(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url.trim()) else {
        return false;
    };
    if parsed.scheme() == "http" {
        return true;
    }
    parsed
        .host_str()
        .map(|host| host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1")
        .unwrap_or(false)
}
