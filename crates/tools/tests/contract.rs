//! Contract unit tests moved out of contract.rs to keep files ≤ 400 lines.
use omnicode_tools::contract::{FileOp, ToolAccess, accesses_conflict, validate_against};
use serde_json::json;

#[test]
fn schema_validation_reports_missing_and_wrong_type() {
    let schema = json!({
        "type": "object",
        "properties": { "path": {"type": "string"}, "limit": {"type": "integer"} },
        "required": ["path"]
    });
    assert!(validate_against(&schema, &json!({"path": "a"})).is_empty());
    let issues = validate_against(&schema, &json!({"limit": "x"}));
    assert_eq!(issues.len(), 2);
    assert!(issues.iter().any(|i| i.contains("'path'")));
    assert!(issues.iter().any(|i| i.contains("'limit'")));
    assert!(!validate_against(&schema, &json!([1])).is_empty());
}

#[test]
fn access_conflicts_detect_overlapping_writes() {
    let read_a = vec![ToolAccess::read("/w/a.txt")];
    let write_a = vec![ToolAccess::write("/w/a.txt")];
    let write_b = vec![ToolAccess::write("/w/b.txt")];
    let write_dir = vec![ToolAccess::File {
        op: FileOp::Write,
        path: "/w".into(),
        recursive: true,
    }];
    assert!(accesses_conflict(&read_a, &write_a));
    assert!(!accesses_conflict(&read_a, &write_b));
    assert!(!accesses_conflict(
        &read_a,
        &vec![ToolAccess::read("/w/a.txt")]
    ));
    assert!(accesses_conflict(&write_dir, &read_a));
    assert!(accesses_conflict(&vec![ToolAccess::All], &read_a));
}
