//! Tools › Fingering…: the selection or the track played in other frets, at the same
//! pitches. The frets are chosen on a fretboard; the score shows the new fingering at once,
//! and Apply makes it one `refinger` edit, one undo step.

use egui::{Align, Layout, Margin, Pos2, RichText, vec2};
use gscore_edit::{Command, NoteFilter, Selection, matching_notes, refingering};
use gscore_model::{BeatPosition, NoteKind, Song, StringNumber, TrackIndex};

use super::GuitarScoreApp;
use super::palm_mutes::{
    Fretboard, Scope, count, fretboard, open_strings, selection_text, track_name, whole_track,
};
use super::shape_editor::Outcome;
use super::style;

/// The window's content width.
const WIDTH: f32 = 440.0;

/// What the frets chosen do, worked out once per change of the song or the window.
#[derive(Debug)]
struct Found {
    /// The song's revision, the range and the frets it was worked out for.
    key: (u64, Selection, (u8, u8)),
    /// Where the notes are that change their string.
    moved: Vec<(BeatPosition, StringNumber)>,
    /// How many notes are outside the frets then.
    outside: usize,
}

/// The open fingering window.
#[derive(Debug)]
pub(super) struct FingeringWindow {
    /// Where the window is; `None` until its first frame.
    pos: Option<Pos2>,
    fret_drag: Option<u8>,
    scope: Scope,
    /// The lowest and the highest fret; `None` until they are chosen: then those played now
    /// are shown, and nothing moves.
    frets: Option<(u8, u8)>,
    error: Option<String>,
    found: Option<Found>,
}

impl FingeringWindow {
    fn command(&self) -> Option<Command> {
        let found = self
            .found
            .as_ref()
            .filter(|found| !found.moved.is_empty())?;
        let (_, range, frets) = found.key;
        Some(Command::Refinger {
            range,
            filter: NoteFilter::default(),
            frets,
        })
    }

    fn update_found(&mut self, song: &Song, key: (u64, Selection, (u8, u8))) {
        if self.found.as_ref().is_none_or(|found| found.key != key) {
            let found = refingering(song, key.1, &NoteFilter::default(), key.2);
            self.found = Some(Found {
                key,
                moved: found.moved().to_vec(),
                outside: found.outside(),
            });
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
            fret_drag: None,
            scope: if selected {
                Scope::Selection
            } else {
                Scope::Track
            },
            frets: None,
            error: None,
            found: None,
        });
    }

    /// The edit the open window would make, for the score to show.
    pub(super) fn fingering_preview(&self) -> Vec<Command> {
        let command = self.refinger.as_ref().and_then(FingeringWindow::command);
        command.into_iter().collect()
    }

    /// The notes on other strings than before, to mark in the score that shows them there.
    pub(super) fn fingering_marks(&self) -> Vec<(BeatPosition, StringNumber)> {
        let shown = self
            .document()
            .is_some_and(crate::document::Document::is_previewing);
        self.refinger
            .as_ref()
            .and_then(|window| window.found.as_ref())
            .filter(|_| shown)
            .map(|found| found.moved.clone())
            .unwrap_or_default()
    }

    /// The fingering window, while it is open.
    pub(super) fn show_fingering(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.refinger.take() else {
            return;
        };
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
        if window.frets.is_some() {
            window.update_found(song, (editor.revision(), range, frets));
        }
        let (moving, outside) = window
            .found
            .as_ref()
            .map_or((0, 0), |found| (found.moved.len(), found.outside));

        let chosen = (window.scope, frets);
        let title = "Fingering";
        let size = vec2(WIDTH + 32.0, 418.0);
        let pos = *window.pos.get_or_insert_with(|| {
            // Low, so the score it changes stays in sight above it.
            let centered = style::centered_window_pos(ctx, size);
            let lowest = ctx.content_rect().bottom() - size.y - 12.0;
            Pos2::new(centered.x, lowest.max(centered.y))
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
                    ui.label(weak("Play them in the frets".to_owned()));
                    ui.add_enabled_ui(neck, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("From");
                            let (mut low, mut high) = frets;
                            let from = ui.add(egui::DragValue::new(&mut low).range(0..=last_fret));
                            ui.ctx().accesskit_node_builder(from.id, |node| {
                                node.set_label("Lowest fret");
                            });
                            ui.label("to");
                            let to = ui.add(egui::DragValue::new(&mut high).range(0..=last_fret));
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
                        });
                        ui.add_space(8.0);
                        let board = Fretboard {
                            strings: &mut vec![true; open.len()],
                            frets: &mut frets,
                            drag: &mut window.fret_drag,
                            ticks: false,
                        };
                        fretboard(ui, board, &open, last_fret);
                    });
                    ui.add_space(8.0);
                    let summary = if !neck {
                        "This track has no strings to choose from.".to_owned()
                    } else if window.frets.is_none() {
                        "Choose the frets to play in.".to_owned()
                    } else if moving == 0 {
                        "No note changes its string.".to_owned()
                    } else {
                        format!(
                            "{} another string, as the score shows.",
                            count(moving, "note goes to", "notes go to")
                        )
                    };
                    ui.label(RichText::new(summary).strong());
                    // Always there, so the window keeps its size.
                    ui.label(weak(if outside > 0 && neck {
                        format!(
                            "{} outside these frets.",
                            count(outside, "note stays", "notes stay")
                        )
                    } else {
                        String::new()
                    }));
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
        if chosen != (window.scope, frets) {
            if chosen.1 != frets {
                window.frets = Some(frets);
            }
            window.error = None;
        }
        // The score follows in the next frame, also when the window closes.
        let shown = self
            .document()
            .is_some_and(crate::document::Document::is_previewing);
        if chosen != (window.scope, frets) || outcome != Outcome::Open || shown != (moving > 0) {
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
