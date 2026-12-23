//! Keys act in the order they were pressed, also when several reach one frame.
//!
//! egui moves the focus for a Tab before any widget reads the frame's events, so text
//! typed or pasted around a Tab in the same frame would land in the wrong field. That
//! happens when a frame takes long, as after an edit in a large song. Each Tab therefore
//! gets a frame of its own.

/// The events that wait for a later frame.
#[derive(Debug, Default)]
pub(super) struct KeyOrder {
    later: Vec<egui::Event>,
    /// The last frame moved the focus back, which egui completes a frame later than
    /// forward: the next events wait until the field has the keyboard and its text is
    /// selected.
    settling: bool,
}

impl KeyOrder {
    /// Leaves in `events` what this frame may handle and keeps the rest. Returns whether
    /// something is left for another frame.
    pub(super) fn split(&mut self, events: &mut Vec<egui::Event>) -> bool {
        self.later.append(events);
        if std::mem::take(&mut self.settling) && !self.later.is_empty() {
            return true;
        }
        let end = match self.later.iter().position(|event| tab(event).is_some()) {
            Some(0) => {
                self.settling = self.later.first().and_then(tab) == Some(true);
                1
            }
            Some(first) => first,
            None => self.later.len(),
        };
        let rest = self.later.split_off(end);
        *events = std::mem::replace(&mut self.later, rest);
        !self.later.is_empty()
    }
}

/// Whether `event` is a press of Tab, and if so whether Shift is held (it moves back).
fn tab(event: &egui::Event) -> Option<bool> {
    match event {
        egui::Event::Key {
            key: egui::Key::Tab,
            pressed: true,
            modifiers,
            ..
        } => Some(modifiers.shift),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::app::style::select_when_tabbed_into;

    fn press(modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// Three fields given all of `events` at once, as after a slow frame; the texts they
    /// end up with. The first field has the keyboard.
    fn fields_after(events: Vec<egui::Event>) -> [String; 3] {
        let ctx = egui::Context::default();
        let mut texts = ["one".to_owned(), "two".to_owned(), "three".to_owned()];
        let mut order = KeyOrder::default();
        let mut frame = |mut events: Vec<egui::Event>, focus_first: bool| {
            let more = order.split(&mut events);
            let raw = egui::RawInput {
                events,
                ..egui::RawInput::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                for (index, text) in texts.iter_mut().enumerate() {
                    let response = ui.add(egui::TextEdit::singleline(text));
                    if focus_first && index == 0 {
                        response.request_focus();
                    }
                    select_when_tabbed_into(ui, &response, text);
                }
            });
            output.textures_delta.clear();
            more
        };
        frame(Vec::new(), true);
        frame(Vec::new(), false);
        let mut more = frame(events, false);
        for _ in 0..20 {
            if !more {
                break;
            }
            more = frame(Vec::new(), false);
        }
        assert!(!more, "events are left over");
        texts
    }

    #[test]
    fn keys_of_one_frame_reach_the_fields_in_order() {
        let paste = |text: &str| egui::Event::Paste(text.to_owned());
        let next = || press(egui::Modifiers::NONE);
        let back = || press(egui::Modifiers::SHIFT);
        assert_eq!(
            fields_after(vec![next(), paste("a"), next(), paste("b")]),
            ["one", "a", "b"]
        );
        // Both ways, replacing the whole text each time.
        assert_eq!(
            fields_after(vec![
                next(),
                next(),
                paste("c"),
                back(),
                paste("b"),
                back(),
                paste("a")
            ]),
            ["a", "b", "c"]
        );
    }

    #[test]
    fn events_without_a_tab_stay_in_one_frame() {
        let mut order = KeyOrder::default();
        let mut events = vec![
            egui::Event::Text("a".to_owned()),
            egui::Event::Text("b".to_owned()),
        ];
        assert!(!order.split(&mut events));
        assert_eq!(events.len(), 2);
    }
}
