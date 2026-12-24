//! Save and close decisions. The app supplies current dirty tabs after applying a
//! save result and performs the returned action, including any platform work.

use super::tab::TabId;

/// What the user asked to do after a successful save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Then {
    CloseTab,
    SaveNext,
}

/// A single action for the app. A window close keeps tabs for session restore.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    Wait,
    Ask(TabId),
    Remove(TabId),
    SaveNext,
    CloseWindow,
}

#[derive(Debug, Default)]
enum Window {
    #[default]
    Open,
    Asking {
        discarded: Vec<TabId>,
    },
    Approved,
}

#[derive(Debug, Default)]
pub(super) struct SaveClose {
    // Background save results have no tab id. Keep the one target and its
    // continuation together until the write succeeds or is abandoned.
    saving: Option<(TabId, Option<Then>)>,
    window: Window,
    pub(super) pending_saves: Vec<TabId>,
    pub(super) pending_close: Vec<TabId>,
}

impl SaveClose {
    pub(super) fn saving_tab(&self) -> Option<TabId> {
        self.saving.map(|(id, _)| id)
    }

    pub(super) fn begin(&mut self, id: TabId, then: Option<Then>) -> bool {
        if self.saving.is_some() {
            return false;
        }
        self.saving = Some((id, then));
        true
    }

    pub(super) fn may_close(&self) -> bool {
        matches!(self.window, Window::Approved)
    }

    // Only after any pending update has launched successfully.
    pub(super) fn approve(&mut self) {
        self.window = Window::Approved;
    }

    pub(super) fn cancel_close(&mut self) {
        self.pending_close.clear();
        if !self.may_close() {
            self.window = Window::Open;
        }
    }

    pub(super) fn abandon(&mut self) {
        self.saving = None;
        self.pending_saves.clear();
        self.cancel_close();
    }

    pub(super) fn request_window(&mut self, first_dirty: Option<TabId>, busy: bool) -> Step {
        // Undo can match the old file while the worker is replacing it.
        // Only the result tells us which version is safe to close.
        if self.saving.is_some() || !matches!(self.window, Window::Open) {
            return Step::Wait;
        }
        let Some(id) = first_dirty else {
            return Step::CloseWindow;
        };
        if busy {
            return Step::Wait;
        }
        self.window = Window::Asking {
            discarded: Vec::new(),
        };
        Step::Ask(id)
    }

    pub(super) fn saved(&mut self, dirty: impl Iterator<Item = TabId> + Clone) -> Step {
        match self.saving.take() {
            Some((_, Some(Then::SaveNext))) => Step::SaveNext,
            Some((id, Some(Then::CloseTab))) => {
                if dirty.clone().any(|tab| tab == id) {
                    return Step::Ask(id);
                }
                self.advance(id, dirty)
            }
            _ => Step::Wait,
        }
    }

    pub(super) fn discard(&mut self, id: TabId, dirty: impl Iterator<Item = TabId>) -> Step {
        if let Window::Asking { discarded } = &mut self.window {
            discarded.push(id);
        }
        self.advance(id, dirty)
    }

    fn advance(&mut self, id: TabId, mut dirty: impl Iterator<Item = TabId>) -> Step {
        let Window::Asking { discarded } = &self.window else {
            return Step::Remove(id);
        };
        // Recheck earlier tabs too. They may have changed during a later save.
        if let Some(next) = dirty.find(|tab| !discarded.contains(tab)) {
            return Step::Ask(next);
        }
        self.window = Window::Open;
        Step::CloseWindow
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_discard_skips_a_dirty_tab_and_only_for_this_attempt() {
        let a = TabId::for_tests(1);
        let b = TabId::for_tests(2);
        let mut state = SaveClose::default();
        assert_eq!(state.request_window(Some(a), false), Step::Ask(a));
        assert_eq!(state.discard(a, [a, b].into_iter()), Step::Ask(b));
        assert!(state.begin(b, Some(Then::CloseTab)));
        assert!(!state.begin(a, None));
        assert_eq!(state.saved([a].into_iter()), Step::CloseWindow);
        // A platform operation can still prevent closing.
        assert!(!state.may_close());
        assert_eq!(state.request_window(Some(a), false), Step::Ask(a));
    }

    #[test]
    fn a_failed_save_cannot_close_a_tab_after_a_later_save() {
        let id = TabId::for_tests(1);
        let mut state = SaveClose::default();
        assert!(state.begin(id, Some(Then::CloseTab)));
        state.abandon();
        assert!(state.begin(TabId::for_tests(2), None));
        assert_eq!(state.saved(std::iter::empty()), Step::Wait);
    }
}
