//! The "paste bars" dialog: where the copied bars go — before or after the selection, or
//! at a bar typed in — either adding bars or overwriting the ones there. Copied beats go to
//! the cursor. On a track with other strings the notes can keep their pitch.

use egui::{Margin, RichText, vec2};
use gscore_edit::{MAX_PASTE_COPIES, PasteOptions, SamePitch};
use gscore_model::{MeasureIndex, VoiceIndex};

use super::GuitarScoreApp;
use super::{style, tiles};

/// Where the copied bars go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Place {
    /// Before the selection.
    Before,
    /// After the selection.
    #[default]
    After,
    /// At a bar typed in, before the bar there.
    AtBar,
}

/// The open dialog: the selection the copied bars go around, and the choices made so far.
#[derive(Debug)]
pub(super) struct PasteAround {
    /// The selection's first and last bar (0-based).
    start: usize,
    end: usize,
    /// The song's bars, to bound the bar field.
    measure_count: usize,
    /// How many bars were copied; `None` for notes or beats, which go to the cursor.
    bars: Option<usize>,
    /// Keep the notes' pitch, not their frets.
    keep_pitch: bool,
    /// What that does with the copied notes.
    same_pitch: SamePitch,
    /// Where the bars go.
    place: Place,
    /// The bar typed in for [`Place::AtBar`] (1-based).
    bar: usize,
    /// Write the bars over the ones at the place instead of adding them.
    overwrite: bool,
    /// How many times the copied bars are pasted.
    copies: usize,
    /// The voice the notes go into, or every voice into its own.
    into_voice: Option<VoiceIndex>,
    /// Take the copied bars' time signatures.
    time_signatures: bool,
    /// Take their tempo changes.
    tempo: bool,
    /// Take their volume, pan and sound changes.
    automations: bool,
    /// Take their section markers.
    sections: bool,
    /// Take their beat texts.
    texts: bool,
    /// Where the window is, remembered while it is open.
    pos: Option<egui::Pos2>,
}

impl PasteAround {
    /// The notes go into `voice`, or every voice into its own. Notes for one voice are put
    /// beside those of the selected bars, whose tempo, sections and the like stay; all of it
    /// is shown in the window and can be changed there.
    fn choose_voice(&mut self, voice: Option<VoiceIndex>) {
        if voice.is_some() != self.into_voice.is_some() {
            let beside = voice.is_some();
            self.overwrite = beside;
            if beside {
                self.place = Place::AtBar;
                self.bar = self.start.saturating_add(1);
            }
            self.time_signatures = !beside;
            self.tempo = !beside;
            self.automations = !beside;
            self.sections = !beside;
        }
        self.into_voice = voice;
    }

    /// What comes along with the notes, or not.
    fn includes(&mut self) -> [&mut bool; 5] {
        [
            &mut self.time_signatures,
            &mut self.tempo,
            &mut self.sections,
            &mut self.texts,
            &mut self.automations,
        ]
    }
}

/// Where copied bars go, how often, and what comes along.
fn bar_choices(ui: &mut egui::Ui, dialog: &mut PasteAround, count: usize) {
    let (noun, verb) = if count == 1 {
        ("bar", "goes")
    } else {
        ("bars", "go")
    };
    ui.label(
        RichText::new(format!(
            "The copied {noun} {verb} before, after or at a bar; the selection \
             is bars {} to {}.",
            dialog.start.saturating_add(1),
            dialog.end.saturating_add(1),
        ))
        .weak(),
    );
    ui.add_space(6.0);
    ui.radio_value(&mut dialog.place, Place::Before, "Before the selection");
    ui.radio_value(&mut dialog.place, Place::After, "After the selection");
    ui.horizontal(|ui| {
        ui.radio_value(&mut dialog.place, Place::AtBar, "At bar");
        let response = ui.add(
            egui::DragValue::new(&mut dialog.bar)
                .range(1..=dialog.measure_count.max(1))
                .speed(0.2),
        );
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label("Paste bar");
        });
    });
    ui.add_space(6.0);
    ui.checkbox(
        &mut dialog.overwrite,
        "Overwrite the bars there (otherwise the song gets longer)",
    )
    .on_hover_text(
        "Write the copied bars over the bars at that place, in every track; \
         off, bars are added and the rest of the song moves right",
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label("Copies");
        let response = ui.add(
            egui::DragValue::new(&mut dialog.copies)
                .range(1..=MAX_PASTE_COPIES)
                .speed(0.2),
        );
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label("Paste copies");
        });
        ui.label(RichText::new(format!("({} bars)", count.saturating_mul(dialog.copies))).weak());
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Into voice");
        let chosen = dialog.into_voice.map_or(0, |to| to.get().saturating_add(1));
        let items = [
            ("All", "Every voice"),
            ("1", "Into voice 1"),
            ("2", "Into voice 2"),
            ("3", "Into voice 3"),
            ("4", "Into voice 4"),
        ];
        let tip = "All: every voice of the bars there is replaced. 1 to 4: the \
                   copied notes go into that voice, and the others there stay";
        if let Some(index) = tiles::segments(ui, &items, chosen, tip) {
            dialog.choose_voice(index.checked_sub(1).map(VoiceIndex::new));
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Include").weak());
        for (label, tip, on) in [
            ("All", "Everything below comes along", true),
            ("None", "Only the notes are pasted", false),
        ] {
            let button = ui.small_button(label).on_hover_text(tip);
            ui.ctx().accesskit_node_builder(button.id, |node| {
                node.set_label(if on { "Include all" } else { "Include none" });
            });
            if button.clicked() {
                for included in dialog.includes() {
                    *included = on;
                }
            }
        }
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut dialog.time_signatures, "Time signatures");
        ui.checkbox(&mut dialog.tempo, "Tempo");
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut dialog.sections, "Sections");
        ui.checkbox(&mut dialog.texts, "Texts");
    });
    ui.checkbox(&mut dialog.automations, "Automations")
        .on_hover_text(
            "The tracks' volume, pan and sound changes, and the master's volume \
             and pan when every track was copied",
        );
}

/// The choice to keep the notes' pitch, gray with the reason where it changes nothing, and
/// under it how many notes will be below the strings.
fn keep_pitch_row(ui: &mut egui::Ui, dialog: &mut PasteAround) {
    let why_not = match dialog.same_pitch {
        SamePitch::Refretted { .. } => None,
        SamePitch::SameStrings => Some(
            "The strings are tuned as those the notes were copied from: the pitch stays anyway",
        ),
        SamePitch::Drums => Some("Drum sounds have no pitch to keep"),
        SamePitch::OnCursors => {
            Some("Notes copied with several cursors go on the strings of the cursors")
        }
        SamePitch::TooFewStrings => {
            Some("More of the copied notes sound together than this track has strings")
        }
    };
    // On the same strings it is kept, whatever is chosen.
    let mut kept = true;
    let on = if dialog.same_pitch == SamePitch::SameStrings {
        &mut kept
    } else {
        &mut dialog.keep_pitch
    };
    let choice = egui::Checkbox::new(on, "Keep the pitch");
    ui.add_enabled(why_not.is_none(), choice)
        .on_hover_text(
            "This track's strings are tuned differently: the notes get other frets, and \
             another string where needed, so that they sound the same. Off, the frets stay",
        )
        .on_disabled_hover_text(why_not.unwrap_or_default());
    if let SamePitch::Refretted { below } = dialog.same_pitch
        && dialog.keep_pitch
        && below > 0
    {
        let notes = if below == 1 {
            "1 note is too low for these strings: it gets".to_owned()
        } else {
            format!("{below} notes are too low for these strings: they get")
        };
        let text = format!("{notes} a negative fret number.");
        ui.label(RichText::new(text).color(ui.visuals().warn_fg_color));
    }
}

impl GuitarScoreApp {
    /// Opens the dialog for the active tab; the status bar says so when nothing was copied.
    pub(super) fn open_paste_around(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let editor = tab.document.editor();
        if editor.clipboard_text().is_none() {
            self.status = Some("Nothing was copied yet".to_owned());
            return;
        }
        let measure_count = editor.song().measure_count();
        let (start, end) = match editor.selection() {
            Some(selection) => (
                selection.first_measure().get(),
                selection.last_measure().get(),
            ),
            // The bar under the cursor is the one they go around.
            None => {
                let measure = editor.cursor().measure.get();
                (measure, measure)
            }
        };
        let (start, end) = (start.min(end), start.max(end));
        self.paste_around = Some(PasteAround {
            start,
            end,
            measure_count,
            bars: editor.clipboard_bars(),
            keep_pitch: false,
            same_pitch: editor.same_pitch(),
            place: Place::After,
            bar: end.saturating_add(2).min(measure_count.max(1)),
            overwrite: false,
            copies: 1,
            into_voice: None,
            time_signatures: true,
            tempo: true,
            automations: true,
            sections: true,
            texts: true,
            pos: None,
        });
    }

    /// The dialog, while it is open.
    pub(super) fn show_paste_around(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.paste_around.take() else {
            return;
        };
        let title = if dialog.bars.is_some() {
            "Paste bars"
        } else {
            "Paste beats"
        };
        let width = 400.0;
        let height = if dialog.bars.is_some() { 470.0 } else { 150.0 };
        let size = vec2(width + 32.0, height);
        let pos = *dialog
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        let mut paste = false;
        let mut close = false;
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut dialog.pos) {
                    close = true;
                }
                let escape = style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.set_width(width);
                    match dialog.bars {
                        Some(count) => bar_choices(ui, &mut dialog, count),
                        None => {
                            let text = "The copied beats go to the cursor or over the selection.";
                            ui.label(RichText::new(text).weak());
                            ui.add_space(6.0);
                        }
                    }
                    keep_pitch_row(ui, &mut dialog);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let tokens = style::tokens(ui);
                        let ok = egui::Button::new(RichText::new("Paste").color(tokens.on_accent))
                            .fill(tokens.accent)
                            .min_size(vec2(84.0, 28.0));
                        if ui.add(ok).clicked() {
                            paste = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
                close |= escape;
            });
        if paste {
            let at = match dialog.place {
                Place::Before => dialog.start,
                Place::After => dialog.end.saturating_add(1),
                Place::AtBar => dialog.bar.saturating_sub(1),
            };
            let at = MeasureIndex::new(at.min(dialog.measure_count));
            let options = PasteOptions {
                copies: dialog.copies,
                time_signatures: dialog.time_signatures,
                tempo: dialog.tempo,
                automations: dialog.automations,
                sections: dialog.sections,
                texts: dialog.texts,
                into_voice: dialog.into_voice,
                keep_pitch: dialog.keep_pitch,
            };
            let bars = dialog.bars.is_some();
            let pasted = self.document_mut().map(|document| {
                let editor = document.editor_mut();
                if !bars {
                    if dialog.keep_pitch {
                        editor.paste_keeping_pitch()
                    } else {
                        editor.paste_clipboard()
                    }
                } else if dialog.overwrite {
                    editor.paste_measures_overwriting_with(at, options)
                } else {
                    editor.paste_measures_inserting_with(at, options)
                }
            });
            match pasted {
                Some(Ok(_)) => self.after_bars_edit(),
                Some(Err(error)) => self.notice = Some(error.to_string()),
                None => {}
            }
        } else if !close {
            self.paste_around = Some(dialog);
        }
    }
}
