//! Markdown renderer parity tests against the old TUI renderer output.

use omnicode_tui::markdown::render_markdown;
use omnicode_tui::theme::Palette;

fn lines_of(src: &str, width: usize) -> Vec<String> {
    let p = Palette::dark();
    render_markdown(src, width, &p)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

#[test]
fn renders_bullets() {
    let src = "- one\n- two\n  - nested a\n  - nested b\n- three";
    let expected: Vec<&str> = vec![
        "• one",
        "• two",
        "    • nested a",
        "    • nested b",
        "• three",
    ];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_ordered() {
    let src = "1. alpha\n1. beta\n1. gamma";
    let expected: Vec<&str> = vec!["1. alpha", "2. beta", "3. gamma"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_nested_ordered() {
    let src = "1. First\n   1. Nested first\n   2. Nested second\n2. Second";
    let expected: Vec<&str> = vec![
        "1. First",
        "    1. Nested first",
        "    2. Nested second",
        "2. Second",
    ];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_mixed() {
    let src = "Intro:\n- one\n- two\n\nAfter list paragraph.";
    let expected: Vec<&str> = vec!["Intro:", "• one", "• two", "", "After list paragraph."];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_heading() {
    let src = "# H1\n\n## H2\n\n### H3\n\nText";
    let expected: Vec<&str> = vec!["H1", "", "H2", "", "H3", "", "Text"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_table() {
    let src = "| Name | Age |\n| --- | --- |\n| Alice | 30 |\n| Bob | 5 |";
    let expected: Vec<&str> = vec![
        "┌───────┬─────┐",
        "│ Name  │ Age │",
        "├───────┼─────┤",
        "│ Alice │ 30  │",
        "├───────┼─────┤",
        "│ Bob   │ 5   │",
        "└───────┴─────┘",
    ];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_table_wrap() {
    let src = "| Command | Description | Example |\n| --- | --- | --- |\n| npm install | Install all dependencies | npm install |\n| npm run build | Build the project | npm run build |";
    let expected: Vec<&str> = vec![
        "┌─────────────┬─────────────────────┬────────────┐",
        "│ Command     │ Description         │ Example    │",
        "├─────────────┼─────────────────────┼────────────┤",
        "│ npm install │ Install all         │ npm        │",
        "│             │ dependencies        │ install    │",
        "├─────────────┼─────────────────────┼────────────┤",
        "│ npm run     │ Build the project   │ npm run    │",
        "│ build       │                     │ build      │",
        "└─────────────┴─────────────────────┴────────────┘",
    ];
    assert_eq!(lines_of(src, 50), expected);
}

#[test]
fn renders_table_wrap2() {
    let src = "| A | B |\n|---|---|\n| one two three four five six | x |";
    let expected: Vec<&str> = vec![
        "┌──────────────────┬───┐",
        "│ A                │ B │",
        "├──────────────────┼───┤",
        "│ one two three    │ x │",
        "│ four five six    │   │",
        "└──────────────────┴───┘",
    ];
    assert_eq!(lines_of(src, 24), expected);
}

#[test]
fn renders_code() {
    let src = "Before\n\n```rust\nfn main() {\n    let x = 1;\n}\n```\n\nAfter";
    let expected: Vec<&str> = vec![
        "Before",
        "",
        "```rust",
        "  fn main() {",
        "      let x = 1;",
        "  }",
        "```",
        "",
        "After",
    ];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_quote() {
    let src = "> Quote with **bold** and `code`\n> second line";
    let expected: Vec<&str> = vec!["│ Quote with bold and code", "│ second line"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_link() {
    let src = "See [docs](https://example.com) and https://foo.bar now";
    let expected: Vec<&str> = vec!["See docs (https://example.com) and https://foo.bar now"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_inline() {
    let src = "**bold `code` bold** and *em* and _em2_ and ~~del~~";
    let expected: Vec<&str> = vec!["bold code bold and em and em2 and del"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_loose() {
    let src = "1. One\n\n2. Two\n\n3. Three";
    let expected: Vec<&str> = vec!["1. One", "", "2. Two", "", "3. Three"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_softbreak() {
    let src = "line one\nline two";
    let expected: Vec<&str> = vec!["line one", "line two"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_nested2space() {
    let src = "- a\n  - b\n    - c\n- d";
    let expected: Vec<&str> = vec!["• a", "    • b", "        • c", "• d"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_list_cont_unindented() {
    let src = "- item one\ncontinuation line\n- item two";
    let expected: Vec<&str> = vec!["• item one", "  continuation line", "• item two"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_list_ordered_code() {
    let src = "1. First item\n\n```ts\n// code\n```\n\n2. Second item";
    let expected: Vec<&str> = vec![
        "1. First item",
        "",
        "```ts",
        "  // code",
        "```",
        "",
        "2. Second item",
    ];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_bold_star_inner() {
    let src = "**bold with *italic* inside**";
    let expected: Vec<&str> = vec!["bold with italic inside"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_quote_nested_list() {
    let src = "> - a\n>   - b\n> - c";
    let expected: Vec<&str> = vec!["│ • a", "│     • b", "│ • c"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_task_list() {
    let src = "- [ ] todo\n- [x] done";
    let expected: Vec<&str> = vec!["• [ ] todo", "• [x] done"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_quote_nested() {
    let src = "> outer\n>\n> > inner";
    let expected: Vec<&str> = vec!["│ outer", "│", "│ │ inner"];
    assert_eq!(lines_of(src, 80), expected);
}

#[test]
fn renders_list_loose_para() {
    let src = "- a\n\n  second para\n\n- b";
    let expected: Vec<&str> = vec!["• a", "", "  second para", "", "• b"];
    assert_eq!(lines_of(src, 80), expected);
}
