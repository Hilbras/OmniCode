//! Coding rules section.

use crate::templates::{Vars, render};

const TEMPLATE: &str = include_str!("text/coding.md");

pub fn section(vars: &Vars) -> String {
    render(TEMPLATE, vars).trim().to_string()
}
