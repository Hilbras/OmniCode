//! Screen composition: body, activity pane, inline page band, editor, footer.

use ratatui::text::{Line, Span};

use crate::app::{App, TranscriptKind};
use crate::markdown::{render_assistant_message, render_tool_card, render_user_message};
use crate::render_helpers::{composite_indicator, render_skill_activated, transcript_style};

/// Compose the whole screen for the given terminal size.
pub fn render_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let w = width as usize;
    let p = &app.palette;
    // Full-screen takeover pages replace everything.
    if let Some(page) = &app.page
        && page.is_takeover()
    {
        let mut lines = page.lines(width, height, p, now_ms_i64());
        lines.resize(height as usize, Line::from(""));
        return lines;
    }
    // Expanded approval preview takes over the screen (old ApprovalPreviewViewer).
    if let Some(pending) = &app.pending_approval
        && pending.expanded
    {
        return crate::pages::approval_preview::preview_rows(
            &pending.request,
            pending.scroll,
            width,
            height,
            p,
        );
    }
    let mut body: Vec<Line<'static>> = Vec::new();
    body.extend(crate::chrome::welcome_lines(&app.state, w, p));
    if app.state.session_id.is_none() {
        body.push(crate::chrome::dim_line(
            "  No session yet — one will be created on your first message.",
            p,
        ));
    }
    body.push(Line::from(""));
    // Old `shouldPlaceActivitySpinnerInAgentSwarm`: while an AgentSwarm tool
    // call is live and the turn is waiting/tool, the moon spinner moves into
    // the swarm status line instead of the activity pane.
    let swarm_spinner = app.has_active_swarm_tool_call()
        && matches!(
            app.activity,
            crate::motion::ActivityMode::Waiting | crate::motion::ActivityMode::Tool
        );
    let swarm_spinner_text =
        swarm_spinner.then(|| crate::motion::SpinnerStyle::Moon.frame_at(app.now_ms));
    let swarm_grid_rows =
        crate::swarm_panel_layout::grid_height_for_terminal_rows(height as usize, 6);
    for (index, item) in app.transcript.iter().enumerate() {
        if matches!(&item.kind, TranscriptKind::Subagent(_)) {
            let first = index == 0
                || !matches!(&app.transcript[index - 1].kind, TranscriptKind::Subagent(_));
            if !first {
                continue;
            }
            let cards: Vec<&crate::transcript::SubagentCard> = app.transcript[index..]
                .iter()
                .take_while(|item| matches!(&item.kind, TranscriptKind::Subagent(_)))
                .filter_map(|item| match &item.kind {
                    TranscriptKind::Subagent(card) => Some(card),
                    _ => None,
                })
                .collect();
            let inner_w = w.saturating_sub(2).max(1);
            let mut lines = if cards.len() == 1 {
                crate::subagent_render::render_subagent_card(cards[0], inner_w, app.now_ms, p)
            } else {
                crate::subagent_group_render::render_subagent_group(&cards, inner_w, app.now_ms, p)
            };
            for line in &mut lines {
                line.spans.insert(0, Span::raw(" "));
            }
            body.extend(lines);
            continue;
        }
        match &item.kind {
            TranscriptKind::Thinking => {
                body.extend(crate::motion::thinking_block_lines(
                    &item.text,
                    p,
                    w,
                    app.expand_thinking,
                ));
            }
            TranscriptKind::User => {
                body.extend(render_user_message(&item.text, w, p));
            }
            TranscriptKind::Assistant => {
                body.extend(render_assistant_message(&item.text, w, p));
            }
            TranscriptKind::Tool(card) => {
                body.extend(render_tool_card(card, w, p, app.expand_thinking));
            }
            TranscriptKind::Subagent(_) => {}
            TranscriptKind::Task(card) => {
                body.extend(crate::task_card::render_task_card(card, w, p));
            }
            TranscriptKind::Cron(card) => {
                body.extend(crate::cron_card::render_cron_card(card, w, p));
            }
            TranscriptKind::ShellInput(command) => {
                // Old bash-input: plain user entry with a `$ ` bullet in the
                // shellMode hue.
                body.push(Line::from(""));
                body.push(Line::from(Span::styled(
                    format!(" $ {command}"),
                    p.fg(p.shell_mode),
                )));
            }
            TranscriptKind::ShellOutput {
                stdout,
                stderr,
                is_error,
            } => {
                body.extend(crate::shell_mode::output_lines(
                    stdout,
                    stderr,
                    *is_error,
                    app.expand_thinking,
                    p,
                    w,
                ));
            }
            TranscriptKind::SwarmMarker { label, dim } => {
                let color = if *dim { p.text_dim } else { p.success };
                let text = format!("● {label}");
                let clipped = if text.chars().count() > w {
                    if w == 0 {
                        String::new()
                    } else {
                        format!("{}…", text.chars().take(w - 1).collect::<String>())
                    }
                } else {
                    text
                };
                body.push(Line::from(""));
                body.push(Line::from(Span::styled(clipped, p.bold(color))));
            }
            TranscriptKind::SwarmPanel(panel) => {
                // Old panel lived inside the transcript GutterContainer
                // (CHROME_GUTTER = 1 both sides): the child rendered at
                // `width - 2` and the container prefixed one more gutter cell.
                // Replicate both so the panel spans the same columns as old.
                let panel_width = w.saturating_sub(2).max(1);
                let mut panel_lines = crate::swarm_panel_render::render_lines(
                    panel,
                    panel_width,
                    Some(swarm_grid_rows),
                    app.now_ms,
                    swarm_spinner_text,
                    p,
                );
                for line in &mut panel_lines {
                    line.spans.insert(0, Span::raw(" "));
                }
                body.extend(panel_lines);
            }
            TranscriptKind::SkillActivated { name, args } => {
                body.extend(render_skill_activated(name, args.as_deref(), w, p));
            }
            TranscriptKind::GoalPanel(snapshot) => {
                body.push(Line::from(""));
                body.extend(crate::goal_ui::goal_panel_lines(snapshot, w, p));
            }
            TranscriptKind::GoalSet => {
                body.push(Line::from(""));
                body.push(Line::from(vec![
                    Span::styled(crate::markdown::render::GUTTER, p.bold(p.primary)),
                    Span::styled("● ", p.bold(p.primary)),
                    Span::styled("Goal set", p.bold(p.primary)),
                ]));
            }
            TranscriptKind::GoalMarker { headline, tone } => {
                let style = match tone {
                    crate::app::GoalTone::Warning => p.bold(p.warning),
                    crate::app::GoalTone::Primary => p.bold(p.primary),
                    crate::app::GoalTone::Success => p.bold(p.success),
                    crate::app::GoalTone::Dim => p.fg(p.text_dim),
                };
                body.push(Line::from(""));
                body.push(Line::from(vec![
                    Span::styled("● ", style),
                    Span::styled(headline.clone(), style),
                ]));
            }
            TranscriptKind::GoalComplete(text) => {
                body.extend(render_assistant_message(text, w, p));
            }
            TranscriptKind::Compaction(view) => {
                body.extend(crate::compaction_ui::compaction_lines(
                    view,
                    w,
                    p,
                    app.expand_thinking,
                    app.now_ms,
                    app.compaction_tip.as_deref(),
                ));
            }
            TranscriptKind::PlanBox(plan) => {
                body.extend(crate::plan_box::render_plan_box(plan, w, p));
            }
            TranscriptKind::BackgroundAgent(card) => {
                body.extend(crate::background_agent_card::render_background_agent(
                    card,
                    w.saturating_sub(2).max(1),
                    p,
                ));
            }
            TranscriptKind::Status(report) => {
                body.push(Line::from(""));
                body.extend(crate::status_panel::render_report(report, p));
            }
            TranscriptKind::Info | TranscriptKind::Notice | TranscriptKind::Error => {
                for line in item.text.lines() {
                    let style = transcript_style(&item.kind, p);
                    body.push(Line::from(Span::styled(format!("  {line}"), style)));
                }
            }
        }
    }
    // Live `!` shell command: running tail card above the activity pane.
    if let Some(run) = &app.active_shell {
        body.extend(crate::shell_mode::running_lines(run, p, app.now_ms, w));
    }
    // Streaming deltas: live thinking block + live text before the activity pane.
    if let Some(turn) = &app.active_turn {
        if !turn.streaming_thinking.trim().is_empty() {
            body.extend(crate::motion::live_thinking_lines(
                &turn.streaming_thinking,
                app.now_ms,
                p,
                w,
                2,
            ));
        }
        if !turn.streaming_text.is_empty() {
            body.extend(render_assistant_message(&turn.streaming_text, w, p));
        }
    }
    // Activity pane (moon/braille spinner + working tip) while a turn runs.
    // While compacting the compaction block carries the running indicator
    // (old `resolveActivityPaneMode`: isCompacting → hidden).
    if app.pending_approval.is_none()
        && app.pending_question.is_none()
        && app.active_shell.is_none()
        && !app.is_compacting()
        && !swarm_spinner
    {
        let tip = crate::motion::working_tip_for(app.now_ms);
        body.extend(crate::motion::activity_lines(
            app.activity,
            Some(tip.as_str()),
            app.now_ms,
            p,
            w,
        ));
    }

    let transient = app.transient_hint();
    let expand = app.expand_hint();
    let footer = crate::chrome::footer_lines_full(
        &app.state,
        w,
        p,
        app.now_ms,
        transient.as_deref(),
        expand,
    );
    // Inline band: approval panel > page > editor. Old TUI wraps this in a
    // one-cell gutter container, so content is laid out at width-2 and each
    // row is prefixed with one space.
    let band_w = w.saturating_sub(2).max(4) as u16;
    let mut band: Vec<Line<'static>> = if let Some(confirm) = &app.pending_loop_confirm {
        confirm.lines(band_w as usize, p)
    } else if let Some(pending) = &app.pending_question {
        crate::pages::question_render::question_lines(&pending.page, band_w as usize, p)
    } else if let Some(pending) = &app.pending_approval {
        crate::pages::approval::approval_lines(pending, band_w as usize, p)
    } else {
        match &app.page {
            Some(page) => page.lines(band_w, height, p, now_ms_i64()),
            None => crate::chrome::editor_lines_with_mode(
                &app.draft,
                app.cursor,
                band_w as usize,
                p,
                &app.slash_matches,
                app.completion_selected,
                crate::chrome::EditorMode {
                    bash: app.state.shell_mode,
                    plan: app.state.plan_mode,
                },
            ),
        }
    };
    for line in &mut band {
        line.spans.insert(0, Span::raw(" "));
    }

    // Queue pane (old `QueuePaneComponent`) sits above the editor band inside
    // the same one-cell gutter.
    let queue_inner = w.saturating_sub(2).max(4);
    let mut queue = app.queue_lines(queue_inner, p);
    for line in &mut queue {
        line.spans.insert(0, Span::raw(" "));
    }
    // Todo panel (old `TodoPanelComponent`): transcript → activity → todo →
    // updates → BTW → queue → editor. Sits above the queue/editor band in the
    // same gutter.
    let mut todo = app.todo_lines(queue_inner, p);
    for line in &mut todo {
        line.spans.insert(0, Span::raw(" "));
    }
    let mut notify = app.notify_panel.lines(queue_inner, p);
    for line in &mut notify {
        line.spans.insert(0, Span::raw(" "));
    }
    let btw_rows = (height as usize / 3).saturating_sub(1).max(2);
    let mut btw = app
        .btw_panel
        .as_ref()
        .map(|panel| panel.lines(queue_inner, btw_rows, p))
        .unwrap_or_default();
    for line in &mut btw {
        line.spans.insert(0, Span::raw(" "));
    }
    // Layout: body takes remaining room, then todo, updates, btw, queue, band, footer.
    let fixed = todo.len() + notify.len() + btw.len() + queue.len() + band.len() + footer.len();
    let body_room = (height as usize).saturating_sub(fixed);
    app.viewport_height.set(body_room.max(1));
    // Scrolling (old alt-screen ScrollView): follow the live end by default;
    // when detached, keep the same top line as content grows.
    let max_scroll = body.len().saturating_sub(body_room);
    app.scroll_max.set(max_scroll);
    let start = if app.scroll_follow_end.get() {
        max_scroll
    } else {
        app.scroll_top.get().min(max_scroll)
    };
    if !app.scroll_follow_end.get() && start >= max_scroll {
        app.scroll_follow_end.set(true);
    } else if !app.scroll_follow_end.get() {
        app.scroll_top.set(start);
    }
    let offset = max_scroll - start;
    let end = start + body_room.min(body.len().saturating_sub(start));
    let mut visible: Vec<Line<'static>> = body[start..end].to_vec();
    // Old `compositeScrollToEndIndicator`: when scrolled away from the end, a
    // centered ` ↓ Jump to bottom ` pill is composited over the last transcript
    // row (content left of the pill stays visible, the pill region replaces
    // the line).
    if offset > 0
        && body_room > 0
        && let Some(last) = visible.last_mut()
    {
        let pill = " ↓ Jump to bottom ";
        *last = composite_indicator(last, w, pill, p.fg(p.primary));
    }
    let mut out = visible;
    while out.len() < body_room {
        out.push(Line::from(""));
    }
    out.extend(todo);
    out.extend(notify);
    out.extend(btw);
    out.extend(queue);
    out.extend(band);
    out.extend(footer);
    out
}

pub use crate::render_cursor::editor_cursor;

fn now_ms_i64() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
