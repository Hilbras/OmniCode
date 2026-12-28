//! Identity section (`You are ${product_name}, …`).

use crate::templates::{Vars, render};

const TEMPLATE: &str = include_str!("text/identity.md");

pub fn section(vars: &Vars) -> String {
    render(TEMPLATE, vars).trim().to_string()
}
