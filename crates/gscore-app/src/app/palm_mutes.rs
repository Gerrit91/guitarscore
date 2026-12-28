//! Tools › Palm mutes and let ring…: either set on (or taken off) many notes at once. The
//! notes are those of the selection (or the whole track) on the strings ticked and within a fret
//! range, say "the low E and A strings up to fret 3". While the window is open the score
//! marks the notes it would change, and a line says how many; Apply makes it one
//! `set_palm_mutes` or `set_let_rings` edit, one undo step.

use egui::{
    Align, CornerRadius, FontId, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    pos2, vec2,
};
use gscore_edit::{Command, NoteFilter, NoteMark, Selection, matching_notes, pitch_name};
use gscore_model::{BeatPosition, MeasureIndex, Song, StringNumber, TrackIndex, TrackView};

use super::GuitarScoreApp;
use super::shape_editor::Outcome;
use super::style;

/// The window's content width.
const WIDTH: f32 = 440.0;

/// Which notes the window works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    /// The selected beats or bars.
    Selection,
    /// Every bar of the track the cursor is on.
    Track,
}

/// The window's words for `mark`.
struct Words {
    /// Its choice, and the button that sets it.
    name: &'static str,
    /// "18 notes ...": what they get, and what they lose.
    get: &'static str,
    lose: &'static str,
    /// "12 matching notes are ..." and "none is ...".
    have: &'static str,
    /// After Apply: "... 18 notes".
    set: &'static str,
    taken: &'static str,
    /// The Apply button for screen readers.
    apply: &'static str,
}

fn words(mark: NoteMark) -> Words {
    match mark {
        NoteMark::PalmMute => Words {
            name: "Palm mute",
            get: "get a palm mute",
            lose: "lose their palm mute",
            have: "palm muted",
            set: "Palm muted",
            taken: "Took the palm mute off",
            apply: "Apply the palm mutes",
        },
        NoteMark::LetRing => Words {
            name: "Let ring",
            get: "ring on",
            lose: "no longer ring on",
            have: "let ring",
            set: "Let ring",
            taken: "Took let ring off",
            apply: "Apply let ring",
        },
    }
}

/// The strings ticked and the frets a window for `mark` starts with: the lowest string open,
/// as most palm mutes go; every note for let ring.
fn usual(mark: NoteMark, strings: usize, last_fret: u8) -> (Vec<bool>, (u8, u8)) {
    match mark {
        NoteMark::PalmMute => {
            let mut ticked = vec![false; strings];
            if let Some(lowest) = ticked.last_mut() {
                *lowest = true;
            }
            (ticked, (0, 0))
        }
        NoteMark::LetRing => (vec![true; strings], (0, last_fret)),
    }
}

/// What the filter takes now, worked out once per change of the song or the window.
#[derive(Debug, Clone)]
struct Found {
    /// What it was worked out for: the song's revision, the range, the filter (`None`
    /// with no string ticked), what is set, on or off.
    key: (u64, Selection, Option<NoteFilter>, NoteMark, bool),
    /// The notes the filter takes.
    matched: usize,
    /// The ones of them the edit changes, for the score to mark.
    changed: Vec<(BeatPosition, StringNumber)>,
}

/// The open palm-mute window.
#[derive(Debug)]
pub(super) struct PalmMuteWindow {
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<Pos2>,
    /// Palm mutes or let ring.
    mark: NoteMark,
    scope: Scope,
    /// Which strings are ticked, string 1 (the highest) first; sized to the track's
    /// strings on the first frame ([`usual`]).
    strings: Vec<bool>,
    /// The lowest and the highest fret, both included.
    frets: (u8, u8),
    /// The track's highest fret.
    last_fret: u8,
    /// Whether chords (beats with two or more notes) are left out.
    skip_chords: bool,
    /// On (`true`) or off.
    on: bool,
    /// Why the last Apply did nothing, if it did nothing.
    error: Option<String>,
    found: Option<Found>,
}

impl PalmMuteWindow {
    /// The notes the window would change, for the score to mark while it is open.
    pub(super) fn marks(&self) -> &[(BeatPosition, StringNumber)] {
        self.found.as_ref().map_or(&[], |found| &found.changed)
    }

    /// Works on `mark` from now on. Strings and frets nobody changed yet become what is
    /// usual for it.
    fn turn_to(&mut self, mark: NoteMark) {
        if self.mark == mark {
            return;
        }
        let strings = self.strings.len();
        let untouched = usual(self.mark, strings, self.last_fret);
        if (&self.strings, self.frets) == (&untouched.0, untouched.1) {
            (self.strings, self.frets) = usual(mark, strings, self.last_fret);
        }
        self.mark = mark;
        self.error = None;
    }

    /// The filter as ticked: every string ticked is every string (on any track); `None`
    /// with no string ticked, which takes no note.
    fn filter(&self) -> Option<NoteFilter> {
        if !self.strings.iter().any(|ticked| *ticked) {
            return None;
        }
        let strings = if self.strings.iter().all(|ticked| *ticked) {
            Vec::new()
        } else {
            self.strings
                .iter()
                .enumerate()
                .filter(|(_, ticked)| **ticked)
                .filter_map(|(index, _)| {
                    u8::try_from(index + 1)
                        .ok()
                        .and_then(|number| StringNumber::new(number).ok())
                })
                .collect()
        };
        Some(NoteFilter::new(strings, self.frets.0, self.frets.1).single_notes(self.skip_chords))
    }

    /// What the filter takes in `range` of `song` (at `revision`), worked out again only
    /// when something changed.
    fn update_found(&mut self, song: &Song, revision: u64, range: Selection) -> &Found {
        let key = (revision, range, self.filter(), self.mark, self.on);
        if self.found.as_ref().is_none_or(|found| found.key != key) {
            let notes = key
                .2
                .as_ref()
                .map(|filter| matching_notes(song, range, filter))
                .unwrap_or_default();
            let changed = notes
                .iter()
                .filter(|note| note.has(self.mark) != self.on)
                .map(|note| (note.at, note.string))
                .collect();
            self.found = Some(Found {
                key: key.clone(),
                matched: notes.len(),
                changed,
            });
        }
        self.found.get_or_insert_with(|| Found {
            key,
            matched: 0,
            changed: Vec::new(),
        })
    }
}

impl GuitarScoreApp {
    /// Opens the window for `mark` (or turns the open one to it).
    pub(super) fn open_note_marks(&mut self, mark: NoteMark) {
        if let Some(window) = &mut self.palm_mutes {
            window.turn_to(mark);
            return;
        }
        let selected = self
            .document()
            .is_some_and(|document| document.editor().selection().is_some());
        self.palm_mutes = Some(PalmMuteWindow {
            pos: None,
            mark,
            scope: if selected {
                Scope::Selection
            } else {
                Scope::Track
            },
            strings: Vec::new(),
            frets: (0, 0),
            last_fret: 24,
            skip_chords: false,
            on: true,
            error: None,
            found: None,
        });
    }

    /// The palm-mute window, while it is open.
    pub(super) fn show_palm_mutes(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.palm_mutes.take() else {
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
        let track_name = track_name(song, track);
        let open = view.map(open_strings).unwrap_or_default();
        let last_fret = view.map_or(24, |view| view.fret_count());
        if window.strings.len() != open.len() {
            (window.strings, window.frets) = usual(window.mark, open.len(), last_fret);
        }
        window.last_fret = last_fret;
        if window.frets.1 > last_fret {
            window.frets.1 = last_fret;
            window.frets.0 = window.frets.0.min(last_fret);
        }
        if selection.is_none() {
            window.scope = Scope::Track;
        }
        let range = match (window.scope, selection) {
            (Scope::Selection, Some(selection)) => selection,
            _ => whole_track(song, track),
        };
        let selection_text = selection.map(selection_text);
        let revision = editor.revision();
        let (matched, changing) = {
            let found = window.update_found(song, revision, range);
            (found.matched, found.changed.len())
        };

        // What was chosen before this frame: a change is counted (and marked) again at once.
        let chosen = (
            window.mark,
            window.scope,
            window.strings.clone(),
            window.frets,
            window.skip_chords,
            window.on,
        );
        let title = "Palm mutes and let ring";
        let size = vec2(WIDTH + 32.0, 540.0);
        let pos = *window
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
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
                    let heading = |ui: &mut egui::Ui, text: &str| {
                        ui.label(RichText::new(text).color(tokens.text_weak).size(12.0));
                    };
                    ui.horizontal(|ui| {
                        for mark in [NoteMark::PalmMute, NoteMark::LetRing] {
                            let button =
                                style::choice_button(window.mark == mark, words(mark).name, tokens);
                            if ui.add(button).clicked() {
                                window.turn_to(mark);
                            }
                        }
                    });
                    let words = words(window.mark);
                    ui.add_space(8.0);
                    heading(ui, "Notes in");
                    ui.add_enabled_ui(selection.is_some(), |ui| {
                        ui.radio_value(
                            &mut window.scope,
                            Scope::Selection,
                            selection_text
                                .clone()
                                .unwrap_or_else(|| "The selection (nothing selected)".to_owned()),
                        );
                    });
                    ui.radio_value(
                        &mut window.scope,
                        Scope::Track,
                        format!("The whole of {track_name}"),
                    );
                    ui.add_space(6.0);
                    heading(ui, "On the strings");
                    ui.horizontal_wrapped(|ui| {
                        // Lowest string first, as the strings lie under the hand.
                        for index in (0..window.strings.len()).rev() {
                            let number = index + 1;
                            let name = open
                                .get(index)
                                .copied()
                                .flatten()
                                .map_or_else(|| number.to_string(), pitch_name);
                            let Some(ticked) = window.strings.get_mut(index) else {
                                continue;
                            };
                            let button = ui
                                .add(
                                    egui::Button::selectable(*ticked, name.as_str())
                                        .min_size(vec2(44.0, 26.0)),
                                )
                                .on_hover_text(format!("String {number} ({name})"));
                            ui.ctx().accesskit_node_builder(button.id, |node| {
                                node.set_label(format!("String {number} ({name})"));
                            });
                            if button.clicked() {
                                *ticked = !*ticked;
                            }
                        }
                        ui.add_space(6.0);
                        if ui.small_button("All").clicked() {
                            window.strings.iter_mut().for_each(|ticked| *ticked = true);
                        }
                        if ui.small_button("None").clicked() {
                            window.strings.iter_mut().for_each(|ticked| *ticked = false);
                        }
                    });
                    ui.add_space(6.0);
                    heading(ui, "Frets");
                    ui.horizontal(|ui| {
                        ui.label("From");
                        let (mut lowest, mut highest) = window.frets;
                        let from = ui.add(fret_field(&mut lowest, last_fret));
                        ui.ctx().accesskit_node_builder(from.id, |node| {
                            node.set_label("Lowest fret");
                        });
                        ui.label("to");
                        let to = ui.add(fret_field(&mut highest, last_fret));
                        ui.ctx().accesskit_node_builder(to.id, |node| {
                            node.set_label("Highest fret");
                        });
                        // The other end follows, so the range never turns inside out.
                        if from.changed() {
                            highest = highest.max(lowest);
                        }
                        if to.changed() {
                            lowest = lowest.min(highest);
                        }
                        window.frets = (lowest, highest);
                        ui.label(
                            RichText::new("both included")
                                .color(tokens.text_weak)
                                .size(12.0),
                        );
                        if ui.small_button("Every fret").clicked() {
                            window.frets = (0, last_fret);
                        }
                    });
                    ui.add_space(8.0);
                    let board = Fretboard {
                        strings: &mut window.strings,
                        frets: &mut window.frets,
                    };
                    fretboard(ui, board, &open, last_fret, left_handed);
                    ui.add_space(4.0);
                    ui.checkbox(&mut window.skip_chords, "Skip chords")
                        .on_hover_text("Leave out beats with two or more notes, so only notes played alone get the change");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut window.on, true, "Add");
                        ui.radio_value(&mut window.on, false, "Remove");
                    });
                    ui.add_space(8.0);
                    let already = matched - changing;
                    let summary = match (window.on, matched, changing) {
                        (_, 0, _) => "No notes match.".to_owned(),
                        (true, _, 0) => {
                            format!(
                                "{} {} already.",
                                count(matched, "matching note is", "matching notes are"),
                                words.have
                            )
                        }
                        (false, _, 0) => format!(
                            "None of the {} is {}.",
                            count(matched, "matching note", "matching notes"),
                            words.have
                        ),
                        (true, _, _) if already > 0 => format!(
                            "{} {} ({already} {} already). They are marked in the score.",
                            count(changing, "note", "notes"),
                            words.get,
                            if already == 1 { "does" } else { "do" }
                        ),
                        (true, _, _) => format!(
                            "{} {}. They are marked in the score.",
                            count(changing, "note", "notes"),
                            words.get
                        ),
                        (false, _, _) => format!(
                            "{} {}. They are marked in the score.",
                            count(changing, "note", "notes"),
                            words.lose
                        ),
                    };
                    ui.label(RichText::new(summary).strong());
                    if let Some(error) = &window.error {
                        ui.add_space(4.0);
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    ui.add_space(8.0);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 30.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            if ui
                                .add(egui::Button::new("Cancel").min_size(vec2(96.0, 28.0)))
                                .clicked()
                            {
                                outcome = Outcome::Cancel;
                            }
                            let tokens = style::tokens(ui);
                            let label = if window.on { words.name } else { "Remove" };
                            let button =
                                egui::Button::new(RichText::new(label).color(tokens.on_accent))
                                    .fill(tokens.accent)
                                    .min_size(vec2(96.0, 28.0));
                            let button = ui
                                .add_enabled(changing > 0, button)
                                .on_disabled_hover_text("No note would change");
                            ui.ctx().accesskit_node_builder(button.id, |node| {
                                node.set_label(words.apply);
                            });
                            if button.clicked() {
                                apply = true;
                            }
                        },
                    );
                    if outcome == Outcome::Open {
                        ui.input(|input| {
                            if input.key_pressed(egui::Key::Escape) {
                                outcome = Outcome::Cancel;
                            }
                        });
                    }
                });
            });
        if chosen
            != (
                window.mark,
                window.scope,
                window.strings.clone(),
                window.frets,
                window.skip_chords,
                window.on,
            )
        {
            ctx.request_repaint();
        }
        if apply && let Some(filter) = window.filter() {
            let on = window.on;
            let command = match window.mark {
                NoteMark::PalmMute => Command::SetPalmMutes { range, filter, on },
                NoteMark::LetRing => Command::SetLetRings { range, filter, on },
            };
            let words = words(window.mark);
            match self.run_command_from_window(command) {
                Ok(()) => {
                    let notes = count(changing, "note", "notes");
                    self.status = Some(if window.on {
                        format!("{} {notes}", words.set)
                    } else {
                        format!("{} {notes}", words.taken)
                    });
                    outcome = Outcome::Apply;
                }
                Err(error) => window.error = Some(error),
            }
        }
        if outcome == Outcome::Open {
            self.palm_mutes = Some(window);
        }
    }
}

/// The name of `track`, or its number.
pub(super) fn track_name(song: &Song, track: TrackIndex) -> String {
    song.track(track)
        .map(|view| view.name().trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("track {}", track.get() + 1))
}

/// The open strings of `view`, string 1 first.
pub(super) fn open_strings(view: TrackView<'_>) -> Vec<Option<u8>> {
    let tuning = view.note_tuning().ok().flatten().unwrap_or_default();
    (1..=view.string_count())
        .map(|number| {
            tuning
                .iter()
                .find(|string| usize::from(string.string.get()) == number)
                .map(|string| string.pitch.get())
        })
        .collect()
}

/// Every bar of `track`.
pub(super) fn whole_track(song: &Song, track: TrackIndex) -> Selection {
    Selection::Measures {
        anchor: MeasureIndex::new(0),
        focus: MeasureIndex::new(song.measure_count().saturating_sub(1)),
        track: Some(track),
    }
}

/// What `selection` holds, in words.
pub(super) fn selection_text(selection: Selection) -> String {
    let first = selection.first_measure().get() + 1;
    let last = selection.last_measure().get() + 1;
    let bars = if first == last {
        format!("bar {first}")
    } else {
        format!("bars {first} to {last}")
    };
    match selection {
        Selection::Beats { .. } => format!("The selected notes ({bars})"),
        Selection::Measures { track: None, .. } => format!("The selection ({bars}, every track)"),
        Selection::Measures { .. } => format!("The selection ({bars})"),
    }
}

/// "1 note", "18 notes".
pub(super) fn count(number: usize, one: &str, many: &str) -> String {
    if number == 1 {
        format!("1 {one}")
    } else {
        format!("{number} {many}")
    }
}

/// The height of one string's row on the fretboard.
const ROW: f32 = 15.0;
/// The width of the string names left of the fretboard.
const NAMES: f32 = 30.0;
/// The frets with an inlay dot; 12 and 24 have two.
const INLAYS: [u8; 10] = [3, 5, 7, 9, 12, 15, 17, 19, 21, 24];

/// The fretboard's columns inside the area right of the string names: the open-string
/// column and one per fret, mirrored for a left-handed player (nut at the right, open
/// strings at the right, string names still at the left).
#[derive(Debug, Clone, Copy)]
struct Columns {
    /// The board's left edge, right of the string names.
    left: f32,
    /// The board's right edge.
    right: f32,
    last_fret: u8,
    /// Mirrored for a left-handed player.
    left_handed: bool,
}

impl Columns {
    /// The width of one fret column.
    fn cell(self) -> f32 {
        (self.right - self.left) / (f32::from(self.last_fret) + 1.0)
    }

    /// `x` seen as on a right-handed neck.
    fn turned(self, x: f32) -> f32 {
        if self.left_handed {
            self.left + self.right - x
        } else {
            x
        }
    }

    /// The x of fret `fret`'s wire (the nut for 0).
    fn wire(self, fret: u8) -> f32 {
        self.turned(self.left + self.cell() * (f32::from(fret) + 1.0))
    }

    /// The column of `fret` (0: open strings) as `(left, right)` on screen.
    fn column(self, fret: u8) -> (f32, f32) {
        let cell = self.cell();
        let from = self.left + cell * f32::from(fret);
        let to = from + cell;
        let a = self.turned(from);
        let b = self.turned(to);
        (a.min(b), a.max(b))
    }

    /// The fret whose column contains screen `x`.
    fn fret_at(self, x: f32) -> u8 {
        let x = self.turned(x);
        let fret = ((x - self.left) / self.cell()).floor().max(0.0);
        // Within 0..=last_fret, so the cast is exact.
        (fret.min(f32::from(self.last_fret))) as u8
    }
}

/// The field for one end of a fret range. It takes a typed number when it is left: the 1 of
/// a 15 would pull the other end along.
pub(super) fn fret_field(fret: &mut u8, last_fret: u8) -> egui::DragValue<'_> {
    egui::DragValue::new(fret)
        .range(0..=last_fret)
        .update_while_editing(false)
}

/// What is chosen on a [`fretboard`].
pub(super) struct Fretboard<'a> {
    pub(super) strings: &'a mut [bool],
    /// The lowest and the highest fret.
    pub(super) frets: &'a mut (u8, u8),
}

/// The strings and frets chosen, drawn on a fretboard: string 1 on top as in the tab, the
/// open strings before the nut (left of it, or at the right for a left-handed player), the
/// chosen spots filled. A drag chooses the frets and strings it spans (over the strings'
/// names, the strings alone), a click switches a string.
pub(super) fn fretboard(
    ui: &mut egui::Ui,
    window: Fretboard<'_>,
    open: &[Option<u8>],
    last_fret: u8,
    left_handed: bool,
) {
    let tokens = style::tokens(ui);
    let rows = window.strings.len();
    if rows == 0 {
        return;
    }
    let numbers = 14.0;
    let size = vec2(ui.available_width(), ROW * rows as f32 + numbers + 4.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label("Fretboard with the strings and frets chosen");
    });
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(
            "Drag over the frets and strings to choose; click a string to switch it on or off",
        );
    let top = rect.top() + 2.0;
    let board_left = rect.left() + NAMES;
    let columns = Columns {
        left: board_left,
        right: rect.right(),
        last_fret,
        left_handed,
    };
    let nut = columns.wire(0);
    let bottom = top + ROW * rows as f32;
    let row_y = |row: usize| top + ROW * (row as f32 + 0.5);

    // Choosing: a drag spans the strings and the frets, one over the names the strings alone.
    let row_at = |y: f32| -> usize {
        // Within 0..rows, so the cast is exact.
        ((y - top) / ROW).clamp(0.0, rows as f32 - 1.0) as usize
    };
    if response.dragged()
        && let Some(start) = ui.input(|input| input.pointer.press_origin())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let (from, to) = (row_at(start.y), row_at(pointer.y));
        for (row, ticked) in window.strings.iter_mut().enumerate() {
            *ticked = (from.min(to)..=from.max(to)).contains(&row);
        }
        if start.x >= board_left {
            let (from, to) = (columns.fret_at(start.x), columns.fret_at(pointer.x));
            *window.frets = (from.min(to), from.max(to));
        }
    }
    if response.clicked()
        && let Some(pointer) = response.interact_pointer_pos()
        && pointer.y >= top
        && pointer.y < bottom
        && let Some(ticked) = window.strings.get_mut(row_at(pointer.y))
    {
        *ticked = !*ticked;
    }

    // Drawing.
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        Rect::from_two_pos(pos2(nut, top), pos2(columns.wire(last_fret), bottom)),
        CornerRadius::same(2),
        tokens.control_hover,
    );
    for fret in INLAYS.iter().copied().filter(|fret| *fret <= last_fret) {
        let (left, right) = columns.column(fret);
        let x = (left + right) / 2.0;
        let middle = (top + bottom) / 2.0;
        let dots: &[f32] = if fret % 12 == 0 {
            &[middle - ROW, middle + ROW]
        } else {
            &[middle]
        };
        for y in dots {
            painter.circle_filled(pos2(x, *y), 2.5, tokens.text_weak.gamma_multiply(0.6));
        }
    }
    // The chosen spots, under the strings.
    let (lowest, highest) = *window.frets;
    let fill = tokens.accent.gamma_multiply(0.45);
    for (row, ticked) in window.strings.iter().enumerate() {
        if !*ticked {
            continue;
        }
        let y = row_y(row);
        let (low_left, low_right) = columns.column(lowest.min(last_fret));
        let (high_left, high_right) = columns.column(highest.min(last_fret));
        let left = low_left.min(high_left) + 1.5;
        let right = low_right.max(high_right) - 1.5;
        let spot = Rect::from_min_max(
            pos2(left, y - ROW / 2.0 + 2.0),
            pos2(right, y + ROW / 2.0 - 2.0),
        );
        painter.rect(
            spot,
            CornerRadius::same(5),
            fill,
            Stroke::new(1.0, tokens.accent),
            StrokeKind::Inside,
        );
    }
    for fret in 1..=last_fret {
        let x = columns.wire(fret);
        painter.line_segment(
            [pos2(x, top), pos2(x, bottom)],
            Stroke::new(1.0, tokens.line),
        );
    }
    painter.line_segment(
        [pos2(nut, top), pos2(nut, bottom)],
        Stroke::new(3.0, tokens.text_weak),
    );
    for row in 0..rows {
        let y = row_y(row);
        // The low strings thicker, as they are.
        let width = 0.6 + 1.2 * row as f32 / rows.saturating_sub(1).max(1) as f32;
        painter.line_segment(
            [pos2(board_left + 2.0, y), pos2(rect.right(), y)],
            Stroke::new(width, tokens.text_weak),
        );
        let ticked = window.strings.get(row).copied().unwrap_or(false);
        let name = open
            .get(row)
            .copied()
            .flatten()
            .map_or_else(|| (row + 1).to_string(), pitch_name);
        painter.text(
            pos2(rect.left() + 2.0, y),
            egui::Align2::LEFT_CENTER,
            name,
            FontId::proportional(11.0),
            if ticked {
                tokens.accent
            } else {
                tokens.text_weak
            },
        );
    }
    // The fret numbers under the inlays, and under the open strings.
    for fret in std::iter::once(0).chain(INLAYS.iter().copied().filter(|fret| *fret <= last_fret)) {
        let (left, right) = columns.column(fret);
        let chosen = (lowest..=highest).contains(&fret);
        painter.text(
            pos2((left + right) / 2.0, bottom + 3.0),
            egui::Align2::CENTER_TOP,
            fret.to_string(),
            FontId::proportional(10.0),
            if chosen {
                tokens.accent
            } else {
                tokens.text_weak
            },
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn every_fret_is_found_again_by_a_click_for_both_hands() {
        for left_handed in [false, true] {
            let columns = Columns {
                left: 30.0,
                right: 470.0,
                last_fret: 24,
                left_handed,
            };
            for fret in 0..=24 {
                let (left, right) = columns.column(fret);
                assert_eq!(
                    columns.fret_at((left + right) / 2.0),
                    fret,
                    "left-handed {left_handed}, fret {fret}"
                );
            }
            assert_eq!(
                columns.fret_at(columns.left - 50.0),
                if left_handed { 24 } else { 0 },
                "past the board's left edge"
            );
        }
        let right = Columns {
            left: 30.0,
            right: 470.0,
            last_fret: 24,
            left_handed: false,
        };
        let left = Columns {
            left_handed: true,
            ..right
        };
        assert!(right.wire(0) < right.wire(12));
        assert!(left.wire(0) > left.wire(12), "the nut is at the right");
        let (open_left, _) = left.column(0);
        let (_, fret_12_right) = left.column(12);
        assert!(
            open_left > fret_12_right,
            "the open strings' column is at the right"
        );
    }
}
