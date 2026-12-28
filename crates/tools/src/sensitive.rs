//! Shared sensitive-file filter (spec 0021a).
//!
//! One detector used by Read/Write/Edit refusals, the agent policy layer
//! (`PathPolicy`) and the search/list tools (Grep/Glob, W0-10): `.env*`
//! variants, credential stores, SSH private keys, `*.pem|key|p12|pfx` and VCS
//! metadata directories (`.git`, `.hg`, `.svn`). Templates and public keys stay
//! readable.

use std::path::{Component, Path};

const ENV_EXEMPTIONS: &[&str] = &[".env.example", ".env.sample", ".env.template"];
const PUBLIC_KEY_BASENAMES: &[&str] =
    &["id_rsa.pub", "id_ed25519.pub", "id_ecdsa.pub", "id_dsa.pub"];
const SENSITIVE_BASENAMES: &[&str] = &[
    ".env",
    ".git-credentials",
    ".netrc",
    ".npmrc",
    ".pypirc",
    "application_default_credentials.json",
    "credentials",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "id_rsa",
    "kubeconfig",
    "service-account.json",
];
const SENSITIVE_EXTENSIONS: &[&str] = &[".pem", ".key", ".p12", ".pfx"];
const SENSITIVE_PREFIXES: &[&str] = &["id_rsa", "id_ed25519", "id_ecdsa", "id_dsa", "credentials"];
const DOT_VARIANT_SUFFIXES: &[&str] = &[
    ".bak",
    ".backup",
    ".copy",
    ".disabled",
    ".key",
    ".old",
    ".orig",
    ".pem",
    ".save",
    ".tmp",
];
const SENSITIVE_PATH_SUFFIXES: &[&[&str]] = &[
    &[".aws", "credentials"],
    &[".gcp", "credentials"],
    &[".kube", "config"],
    &[".docker", "config.json"],
    &[".config", "gcloud", "application_default_credentials.json"],
    &[".azure", "accessTokens.json"],
    &[".azure", "msal_token_cache.json"],
    &[".config", "gh", "hosts.yml"],
    &[".ssh", "config"],
    &[".omnicode", "credentials.json"],
    &[".omnicode", "mcp.json"],
];
const VCS_DIRS: &[&str] = &[".git", ".hg", ".svn"];

/// Whether any path component is VCS metadata (`.git`, `.hg`, `.svn`).
pub fn is_vcs_metadata(path: &Path) -> bool {
    path.components().any(|component| match component {
        Component::Normal(name) => name
            .to_str()
            .is_some_and(|text| VCS_DIRS.iter().any(|dir| text.eq_ignore_ascii_case(dir))),
        _ => false,
    })
}

/// Whether a path matches the shared sensitive-file pattern set.
pub fn is_sensitive_file(path: &Path) -> bool {
    if is_vcs_metadata(path) {
        return true;
    }
    let text = path.to_string_lossy().replace('\\', "/").to_lowercase();
    let name = text.rsplit('/').next().unwrap_or(&text).to_string();
    if ENV_EXEMPTIONS.contains(&name.as_str()) || PUBLIC_KEY_BASENAMES.contains(&name.as_str()) {
        return false;
    }
    if SENSITIVE_BASENAMES.contains(&name.as_str()) || name.starts_with(".env.") {
        return true;
    }
    if SENSITIVE_EXTENSIONS.iter().any(|ext| name.ends_with(ext)) {
        return true;
    }
    for prefix in SENSITIVE_PREFIXES {
        if name == *prefix {
            return true;
        }
        if let Some(suffix) = name.strip_prefix(prefix) {
            let next = suffix.chars().next();
            if next == Some('-') || next == Some('_') {
                return true;
            }
            if next == Some('.') && DOT_VARIANT_SUFFIXES.contains(&suffix) {
                return true;
            }
        }
    }
    for parts in SENSITIVE_PATH_SUFFIXES {
        let suffix = parts.join("/");
        if text == suffix
            || text.ends_with(&format!("/{suffix}"))
            || text.contains(&format!("/{suffix}/"))
        {
            return true;
        }
    }
    false
}

/// Refusal line for tool results when a call targets a sensitive path.
/// `raw` is the model-supplied path, `resolved` the canonical target.
pub fn sensitive_refusal(raw: &str, resolved: &Path) -> Option<String> {
    if is_sensitive_file(resolved) || is_sensitive_file(Path::new(raw)) {
        Some(format!(
            "\"{raw}\" matches a sensitive-file pattern (env / credential / SSH key). \
             Access is blocked to protect secrets."
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_list_pins_sensitive_and_exempt_paths() {
        let sensitive = [
            "/ws/.env",
            "/ws/.env.local",
            "/ws/.env.production",
            "/ws/id_rsa",
            "/ws/id_ed25519",
            "/ws/id_dsa",
            "/ws/id_ecdsa",
            "/ws/id_rsa.bak",
            "/ws/id_rsa-old",
            "/ws/certs/server.pem",
            "/ws/certs/server.key",
            "/ws/certs/bundle.P12",
            "/ws/certs/legacy.pfx",
            "/home/u/.aws/credentials",
            "/home/u/.ssh/config",
            "/home/u/.config/gh/hosts.yml",
            "/home/u/.omnicode/credentials.json",
            "/home/u/.netrc",
            "/home/u/.npmrc",
            "/ws/.git/config",
            "/ws/.git/objects/ab/cdef",
            "/ws/.hg/store",
            "/ws/.svn/entries",
        ];
        for path in sensitive {
            assert!(
                is_sensitive_file(Path::new(path)),
                "expected sensitive: {path}"
            );
        }
        let allowed = [
            "/ws/.env.example",
            "/ws/.env.sample",
            "/ws/.env.template",
            "/ws/id_rsa.pub",
            "/ws/id_ed25519.pub",
            "/ws/id_ecdsa.pub",
            "/ws/id_dsa.pub",
            "/ws/.github/workflows/ci.yml",
            "/ws/src/main.rs",
            "/ws/docs/README.md",
            "/ws/keyboard.rs",
        ];
        for path in allowed {
            assert!(
                !is_sensitive_file(Path::new(path)),
                "expected allowed: {path}"
            );
        }
    }

    #[test]
    fn refusal_mentions_sensitive_reason() {
        let line = sensitive_refusal(".env", Path::new("/ws/.env")).unwrap();
        assert!(line.contains("sensitive-file pattern"), "{line}");
        assert!(sensitive_refusal("src/main.rs", Path::new("/ws/src/main.rs")).is_none());
    }
}
