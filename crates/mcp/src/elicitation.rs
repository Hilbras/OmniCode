//! Elicitation admission policy (spec 0030c).
//!
//! Server-initiated elicitation is fail-closed: disabled by default, and even
//! when enabled only servers named in the allowlist may elicit.

use crate::config::CommonConfig;

/// Admission policy for server-initiated elicitation requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElicitationPolicy {
    pub enabled: bool,
    pub allowed_servers: Vec<String>,
}

impl ElicitationPolicy {
    pub fn from_common(config: &CommonConfig) -> Self {
        Self {
            enabled: config.elicitation.unwrap_or(false),
            allowed_servers: config
                .elicitation_allowlist
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|name| name.trim().to_string())
                .filter(|name| !name.is_empty())
                .collect(),
        }
    }

    /// Whether `server_name` may elicit (enabled + allowlisted).
    pub fn allows_server(&self, server_name: &str) -> bool {
        if !self.enabled {
            return false;
        }
        self.allowed_servers
            .iter()
            .any(|allowed| allowed == "*" || allowed == server_name)
    }

    /// Validate one elicitation request; returns a refusal reason otherwise.
    pub fn admit_request(&self, server_name: &str, message: &str) -> Result<(), String> {
        if !self.enabled {
            return Err("elicitation disabled".into());
        }
        if !self.allows_server(server_name) {
            return Err(format!("server {server_name} is not allowed to elicit"));
        }
        if message.trim().is_empty() {
            return Err("elicitation message is empty".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elicitation_fails_closed_by_default() {
        let policy = ElicitationPolicy::default();
        assert!(!policy.allows_server("srv"));
        let err = policy.admit_request("srv", "Pick one").unwrap_err();
        assert!(err.contains("disabled"), "{err}");
    }

    #[test]
    fn elicitation_requires_enabled_and_allowlisted_server() {
        let config = CommonConfig {
            elicitation: Some(true),
            elicitation_allowlist: Some(vec!["allowed".into()]),
            ..Default::default()
        };
        let policy = ElicitationPolicy::from_common(&config);
        assert!(policy.admit_request("allowed", "Pick one").is_ok());
        let err = policy.admit_request("other", "Pick one").unwrap_err();
        assert!(err.contains("not allowed"), "{err}");
        let err = policy.admit_request("allowed", "   ").unwrap_err();
        assert!(err.contains("empty"), "{err}");
        let disabled = ElicitationPolicy::from_common(&CommonConfig {
            elicitation: Some(false),
            elicitation_allowlist: Some(vec!["allowed".into()]),
            ..Default::default()
        });
        assert!(!disabled.allows_server("allowed"));
    }
}
