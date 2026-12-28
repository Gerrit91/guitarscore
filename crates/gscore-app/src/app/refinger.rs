//! Tools › Fingering…: the selection or the track played in other frets or on other strings,
//! at the same pitches. They are chosen on a fretboard; the score shows the new fingering at once,
//! and Apply makes it one `refinger` edit, one undo step.

use std::collections::BTreeSet;

use egui::{Align, Color32, Layout, Margin, Pos2, Rect, RichText, Sense, Vec2, vec2};
use gscore_edit::{Command, NoteFilter, Selection, matching_notes, refingering};
use gscore_model::{BeatPosition, NeckArea, NoteKind, Refingering, Song, StringNumber, TrackIndex};

use super::GuitarScoreApp;
use super::palm_mutes::{
    Fretboard, Scope, count, fret_field, fretboard, open_strings, selection_text, track_name,
    whole_track,
};
use super::shape_editor::Outcome;
use super::style;

/// A note marked in the score, in a color of its own or the selection's.
pub(super) type NoteMark = (BeatPosition, StringNumber, Option<Color32>);

/// Notes nearer to the frets than before, but still outside.
const NEARER: Color32 = Color32::from_rgb(0xE6, 0x7E, 0x14);
/// Notes that stay outside the frets, where they are.
const STUCK: Color32 = Color32::from_rgb(0xD8, 0x2C, 0x3A);

/// The window's content width.
const WIDTH: f32 = 440.0;

/// What a song, its notes and the part of the neck chosen are told by: the revision, the
/// range and the area.
type Key = (u64, Selection, NeckArea);

/// What the area chosen does, worked out once per change of the song or the window.
#[derive(Debug)]
struct Found {
    /// What it was worked out for.
    key: Key,
    /// The notes that change their string or are outside the frets, where they are then.
    marks: Vec<NoteMark>,
    /// How many notes change their string into the frets, change it but are still outside,
    /// and stay outside.
    fitting: usize,
    nearer: usize,
    stuck: usize,
}

/// The open fingering window.
#[derive(Debug)]
pub(super) struct FingeringWindow {
    /// Where the window is; `None` until its first frame.
    pos: Option<Pos2>,
    scope: Scope,
    /// The lowest and the highest fret; `None` until they are chosen: then those played now
    /// are shown, and nothing moves.
    frets: Option<(u8, u8)>,
    /// Which strings to play on, string 1 first.
    strings: Vec<bool>,
    error: Option<String>,
    found: Option<Found>,
}

impl Found {
    fn new(key: Key, found: &Refingering) -> Self {
        let moved: BTreeSet<_> = found.moved().iter().copied().collect();
        let outside: BTreeSet<_> = found.outside().iter().copied().collect();
        let marks = moved.union(&outside).map(|&(at, string)| {
            let color = match (
                moved.contains(&(at, string)),
                outside.contains(&(at, string)),
            ) {
                (true, false) => None,
                (true, true) => Some(NEARER),
                (false, _) => Some(STUCK),
            };
            (at, string, color)
        });
        let nearer = moved.intersection(&outside).count();
        Found {
            key,
            marks: marks.collect(),
            fitting: moved.len() - nearer,
            nearer,
            stuck: outside.len() - nearer,
        }
    }

    fn moving(&self) -> usize {
        self.fitting + self.nearer
    }
}

impl FingeringWindow {
    fn command(&self) -> Option<Command> {
        let found = self.found.as_ref().filter(|found| found.moving() > 0)?;
        let (_, range, area) = found.key.clone();
        Some(Command::Refinger {
            range,
            filter: NoteFilter::default(),
            area,
        })
    }

    /// The strings ticked; none when all are, which is every string.
    fn chosen_strings(&self) -> Vec<StringNumber> {
        if !self.strings.contains(&false) {
            return Vec::new();
        }
        let ticked = (1_u8..).zip(&self.strings).filter(|(_, ticked)| **ticked);
        let strings = ticked.map(|(number, _)| StringNumber::new(number).ok());
        strings.flatten().collect()
    }

    fn update_found(&mut self, song: &Song, key: Key) {
        if self.found.as_ref().is_none_or(|found| found.key != key) {
            let found = refingering(song, key.1, &NoteFilter::default(), &key.2);
            self.found = Some(Found::new(key, &found));
        }
    }
}

/// The lowest and the highest fret fingered in `range`; open strings do not count.
fn frets_now(song: &Song, range: Selection) -> Option<(u8, u8)> {
    let notes = matching_notes(song, range, &NoteFilter::default());
    let frets = notes.iter().filter_map(|note| {
        let beat = song.beat(note.at)?;
        let mut notes = beat.notes();
        let own = notes.find(|own| own.string().ok() == Some(note.string))?;
        let fret = own.fret().ok()?.get();
        (own.kind() != NoteKind::Dead && fret > 0).then_some(fret)
    });
    frets.fold(None, |range, fret| {
        let (low, high) = range.unwrap_or((fret, fret));
        Some((fret.min(low), fret.max(high)))
    })
}

/// Where a window of `size` leaves `notes` in sight on `screen`: under them, else over them,
/// else beside them; `None` where there is no room.
fn beside(notes: Rect, screen: Rect, size: Vec2) -> Option<Pos2> {
    const GAP: f32 = 12.0;
    // The title bar stays clear of the toolbar.
    let room = Rect::from_min_max(
        screen.min + vec2(8.0, 80.0),
        screen.max - size - vec2(8.0, 4.0),
    );
    if room.is_negative() {
        return None;
    }
    let middle = room.clamp(notes.center() - size / 2.0);
    let places = [
        Pos2::new(middle.x, notes.bottom() + GAP),
        Pos2::new(middle.x, notes.top() - GAP - size.y),
        Pos2::new(notes.right() + GAP, middle.y),
        Pos2::new(notes.left() - GAP - size.x, middle.y),
    ];
    places.into_iter().find(|place| room.contains(*place))
}

/// Whether `track` has a neck to choose frets on.
fn has_neck(song: &Song, track: TrackIndex) -> bool {
    song.track(track)
        .is_some_and(|track| matches!(track.tuning(), Ok(Some(_))))
}

impl GuitarScoreApp {
    /// Opens the fingering window (or brings it up again).
    pub(super) fn open_fingering(&mut self) {
        if self.refinger.is_some() {
            return;
        }
        // Both mark notes in the score.
        self.palm_mutes = None;
        let selected = self
            .document()
            .is_some_and(|document| document.editor().selection().is_some());
        self.refinger = Some(FingeringWindow {
            pos: None,
            scope: if selected {
                Scope::Selection
            } else {
                Scope::Track
            },
            frets: None,
            strings: Vec::new(),
            error: None,
            found: None,
        });
    }

    /// The edit the open window would make, for the score to show.
    pub(super) fn fingering_preview(&self) -> Vec<Command> {
        let command = self.refinger.as_ref().and_then(FingeringWindow::command);
        command.into_iter().collect()
    }

    /// The notes that move and those left outside the frets, to mark in the score that shows
    /// them there.
    pub(super) fn fingering_marks(&self) -> Vec<NoteMark> {
        let shown = self
            .document()
            .is_some_and(crate::document::Document::is_previewing);
        self.refinger
            .as_ref()
            .and_then(|window| window.found.as_ref())
            // With nothing to move, the score is as it was.
            .filter(|found| shown || found.moving() == 0)
            .map(|found| found.marks.clone())
            .unwrap_or_default()
    }

    /// The fingering window, while it is open.
    pub(super) fn show_fingering(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.refinger.take() else {
            return;
        };
        let left_handed = self.settings.fretboard_left_handed;
        let Some(document) = self.document() else {
            // The song was closed: the window goes with it.
            return;
        };
        let song = document.song();
        let editor = document.editor();
        let selection = editor.selection();
        let track = editor.cursor().track;
        let view = song.track(track);
        let open = view.map(open_strings).unwrap_or_default();
        let last_fret = view.map_or(24, |view| view.fret_count());
        let neck = has_neck(song, track);
        let track_name = track_name(song, track);
        if selection.is_none() {
            window.scope = Scope::Track;
        }
        let range = match (window.scope, selection) {
            (Scope::Selection, Some(selection)) => selection,
            _ => whole_track(song, track),
        };
        let now = frets_now(song, range);
        let (low, high) = window.frets.or(now).unwrap_or((0, 4));
        let mut frets = (low.min(last_fret), high.min(last_fret));
        if window.strings.len() != open.len() {
            window.strings = vec![true; open.len()];
        }
        if window.frets.is_some() && window.strings.contains(&true) {
            let area = NeckArea {
                frets,
                strings: window.chosen_strings(),
            };
            window.update_found(song, (editor.revision(), range, area));
        } else {
            window.found = None;
        }
        let found = window.found.as_ref();
        let moving = found.map_or(0, Found::moving);
        let legend = found.map_or([0; 3], |found| [found.fitting, found.nearer, found.stuck]);

        let chosen = (window.scope, frets);
        let strings = window.strings.clone();
        let title = "Fingering";
        let size = vec2(WIDTH + 34.0, 428.0);
        let notes = self.tabs.get(self.active);
        let notes = notes.and_then(|tab| tab.notes_on_screen);
        let pos = *window.pos.get_or_insert_with(|| {
            notes
                .and_then(|notes| beside(notes, ctx.content_rect(), size))
                .unwrap_or_else(|| style::centered_window_pos(ctx, size))
        });
        let mut outcome = Outcome::Open;
        let mut apply = false;
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut window.pos) {
                    outcome = Outcome::Cancel;
                }
                style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.set_width(WIDTH);
                    let tokens = style::tokens(ui);
                    let weak =
                        |text: String| RichText::new(text).color(tokens.text_weak).size(12.0);
                    ui.label(weak("Notes in".to_owned()));
                    ui.add_enabled_ui(selection.is_some(), |ui| {
                        let text = selection.map_or_else(
                            || "The selection (nothing selected)".to_owned(),
                            selection_text,
                        );
                        ui.radio_value(&mut window.scope, Scope::Selection, text);
                    });
                    let text = format!("The whole of {track_name}");
                    ui.radio_value(&mut window.scope, Scope::Track, text);
                    ui.add_space(6.0);
                    ui.label(weak(
                        "Play them in these frets, on the strings ticked".to_owned(),
                    ));
                    ui.add_enabled_ui(neck, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("From");
                            let (mut low, mut high) = frets;
                            let from = ui.add(fret_field(&mut low, last_fret));
                            ui.ctx().accesskit_node_builder(from.id, |node| {
                                node.set_label("Lowest fret");
                            });
                            ui.label("to");
                            let to = ui.add(fret_field(&mut high, last_fret));
                            ui.ctx().accesskit_node_builder(to.id, |node| {
                                node.set_label("Highest fret");
                            });
                            // The other end follows, so the range never turns inside out.
                            if from.changed() {
                                high = high.max(low);
                            }
                            if to.changed() {
                                low = low.min(high);
                            }
                            frets = (low, high);
                            if let Some((low, high)) = now {
                                ui.label(weak(format!("now {low} to {high}")));
                            }
                            let whole = ui.button("Whole neck").on_hover_text(
                                "Finds the easiest fingering on the strings ticked, wherever on \
                                 the neck it is",
                            );
                            if whole.clicked() {
                                frets = (0, last_fret);
                                window.frets = Some(frets);
                            }
                        });
                        ui.add_space(8.0);
                        let board = Fretboard {
                            strings: &mut window.strings,
                            frets: &mut frets,
                        };
                        fretboard(ui, board, &open, last_fret, left_handed);
                    });
                    ui.add_space(8.0);
                    let summary = if !neck {
                        "This track has no strings to choose from.".to_owned()
                    } else if !window.strings.contains(&true) {
                        "Tick a string to play on.".to_owned()
                    } else if window.frets.is_none() {
                        "Choose the frets or the strings to play on.".to_owned()
                    } else if moving == 0 {
                        "No note changes its string.".to_owned()
                    } else {
                        format!(
                            "{} another string, as the score shows.",
                            count(moving, "note goes to", "notes go to")
                        )
                    };
                    ui.label(RichText::new(summary).strong());
                    // Always as high, so the window keeps its size.
                    ui.horizontal(|ui| {
                        ui.set_min_height(18.0);
                        let colors = [tokens.accent, NEARER, STUCK];
                        let texts = ["now inside", "nearer, still outside", "stay outside"];
                        for ((number, color), text) in legend.into_iter().zip(colors).zip(texts) {
                            if number == 0 || !neck {
                                continue;
                            }
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                            ui.painter().rect_filled(rect, 3.0, color);
                            ui.label(weak(format!("{number} {text}")));
                            ui.add_space(8.0);
                        }
                    });
                    if let Some(error) = &window.error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    ui.add_space(4.0);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 30.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            let cancel = egui::Button::new("Cancel").min_size(vec2(96.0, 28.0));
                            if ui.add(cancel).clicked() {
                                outcome = Outcome::Cancel;
                            }
                            let button =
                                egui::Button::new(RichText::new("Apply").color(tokens.on_accent))
                                    .fill(tokens.accent)
                                    .min_size(vec2(96.0, 28.0));
                            let button = ui
                                .add_enabled(moving > 0, button)
                                .on_disabled_hover_text("No note would change");
                            ui.ctx().accesskit_node_builder(button.id, |node| {
                                node.set_label("Apply the fingering");
                            });
                            apply = button.clicked();
                        },
                    );
                    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                        outcome = Outcome::Cancel;
                    }
                });
            });
        let changed = chosen != (window.scope, frets) || strings != window.strings;
        if changed {
            if chosen.1 != frets {
                window.frets = Some(frets);
            } else if strings != window.strings {
                // Strings alone: along the whole neck.
                window.frets.get_or_insert((0, last_fret));
            }
            window.error = None;
        }
        // The score follows in the next frame, also when the window closes.
        let shown = self
            .document()
            .is_some_and(crate::document::Document::is_previewing);
        if changed || outcome != Outcome::Open || shown != (moving > 0) {
            ctx.request_repaint();
        }
        if apply && let Some(command) = window.command() {
            match self.run_command_from_window(command) {
                Ok(()) => {
                    let notes = count(moving, "note", "notes");
                    self.status = Some(format!("Moved {notes} to another string"));
                    outcome = Outcome::Apply;
                }
                Err(error) => window.error = Some(error),
            }
        }
        if outcome == Outcome::Open {
            self.refinger = Some(window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_opens_where_the_notes_stay_in_sight() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 1000.0));
        let size = vec2(470.0, 430.0);
        let bar = |left, top| Rect::from_min_size(Pos2::new(left, top), vec2(200.0, 140.0));
        for (notes, side) in [
            (bar(600.0, 200.0), "under"),
            (bar(600.0, 700.0), "over"),
            (bar(300.0, 450.0), "right"),
            (bar(1000.0, 450.0), "left"),
            // At the edge of the screen it moves in.
            (bar(20.0, 200.0), "under"),
        ] {
            let window = Rect::from_min_size(beside(notes, screen, size).unwrap(), size);
            assert!(screen.contains_rect(window), "{side}: {window:?}");
            assert!(!window.intersects(notes), "{side}: {window:?}");
            let is = match side {
                "under" => window.top() > notes.bottom(),
                "over" => window.bottom() < notes.top(),
                "right" => window.left() > notes.right(),
                _ => window.right() < notes.left(),
            };
            assert!(is, "{side}: {window:?}");
        }
        // Notes everywhere, or a small screen: the caller centers it.
        assert_eq!(beside(screen, screen, size), None);
        let small = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        assert_eq!(beside(bar(0.0, 0.0), small, size), None);
    }
}
