//! `/memory` TUI parser, page and slash-command tests (spec 0022c).

use std::fs;

use omnicode_sdk::memory::{
    MemoryDraft, MemoryScope, MemoryStore, Provenance, ReviewQueue, Sensitivity, evidence_for_text,
};
use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_enter, key_escape};
use omnicode_tui::pages::Page;
use omnicode_tui::pages::memory::{ParsedMemoryCommand, parse_memory_command};
use omnicode_tui::state::AppState;

fn render(app: &mut App) -> String {
    app.render_lines(140, 40)
        .iter()
        .map(|line| {
            let mut text = String::new();
            for span in &line.spans {
                text.push_str(&span.content);
            }
            text.push('\n');
            text
        })
        .collect()
}

fn write_config(home: &std::path::Path, text: &str) {
    fs::write(home.join("config.toml"), text).unwrap();
}

fn seed_store(home: &std::path::Path, work: &std::path::Path) -> (String, String, String) {
    fs::create_dir_all(work.join("docs")).unwrap();
    fs::write(work.join("docs/plan.md"), "original plan").unwrap();
    let mut store = MemoryStore::open_home(home).unwrap();
    let trusted = store
        .create(
            MemoryDraft::new("project uses sqlite", MemoryScope::Global, Provenance::User),
            10,
        )
        .unwrap();
    let agent = store
        .create(
            MemoryDraft::new("old caching guess", MemoryScope::Global, Provenance::Agent)
                .with_evidence(vec![evidence_for_text("docs/plan.md", "original plan", 1)]),
            20,
        )
        .unwrap();
    let secret = store
        .create(
            MemoryDraft::new(
                "secret export value",
                MemoryScope::Global,
                Provenance::System,
            )
            .with_sensitivity(Sensitivity::Secret),
            30,
        )
        .unwrap();
    fs::write(work.join("docs/plan.md"), "changed plan").unwrap();
    store.refresh_evidence(work, 40).unwrap();
    drop(store);
    (trusted.id, agent.id, secret.id)
}

#[test]
fn parse_memory_command_matches_old_copy_and_new_subcommands() {
    assert_eq!(
        parse_memory_command(""),
        ParsedMemoryCommand::List {
            scope: None,
            status: None
        }
    );
    assert_eq!(
        parse_memory_command("list repository active"),
        ParsedMemoryCommand::List {
            scope: Some("repository".into()),
            status: Some("active".into())
        }
    );
    assert_eq!(
        parse_memory_command("list bogus"),
        ParsedMemoryCommand::Error {
            message: "Unknown filter \"bogus\". Scopes: global, workspace, repository, session, channel. Statuses: active, superseded, expired, invalidated, all.".into()
        }
    );
    assert_eq!(
        parse_memory_command("show mem_1"),
        ParsedMemoryCommand::Show { id: "mem_1".into() }
    );
    assert_eq!(
        parse_memory_command("show"),
        ParsedMemoryCommand::Error {
            message: "Usage: /memory show <id>".into()
        }
    );
    assert_eq!(
        parse_memory_command("confirm mem_1"),
        ParsedMemoryCommand::Confirm { id: "mem_1".into() }
    );
    assert_eq!(
        parse_memory_command("forget mem_1 wrong fact"),
        ParsedMemoryCommand::Forget {
            id: "mem_1".into(),
            reason: Some("wrong fact".into())
        }
    );
    assert_eq!(
        parse_memory_command("forget mem_1"),
        ParsedMemoryCommand::Forget {
            id: "mem_1".into(),
            reason: None
        }
    );
    assert_eq!(
        parse_memory_command("export"),
        ParsedMemoryCommand::Export { path: None }
    );
    assert_eq!(
        parse_memory_command("export out/memories.json"),
        ParsedMemoryCommand::Export {
            path: Some("out/memories.json".into())
        }
    );
    assert_eq!(
        parse_memory_command("pending"),
        ParsedMemoryCommand::Pending
    );
    assert_eq!(
        parse_memory_command("approve rev_1"),
        ParsedMemoryCommand::Approve {
            id: Some("rev_1".into())
        }
    );
    assert_eq!(
        parse_memory_command("approve"),
        ParsedMemoryCommand::Approve { id: None }
    );
    assert!(matches!(
        parse_memory_command("wat"),
        ParsedMemoryCommand::Error { message } if message.starts_with("Unknown subcommand \"wat\".")
    ));
    let cmd = omnicode_tui::commands::find("memory").expect("memory slash command");
    assert_eq!(cmd.name, "memory");
    assert!(cmd.argument_hint.contains("pending"));
    let args: Vec<&str> = omnicode_tui::arg_completion::complete("memory", "")
        .into_iter()
        .map(|arg| arg.value)
        .collect();
    assert_eq!(
        args,
        vec![
            "list", "show", "confirm", "forget", "export", "pending", "approve"
        ]
    );
}

#[test]
fn memory_page_lists_marks_stale_opens_detail_and_acts() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let (trusted, agent, _secret) = seed_store(&home, &work);
    let mut app = App::new(AppState::load(home.clone(), work.clone()));
    app.state.session_id = Some("s-1".into());
    app.handle_key(&key_enter()); // trust
    app.dispatch_slash("/memory list");
    assert!(matches!(app.page, Some(Page::Memory(_))));
    let lines = render(&mut app);
    assert!(lines.contains("Memories (3)"), "{lines}");
    assert!(lines.contains("scope=all status=active"), "{lines}");
    assert!(lines.contains("unverified (stale)"), "{lines}");
    assert!(lines.contains("old caching guess"), "{lines}");
    assert!(lines.contains("project uses sqlite"), "{lines}");

    // Enter opens the selected (newest updated) stale row detail.
    app.handle_key(&key_enter());
    let detail = render(&mut app);
    assert!(detail.contains(&format!("Memory {agent}")), "{detail}");
    assert!(
        detail.contains("stale: a cited file changed since capture"),
        "{detail}"
    );
    assert!(detail.contains("provenance: agent"), "{detail}");
    assert!(detail.contains("evidence: docs/plan.md"), "{detail}");
    app.handle_key(&key_escape());
    assert!(render(&mut app).contains("Memories (3)"));

    // C confirms the selected unverified memory (user-only page action).
    app.handle_key(&key_char('c'));
    let confirmed = render(&mut app);
    assert!(
        confirmed.contains(&format!("Memory confirmed: {agent}")),
        "{confirmed}"
    );
    let store = MemoryStore::open_home(&home).unwrap();
    assert_eq!(
        store.get(&agent).unwrap().unwrap().trust.as_str(),
        "trusted"
    );
    drop(store);

    // F forgets the selected active memory.
    app.handle_key(&key_char('f'));
    let forgotten = render(&mut app);
    assert!(
        forgotten.contains(&format!("Memory forgotten: {agent}")),
        "{forgotten}"
    );
    // Esc closes the page.
    app.handle_key(&key_escape());
    assert!(app.page.is_none());
    let _ = trusted;
}

#[test]
fn slash_memory_show_confirm_forget_export_pending_approve() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let (trusted, agent, secret) = seed_store(&home, &work);
    let mut app = App::new(AppState::load(home.clone(), work.clone()));
    app.state.session_id = Some("s-1".into());
    app.handle_key(&key_enter());

    app.dispatch_slash(&format!("/memory show {trusted}"));
    let shown = render(&mut app);
    assert!(shown.contains("Memory"), "{shown}");
    assert!(shown.contains(&format!("id: {trusted}")), "{shown}");
    assert!(shown.contains("trust: trusted"), "{shown}");
    assert!(shown.contains("provenance: user"), "{shown}");

    app.dispatch_slash("/memory show missing");
    assert!(
        render(&mut app).contains("Memory not found, or not visible to this session."),
        "{}",
        render(&mut app)
    );

    app.dispatch_slash(&format!("/memory confirm {trusted}"));
    let unchanged = render(&mut app);
    assert!(unchanged.contains("Memory unchanged"), "{unchanged}");
    assert!(unchanged.contains("It is already trusted."), "{unchanged}");

    app.dispatch_slash(&format!("/memory confirm {agent}"));
    let confirmed = render(&mut app);
    assert!(confirmed.contains("Memory confirmed"), "{confirmed}");

    app.dispatch_slash(&format!("/memory forget {agent} cleanup"));
    let forgotten = render(&mut app);
    assert!(forgotten.contains("Memory forgotten"), "{forgotten}");
    app.dispatch_slash(&format!("/memory forget {agent}"));
    assert!(
        render(&mut app)
            .contains("Memory is not active. Run /memory list to see the current state."),
        "{}",
        render(&mut app)
    );

    // Export: visible non-secret memories only, relative to work_dir.
    let output_path = work.join("exports/memory.json");
    app.dispatch_slash("/memory export exports/memory.json");
    let exported = render(&mut app);
    assert!(exported.contains("Exported 2 memories"), "{exported}");
    assert!(exported.contains("exports/memory.json"), "{exported}");
    let text = fs::read_to_string(&output_path).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(doc["format"], "omnicode.memory.export");
    assert_eq!(doc["version"], 1);
    assert_eq!(doc["memories"].as_array().unwrap().len(), 2);
    assert!(!text.contains("secret export value"), "{text}");
    assert!(text.contains("project uses sqlite"));

    // Pending review queue listing and approval.
    let queue = ReviewQueue::in_dir(home.join("memory"));
    let draft = MemoryDraft::new(
        "pending insight from agent",
        MemoryScope::Global,
        Provenance::Agent,
    );
    let (item, _) = queue.enqueue(draft, "needs confirmation", 100).unwrap();
    app.dispatch_slash("/memory pending");
    let pending = render(&mut app);
    assert!(pending.contains("Pending memory writes (1)"), "{pending}");
    assert!(pending.contains(&item.id), "{pending}");
    assert!(pending.contains("pending insight from agent"), "{pending}");
    assert!(pending.contains("(needs confirmation)"), "{pending}");

    app.dispatch_slash(&format!("/memory approve {}", item.id));
    let approved = render(&mut app);
    assert!(approved.contains("Memory approved"), "{approved}");
    app.dispatch_slash("/memory pending");
    assert!(
        render(&mut app).contains("No pending memory writes"),
        "{}",
        render(&mut app)
    );
    app.dispatch_slash("/memory approve");
    assert!(
        render(&mut app).contains("No pending memory writes."),
        "{}",
        render(&mut app)
    );
    let store = MemoryStore::open_home(&home).unwrap();
    assert!(
        store
            .list()
            .unwrap()
            .iter()
            .any(|record| record.content == "pending insight from agent")
    );
    assert_eq!(
        store.get(&secret).unwrap().unwrap().sensitivity,
        Sensitivity::Secret
    );

    // Disabled config refuses /memory commands with the pinned copy.
    write_config(&home, "[memory]\nenabled = false\n");
    let mut disabled = App::new(AppState::load(home.clone(), work.clone()));
    disabled.handle_key(&key_enter());
    disabled.dispatch_slash("/memory list");
    let text = render(&mut disabled);
    assert!(
        text.contains("Memory is disabled. Enable the experimental memory flag (OMNICODE_EXPERIMENTAL_MEMORY=1) to manage memories."),
        "{text}"
    );
    assert!(disabled.page.is_none());
}
