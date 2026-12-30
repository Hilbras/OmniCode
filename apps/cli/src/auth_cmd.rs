//! `omnicode login` / `omnicode logout` (managed OmniCode account, spec 0029a).

use std::path::Path;
use std::sync::Arc;

use omnicode_auth::{
    AuthCancel, DeviceAuthorization, LoginOptions, ManagedAccount, PROVIDER_ID, Region,
};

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
