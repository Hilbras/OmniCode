//! Case-aware path helper tests (spec 0051a): Windows path detection,
//! namespace parsing, machine tails and workspace sandbox ids.

use omnicode_tools::path_policy::{
    PATH_ACTIONS, is_machine_path_rest, is_path_action, is_windows_path_like, is_windows_path_rest,
    is_workspace_sandbox_id, path_namespace,
};

#[test]
fn path_actions_are_the_three_expected_actions() {
    assert_eq!(PATH_ACTIONS, ["external_directory", "read", "edit"]);
    for action in PATH_ACTIONS {
        assert!(is_path_action(action));
    }
    assert!(!is_path_action("bash"));
    assert!(!is_path_action("write"));
}

#[test]
fn detects_windows_paths_on_any_host_including_namespaced_forms() {
    assert!(is_windows_path_like("C:/Users/x"));
    assert!(is_windows_path_like("c:\\Users\\x"));
    assert!(is_windows_path_like("//server/share/x"));
    assert!(is_windows_path_like("\\\\server\\share\\x"));
    assert!(is_windows_path_like("local:C:/Users/x"));
    assert!(is_windows_path_like("win:\\\\server\\share\\x"));
    assert!(is_windows_path_like("wrk_abc:c:/Windows/win.ini"));
    assert!(!is_windows_path_like("machine:/Users/x"));
    assert!(!is_windows_path_like("wrk_abc:/workspace/x"));
    assert!(!is_windows_path_like("src/main.rs"));

    assert!(is_windows_path_rest("C:/x"));
    assert!(is_windows_path_rest("C:\\x"));
    assert!(is_windows_path_rest("//x"));
    assert!(!is_windows_path_rest("/x"));
    assert!(!is_windows_path_rest("C:relative"));
}

#[test]
fn parses_namespace_prefixes_and_workspace_ids() {
    assert_eq!(
        path_namespace("machine:/work/a"),
        Some(("machine", "/work/a"))
    );
    assert_eq!(path_namespace("wrk_abc:c:/x"), Some(("wrk_abc", "c:/x")));
    assert_eq!(path_namespace("local:/x"), Some(("local", "/x")));
    assert_eq!(path_namespace("C:/x"), None);
    assert_eq!(path_namespace("plain/path"), None);
    assert_eq!(path_namespace("bad prefix:/x"), None);

    assert!(is_workspace_sandbox_id("wrk_abc"));
    assert!(!is_workspace_sandbox_id("machine"));
    assert!(is_machine_path_rest("/work"));
    assert!(is_machine_path_rest("~/home"));
    assert!(is_machine_path_rest("C:/x"));
    assert!(is_machine_path_rest("*"));
    assert!(!is_machine_path_rest("v2/public"));
    assert!(!is_machine_path_rest("//unc"));
}
