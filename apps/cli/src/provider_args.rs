//! Argument definitions for `omnicode provider` (spec 0027a), split from
//! `provider_cmd.rs` to keep each module under the 400-line guard.

use clap::{Args, Subcommand};

#[derive(Subcommand, Debug)]
pub enum ProviderCmd {
    /// List known providers (presets and configured entries).
    List {
        /// Print the full JSON response instead of a table.
        #[arg(long)]
        json: bool,
    },
    /// Add a provider with an explicit endpoint (--base-url required).
    Add {
        /// Provider id (defaults to one derived from the base URL).
        id: Option<String>,
        #[command(flatten)]
        fields: ProviderFields,
    },
    /// Add a custom provider with an explicit id and base URL.
    AddManual {
        /// Provider id.
        id: String,
        #[command(flatten)]
        fields: ProviderFields,
    },
    /// Configure a builtin vendor preset by id.
    AddBuiltin {
        /// Builtin preset id (see `provider catalog list`).
        preset: String,
        #[command(flatten)]
        fields: BuiltinFields,
    },
    /// Builtin provider catalog.
    Catalog {
        #[command(subcommand)]
        cmd: CatalogCmd,
    },
    /// Change fields of a configured provider (or materialize a preset).
    Edit {
        /// Provider id.
        id: String,
        /// New endpoint base URL.
        #[arg(long = "base-url")]
        base_url: Option<String>,
        /// Wire protocol (`openai-chat`, `openai-responses`, `anthropic`, `google-genai`, `vertex-ai`).
        #[arg(long)]
        wire: Option<String>,
        /// Auth scheme (`api_key`, `bearer`, `custom_header`, `none`).
        #[arg(long)]
        auth: Option<String>,
        /// Custom auth header name (with `--auth custom_header`).
        #[arg(long)]
        header: Option<String>,
        /// Store this API key in the credential store (`-` reads one line from stdin).
        #[arg(long = "api-key", conflicts_with = "clear_api_key")]
        api_key: Option<String>,
        /// Remove the stored API key for this provider.
        #[arg(long = "clear-api-key")]
        clear_api_key: bool,
        /// Environment variable that holds the API key.
        #[arg(long = "api-key-env")]
        api_key_env: Option<String>,
        /// Comma-separated model ids (replaces the list).
        #[arg(long, value_delimiter = ',')]
        models: Option<Vec<String>>,
        /// Allow loopback/private endpoints and plain HTTP.
        #[arg(
            long = "allow-private-network",
            conflicts_with = "no_allow_private_network"
        )]
        allow_private_network: bool,
        /// Disallow loopback/private endpoints and plain HTTP.
        #[arg(long = "no-allow-private-network")]
        no_allow_private_network: bool,
    },
    /// Remove a configured provider and its stored credential.
    Remove {
        /// Provider id.
        id: String,
    },
    /// Show or manage the API key credential of a provider.
    Auth {
        /// Provider id.
        id: String,
        /// Store this API key in the credential store (`-` reads one line from stdin).
        #[arg(long = "api-key", conflicts_with = "remove")]
        api_key: Option<String>,
        /// Remove the stored API key.
        #[arg(long)]
        remove: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum CatalogCmd {
    /// List the builtin provider presets.
    List,
    /// Configure a preset from the catalog (same as `provider add-builtin`).
    Add {
        /// Builtin preset id.
        preset: String,
        #[command(flatten)]
        fields: BuiltinFields,
    },
}

#[derive(Args, Debug, Clone)]
pub struct ProviderFields {
    /// Endpoint base URL (required for `add` / `add-manual`).
    #[arg(long = "base-url")]
    pub base_url: Option<String>,
    /// Wire protocol (`openai-chat`, `openai-responses`, `anthropic`, `google-genai`, `vertex-ai`).
    #[arg(long)]
    pub wire: Option<String>,
    /// Auth scheme (`api_key`, `bearer`, `custom_header`, `none`).
    #[arg(long)]
    pub auth: Option<String>,
    /// Custom auth header name (with `--auth custom_header`).
    #[arg(long)]
    pub header: Option<String>,
    /// Store this API key in the credential store (`-` reads one line from stdin).
    #[arg(long = "api-key")]
    pub api_key: Option<String>,
    /// Environment variable that holds the API key.
    #[arg(long = "api-key-env")]
    pub api_key_env: Option<String>,
    /// Comma-separated model ids.
    #[arg(long, value_delimiter = ',')]
    pub models: Vec<String>,
    /// Allow loopback/private endpoints and plain HTTP.
    #[arg(long = "allow-private-network")]
    pub allow_private_network: bool,
}

#[derive(Args, Debug, Clone)]
pub struct BuiltinFields {
    /// Store this API key in the credential store (`-` reads one line from stdin).
    #[arg(long = "api-key")]
    pub api_key: Option<String>,
    /// Environment variable that holds the API key (overrides the preset default).
    #[arg(long = "api-key-env")]
    pub api_key_env: Option<String>,
    /// Comma-separated model ids.
    #[arg(long, value_delimiter = ',')]
    pub models: Vec<String>,
}
