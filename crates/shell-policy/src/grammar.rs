//! The vendored tree-sitter-bash grammar binding (grammar 0.25.1, ABI 15).

use tree_sitter_language::LanguageFn;

unsafe extern "C" {
    fn tree_sitter_bash() -> *const ();
}

/// The tree-sitter language for bash.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_bash) };
