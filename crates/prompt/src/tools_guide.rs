//! Tool-use guidance section.

use crate::templates::{Vars, render};

const TEMPLATE: &str = include_str!("text/tools_guide.md");

pub fn section(vars: &Vars) -> String {
    render(TEMPLATE, vars).trim().to_string()
}
