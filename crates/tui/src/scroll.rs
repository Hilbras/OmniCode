//! Transcript scrolling (old alt-screen `ScrollView` semantics): the view
//! follows the live end by default; scrolling up detaches it (keeping the same
//! top line as new output arrives), scrolling back to the bottom or sending a
//! prompt re-attaches. Page keys use the viewport height with a 4-line overlap.

use crate::app::App;
use crate::keys::{KeyCode, KeyEvent};

const PAGE_SCROLL_OVERLAP: usize = 4;

impl App {
    /// Whether the transcript is scrolled away from the live end.
    pub fn is_scrolled(&self) -> bool {
        !self.scroll_follow_end.get()
    }

    /// Lines scrolled above the live end (0 when following).
    pub fn scroll_offset(&self) -> usize {
        if self.scroll_follow_end.get() {
            0
        } else {
            self.scroll_max.get().saturating_sub(self.scroll_top.get())
        }
    }

    /// Scroll by `delta` lines (old `ScrollView::scrollBy`: positive moves the
    /// viewport down toward newer content, negative moves up toward older).
    /// Updates the follow-end state.
    pub(crate) fn scroll_by(&mut self, delta: isize) {
        if delta == 0 {
            return;
        }
        let max = self.scroll_max.get();
        let start = if self.scroll_follow_end.get() {
            max as isize
        } else {
            self.scroll_top.get() as isize
        };
        let next = (start + delta).clamp(0, max as isize) as usize;
        self.scroll_top.set(next);
        self.scroll_follow_end.set(next >= max);
    }

    /// Old `scrollToStart`: jump to the very top.
    pub(crate) fn scroll_to_top(&mut self) {
        self.scroll_top.set(0);
        self.scroll_follow_end.set(self.scroll_max.get() == 0);
    }

    /// Old `scrollToEnd`: re-attach to the live end.
    pub(crate) fn scroll_to_bottom(&mut self) {
        self.scroll_follow_end.set(true);
    }

    /// Handle a scroll key when no page/approval/question owns the screen.
    /// Returns `Some(redraw)` when the key was consumed.
    ///
    /// Mirrors old alt-screen defaults: PageUp/PageDown page with a 4-line
    /// overlap; Home/End jump to top/bottom only while the transcript can
    /// actually scroll (otherwise they keep their editor meaning).
    pub(crate) fn handle_scroll_key(&mut self, ev: &KeyEvent) -> Option<bool> {
        if self.scroll_max.get() == 0 {
            return None;
        }
        let page = self
            .viewport_height
            .get()
            .max(1)
            .saturating_sub(PAGE_SCROLL_OVERLAP)
            .max(1) as isize;
        match ev.code {
            KeyCode::PageUp => {
                self.scroll_by(-page);
                Some(true)
            }
            KeyCode::PageDown => {
                self.scroll_by(page);
                Some(true)
            }
            KeyCode::Home if !ev.alt => {
                self.scroll_to_top();
                Some(true)
            }
            KeyCode::End if !ev.alt => {
                self.scroll_to_bottom();
                Some(true)
            }
            _ => None,
        }
    }
}
