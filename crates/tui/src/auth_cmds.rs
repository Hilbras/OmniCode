//! `/login` and `/logout` (managed OmniCode account, spec 0029a).

use std::sync::Arc;

use omnicode_auth::{
    AuthCancel, DeviceAuthorization, LoginOptions, ManagedAccount, PROVIDER_ID, Region,
};

use crate::app::{App, TranscriptKind};

impl App {
    /// `/login [mainland-cn|global]` — run the managed-account device flow.
    pub(crate) fn handle_login_command(&mut self, args: &str) {
        let raw = args.trim();
        let region_text = raw.strip_prefix("--region").map(str::trim).unwrap_or(raw);
        let region = if region_text.is_empty() {
            None
        } else {
            match Region::parse(region_text) {
                Some(region) => Some(region),
                None => {
                    self.add_transcript(
                        TranscriptKind::Error,
                        format!(
                            "Invalid region \"{region_text}\" (expected \"mainland-cn\" or \"global\")."
                        ),
                    );
                    return;
                }
            }
        };
        let account = match region {
            Some(region) => ManagedAccount::with_region(&self.state.home, region),
            None => ManagedAccount::new(&self.state.home),
        };
        let options = LoginOptions {
            cancel: AuthCancel::new(),
            on_device_code: Some(Arc::new(print_device_code)),
            ..Default::default()
        };
        match omnicode_sdk::runtime::block_on(account.login_device(options)) {
            Ok(_) => self.add_transcript(
                TranscriptKind::Notice,
                format!("Logged in to {PROVIDER_ID}."),
            ),
            Err(error) => {
                self.add_transcript(TranscriptKind::Error, format!("Login failed: {error}"))
            }
        }
    }

    /// `/logout` (alias `/disconnect`) — clear the managed credential and config.
    pub(crate) fn handle_logout_command(&mut self) {
        let account = ManagedAccount::new(&self.state.home);
        match account.logout() {
            Ok(true) => self.add_transcript(
                TranscriptKind::Notice,
                format!("Logged out of {PROVIDER_ID}."),
            ),
            Ok(false) => {
                self.add_transcript(TranscriptKind::Info, "No managed login found.".to_string())
            }
            Err(error) => {
                self.add_transcript(TranscriptKind::Error, format!("Logout failed: {error}"))
            }
        }
    }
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
