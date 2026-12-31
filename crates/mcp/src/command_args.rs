//! MCP stdio argument/env guards: refuse inline-code flags, workspace runners
//! and loader environment variables unless `allow_workspace_command` is set.

use std::path::Path;

use crate::policy::PolicyError;

/// Refuse environment keys that can inject code or libraries into the child
/// (loader options, preload hooks) when workspace commands are not allowed.
pub fn check_stdio_env(
    env: &std::collections::BTreeMap<String, String>,
) -> Result<(), PolicyError> {
    const DANGEROUS: &[&str] = &[
        "NODE_OPTIONS",
        "NODE_PATH",
        "PYTHONPATH",
        "PYTHONHOME",
        "PYTHONSTARTUP",
        "PERL5OPT",
        "PERL5LIB",
        "RUBYOPT",
        "RUBYLIB",
        "BASH_ENV",
        "ENV",
        "LD_PRELOAD",
        "LD_LIBRARY_PATH",
        "LD_AUDIT",
        "DYLD_INSERT_LIBRARIES",
        "DYLD_LIBRARY_PATH",
        "DYLD_FRAMEWORK_PATH",
        "GCONV_PATH",
        "GLIBC_TUNABLES",
    ];
    for key in env.keys() {
        let upper = key.to_ascii_uppercase();
        if DANGEROUS.contains(&upper.as_str()) {
            return Err(PolicyError::UnsafeCommand(format!(
                "environment variable '{key}' can inject code or libraries"
            )));
        }
    }
    Ok(())
}

pub(crate) fn lower_base(command: &str) -> String {
    let base = Path::new(command)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(command)
        .to_ascii_lowercase();
    base.strip_suffix(".exe")
        .map(str::to_string)
        .unwrap_or(base)
}

/// Single-dash short-flag cluster (`-lc`, `-pe`) containing one of `letters`.
fn short_cluster_has(arg: &str, letters: &[char]) -> bool {
    let Some(rest) = arg.strip_prefix('-') else {
        return false;
    };
    !rest.is_empty()
        && !rest.starts_with('-')
        && rest.chars().all(|c| c.is_ascii_alphanumeric())
        && rest.chars().any(|c| letters.contains(&c))
}

/// Inline-code / module / loader flags that execute content the path-argument
/// check never sees (`node -e`, `python3 -m`, `sh -c`, ...).
pub(crate) fn dangerous_interpreter_args(base: &str, args: &[String]) -> Option<String> {
    let lowered: Vec<String> = args.iter().map(|a| a.to_ascii_lowercase()).collect();
    match base {
        "env" | "xargs" => return Some(format!("`{base}` can run arbitrary commands")),
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "mksh" | "ash" | "fish" | "csh" | "tcsh" => {
            for (arg, lower) in args.iter().zip(&lowered) {
                if lower == "-c" || short_cluster_has(lower, &['c']) {
                    return Some(format!("inline command flag `{arg}`"));
                }
            }
        }
        "pwsh" | "powershell" => {
            for (arg, lower) in args.iter().zip(&lowered) {
                if matches!(
                    lower.as_str(),
                    "-c" | "-command" | "-encodedcommand" | "-ec" | "-e"
                ) {
                    return Some(format!("inline command flag `{arg}`"));
                }
            }
        }
        "cmd" => {
            for (arg, lower) in args.iter().zip(&lowered) {
                if lower == "/c" || lower == "/k" {
                    return Some(format!("inline command flag `{arg}`"));
                }
            }
        }
        "python" | "python2" | "python3" | "pypy" | "pypy3" => {
            for (arg, lower) in args.iter().zip(&lowered) {
                if lower == "-c" || lower == "-m" || short_cluster_has(lower, &['c', 'm']) {
                    return Some(format!("inline code/module flag `{arg}`"));
                }
            }
        }
        "node" | "nodejs" => {
            for (arg, lower) in args.iter().zip(&lowered) {
                if matches!(lower.as_str(), "-e" | "-p" | "-r")
                    || lower.starts_with("--eval")
                    || lower.starts_with("--print")
                    || lower.starts_with("--require")
                    || lower.starts_with("--import")
                    || lower.starts_with("--loader")
                    || lower.starts_with("--experimental-loader")
                {
                    return Some(format!("inline/loader flag `{arg}`"));
                }
            }
        }
        "deno" => {
            if let Some(first) = args
                .iter()
                .map(String::as_str)
                .find(|a| !a.starts_with('-'))
                && matches!(first.to_ascii_lowercase().as_str(), "eval" | "repl")
            {
                return Some(format!("`deno {first}`"));
            }
        }
        "bun" => {
            for (arg, lower) in args.iter().zip(&lowered) {
                if matches!(lower.as_str(), "-e" | "--eval" | "-p" | "--print") {
                    return Some(format!("inline flag `{arg}`"));
                }
            }
            if args.iter().any(|a| a == "run") {
                return Some("`bun run` runs workspace scripts".to_string());
            }
        }
        "perl" => {
            if args.iter().any(|a| short_cluster_has(a, &['e', 'E'])) {
                return Some("inline eval flag".to_string());
            }
        }
        "ruby" => {
            for (arg, lower) in args.iter().zip(&lowered) {
                if short_cluster_has(lower, &['e'])
                    || (lower.starts_with("-r") && lower.len() > 2)
                    || lower.starts_with("--require")
                {
                    return Some(format!("inline/require flag `{arg}`"));
                }
            }
        }
        "php" => {
            for (arg, lower) in args.iter().zip(&lowered) {
                if lower.starts_with("-r") || lower.starts_with("-f") {
                    return Some(format!("inline file/code flag `{arg}`"));
                }
            }
        }
        "lua" | "luajit" => {
            if args.iter().any(|a| short_cluster_has(a, &['e', 'l'])) {
                return Some("inline/require flag".to_string());
            }
        }
        "rscript" => {
            if args.iter().any(|a| short_cluster_has(a, &['e'])) {
                return Some("inline eval flag".to_string());
            }
        }
        "busybox" => {
            if let Some(applet) = args.first()
                && let Some(reason) =
                    dangerous_interpreter_args(&applet.to_ascii_lowercase(), &args[1..])
            {
                return Some(reason);
            }
        }
        _ => {}
    }
    None
}

/// Commands that run scripts/configs from their working directory by default.
pub(crate) fn is_runner_command(base: &str) -> bool {
    matches!(
        base,
        "npm"
            | "npx"
            | "yarn"
            | "pnpm"
            | "bun"
            | "bunx"
            | "make"
            | "gmake"
            | "cmake"
            | "cargo"
            | "go"
            | "gradle"
            | "mvn"
            | "ant"
            | "rake"
            | "bundle"
            | "poetry"
            | "pipenv"
            | "pip"
            | "pip3"
            | "uv"
            | "uvx"
            | "tox"
            | "nox"
            | "dotnet"
            | "java"
            | "composer"
            | "mix"
    )
}
