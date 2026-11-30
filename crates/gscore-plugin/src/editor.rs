//! A plugin's own editor, whichever format it is: CLAP plugins open a floating window of
//! their own (X11 on Linux, Win32 and Cocoa elsewhere); VST3 editors are views the host
//! embeds in a window it creates and owns (X11 on Linux, Win32 and Cocoa elsewhere). Both
//! live in the plugin host process, so an editor that crashes takes only that process down.

use crate::effect::Kind;
use crate::{Effect, PluginError};

impl Effect {
    /// Whether the plugin has an editor that can open here.
    pub fn has_editor(&mut self) -> bool {
        match &mut self.kind {
            Kind::Clap(effect) => effect.has_editor(),
            Kind::Vst3(effect) => effect.has_editor(),
        }
    }

    /// Opens the plugin's editor in a window titled `title`, at `scale` (the display's
    /// scale, 1 for none; a plugin may ignore it). With `parent`, the app's native window
    /// (an X11 window id on Linux, an `HWND` on Windows), the editor is kept above it
    /// where the window system allows (macOS: it floats above every window). Already open: brings it to the front.
    pub fn open_editor(
        &mut self,
        title: &str,
        scale: f64,
        parent: Option<u64>,
    ) -> Result<(), PluginError> {
        if self.editor_open {
            let kind = &mut self.kind;
            crate::pump::pool(|| match kind {
                Kind::Clap(effect) => effect.show_editor(),
                Kind::Vst3(effect) => effect.show_editor(),
            });
            return Ok(());
        }
        crate::pump::prepare()?;
        let kind = &mut self.kind;
        crate::pump::pool(|| match kind {
            Kind::Clap(effect) => effect.open_editor(title, scale, parent),
            Kind::Vst3(effect) => effect.open_editor(title, scale, parent),
        })?;
        self.editor_open = true;
        Ok(())
    }

    /// Closes the editor (nothing if it is not open).
    pub fn close_editor(&mut self) {
        if !self.editor_open {
            return;
        }
        let kind = &mut self.kind;
        crate::pump::pool(|| match kind {
            Kind::Clap(effect) => effect.close_editor(),
            Kind::Vst3(effect) => effect.close_editor(),
        });
        self.editor_open = false;
    }

    /// Whether the editor is open.
    pub fn editor_open(&self) -> bool {
        self.editor_open
    }

    /// Runs the plugin's due timers and lets it read its file descriptors (its editor's
    /// window events). Call it often (every 10 to 20 ms) on the effect's thread. Returns
    /// true once when the user closed the editor's window.
    pub fn tick(&mut self) -> bool {
        let open = self.editor_open;
        let kind = &mut self.kind;
        let closed = crate::pump::pool(|| {
            if open {
                // Windows and macOS: the editor's window events (Linux: each editor's own
                // connection, read in its run loop below).
                crate::pump::run();
            }
            match kind {
                Kind::Clap(effect) => effect.tick(open),
                Kind::Vst3(effect) => effect.tick(open),
            }
        });
        if closed {
            self.editor_open = false;
        }
        closed
    }
}
