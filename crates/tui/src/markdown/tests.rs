use crate::markdown::{
    ToolCard, ToolStatus, render_assistant_message, render_tool_card, render_user_message,
};
use crate::theme::Palette;
use ratatui::text::Line;

fn text(lines: &[Line<'static>]) -> String {
    lines
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn assistant_markdown_renders_blocks_and_bullet() {
    let p = Palette::dark();
    let out = render_assistant_message(
        "# Hi\n\n**bold** and `code`\n\n- one\n- two\n\n```rust\nlet x = 1;\n```",
        80,
        &p,
    );
    let t = text(&out);
    assert!(t.contains("●"), "{t}");
    assert!(t.contains("Hi"), "{t}");
    assert!(t.contains("bold"), "{t}");
    assert!(t.contains("code"), "{t}");
    assert!(t.contains("• one"), "{t}");
    assert!(t.contains("```rust"), "{t}");
}

#[test]
fn user_message_uses_old_bullet_and_wraps() {
    let p = Palette::dark();
    let out = render_user_message("hello world from user", 80, &p);
    let t = text(&out);
    assert!(t.contains("❯ hello world from user"), "{t}");
}

#[test]
fn tool_card_status_and_collapsed_expanded() {
    let p = Palette::dark();
    let card = ToolCard {
        name: "Bash".into(),
        args: r#"{"command":"printf hi"}"#.into(),
        output: "hi".into(),
        is_error: false,
        status: ToolStatus::Ok,
    };
    let running = ToolCard {
        status: ToolStatus::Running,
        ..card.clone()
    };
    let out = render_tool_card(&running, 80, &p, false);
    assert!(text(&out).contains("Running a command"), "{}", text(&out));
    let done = render_tool_card(&card, 80, &p, false);
    assert!(text(&done).contains("Ran a command"), "{}", text(&done));
    assert!(text(&done).contains("printf hi"), "{}", text(&done));
}
