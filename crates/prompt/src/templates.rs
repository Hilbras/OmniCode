//! `${name}` template substitution used by every prompt section and by the
//! `SYSTEM.md` override.
//!
//! Rules (spec 0017 R4/R5): only `${name}` with an identifier name is a
//! placeholder; an unknown name stays verbatim; a bare `$` is never special;
//! an unclosed `${` is copied literally.

use std::collections::BTreeMap;

/// Template variables by name.
pub type Vars = BTreeMap<String, String>;

/// Render `template` with `vars`.
pub fn render(template: &str, vars: &Vars) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str("${");
            rest = after;
            continue;
        };
        let name = &after[..end];
        if is_identifier(name) {
            match vars.get(name) {
                Some(value) => out.push_str(value),
                None => {
                    out.push_str("${");
                    out.push_str(name);
                    out.push('}');
                }
            }
            rest = &after[end + 1..];
        } else {
            // Not a placeholder: keep the literal `${` and continue scanning
            // from the next character (a later `${...}` may still be valid).
            out.push_str("${");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn is_identifier(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> Vars {
        let mut v = Vars::new();
        v.insert("product_name".into(), "OmniCode".into());
        v.insert("empty".into(), String::new());
        v
    }

    #[test]
    fn substitutes_known_and_preserves_unknown() {
        let out = render("hi ${product_name} ${nope}!", &vars());
        assert_eq!(out, "hi OmniCode ${nope}!");
    }

    #[test]
    fn empty_value_renders_empty() {
        assert_eq!(render("[${empty}]", &vars()), "[]");
    }

    #[test]
    fn bare_dollar_and_unclosed_are_literal() {
        assert_eq!(
            render("cost $5 and ${unclosed", &vars()),
            "cost $5 and ${unclosed"
        );
        assert_eq!(render("a $ b", &vars()), "a $ b");
    }

    #[test]
    fn invalid_name_is_literal_and_scan_continues() {
        let out = render("${bad-name} ${product_name}", &vars());
        assert_eq!(out, "${bad-name} OmniCode");
    }
}
