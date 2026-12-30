//! Formatting snapshots for diagnostics, hover, locations and symbols.

use std::path::Path;

use omnicode_lsp::format::{
    render_definition, render_diagnostics, render_hover, render_references,
};
use omnicode_lsp::servers::MAX_RESULTS;
use omnicode_lsp::symbols::{render_document_symbols, render_workspace_symbols};
use serde_json::{Value, json};

#[test]
fn diagnostics_sorted_limited_and_rendered() {
    let workspace = Path::new("/w");
    let path = Path::new("/w/src/lib.rs");
    let diags = vec![
        json!({"range":{"start":{"line":9,"character":4},"end":{"line":9,"character":8}},"severity":2,"source":"rustc","code":"unused","message":"unused variable\nx"}),
        json!({"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}},"severity":1,"message":"boom"}),
    ];
    let rendered = render_diagnostics(path, workspace, &diags);
    assert_eq!(rendered.count, 2);
    assert!(!rendered.truncated);
    assert!(rendered.text.starts_with("Diagnostics for src/lib.rs (2):"));
    assert!(rendered.text.contains("  1:1 error: boom"));
    assert!(
        rendered
            .text
            .contains("  10:5 warning: unused variable x [rustc unused]")
    );
    assert_eq!(
        render_diagnostics(path, workspace, &[]).text,
        "No diagnostics reported for src/lib.rs."
    );
}

#[test]
fn hover_locations_and_symbols_format() {
    let workspace = Path::new("/w");
    let path = Path::new("/w/src/lib.rs");
    let hover = render_hover(
        path,
        workspace,
        3,
        5,
        "rust",
        &json!({"contents":{"kind":"markdown","value":"`fn main()`"}}),
    );
    assert_eq!(hover.count, 1);
    assert!(
        hover
            .text
            .contains("Hover at src/lib.rs:3:5 (rust):\n`fn main()`")
    );
    assert_eq!(
        render_hover(path, workspace, 1, 1, "rust", &Value::Null).text,
        "No hover information at src/lib.rs:1:1."
    );

    let defs = render_definition(
        path,
        workspace,
        1,
        1,
        &json!([{"uri":"file:///w/src/other.rs","range":{"start":{"line":2,"character":1},"end":{"line":2,"character":4}}}]),
    );
    assert!(defs.text.contains("Definitions for src/lib.rs:1:1 (1):"));
    assert!(defs.text.contains("  src/other.rs:3:2"));
    let refs = render_references(
        path,
        workspace,
        1,
        1,
        &json!({"uri":"file:///w/src/lib.rs","range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}}}),
    );
    assert!(refs.text.contains("References for src/lib.rs:1:1 (1):"));
    assert!(refs.text.contains("  src/lib.rs:1:1"));

    let symbols = render_document_symbols(
        path,
        workspace,
        &json!([{
            "name":"Widget",
            "kind":23,
            "detail":"struct",
            "range":{"start":{"line":0,"character":0},"end":{"line":5,"character":0}},
            "selectionRange":{"start":{"line":1,"character":6},"end":{"line":1,"character":12}},
            "children":[{
                "name":"run",
                "kind":12,
                "range":{"start":{"line":2,"character":2},"end":{"line":4,"character":1}},
                "selectionRange":{"start":{"line":2,"character":6},"end":{"line":2,"character":9}}
            }]
        }]),
    );
    assert!(
        symbols
            .text
            .contains("Document symbols for src/lib.rs (2):")
    );
    assert!(symbols.text.contains("  Widget [struct] 2:7 - struct"));
    assert!(symbols.text.contains("    run [function] 3:7"));

    let ws = render_workspace_symbols(
        "main",
        workspace,
        &json!([{"name":"main","kind":12,"location":{"uri":"file:///w/src/main.rs","range":{"start":{"line":4,"character":0},"end":{"line":4,"character":4}}},"containerName":"app"}]),
    );
    assert!(ws.text.contains("Workspace symbols for \"main\" (1):"));
    assert!(
        ws.text
            .contains("  main [function] src/main.rs:5:1 (in app)")
    );
}

#[test]
fn list_results_are_capped() {
    let items: Vec<Value> = (0..=MAX_RESULTS)
        .map(|index| json!({"name":format!("s{index}"),"kind":12,"location":{"uri":"file:///w/a.rs","range":{"start":{"line":0,"character":0},"end":{"line":0,"character":0}}}}))
        .collect();
    let rendered = render_workspace_symbols("", Path::new("/w"), &Value::Array(items));
    assert!(rendered.truncated);
    assert_eq!(rendered.count, MAX_RESULTS + 1);
    assert!(rendered.text.contains("… and 1 more (truncated)"));
}
