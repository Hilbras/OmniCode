//! Keyboard routing for secondary mode panels (loop confirmation, `/btw`,
//! `NotifyUser` Updates). Split from `app.rs` to keep it small.

use crate::app::App;
use crate::keys::KeyEvent;
use crate::pages::Page;
use crate::pages::model::ModelPage;

impl App {
    /// Loop-guard confirmation owns the keyboard while shown; Esc continues
    /// without stopping the turn, Stop cancels it.
    pub(crate) fn handle_loop_confirm_key(&mut self, ev: &KeyEvent) -> Option<bool> {
        self.pending_loop_confirm.as_ref()?;
        let decision = self
            .pending_loop_confirm
            .as_mut()
            .and_then(|dialog| dialog.handle_key(ev));
        if let Some(decision) = decision {
            self.pending_loop_confirm = None;
            if decision == crate::loop_confirm::LoopDecision::Stop {
                self.cancel_turn();
            }
        }
        Some(true)
    }

    /// `/btw` panel: Esc closes it (empty draft), arrows/Page keys scroll it;
    /// Updates panel: `Ctrl+N` toggles focus, focused arrows page channels.
    pub(crate) fn handle_btw_notify_key(&mut self, ev: &KeyEvent) -> Option<bool> {
        if self.btw_panel.is_some()
            && self.draft.is_empty()
            && ev.code == crate::keys::KeyCode::Escape
        {
            self.close_btw_panel();
            return Some(true);
        }
        if self.btw_panel.is_some() && self.draft.is_empty() {
            let redraw = self
                .btw_panel
                .as_mut()
                .and_then(|panel| panel.handle_scroll_key(&ev.code));
            if let Some(redraw) = redraw {
                return Some(redraw);
            }
        }
        if self.page.is_none() {
            return self.notify_panel.handle_key(ev);
        }
        None
    }

    /// After a provider flow selects a platform: open the model picker scoped
    /// to its providers (old TUI: picking a model is what activates a platform).
    pub(crate) fn apply_provider_followup(&mut self) {
        if let Some(Page::Providers(page)) = &mut self.page
            && let Some((_label, ids)) = page.select_platform.take()
        {
            let scoped = ModelPage::scoped(&self.state, &ids);
            self.page = Some(Page::Model(scoped));
            self.provider_scope = Some(ids);
        }
    }
}
