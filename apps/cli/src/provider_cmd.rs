//! `omnicode provider` administration (spec 0027a): list, add, add-manual,
//! add-builtin, catalog list|add, edit, remove and auth. Delegates to the
//! daemon's provider services so the CLI, daemon and TUI agree on validation
//! and storage (`[providers.<id>]` in config.toml + the 0600 credential store).

use std::io::BufRead;
use std::path::Path;

use omnicode_config::layered::load;
use omnicode_daemon::models::{ProviderBody, ProviderPatch};
use omnicode_daemon::service::providers_edit::{add, remove, update};
use omnicode_daemon::service::providers_view::list;
use omnicode_egress::CredentialStore;
use omnicode_providers::{AuthStyle, Wire, preset};

use crate::provider_args::{BuiltinFields, CatalogCmd, ProviderCmd, ProviderFields};

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn wire_name(wire: Wire) -> &'static str {
    match wire {
        Wire::OpenAiChat => "openai-chat",
        Wire::OpenAiResponses => "openai-responses",
        Wire::Anthropic => "anthropic",
        Wire::GoogleGenAi => "google-genai",
        Wire::VertexAi => "vertex-ai",
    }
}

fn auth_name(auth: AuthStyle) -> &'static str {
    match auth {
        AuthStyle::Bearer => "bearer",
        AuthStyle::ApiKey => "api_key",
        AuthStyle::CustomHeader => "custom_header",
        AuthStyle::None => "none",
    }
}

/// `--api-key -` reads the key from one stdin line so it need not appear in
/// shell history or process arguments.
fn secret(raw: Option<String>) -> Result<Option<String>, String> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw != "-" {
        return Ok(Some(raw));
    }
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|error| error.to_string())?;
    let key = line.trim().to_string();
    if key.is_empty() {
        return Err("no API key on stdin".into());
    }
    Ok(Some(key))
}

fn list_cmd(home: &Path, json: bool) -> Result<(), String> {
    let layered = load(home).map_err(|error| error.to_string())?;
    let response = list(&layered, home);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&response).map_err(|error| error.to_string())?
        );
        return Ok(());
    }
    if response.providers.is_empty() {
        println!("No providers available.");
        return Ok(());
    }
    for provider in &response.providers {
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            provider.id,
            if provider.configured {
                "configured"
            } else {
                "preset"
            },
            if provider.has_key { "key" } else { "no-key" },
            provider.wire,
            provider.auth,
            provider.models.len(),
            provider.label,
            provider.base_url
        );
    }
    Ok(())
}

fn catalog_list(home: &Path) -> Result<(), String> {
    let layered = load(home).map_err(|error| error.to_string())?;
    let response = list(&layered, home);
    for provider in response.providers.iter().filter(|provider| provider.preset) {
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            provider.id,
            provider.label,
            provider.wire,
            provider.auth,
            provider.api_key_env.as_deref().unwrap_or("-"),
            provider.models.len(),
            provider.base_url
        );
    }
    Ok(())
}

fn add_custom(
    home: &Path,
    id: Option<String>,
    base_url: String,
    fields: &ProviderFields,
) -> Result<(), String> {
    let body = ProviderBody {
        id: id.filter(|id| !id.trim().is_empty()),
        base_url,
        wire: fields.wire.clone(),
        auth: fields.auth.clone(),
        header: fields.header.clone(),
        api_key_env: fields.api_key_env.clone(),
        api_key: secret(fields.api_key.clone())?,
        models: fields.models.clone(),
        allow_private_network: fields.allow_private_network.then_some(true),
    };
    let view = add(home, &body).map_err(|error| error.message)?;
    println!(
        "Added provider \"{}\" ({} / {}).",
        view.id, view.wire, view.auth
    );
    Ok(())
}

fn add_builtin(home: &Path, preset_id: &str, fields: &BuiltinFields) -> Result<(), String> {
    let definition = preset(preset_id).ok_or_else(|| {
        format!("unknown provider preset '{preset_id}' (see `omnicode provider catalog list`)")
    })?;
    let body = ProviderBody {
        id: Some(definition.id.to_string()),
        base_url: definition.base_url.to_string(),
        wire: Some(wire_name(definition.wire).to_string()),
        auth: Some(auth_name(definition.auth).to_string()),
        header: definition.auth_header.map(str::to_string),
        api_key_env: fields
            .api_key_env
            .clone()
            .or_else(|| Some(definition.api_key_env.to_string())),
        api_key: secret(fields.api_key.clone())?,
        models: fields.models.clone(),
        allow_private_network: None,
    };
    let view = add(home, &body).map_err(|error| error.message)?;
    println!(
        "Added provider \"{}\" ({} / {}).",
        view.id, view.wire, view.auth
    );
    Ok(())
}

fn edit_cmd(home: &Path, id: &str, fields: EditFields) -> Result<(), String> {
    let api_key = secret(fields.api_key)?;
    if fields.base_url.is_none()
        && fields.wire.is_none()
        && fields.auth.is_none()
        && fields.header.is_none()
        && fields.api_key_env.is_none()
        && fields.models.is_none()
        && !fields.allow_private_network
        && !fields.no_allow_private_network
        && !fields.clear_api_key
        && api_key.is_none()
    {
        return Err("no changes provided; pass at least one field flag".into());
    }
    let patch = ProviderPatch {
        base_url: fields.base_url,
        wire: fields.wire,
        auth: fields.auth,
        header: fields.header,
        api_key_env: fields.api_key_env,
        api_key: if fields.clear_api_key {
            Some(String::new())
        } else {
            api_key
        },
        models: fields.models,
        allow_private_network: if fields.allow_private_network {
            Some(true)
        } else if fields.no_allow_private_network {
            Some(false)
        } else {
            None
        },
    };
    let view = update(home, id, &patch).map_err(|error| error.message)?;
    println!(
        "Updated provider \"{}\" ({} / {}).",
        view.id, view.wire, view.auth
    );
    Ok(())
}

fn auth_cmd(home: &Path, id: &str, api_key: Option<&str>, remove_key: bool) -> Result<(), String> {
    let layered = load(home).map_err(|error| error.to_string())?;
    let known = layered.effective.providers.contains_key(id) || preset(id).is_some();
    if !known {
        return Err(format!(
            "unknown provider '{id}' (see `omnicode provider catalog list`)"
        ));
    }
    let store = CredentialStore::new(home);
    if let Some(raw) = api_key {
        let key = secret(Some(raw.to_string()))?.unwrap_or_default();
        store.set(id, &key).map_err(|error| error.to_string())?;
        println!(
            "Stored API key for provider \"{id}\" in {}.",
            store.path().display()
        );
        return Ok(());
    }
    if remove_key {
        store.remove(id).map_err(|error| error.to_string())?;
        println!("Removed stored API key for provider \"{id}\".");
        return Ok(());
    }
    let response = list(&layered, home);
    let view = response
        .providers
        .iter()
        .find(|provider| provider.id == id)
        .ok_or_else(|| format!("unknown provider '{id}'"))?;
    println!("provider: {}", view.id);
    println!("configured: {}", yes_no(view.configured));
    println!("has_key: {}", yes_no(view.has_key));
    println!(
        "api_key_env: {}",
        view.api_key_env.as_deref().unwrap_or("-")
    );
    Ok(())
}

pub struct EditFields {
    pub base_url: Option<String>,
    pub wire: Option<String>,
    pub auth: Option<String>,
    pub header: Option<String>,
    pub api_key: Option<String>,
    pub clear_api_key: bool,
    pub api_key_env: Option<String>,
    pub models: Option<Vec<String>>,
    pub allow_private_network: bool,
    pub no_allow_private_network: bool,
}

pub fn run(cmd: &ProviderCmd, home: &Path) -> Result<(), String> {
    match cmd {
        ProviderCmd::List { json } => list_cmd(home, *json),
        ProviderCmd::Add { id, fields } => {
            let base_url = fields
                .base_url
                .clone()
                .ok_or("--base-url is required for `provider add`")?;
            add_custom(home, id.clone(), base_url, fields)
        }
        ProviderCmd::AddManual { id, fields } => {
            let base_url = fields
                .base_url
                .clone()
                .ok_or("--base-url is required for `provider add-manual`")?;
            add_custom(home, Some(id.clone()), base_url, fields)
        }
        ProviderCmd::AddBuiltin { preset, fields } => add_builtin(home, preset, fields),
        ProviderCmd::Catalog { cmd } => match cmd {
            CatalogCmd::List => catalog_list(home),
            CatalogCmd::Add { preset, fields } => add_builtin(home, preset, fields),
        },
        ProviderCmd::Edit {
            id,
            base_url,
            wire,
            auth,
            header,
            api_key,
            clear_api_key,
            api_key_env,
            models,
            allow_private_network,
            no_allow_private_network,
        } => edit_cmd(
            home,
            id,
            EditFields {
                base_url: base_url.clone(),
                wire: wire.clone(),
                auth: auth.clone(),
                header: header.clone(),
                api_key: api_key.clone(),
                clear_api_key: *clear_api_key,
                api_key_env: api_key_env.clone(),
                models: models.clone(),
                allow_private_network: *allow_private_network,
                no_allow_private_network: *no_allow_private_network,
            },
        ),
        ProviderCmd::Remove { id } => {
            remove(home, id).map_err(|error| error.message)?;
            println!("Removed provider \"{id}\".");
            Ok(())
        }
        ProviderCmd::Auth {
            id,
            api_key,
            remove: remove_key,
        } => auth_cmd(home, id, api_key.as_deref(), *remove_key),
    }
}
