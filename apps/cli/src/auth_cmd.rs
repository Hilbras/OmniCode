//! `omnicode login` / `omnicode logout` and the `omnicode auth` family
//! (managed OmniCode account, spec 0029a / 0027a).

use std::path::Path;
use std::sync::Arc;

use clap::Subcommand;
use omnicode_auth::{
    AuthCancel, DeviceAuthorization, LoginOptions, ManagedAccount, PROVIDER_ID, Region,
};

/// `omnicode auth status|login|logout` (spec 0027a R5).
#[derive(Subcommand, Debug)]
pub enum AuthCmd {
    /// Show the managed account credential status.
    Status,
    /// Authenticate with the managed OmniCode account (device flow or API key).
    Login {
        /// Login region: "mainland-cn" (omnicode.com) or "global" (omnicode.ai).
        #[arg(long)]
        region: Option<String>,
        /// Platform API-key login instead of the OAuth device flow.
        #[arg(long = "api-key")]
        api_key: Option<String>,
    },
    /// Remove the managed OmniCode credential and provider configuration.
    Logout,
}

pub fn run(cmd: &AuthCmd, home: &Path) -> Result<(), String> {
    match cmd {
        AuthCmd::Status => status(home),
        AuthCmd::Login { region, api_key } => {
            run_login(home, region.as_deref(), api_key.as_deref())
        }
        AuthCmd::Logout => run_logout(home),
    }
}

fn status(home: &Path) -> Result<(), String> {
    let account = ManagedAccount::new(home);
    let status = account.status().map_err(|error| error.to_string())?;
    let config = omnicode_config::read_file(&home.join("config.toml"))
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    let configured = config.providers.contains_key(PROVIDER_ID);
    println!("region: {}", status.region);
    println!("oauth_host: {}", status.oauth_host);
    println!("base_url: {}", status.base_url);
    println!("has_token: {}", status.has_token);
    println!("has_api_key: {}", status.has_api_key);
    println!(
        "provider: {PROVIDER_ID} ({})",
        if configured {
            "configured"
        } else {
            "not configured"
        }
    );
    Ok(())
}

pub fn run_login(home: &Path, region: Option<&str>, api_key: Option<&str>) -> Result<(), String> {
    let parsed_region = match region {
        Some(value) => Some(Region::parse(value).ok_or_else(|| {
            format!("Invalid --region \"{value}\" (expected \"mainland-cn\" or \"global\").")
        })?),
        None => None,
    };
    let account = match parsed_region {
        Some(region) => ManagedAccount::with_region(home, region),
        None => ManagedAccount::new(home),
    };
    if let Some(key) = api_key {
        account
            .login_api_key(key)
            .map_err(|error| error.to_string())?;
        eprintln!("Logged in to {PROVIDER_ID} (API key).");
        return Ok(());
    }
    let cancel = AuthCancel::new();
    let signal_cancel = cancel.clone();
    let options = LoginOptions {
        cancel: cancel.clone(),
        on_device_code: Some(Arc::new(print_device_code)),
        ..Default::default()
    };
    omnicode_sdk::runtime::block_on(async move {
        let signal = tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                signal_cancel.cancel();
            }
        });
        let result = account.login_device(options).await;
        signal.abort();
        result.map(|_| ()).map_err(|error| error.to_string())
    })?;
    eprintln!("Logged in to {PROVIDER_ID}.");
    Ok(())
}

fn print_device_code(auth: &DeviceAuthorization) {
    let url = if auth.verification_uri_complete.is_empty() {
        &auth.verification_uri
    } else {
        &auth.verification_uri_complete
    };
    eprintln!();
    eprintln!("Opening browser for Omnicode device login: {url}");
    eprintln!(
        "If the browser did not open, paste the URL above and enter code: {}",
        auth.user_code
    );
    if let Some(expires) = auth.expires_in {
        eprintln!("Code expires in {expires}s.");
    }
    eprintln!("Waiting for authorization to complete…");
    eprintln!();
}

pub fn run_logout(home: &Path) -> Result<(), String> {
    let account = ManagedAccount::new(home);
    let removed = account.logout().map_err(|error| error.to_string())?;
    if removed {
        eprintln!("Logged out of {PROVIDER_ID}.");
    } else {
        eprintln!("No managed login found.");
    }
    Ok(())
}
