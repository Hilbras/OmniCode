//! Argument preprocessing: `--session` before a subcommand is the legacy
//! global resume alias (the `prompt` subcommand keeps its own `--session`).

use std::ffi::OsString;

pub fn normalize_args<I: IntoIterator<Item = OsString>>(args: I) -> Vec<OsString> {
    let mut out = Vec::new();
    let mut before_prompt = true;
    for arg in args {
        if arg == "prompt" {
            before_prompt = false;
        }
        if before_prompt && let Some(text) = arg.to_str() {
            if text == "--session" {
                out.push(OsString::from("--resume"));
                continue;
            }
            if let Some(rest) = text.strip_prefix("--session=") {
                out.push(OsString::from(format!("--resume={rest}")));
                continue;
            }
        }
        out.push(arg);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_global_session_before_prompt_only() {
        let args = ["omnicode", "--session", "s-1", "version"]
            .into_iter()
            .map(OsString::from);
        let out: Vec<String> = normalize_args(args)
            .into_iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert_eq!(out, vec!["omnicode", "--resume", "s-1", "version"]);
        let prompt = ["omnicode", "prompt", "--session", "s-2", "hi"]
            .into_iter()
            .map(OsString::from);
        let out: Vec<String> = normalize_args(prompt)
            .into_iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert_eq!(out, vec!["omnicode", "prompt", "--session", "s-2", "hi"]);
    }
}
