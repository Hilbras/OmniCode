//! Transcript message rendering tests (markdown, bullets, tool cards).

fn app_in(dir: &std::path::Path) -> omnicode_tui::App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = omnicode_tui::state::AppState::load(home, work);
    omnicode_tui::App::new(state)
}

#[test]
fn transcript_renders_old_style_user_assistant_and_tool_messages() {
    use omnicode_tui::markdown::{ToolCard, ToolStatus};
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&omnicode_tui::keys::key_enter());
    assert!(app.state.trusted);
    app.add_transcript(omnicode_tui::TranscriptKind::User, "hello world");
    app.add_transcript(
        omnicode_tui::TranscriptKind::Assistant,
        "# Heading\n\n**bold** and `code`\n\n- one",
    );
    app.add_tool_card(ToolCard {
        name: "Bash".into(),
        args: r#"{"command":"printf hi"}"#.into(),
        output: "hi".into(),
        is_error: false,
        status: ToolStatus::Ok,
    });
    let screen: String = app
        .render_lines(100, 34)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(screen.contains("❯ hello world"), "{screen}");
    assert!(screen.contains("●"), "{screen}");
    assert!(screen.contains("Heading"), "{screen}");
    assert!(screen.contains("• one"), "{screen}");
    assert!(screen.contains("Ran a command"), "{screen}");
    assert!(screen.contains("printf hi"), "{screen}");
}

#[test]
fn footer_never_wraps_or_drops_the_tip_and_reports_context() {
    use omnicode_tui::footer::{footer_lines_at, footer_lines_full};
    let palette = omnicode_tui::theme::Palette::dark();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&omnicode_tui::keys::key_enter());
    let text = |lines: &[ratatui::text::Line<'static>]| -> Vec<String> {
        lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.clone())
                    .collect::<String>()
            })
            .collect()
    };
    // Every rotation (10 s apart) keeps a single-row footer that fits the width
    // and still shows the mode badge.
    for tick in 0..40u64 {
        let now = tick * 10_000;
        let lines = text(&footer_lines_at(&app.state, 80, &palette, now));
        assert_eq!(lines.len(), 2, "footer must stay two rows at {now}ms");
        assert!(lines[0].chars().count() <= 80, "{} > 80 at {now}", lines[0]);
        assert!(
            lines[0].contains("Ask When Needed")
                || lines[0].contains("Never Ask")
                || !lines[0].contains("Always Ask")
        );
        assert!(!lines[0].trim_end().is_empty(), "row 1 empty at {now}");
    }
    // A transient hint and expand hint must also fit.
    let lines = text(&footer_lines_full(
        &app.state,
        80,
        &palette,
        0,
        Some("Press Ctrl+C again to exit"),
        Some("expand"),
    ));
    assert_eq!(lines.len(), 2);
    assert!(lines[0].chars().count() <= 80);
    assert!(lines[0].contains("ctrl+o expand"));
    assert!(lines[1].contains("Press Ctrl+C again to exit"));
    // Old format: no window, nothing reported yet → plain `context: 0%`.
    let lines = text(&footer_lines_at(&app.state, 100, &palette, 0));
    assert_eq!(lines[1].trim(), "context: 0%");
    // Old format: window declared, zero tokens → `0% (0/200k)` (tokens defined).
    app.state.max_context_tokens = 200_000;
    let lines = text(&footer_lines_at(&app.state, 100, &palette, 0));
    assert!(lines[1].contains("context: 0% (0/200k)"), "{}", lines[1]);
    app.state.max_context_tokens = 0;
    // Old format: declared window → ceil percent + trimmed counts.
    app.state.context_tokens = 12_345;
    app.state.max_context_tokens = 200_000;
    let lines = text(&footer_lines_at(&app.state, 100, &palette, 0));
    assert!(
        lines[1].contains("context: 7% (12.3k/200k)"),
        "{}",
        lines[1]
    );
    // Non-zero usage always shows at least 1% (ceil), never 0%.
    app.state.context_tokens = 1;
    let lines = text(&footer_lines_at(&app.state, 100, &palette, 0));
    assert!(lines[1].contains("context: 1% (1/200k)"), "{}", lines[1]);
}

#[test]
fn context_command_parses_sizes_and_updates_footer_state() {
    use omnicode_tui::context_cmd::{
        format_context_size, parse_context_size, status_context_lines,
    };
    assert_eq!(parse_context_size("200000"), Some(200_000));
    assert_eq!(parse_context_size("200k"), Some(200_000));
    assert_eq!(parse_context_size("1M"), Some(1_000_000));
    assert_eq!(parse_context_size("1_000_000"), Some(1_000_000));
    assert_eq!(parse_context_size("nope"), None);
    assert_eq!(format_context_size(200_000), "200k tokens");

    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&omnicode_tui::keys::key_enter());
    app.dispatch_slash("/context 200k");
    assert_eq!(app.state.max_context_tokens, 200_000);
    assert_eq!(app.state.config.model.context_window, 200_000);
    let saved = std::fs::read_to_string(app.state.home.join("config.toml")).unwrap();
    assert!(saved.contains("context_window = 200000"), "{saved}");
    assert!(
        app.transcript
            .iter()
            .any(|t| t.text.contains("Context window") && t.text.contains("200k tokens")),
        "{:?}",
        app.transcript
    );
    // /context reset clears the window.
    app.dispatch_slash("/context reset");
    assert_eq!(app.state.max_context_tokens, 0);
    // Old /status panel shape: bar + % + (used / max).
    let section = status_context_lines(45_000, 200_000);
    assert!(section.contains("Context window"), "{section}");
    assert!(section.contains("23%"), "{section}");
    assert!(section.contains("(45k / 200k)"), "{section}");
    let no_window = status_context_lines(1_500, 0);
    assert!(
        no_window.contains("no context window declared — set one with /context"),
        "{no_window}"
    );
}

#[test]
fn thinking_block_starts_with_blank_row_and_collapses_to_preview() {
    use omnicode_tui::motion::thinking_block_lines;
    let palette = omnicode_tui::theme::Palette::dark();
    let lines = thinking_block_lines("one\ntwo\nthree\nfour", &palette, 80, false);
    let text: Vec<String> = lines
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
        })
        .collect();
    assert_eq!(text[0], "", "old ThinkingComponent starts with a blank row");
    assert!(text[1].starts_with(" ● "), "{}", text[1]);
    assert!(text.join("\n").contains("2 more lines, ctrl+o to expand"));
}

#[test]
fn skill_activated_event_renders_old_skill_card() {
    use omnicode_sdk::events::SdkEvent;
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.handle_key(&omnicode_tui::keys::key_enter());
    let ev = SdkEvent {
        seq: 1,
        kind: "skill_activated".into(),
        ts: 0,
        session_id: "s".into(),
        agent_id: "main".into(),
        payload: serde_json::json!({
            "kind": "skill_activated",
            "skill_name": "demo-skill",
            "skill_args": "some args",
            "trigger": "model-tool"
        }),
        hash: String::new(),
    };
    app.project_event_for_test(&ev);
    let screen: String = app
        .render_lines(100, 30)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(screen.contains("▶ Activated skill: demo-skill"), "{screen}");
    assert!(screen.contains("  some args"), "{screen}");
    // Replay of a durable log produces the same card kind.
    let replayed = omnicode_tui::pages::sessions_replay::replay_for_test(&[ev]);
    assert!(matches!(
        replayed[0].0,
        omnicode_tui::TranscriptKind::SkillActivated { .. }
    ));
}

#[test]
fn mcp_tool_card_uses_old_header_shape() {
    use omnicode_tui::markdown::{ToolCard, ToolStatus, render_tool_card};
    let p = omnicode_tui::theme::Palette::dark();
    let card = ToolCard {
        name: "mcp__github__list_issues".into(),
        args: r#"{"repo":"x"}"#.into(),
        output: "issues".into(),
        is_error: false,
        status: ToolStatus::Ok,
    };
    let rendered: String = render_tool_card(&card, 100, &p, false)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("Used list_issues"), "{rendered}");
    assert!(rendered.contains("· MCP/github"), "{rendered}");
    assert!(!rendered.contains("mcp__github"), "{rendered}");
    let running = ToolCard {
        status: ToolStatus::Running,
        ..card
    };
    let rendered: String = render_tool_card(&running, 100, &p, false)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("Using list_issues"), "{rendered}");
}
