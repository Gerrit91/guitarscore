//! How a transposing instrument is written: the key it reads in and its octave, chosen in the
//! track's properties.

use gscore_edit::Command;
use gscore_model::{TrackIndex, TrackView};

use super::{icons, style};

/// The notes a written C can sound as, from C down: the semitones, the note and who reads so.
const WRITTEN_C: [(i32, &str, &str); 12] = [
    (0, "C", "guitar, piano, flute"),
    (-1, "B", ""),
    (-2, "Bb", "trumpet, clarinet, tenor sax"),
    (-3, "A", "clarinet in A"),
    (-4, "Ab", ""),
    (-5, "G", "alto flute"),
    (-6, "Gb", ""),
    (-7, "F", "horn, English horn"),
    (-8, "E", ""),
    (-9, "Eb", "alto and baritone sax"),
    (-10, "D", ""),
    (-11, "Db", ""),
];

/// How far an instrument sounds from the notes written for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct WrittenPitch {
    /// 0 to −11.
    semitones: i32,
    octave: i32,
}

impl WrittenPitch {
    /// A guitar's: an octave above where it sounds.
    pub(super) const GUITAR: WrittenPitch = WrittenPitch {
        semitones: 0,
        octave: -1,
    };

    /// One that sounds `semitones` (0 to −11) and `octave` octaves from what is written.
    pub(super) const fn new(semitones: i32, octave: i32) -> Self {
        WrittenPitch { semitones, octave }
    }

    /// How `track` is written; `None` for a drum kit and for a track without pitches.
    pub(super) fn of(track: &TrackView<'_>) -> Option<WrittenPitch> {
        if track.is_percussion() || track.note_tuning().ok().flatten().is_none() {
            return None;
        }
        // Files can also say it upwards: three semitones up is E flat, an octave higher than
        // the one of the list.
        let (chromatic, octave) = track.notation_transposition();
        let semitones = chromatic.saturating_neg().rem_euclid(12).saturating_neg();
        let octaves = chromatic.saturating_sub(semitones) / 12;
        Some(WrittenPitch {
            semitones,
            octave: octave.saturating_add(octaves),
        })
    }

    /// Whether its staff has another key than the song.
    pub(super) fn transposes(self) -> bool {
        self.semitones != 0
    }

    /// As musicians say it: "in Bb".
    pub(super) fn name(self) -> String {
        let entry = WRITTEN_C.iter().find(|(own, ..)| *own == self.semitones);
        format!("in {}", entry.map_or("C", |(_, note, _)| *note))
    }

    pub(super) fn command(self, track: TrackIndex) -> Command {
        Command::SetTrackWrittenPitch {
            track,
            semitones: self.semitones,
            octave: self.octave,
        }
    }

    /// The line that chooses both.
    pub(super) fn line(&mut self, ui: &mut egui::Ui) {
        let weak = style::tokens(ui).text_weak;
        ui.horizontal(|ui| {
            ui.label("Reads");
            let combo = egui::ComboBox::from_id_salt("written_pitch")
                .selected_text(self.name())
                .width(64.0)
                .height(420.0)
                .show_ui(ui, |ui| {
                    ui.label(egui::RichText::new("A written C sounds as").color(weak));
                    for (semitones, note, readers) in WRITTEN_C {
                        let mut text = egui::text::LayoutJob::default();
                        let font = egui::TextStyle::Button.resolve(ui.style());
                        let format = |color| egui::TextFormat::simple(font.clone(), color);
                        let normal = ui.visuals().text_color();
                        text.append(note, 0.0, format(normal));
                        if !readers.is_empty() {
                            let chosen = semitones == self.semitones;
                            text.append(readers, 10.0, format(if chosen { normal } else { weak }));
                        }
                        ui.selectable_value(&mut self.semitones, semitones, text);
                    }
                });
            ui.ctx().accesskit_node_builder(combo.response.id, |node| {
                node.set_label("Written pitch");
            });
            combo.response.on_hover_text(
                "Written pitch\nThe key the instrument reads in, as a trumpet in Bb: its staff \
                 shows its own notes and key signature. Tablature and sound do not change.",
            );
            ui.add_space(12.0);
            ui.label("Octave");
            let octave = format!("{:+}", self.octave)
                .replace("+0", "0")
                .replace('-', "−");
            let (lower, higher) = ("Sounds an octave lower", "Sounds an octave higher");
            let far = "Three octaves are the most";
            let (least, most) = (self.octave <= -3, self.octave >= 3);
            let (down, up) = icons::step_field(
                ui,
                &octave,
                56.0,
                (lower, if least { far } else { lower }, !least),
                (higher, if most { far } else { higher }, !most),
            );
            if down {
                self.octave = self.octave.saturating_sub(1);
            }
            if up {
                self.octave = self.octave.saturating_add(1);
            }
        });
    }
}
