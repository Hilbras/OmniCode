//! `/model` — searchable model picker with provider tabs and thinking effort.

use ratatui::text::Line;

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::{AppState, ModelChoice};
use crate::theme::Palette;

pub(crate) const TABS_LABEL: &str = "Tab toggle provider";
pub(crate) const MODEL_WARNING: &str = "Note: Switching models invalidates the existing prompt cache. Use /new to avoid extra token costs.";

/// `Select a model` picker (flat searchable list + provider tabs + effort).
pub struct ModelPage {
    pub models: Vec<ModelChoice>,
    /// Provider tabs: `"All"` plus provider ids in order.
    pub tabs: Vec<String>,
    pub tab: usize,
    pub query: String,
    /// Indices into `models` matching the filter (in display order).
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub current: String,
    pub effort: String,
    /// Per-alias effort override chosen with ←/→.
    pub efforts: std::collections::BTreeMap<String, String>,
    pub selected_value: Option<String>,
    pub notice: String,
}

impl ModelPage {
    /// Picker scoped to one platform: opens on that provider's tab (every
    /// provider's models stay reachable with Tab, like the old TUI).
    pub fn scoped(state: &AppState, provider_ids: &[String]) -> Self {
        let mut page = Self::new(state, None);
        if let Some(tab) = page
            .tabs
            .iter()
            .skip(1)
            .find(|t| provider_ids.iter().any(|id| id == *t))
            .cloned()
        {
            page.tab = page.tabs.iter().position(|t| *t == tab).unwrap_or(0);
            page.selected = 0;
            page.apply_filter();
        }
        page
    }

    pub fn new(state: &AppState, selected_value: Option<String>) -> Self {
        let models = state.models();
        let mut tabs = vec!["All".to_string()];
        for m in &models {
            if !tabs.iter().any(|t| t == &m.provider) {
                tabs.push(m.provider.clone());
            }
        }
        let filtered: Vec<usize> = (0..models.len()).collect();
        let current = state.model_alias.clone();
        let mut page = Self {
            tabs,
            tab: 0,
            query: String::new(),
            selected: 0,
            current,
            effort: state.thinking_effort.clone(),
            efforts: Default::default(),
            selected_value,
            notice: String::new(),
            models,
            filtered,
        };
        if let Some(sel) = &page.selected_value
            && let Some(pos) = page
                .filtered
                .iter()
                .position(|&i| &page.models[i].alias == sel)
        {
            page.selected = pos;
        }
        page
    }

    fn apply_filter(&mut self) {
        let q = self.query.to_lowercase();
        let tab = self
            .tabs
            .get(self.tab)
            .cloned()
            .unwrap_or_else(|| "All".into());
        self.filtered = self
            .models
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                let in_tab = tab == "All" || m.provider == tab;
                let hay = format!(
                    "{} {} {} {}",
                    m.name,
                    m.alias,
                    m.provider,
                    m.name.to_lowercase()
                )
                .to_lowercase();
                in_tab && (q.is_empty() || hay.contains(&q))
            })
            .map(|(i, _)| i)
            .collect();
        if self.selected >= self.filtered.len() {
            self.selected = self.filtered.len().saturating_sub(1);
        }
    }

    pub(crate) fn current_choice(&self) -> Option<&ModelChoice> {
        self.filtered.get(self.selected).map(|&i| &self.models[i])
    }

    pub(crate) fn segments_for(&self, m: &ModelChoice) -> Vec<String> {
        if m.efforts.is_empty() {
            vec!["on".into(), "off".into()]
        } else {
            m.efforts.clone()
        }
    }

    pub(crate) fn draft_effort(&self, m: &ModelChoice) -> String {
        if let Some(over) = self.efforts.get(&m.alias) {
            return over.clone();
        }
        if m.alias == self.current && !self.effort.is_empty() {
            return self.effort.clone();
        }
        let segs = self.segments_for(m);
        if m.efforts.is_empty() {
            "off".into()
        } else {
            segs.get(segs.len() / 2)
                .cloned()
                .unwrap_or_else(|| segs[0].clone())
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent, state: &mut AppState) -> PageAction {
        if ev.is_ctrl('r') {
            return self.refresh(state);
        }
        match ev.code {
            KeyCode::Escape => {
                if !self.query.is_empty() {
                    self.query.clear();
                    self.apply_filter();
                    return PageAction::Continue;
                }
                PageAction::Close
            }
            KeyCode::Up => {
                if self.selected > 0 {
                    self.selected -= 1;
                }
                PageAction::Continue
            }
            KeyCode::Down => {
                if self.selected + 1 < self.filtered.len() {
                    self.selected += 1;
                }
                PageAction::Continue
            }
            KeyCode::Tab => {
                if self.tabs.len() > 1 {
                    self.tab = (self.tab + 1) % self.tabs.len();
                    self.selected = 0;
                    self.apply_filter();
                }
                PageAction::Continue
            }
            KeyCode::BackTab => {
                if self.tabs.len() > 1 {
                    self.tab = (self.tab + self.tabs.len() - 1) % self.tabs.len();
                    self.selected = 0;
                    self.apply_filter();
                }
                PageAction::Continue
            }
            KeyCode::Left | KeyCode::Right => {
                if let Some(m) = self.current_choice().cloned() {
                    let segs = self.segments_for(&m);
                    if segs.len() > 1 {
                        let cur = self.draft_effort(&m);
                        let idx = segs.iter().position(|s| *s == cur).unwrap_or(0);
                        let next = if ev.code == KeyCode::Left {
                            (idx + segs.len() - 1) % segs.len()
                        } else {
                            (idx + 1) % segs.len()
                        };
                        self.efforts.insert(m.alias.clone(), segs[next].clone());
                    }
                }
                PageAction::Continue
            }
            KeyCode::Backspace => {
                self.query.pop();
                self.apply_filter();
                PageAction::Continue
            }
            KeyCode::Enter => {
                let Some(m) = self.current_choice().cloned() else {
                    return PageAction::Continue;
                };
                let effort = self.draft_effort(&m);
                self.select(state, &m, effort)
            }
            KeyCode::Char('s') if ev.alt => {
                let Some(m) = self.current_choice().cloned() else {
                    return PageAction::Continue;
                };
                let effort = self.draft_effort(&m);
                // Session-only: no config write.
                state.model_alias = m.alias.clone();
                state.thinking_effort = effort;
                PageAction::Notice(format!("Model (this session): {}", m.alias))
            }
            KeyCode::Char(c) if !ev.ctrl && !ev.alt => {
                self.query.push(c);
                self.apply_filter();
                PageAction::Continue
            }
            _ => PageAction::Continue,
        }
    }

    /// Refresh provider model lists (`/models`), then rebuild the picker rows.
    fn refresh(&mut self, state: &mut AppState) -> PageAction {
        let ids: Vec<String> = state.config.providers.keys().cloned().collect();
        if ids.is_empty() {
            self.notice = "No providers configured to refresh.".into();
            return PageAction::Continue;
        }
        let mut failures: Vec<String> = Vec::new();
        for id in &ids {
            match crate::provider_runtime::refresh_provider_models(state, id) {
                Ok(_) => {}
                Err(err) => failures.push(format!("{id}: {err}")),
            }
        }
        let before = self.models.len();
        self.models = state.models();
        let added = self.models.len().saturating_sub(before);
        // Rebuild tabs/filter preserving the selected alias.
        let selected_alias = self.current_choice().map(|m| m.alias.clone());
        let mut tabs = vec!["All".to_string()];
        for m in &self.models {
            if !tabs.iter().any(|t| t == &m.provider) {
                tabs.push(m.provider.clone());
            }
        }
        self.tabs = tabs;
        if self.tab >= self.tabs.len() {
            self.tab = 0;
        }
        self.apply_filter();
        if let Some(alias) = selected_alias
            && let Some(pos) = self
                .filtered
                .iter()
                .position(|&i| self.models[i].alias == alias)
        {
            self.selected = pos;
        }
        self.notice = if failures.is_empty() {
            format!("Models refreshed ({added} new).")
        } else {
            format!("Models refreshed; failed: {}", failures.join("; "))
        };
        PageAction::Continue
    }

    fn select(&mut self, state: &mut AppState, m: &ModelChoice, effort: String) -> PageAction {
        state.model_alias = m.alias.clone();
        state.thinking_effort = effort;
        state.save_config();
        state.refresh_context_window();
        PageAction::Notice(format!("Model: {}", m.alias))
    }

    pub fn lines(&self, palette: &Palette) -> Vec<Line<'static>> {
        crate::pages::model_render::render_model_page(self, 60, palette)
    }

    pub fn lines_with_width(&self, width: usize, palette: &Palette) -> Vec<Line<'static>> {
        crate::pages::model_render::render_model_page(self, width, palette)
    }
}
