//! `[image]` configuration: image edge ceiling and per-image read byte budget,
//! plus `OMNICODE_IMAGE_*` env overrides (spec 0023c).

use std::env;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const IMAGE_MAX_EDGE_PX_ENV: &str = "OMNICODE_IMAGE_MAX_EDGE_PX";
pub const IMAGE_READ_BYTE_BUDGET_ENV: &str = "OMNICODE_IMAGE_READ_BYTE_BUDGET";
pub const DEFAULT_MAX_EDGE_PX: u32 = 2000;
pub const DEFAULT_READ_BYTE_BUDGET: usize = 256 * 1024;

/// `[image]` config table; absent fields keep defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ImageSection {
    /// Longest-edge ceiling in pixels; larger images scale down proportionally.
    pub max_edge_px: Option<u32>,
    /// Per-image byte budget for default `ReadMediaFile` reads.
    pub read_byte_budget: Option<usize>,
}

impl ImageSection {
    pub fn is_empty(&self) -> bool {
        self.max_edge_px.is_none() && self.read_byte_budget.is_none()
    }

    /// Resolve defaults, then section values, then env overrides (env wins).
    pub fn resolve(&self) -> ResolvedImageConfig {
        let mut out = ResolvedImageConfig {
            max_edge_px: self
                .max_edge_px
                .filter(|value| *value > 0)
                .unwrap_or(DEFAULT_MAX_EDGE_PX),
            read_byte_budget: self
                .read_byte_budget
                .filter(|value| *value > 0)
                .unwrap_or(DEFAULT_READ_BYTE_BUDGET),
        };
        if let Some(value) = env_positive_u32(IMAGE_MAX_EDGE_PX_ENV) {
            out.max_edge_px = value;
        }
        if let Some(value) = env_positive_usize(IMAGE_READ_BYTE_BUDGET_ENV) {
            out.read_byte_budget = value;
        }
        out
    }

    /// Incremental layer merge: set fields replace the layer below.
    pub fn merge_from(&mut self, other: &ImageSection) {
        if other.max_edge_px.is_some() {
            self.max_edge_px = other.max_edge_px;
        }
        if other.read_byte_budget.is_some() {
            self.read_byte_budget = other.read_byte_budget;
        }
    }
}

/// Resolved image configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedImageConfig {
    pub max_edge_px: u32,
    pub read_byte_budget: usize,
}

impl Default for ResolvedImageConfig {
    fn default() -> Self {
        Self {
            max_edge_px: DEFAULT_MAX_EDGE_PX,
            read_byte_budget: DEFAULT_READ_BYTE_BUDGET,
        }
    }
}

fn env_positive_u32(key: &str) -> Option<u32> {
    env::var(key)
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|value| *value > 0)
}

fn env_positive_usize(key: &str) -> Option<usize> {
    env::var(key)
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|value| *value > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_pinned() {
        assert_eq!(DEFAULT_MAX_EDGE_PX, 2000);
        assert_eq!(DEFAULT_READ_BYTE_BUDGET, 262_144);
        let resolved = ImageSection::default().resolve();
        assert_eq!(resolved.max_edge_px, 2000);
        assert_eq!(resolved.read_byte_budget, 262_144);
    }

    #[test]
    fn section_values_and_merge() {
        let mut base = ImageSection {
            max_edge_px: Some(1200),
            read_byte_budget: Some(100_000),
        };
        let over = ImageSection {
            max_edge_px: Some(1600),
            read_byte_budget: None,
        };
        base.merge_from(&over);
        assert_eq!(base.max_edge_px, Some(1600));
        assert_eq!(base.read_byte_budget, Some(100_000));
        let resolved = base.resolve();
        assert_eq!(resolved.max_edge_px, 1600);
        assert_eq!(resolved.read_byte_budget, 100_000);
    }

    #[test]
    fn env_overrides_win_and_invalid_values_are_ignored() {
        unsafe {
            env::set_var(IMAGE_MAX_EDGE_PX_ENV, "777");
            env::set_var(IMAGE_READ_BYTE_BUDGET_ENV, "123456");
        }
        let resolved = ImageSection {
            max_edge_px: Some(1000),
            read_byte_budget: Some(500_000),
        }
        .resolve();
        assert_eq!(resolved.max_edge_px, 777);
        assert_eq!(resolved.read_byte_budget, 123_456);
        unsafe {
            env::set_var(IMAGE_MAX_EDGE_PX_ENV, "0");
            env::set_var(IMAGE_READ_BYTE_BUDGET_ENV, "not-a-number");
        }
        let resolved = ImageSection::default().resolve();
        assert_eq!(resolved.max_edge_px, 2000);
        assert_eq!(resolved.read_byte_budget, 262_144);
        unsafe {
            env::remove_var(IMAGE_MAX_EDGE_PX_ENV);
            env::remove_var(IMAGE_READ_BYTE_BUDGET_ENV);
        }
    }
}
