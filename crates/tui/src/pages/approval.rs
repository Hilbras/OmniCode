//! Approval page shown in the editor band when a queued tool call needs the
//! user's decision (old TUI `ApprovalPanel` choices and copy).

use omnicode_sdk::approvals::{ApprovalDecision, ApprovalRequest, ApprovalResponse};
use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::theme::Palette;

/// The pending approval being shown.
#[derive(Debug, Clone)]
pub struct PendingApproval {
    pub request: ApprovalRequest,
    pub selected: usize,
    pub feedback: String,
    pub feedback_mode: bool,
    /// Full-screen preview (`ctrl+e`) is open.
    pub expanded: bool,
    /// Scroll offset of the preview body.
    pub scroll: usize,
    /// Reply channel for this exact request (None in UI-only tests).
    pub reply: Option<std::sync::mpsc::Sender<ApprovalResponse>>,
}

/// One choice in the approval panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovalChoice {
    pub label: &'static str,
    pub decision: ApprovalDecision,
    pub requires_feedback: bool,
}

/// Choices in old TUI order (Reject is the default selection).
pub const APPROVAL_CHOICES: [ApprovalChoice; 4] = [
    ApprovalChoice {
        label: "Approve once",
        decision: ApprovalDecision::Allow,
        requires_feedback: false,
    },
    ApprovalChoice {
        label: "Approve for this session",
        decision: ApprovalDecision::AllowSession,
        requires_feedback: false,
    },
    ApprovalChoice {
        label: "Reject",
        decision: ApprovalDecision::Deny,
        requires_feedback: false,
    },
    ApprovalChoice {
        label: "Reject with feedback",
        decision: ApprovalDecision::Deny,
        requires_feedback: true,
    },
];

/// Title for the approval panel by tool name (old `headerFor` copy).
pub fn approval_title(tool_name: &str) -> String {
    match tool_name {
        "Bash" => "Run this command?".to_string(),
        "Write" => "Write this file?".to_string(),
        "Edit" => "Apply these edits?".to_string(),
        "ApplyPatch" => "Apply this patch?".to_string(),
        "TaskStop" => "Stop this task?".to_string(),
        "ExitPlanMode" => "Ready to build with this plan?".to_string(),
        other => format!("Approve {other}?"),
    }
}

/// Render the approval panel as editor-band lines (see `render_lines` usage).
pub fn approval_lines(
    pending: &PendingApproval,
    width: usize,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let w = width.max(20);
    let inner = w.saturating_sub(4);
    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(Span::styled(
        "─".repeat(w),
        palette.fg(palette.border_focus),
    )));
    lines.push(Line::from(vec![
        Span::styled("  ▶ ", palette.bold(palette.border_focus)),
        Span::styled(
            approval_title(&pending.request.tool_name),
            palette.bold(palette.border_focus),
        ),
    ]));
    lines.push(Line::from(""));
    let detail = if pending.request.action.is_empty() {
        format!("{} {}", pending.request.tool_name, pending.request.args)
    } else {
        pending.request.action.clone()
    };
    let rows = crate::pages::widgets_text::wrap_text_all(&detail, inner.saturating_sub(2));
    const VISIBLE_ROWS: usize = 8;
    let hidden = rows.len().saturating_sub(VISIBLE_ROWS);
    let clipped_word = rows.iter().any(|row| row.ends_with('…'));
    for row in rows.iter().take(VISIBLE_ROWS) {
        lines.push(Line::from(Span::styled(
            format!("  {row}"),
            palette.fg(palette.text_dim),
        )));
    }
    if hidden > 0 {
        lines.push(Line::from(Span::styled(
            format!("  … {hidden} more line(s) hidden (ctrl+e to preview)"),
            palette.fg(palette.text_muted),
        )));
    } else if clipped_word {
        lines.push(Line::from(Span::styled(
            "  … clipped line(s) hidden (ctrl+e to preview)".to_string(),
            palette.fg(palette.text_muted),
        )));
    }
    lines.push(Line::from(""));
    for (idx, choice) in APPROVAL_CHOICES.iter().enumerate() {
        let is_selected = idx == pending.selected;
        let label = format!("{}. {}", idx + 1, choice.label);
        if pending.feedback_mode && choice.requires_feedback && is_selected {
            lines.push(Line::from(vec![
                Span::styled("  ▶ ", palette.bold(palette.accent)),
                Span::styled(label, palette.bold(palette.accent)),
            ]));
            lines.push(Line::from(vec![
                Span::styled("     > ", palette.fg(palette.text_dim)),
                Span::styled(pending.feedback.clone(), palette.fg(palette.text)),
                Span::styled("▏", palette.fg(palette.accent)),
            ]));
        } else if is_selected {
            lines.push(Line::from(vec![
                Span::styled("  ▶ ", palette.bold(palette.accent)),
                Span::styled(label, palette.bold(palette.accent)),
            ]));
        } else {
            lines.push(Line::from(Span::styled(
                format!("    {label}"),
                palette.fg(palette.text_strong),
            )));
        }
    }
    lines.push(Line::from(""));
    if pending.feedback_mode {
        lines.push(Line::from(Span::styled(
            "  Type feedback · ↵ submit.",
            palette.fg(palette.text_dim),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "  ↑/↓ select · 1-4 choose · ↵ confirm · ctrl+e preview",
            palette.fg(palette.text_dim),
        )));
    }
    lines.push(Line::from(Span::styled(
        "─".repeat(w),
        palette.fg(palette.border_focus),
    )));
    lines
}

/// Key handling result for the approval page.
pub enum ApprovalKey {
    Continue,
    Respond(ApprovalResponse),
}

impl PendingApproval {
    pub fn new(request: ApprovalRequest) -> Self {
        Self::with_reply(request, None)
    }

    /// Build a pending approval bound to one request's reply channel.
    pub fn with_reply(
        request: ApprovalRequest,
        reply: Option<std::sync::mpsc::Sender<ApprovalResponse>>,
    ) -> Self {
        Self {
            request,
            // Old default: Reject (index 2).
            selected: 2,
            feedback: String::new(),
            feedback_mode: false,
            expanded: false,
            scroll: 0,
            reply,
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> ApprovalKey {
        if ev.ctrl && ev.code == KeyCode::Char('e') {
            self.expanded = !self.expanded;
            self.scroll = 0;
            return ApprovalKey::Continue;
        }
        if self.expanded {
            let max = crate::pages::approval_preview::preview_lines(&self.request)
                .len()
                .saturating_sub(1);
            match ev.code {
                KeyCode::Escape => {
                    self.expanded = false;
                    self.scroll = 0;
                }
                KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
                KeyCode::Down => self.scroll = (self.scroll + 1).min(max),
                KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(10),
                KeyCode::PageDown => self.scroll = (self.scroll + 10).min(max),
                KeyCode::Home => self.scroll = 0,
                KeyCode::End => self.scroll = max,
                _ => {}
            }
            return ApprovalKey::Continue;
        }
        if ev.code == KeyCode::Escape {
            return ApprovalKey::Respond(ApprovalResponse::deny("rejected"));
        }
        if self.feedback_mode {
            match ev.code {
                KeyCode::Enter => return self.response_for(self.selected),
                KeyCode::Up => {
                    self.feedback_mode = false;
                    self.selected =
                        (self.selected + APPROVAL_CHOICES.len() - 1) % APPROVAL_CHOICES.len();
                }
                KeyCode::Down => {
                    self.feedback_mode = false;
                    self.selected = (self.selected + 1) % APPROVAL_CHOICES.len();
                }
                KeyCode::Backspace => {
                    self.feedback.pop();
                }
                KeyCode::Char(c) if !ev.ctrl && !ev.alt => self.feedback.push(c),
                _ => {}
            }
            return ApprovalKey::Continue;
        }
        match ev.code {
            KeyCode::Up => {
                self.selected =
                    (self.selected + APPROVAL_CHOICES.len() - 1) % APPROVAL_CHOICES.len();
            }
            KeyCode::Down => {
                self.selected = (self.selected + 1) % APPROVAL_CHOICES.len();
            }
            KeyCode::Enter => {
                if APPROVAL_CHOICES[self.selected].requires_feedback {
                    self.feedback_mode = true;
                    return ApprovalKey::Continue;
                }
                return self.response_for(self.selected);
            }
            KeyCode::Char(c) if !ev.ctrl && !ev.alt => {
                if let Some(n) = c.to_digit(10)
                    && (1..=APPROVAL_CHOICES.len() as u32).contains(&n)
                {
                    let idx = n as usize - 1;
                    self.selected = idx;
                    if APPROVAL_CHOICES[idx].requires_feedback {
                        self.feedback_mode = true;
                        return ApprovalKey::Continue;
                    }
                    return self.response_for(idx);
                }
            }
            _ => {}
        }
        ApprovalKey::Continue
    }

    fn response_for(&self, idx: usize) -> ApprovalKey {
        let choice = APPROVAL_CHOICES[idx];
        let reason = if self.feedback.trim().is_empty() {
            None
        } else {
            Some(self.feedback.trim().to_string())
        };
        ApprovalKey::Respond(ApprovalResponse {
            decision: choice.decision,
            reason,
        })
    }
}

/// PageAction bridge used by the app when an approval page is open.
pub fn handle_approval_key(
    pending: &mut PendingApproval,
    ev: &KeyEvent,
) -> Option<ApprovalResponse> {
    match pending.handle_key(ev) {
        ApprovalKey::Continue => None,
        ApprovalKey::Respond(resp) => Some(resp),
    }
}

/// Format an approval decision as a transcript line.
pub fn decision_note(decision: ApprovalDecision) -> &'static str {
    match decision {
        ApprovalDecision::Allow => "Approved once",
        ApprovalDecision::AllowSession => "Approved for this session",
        ApprovalDecision::Deny => "Rejected",
    }
}

/// Unused `PageAction` import guard: the approval page is rendered via the
/// app's editor band, not the `Page` enum.
#[allow(dead_code)]
fn _page_action_ref(_: PageAction) {}
