//! Cron transcript card parity tests (old `CronMessageComponent`).

use omnicode_sdk::events::SdkEvent;
use omnicode_tui::cron_card::{CronCard, cron_detail, render_cron_card};
use omnicode_tui::pages::sessions_replay::replay_for_test;
use omnicode_tui::theme::Palette;
use omnicode_tui::{App, TranscriptKind, state::AppState};
use serde_json::json;

fn event(seq: u64, kind: &str, payload: serde_json::Value) -> SdkEvent {
    SdkEvent {
        seq,
        kind: kind.into(),
        ts: 1,
        session_id: "s-1".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

fn fired(seq: u64) -> SdkEvent {
    event(
        seq,
        "cron_fired",
        json!({
            "origin": {
                "kind": "cron",
                "jobId": "deadbeef",
                "cron": "*/5 * * * *",
                "recurring": false,
                "coalescedCount": 3,
                "stale": true
            },
            "prompt": "check build",
            "job_id": "deadbeef"
        }),
    )
}

fn text_of(app: &mut App) -> String {
    app.render_lines(100, 40)
        .iter()
        .map(|line| {
            let mut s = String::new();
            for span in &line.spans {
                s.push_str(&span.content);
            }
            s.push('\n');
            s
        })
        .collect()
}

#[test]
fn live_cron_fired_renders_old_card_layout_flags_and_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut app = App::new(AppState::load(home, work));
    app.project_event_for_test(&fired(2));
    let lines = text_of(&mut app);
    assert!(lines.contains("● Scheduled reminder fired"), "{lines}");
    assert!(
        lines.contains(
            "  */5 * * * * | job deadbeef | one-shot | 3 fires coalesced | final delivery"
        ),
        "{lines}"
    );
    assert!(lines.contains("  check build"), "{lines}");
    assert!(!lines.contains("<cron-fire"), "{lines}");
}

#[test]
fn missed_and_stale_cards_use_warning_copy_and_missed_detail() {
    let palette = Palette::dark();
    let missed = CronCard {
        job_id: None,
        cron: None,
        recurring: None,
        coalesced_count: None,
        stale: false,
        missed_count: Some(2),
        prompt: "two reminders arrived".into(),
    };
    let lines = render_cron_card(&missed, 80, &palette)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>();
    assert_eq!(lines.first().map(String::as_str), Some(""));
    assert_eq!(lines[1], "● Missed scheduled reminders");
    assert_eq!(lines[2], "  2 missed");
    assert_eq!(lines[3], "  two reminders arrived");
    let card = CronCard {
        job_id: Some("deadbeef".into()),
        cron: Some("0 9 * * *".into()),
        recurring: Some(true),
        coalesced_count: Some(1),
        stale: true,
        missed_count: None,
        prompt: "morning".into(),
    };
    assert_eq!(
        cron_detail(&card).as_deref(),
        Some("0 9 * * * | job deadbeef | final delivery")
    );
    // Prompt wrapping keeps continuation lines indented two cells.
    let long = CronCard {
        prompt: "word ".repeat(40),
        ..card
    };
    let wrapped = render_cron_card(&long, 30, &palette);
    assert!(wrapped.len() > 4);
    for line in &wrapped[3..] {
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.starts_with("  "), "{text:?}");
    }
}

#[test]
fn replay_hides_raw_envelopes_and_projects_cron_card_before_assistant() {
    let events = vec![
        event(
            1,
            "prompt_submitted",
            json!({
                "synthetic": true,
                "source": "cron",
                "text": "<cron-fire jobId=\"deadbeef\" cron=\"*/5 * * * *\" recurring=\"true\" coalescedCount=\"1\" stale=\"false\">\n<prompt>\ncheck build\n</prompt>\n</cron-fire>",
                "origin": {"kind": "cron", "jobId": "deadbeef"}
            }),
        ),
        fired(2),
        event(3, "assistant_message", json!({"text": "all good"})),
    ];
    let out = replay_for_test(&events);
    assert_eq!(out.len(), 2, "{out:?}");
    let TranscriptKind::Cron(card) = &out[0].0 else {
        panic!("expected cron card first, got {:?}", out[0].0);
    };
    assert_eq!(card.prompt, "check build");
    assert_eq!(card.job_id.as_deref(), Some("deadbeef"));
    assert_eq!(card.cron.as_deref(), Some("*/5 * * * *"));
    assert_eq!(card.recurring, Some(false));
    assert_eq!(card.coalesced_count, Some(3));
    assert!(card.stale);
    assert!(matches!(out[1].0, TranscriptKind::Assistant));
    assert_eq!(out[1].1, "all good");
    assert!(
        !out.iter()
            .any(|(kind, text)| matches!(kind, TranscriptKind::User) && text.contains("cron-fire"))
    );
}

#[test]
fn replay_supports_old_cron_job_and_cron_missed_message_origins() {
    let events = vec![
        event(
            1,
            "prompt_submitted",
            json!({
                "origin": {
                    "kind": "cron_job",
                    "jobId": "cafebabe",
                    "cron": "0 9 * * 1-5",
                    "recurring": true,
                    "coalescedCount": 2,
                    "stale": false
                },
                "text": "<cron-fire jobId=\"cafebabe\">\n<prompt>\nold reminder\n</prompt>\n</cron-fire>"
            }),
        ),
        event(
            2,
            "prompt_submitted",
            json!({
                "origin": {"kind": "cron_missed", "count": 4},
                "text": "<cron-fire jobId=\"x\">\nmissed several\n</cron-fire>"
            }),
        ),
    ];
    let out = replay_for_test(&events);
    assert_eq!(out.len(), 2, "{out:?}");
    let TranscriptKind::Cron(job) = &out[0].0 else {
        panic!("expected old cron_job card");
    };
    assert_eq!(job.prompt, "old reminder");
    assert_eq!(job.job_id.as_deref(), Some("cafebabe"));
    assert_eq!(job.coalesced_count, Some(2));
    assert_eq!(
        cron_detail(job).as_deref(),
        Some("0 9 * * 1-5 | job cafebabe | 2 fires coalesced")
    );
    let TranscriptKind::Cron(missed) = &out[1].0 else {
        panic!("expected cron_missed card");
    };
    assert_eq!(missed.missed_count, Some(4));
    assert_eq!(missed.prompt, "missed several");
}
