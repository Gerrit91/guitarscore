//! VST3 editors where no window system is hosted for them yet (Windows and macOS: their
//! views need a Win32 or Cocoa window, `docs/gaps.md`): the plugin has no editor here, and
//! its parameters are edited in GuitarScore's own view.

use super::Effect;
use crate::PluginError;

impl Effect {
    /// No editor can open here.
    pub(crate) fn has_editor(&mut self) -> bool {
        false
    }

    /// Refused: no editor can open here.
    pub(crate) fn open_editor(
        &mut self,
        _title: &str,
        _scale: f64,
        _parent: Option<u64>,
    ) -> Result<(), PluginError> {
        Err(PluginError::Unsupported {
            id: self.id.clone(),
            reason: "VST3 editors open on Linux (X11) only so far".to_owned(),
        })
    }

    /// Nothing to show.
    pub(crate) fn show_editor(&mut self) {}

    /// Nothing to close.
    pub(crate) fn close_editor(&mut self) {}

    /// Nothing to run; never closed by the user.
    pub(crate) fn tick(&mut self, _open: bool) -> bool {
        false
    }
}
