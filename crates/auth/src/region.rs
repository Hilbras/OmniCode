//! Region profiles for the mainland-China (.com) and global (.ai) managed
//! deployments, plus the resolver that picks the login/runtime endpoints.

use std::path::Path;

/// Managed OmniCode deployment region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    MainlandCn,
    Global,
}

/// Endpoint bundle for one region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegionProfile {
    pub region: Region,
    pub oauth_host: &'static str,
    pub base_url: &'static str,
}

pub const DEFAULT_OAUTH_HOST: &str = "https://auth.omnicode.com";
pub const DEFAULT_BASE_URL: &str = "https://api.omnicode.com/coding/v1";
pub const GLOBAL_OAUTH_HOST: &str = "https://auth.omnicode.ai";
pub const GLOBAL_BASE_URL: &str = "https://api.omnicode.ai/coding/v1";

/// Install-channel marker under the home directory (consulted only before a
/// persisted login/region override).
pub const REGION_MARKER_FILENAME: &str = "region";

const MAINLAND_PROFILE: RegionProfile = RegionProfile {
    region: Region::MainlandCn,
    oauth_host: DEFAULT_OAUTH_HOST,
    base_url: DEFAULT_BASE_URL,
};

const GLOBAL_PROFILE: RegionProfile = RegionProfile {
    region: Region::Global,
    oauth_host: GLOBAL_OAUTH_HOST,
    base_url: GLOBAL_BASE_URL,
};

impl Region {
    /// Parse `mainland-cn` (also `cn`, `com`) or `global` (also `ai`).
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "mainland-cn" | "mainland" | "cn" | "com" | "omnicode.com" => Some(Self::MainlandCn),
            "global" | "ai" | "omnicode.ai" => Some(Self::Global),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MainlandCn => "mainland-cn",
            Self::Global => "global",
        }
    }

    pub fn profile(self) -> RegionProfile {
        match self {
            Self::MainlandCn => MAINLAND_PROFILE,
            Self::Global => GLOBAL_PROFILE,
        }
    }

    pub fn oauth_host(self) -> &'static str {
        self.profile().oauth_host
    }

    pub fn base_url(self) -> &'static str {
        self.profile().base_url
    }
}

impl std::fmt::Display for Region {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

fn normalize_endpoint(value: &str) -> String {
    value.trim().trim_end_matches('/').to_string()
}

/// Region matching a profile OAuth host, when recognized.
pub fn region_for_oauth_host(oauth_host: &str) -> Option<Region> {
    let host = normalize_endpoint(oauth_host);
    for profile in [MAINLAND_PROFILE, GLOBAL_PROFILE] {
        if normalize_endpoint(profile.oauth_host) == host {
            return Some(profile.region);
        }
    }
    None
}

/// `OMNICODE_OAUTH_HOST` (or legacy `OMNICODE_AUTH_HOST`) override, trimmed.
pub fn env_oauth_host() -> Option<String> {
    for key in ["OMNICODE_OAUTH_HOST", "OMNICODE_AUTH_HOST"] {
        if let Ok(value) = std::env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(normalize_endpoint(trimmed));
            }
        }
    }
    None
}

/// `OMNICODE_BASE_URL` override, trimmed.
pub fn env_base_url() -> Option<String> {
    std::env::var("OMNICODE_BASE_URL")
        .ok()
        .map(|value| normalize_endpoint(&value))
        .filter(|value| !value.is_empty())
}

/// Resolve the OAuth host: explicit override → env override → region profile.
pub fn oauth_host_for(region: Region, explicit: Option<&str>) -> String {
    explicit
        .map(normalize_endpoint)
        .filter(|value| !value.is_empty())
        .or_else(env_oauth_host)
        .unwrap_or_else(|| region.oauth_host().to_string())
}

/// Resolve the managed API base URL: explicit override → env override → region profile.
pub fn base_url_for(region: Region, explicit: Option<&str>) -> String {
    explicit
        .map(normalize_endpoint)
        .filter(|value| !value.is_empty())
        .or_else(env_base_url)
        .unwrap_or_else(|| region.base_url().to_string())
}

fn read_region_marker(home: &Path) -> Option<Region> {
    let raw = std::fs::read_to_string(home.join(REGION_MARKER_FILENAME)).ok()?;
    Region::parse(raw.trim())
}

/// Resolve the region: explicit choice → env OAuth host (recognized profile)
/// → persisted OAuth host → install marker → `mainland-cn` default.
pub fn resolve_region(
    home: &Path,
    explicit: Option<Region>,
    configured_oauth_host: Option<&str>,
) -> Region {
    if let Some(region) = explicit {
        return region;
    }
    if let Some(host) = env_oauth_host() {
        return region_for_oauth_host(&host).unwrap_or(Region::MainlandCn);
    }
    if let Some(host) = configured_oauth_host
        && let Some(region) = region_for_oauth_host(host)
    {
        return region;
    }
    read_region_marker(home).unwrap_or(Region::MainlandCn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_and_parse_are_pinned() {
        assert_eq!(Region::parse("mainland-cn"), Some(Region::MainlandCn));
        assert_eq!(Region::parse("CN"), Some(Region::MainlandCn));
        assert_eq!(Region::parse("global"), Some(Region::Global));
        assert_eq!(Region::parse("other"), None);
        assert_eq!(Region::MainlandCn.oauth_host(), DEFAULT_OAUTH_HOST);
        assert_eq!(Region::MainlandCn.base_url(), DEFAULT_BASE_URL);
        assert_eq!(Region::Global.oauth_host(), GLOBAL_OAUTH_HOST);
        assert_eq!(Region::Global.base_url(), GLOBAL_BASE_URL);
        assert_eq!(
            region_for_oauth_host("https://auth.omnicode.ai/"),
            Some(Region::Global)
        );
        assert_eq!(region_for_oauth_host("https://example.test"), None);
    }

    #[test]
    fn marker_and_explicit_region_resolution() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(resolve_region(dir.path(), None, None), Region::MainlandCn);
        std::fs::write(dir.path().join(REGION_MARKER_FILENAME), "global\n").unwrap();
        assert_eq!(resolve_region(dir.path(), None, None), Region::Global);
        assert_eq!(
            resolve_region(dir.path(), Some(Region::MainlandCn), None),
            Region::MainlandCn
        );
        assert_eq!(
            resolve_region(dir.path(), None, Some(GLOBAL_OAUTH_HOST)),
            Region::Global
        );
    }
}
