//! Working principles: risky actions, autonomy/persistence, delivering work.

use crate::templates::{Vars, render};

const RISKY: &str = include_str!("text/risky.md");
const AUTONOMY: &str = include_str!("text/autonomy.md");
const DELIVERY: &str = include_str!("text/delivery.md");

/// One rendered block combining the three principle sections in order.
pub fn section(vars: &Vars) -> String {
    [RISKY, AUTONOMY, DELIVERY]
        .iter()
        .map(|t| render(t, vars).trim().to_string())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}
