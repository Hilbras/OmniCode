//! Context-management section (compaction summary framing).

use crate::templates::{Vars, render};

const TEMPLATE: &str = include_str!("text/context_management.md");

pub fn section(vars: &Vars) -> String {
    render(TEMPLATE, vars).trim().to_string()
}
