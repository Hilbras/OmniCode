//! Mid-turn `NotifyUser` Updates panel state (old `NotifyPanelComponent`).
//!
//! Updates are grouped into one channel per agent (main first, then arrival).
//! `Ctrl+N` focuses the panel; `←/→` switches agent channels, `↑/↓` pages
//! updates, `Esc` blurs. Unfocused, the panel follows the latest update; when
//! focused, other channels collect an unread dot. After the turn ends it
//! folds to a one-line stub until focused, and clears when the next turn starts.

use crate::keys::{KeyCode, KeyEvent};

const MAIN_AGENT: &str = "main";
/// Maximum rendered rows per Updates page (old `NotifyPanelComponent`).
pub const MAX_PAGE_ROWS: usize = 8;

/// Pages contributed by one update: source lines chunked by `MAX_PAGE_ROWS`
/// (stable when new updates append later).
fn entry_page_count(text: &str) -> usize {
    text.lines().count().max(1).div_ceil(MAX_PAGE_ROWS)
}

fn channel_page_count(channel: &NotifyChannel) -> usize {
    channel
        .entries
        .iter()
        .map(|entry| entry_page_count(&entry.text))
        .sum::<usize>()
        .max(1)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyEntry {
    pub id: u64,
    pub agent_id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotifyChannel {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) entries: Vec<NotifyEntry>,
    pub(crate) page: usize,
    pub(crate) unread_ids: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyPanel {
    pub(crate) channels: Vec<NotifyChannel>,
    pub(crate) active_key: String,
    next_id: u64,
    pub(crate) focused: bool,
    pub(crate) ended: bool,
    pub(crate) collapsed: bool,
}

impl Default for NotifyPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl NotifyPanel {
    pub fn new() -> Self {
        Self {
            channels: Vec::new(),
            active_key: MAIN_AGENT.to_string(),
            next_id: 1,
            focused: false,
            ended: false,
            collapsed: false,
        }
    }

    /// Add an update for `agent_id`; `agent_name` is the channel label base
    /// (subagent type/name, or none for the main agent).
    pub fn upsert(&mut self, agent_id: &str, agent_name: Option<&str>, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        let label_base = agent_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(agent_id);
        let entry = NotifyEntry {
            id,
            agent_id: agent_id.to_string(),
            text: text.to_string(),
        };
        if !self.channels.iter().any(|c| c.key == agent_id) {
            let label = self.unique_label(label_base);
            let channel = NotifyChannel {
                key: agent_id.to_string(),
                label,
                entries: Vec::new(),
                page: 0,
                unread_ids: Vec::new(),
            };
            if agent_id == MAIN_AGENT {
                self.channels.insert(0, channel);
            } else {
                self.channels.push(channel);
            }
        }
        let Some(index) = self.channels.iter().position(|c| c.key == agent_id) else {
            return;
        };
        let active = self.channels[index].key == self.active_key;
        let focused = self.focused;
        let channel = &mut self.channels[index];
        channel.entries.push(entry.clone());
        if !focused {
            self.active_key = channel.key.clone();
            channel.page = channel_page_count(channel) - 1;
            channel.unread_ids.clear();
        } else if !active {
            channel.unread_ids.push(id);
        }
        self.ended = false;
        self.collapsed = false;
    }

    pub fn clear(&mut self) {
        self.channels.clear();
        self.active_key = MAIN_AGENT.to_string();
        self.focused = false;
        self.ended = false;
        self.collapsed = false;
    }

    pub fn is_empty(&self) -> bool {
        self.channels.is_empty()
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn set_ended(&mut self, ended: bool) {
        self.ended = ended;
        if ended && !self.focused {
            self.collapsed = true;
        }
        if !ended {
            self.collapsed = false;
        }
    }

    pub fn entries(&self) -> Vec<&NotifyEntry> {
        self.channels
            .iter()
            .flat_map(|c| c.entries.iter())
            .collect()
    }

    fn unique_label(&self, base: &str) -> String {
        if !self.channels.iter().any(|c| c.label == base) {
            return base.to_string();
        }
        let mut n = 2usize;
        loop {
            let candidate = format!("{base}({n})");
            if !self.channels.iter().any(|c| c.label == candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    pub(crate) fn active_index(&self) -> usize {
        self.channels
            .iter()
            .position(|c| c.key == self.active_key)
            .unwrap_or(0)
    }

    pub(crate) fn active_channel(&self) -> Option<&NotifyChannel> {
        self.channels.get(self.active_index())
    }

    /// Total pages of the active channel (each page holds at most
    /// `MAX_PAGE_ROWS` source rows).
    pub fn total_pages(&self) -> usize {
        self.active_channel().map(channel_page_count).unwrap_or(0)
    }

    /// Current page text chunk, clamped page index and total pages.
    pub(crate) fn active_page_text(&self) -> Option<(String, usize, usize)> {
        let channel = self.active_channel()?;
        let total = channel_page_count(channel);
        let page = channel.page.min(total.saturating_sub(1));
        let mut remaining = page;
        for entry in &channel.entries {
            let lines: Vec<&str> = entry.text.lines().collect();
            let pages = lines.len().max(1).div_ceil(MAX_PAGE_ROWS);
            if remaining < pages {
                let start = remaining * MAX_PAGE_ROWS;
                let end = (start + MAX_PAGE_ROWS).min(lines.len());
                let chunk = if lines.is_empty() {
                    String::new()
                } else {
                    lines[start..end].join("\n")
                };
                return Some((chunk, page, total));
            }
            remaining -= pages;
        }
        None
    }

    fn active_channel_mut(&mut self) -> Option<&mut NotifyChannel> {
        let idx = self.active_index();
        self.channels.get_mut(idx)
    }

    pub fn focus(&mut self) -> bool {
        if self.channels.is_empty() {
            return false;
        }
        self.focused = true;
        self.collapsed = false;
        if let Some(ch) = self.active_channel_mut() {
            ch.unread_ids.clear();
        }
        true
    }

    pub fn blur(&mut self) -> bool {
        if !self.focused {
            return false;
        }
        self.focused = false;
        if self.ended {
            self.collapsed = true;
        }
        true
    }

    fn prev_channel(&mut self) -> bool {
        let idx = self.active_index();
        if idx == 0 {
            return false;
        }
        self.active_key = self.channels[idx - 1].key.clone();
        if let Some(ch) = self.active_channel_mut() {
            ch.page = channel_page_count(ch).saturating_sub(1);
            ch.unread_ids.clear();
        }
        true
    }

    fn next_channel(&mut self) -> bool {
        let idx = self.active_index();
        if idx + 1 >= self.channels.len() {
            return false;
        }
        self.active_key = self.channels[idx + 1].key.clone();
        if let Some(ch) = self.active_channel_mut() {
            ch.page = channel_page_count(ch).saturating_sub(1);
            ch.unread_ids.clear();
        }
        true
    }

    fn prev_page(&mut self) -> bool {
        let Some(ch) = self.active_channel_mut() else {
            return false;
        };
        if ch.page == 0 {
            return false;
        }
        ch.page -= 1;
        true
    }

    fn next_page(&mut self) -> bool {
        let total = self.total_pages();
        let Some(ch) = self.active_channel_mut() else {
            return false;
        };
        if ch.page + 1 >= total {
            return false;
        }
        ch.page += 1;
        true
    }

    /// Key handling. Returns `Some(redraw)` when the panel consumed the key.
    /// `Ctrl+N` toggles focus (or expands a collapsed stub); when focused,
    /// arrows switch/page and Esc blurs.
    pub fn handle_key(&mut self, ev: &KeyEvent) -> Option<bool> {
        if ev.is_ctrl('n') {
            if self.channels.is_empty() {
                return None;
            }
            if self.focused {
                self.next_page();
            } else {
                self.focus();
            }
            return Some(true);
        }
        if ev.is_ctrl('p') {
            if self.channels.is_empty() {
                return None;
            }
            if !self.focused {
                self.focus();
            }
            self.prev_page();
            return Some(true);
        }
        if !self.focused {
            return None;
        }
        match ev.code {
            KeyCode::Escape => {
                self.blur();
                Some(true)
            }
            KeyCode::Left => Some(self.prev_channel()),
            KeyCode::Right => Some(self.next_channel()),
            KeyCode::Up => Some(self.prev_page()),
            KeyCode::Down => Some(self.next_page()),
            _ => None,
        }
    }
}
