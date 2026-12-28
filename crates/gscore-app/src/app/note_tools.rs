//! The note tools: a virtual fretboard, a piano keyboard and the drum map. Each is a
//! floating window that shows the notes of the cursor's beat; a click on the fretboard or
//! the keyboard puts a note into that beat (or takes it out again). In step entry a click
//! enters a step and the cursor moves on; with Shift the note joins the chord entered last.

use egui::{Align2, Color32, FontId, Margin, Pos2, Rect, RichText, Sense, Stroke, pos2, vec2};
use gscore_edit::{Command, Neck, Place, StepInput};
use gscore_model::{BeatPosition, BeatView, Fret, MeasureIndex, NoteValue, StringNumber};

use super::GuitarScoreApp;
use super::style;
use crate::chain_settings::DrumPart;
use crate::settings::{FretboardNotes, NoteToolState};

/// One of the note tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoteTool {
    /// The strings and frets of the shown track.
    Fretboard,
    /// A piano keyboard.
    Keyboard,
    /// Which General MIDI drum note is which sound, and the kit part it is mixed in.
    Drums,
}

impl NoteTool {
    /// Every tool, in toolbar and menu order.
    pub(super) const ALL: [NoteTool; 3] =
        [NoteTool::Fretboard, NoteTool::Keyboard, NoteTool::Drums];

    /// The window's title, also the toolbar button's and the menu entry's name.
    pub(super) fn title(self) -> &'static str {
        match self {
            NoteTool::Fretboard => "Fretboard",
            NoteTool::Keyboard => "Keyboard",
            NoteTool::Drums => "Drum map",
        }
    }

    /// What the tool is for, as a tooltip.
    pub(super) fn tip(self) -> &'static str {
        self.title()
    }

    /// The tool's name in the settings.
    fn id(self) -> &'static str {
        match self {
            NoteTool::Fretboard => "fretboard",
            NoteTool::Keyboard => "keyboard",
            NoteTool::Drums => "drums",
        }
    }

    fn index(self) -> usize {
        match self {
            NoteTool::Fretboard => 0,
            NoteTool::Keyboard => 1,
            NoteTool::Drums => 2,
        }
    }

    /// The window's [`egui::Area`] id.
    fn window_id(self) -> egui::Id {
        egui::Id::unique(("gscore_note_tool", self.index()))
    }
}

/// Which note tools are open, and where their windows sit.
#[derive(Debug, Default)]
pub(super) struct NoteTools {
    open: [bool; 3],
    pos: [Option<Pos2>; 3],
}

impl NoteTools {
    /// Whether `tool`'s window is open.
    pub(super) fn is_open(&self, tool: NoteTool) -> bool {
        self.open.get(tool.index()).copied().unwrap_or(false)
    }

    /// The tools as they were left last time (unknown names are skipped).
    pub(super) fn from_settings(saved: &[NoteToolState]) -> Self {
        let mut tools = Self::default();
        for state in saved {
            let Some(tool) = NoteTool::ALL
                .into_iter()
                .find(|tool| tool.id() == state.tool)
            else {
                continue;
            };
            let index = tool.index();
            if let Some(open) = tools.open.get_mut(index) {
                *open = state.open;
            }
            if let Some(pos) = tools.pos.get_mut(index) {
                *pos = match (state.x, state.y) {
                    (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Some(pos2(x, y)),
                    _ => None,
                };
            }
        }
        tools
    }

    /// The tools as they are now, for the settings.
    pub(super) fn to_settings(&self) -> Vec<NoteToolState> {
        NoteTool::ALL
            .into_iter()
            .map(|tool| {
                let pos = self.pos.get(tool.index()).copied().flatten();
                NoteToolState {
                    tool: tool.id().to_owned(),
                    open: self.is_open(tool),
                    x: pos.map(|pos| pos.x),
                    y: pos.map(|pos| pos.y),
                }
            })
            .collect()
    }
}

/// Height of the line of fret numbers below the fretboard.
const NUMBERS: f32 = 16.0;
/// How many bars ahead the next beat is looked for.
const NEXT_BARS: usize = 4;
/// How many frets the fretboard shows.
const FRETS: u8 = 24;
/// The keyboard's lowest and highest key (C1 to C7).
const LOWEST_KEY: u8 = 24;
const HIGHEST_KEY: u8 = 96;
/// The General MIDI drum notes the map lists.
const DRUM_KEYS: std::ops::RangeInclusive<u8> = 35..=81;

/// A note of the cursor's beat.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ShownNote {
    string: StringNumber,
    /// The fret, or the drum's MIDI note on a drum track.
    fret: u8,
    /// The pitch it sounds at (MIDI), with its name; none on a drum track.
    pitch: Option<(u8, String)>,
}

/// The cursor's beat, as the tools show it.
#[derive(Debug, Clone)]
struct BeatNotes {
    at: BeatPosition,
    percussion: bool,
    /// The staff's strings from string 1 down, each with the pitch it sounds open.
    strings: Vec<(StringNumber, u8)>,
    /// How many strings the staff has (a drum kit's notes sit on strings too).
    string_count: usize,
    /// The cursor's string.
    cursor_string: Option<StringNumber>,
    /// The note value of the beat to make first, when the cursor's bar has no beat yet (an
    /// empty Guitar Pro 7 bar): a note entered there needs its beat, as a typed fret does.
    new_beat: Option<NoteValue>,
    notes: Vec<ShownNote>,
    /// The notes the fretboard shows besides, fainter: the next beat's or the bar's.
    beside: Vec<ShownNote>,
}

impl BeatNotes {
    /// The string a new drum note goes on: the first the beat does not use, else the
    /// cursor's (its note is replaced).
    fn free_kit_string(&self) -> Option<StringNumber> {
        (1..=self.string_count)
            .filter_map(|number| StringNumber::new(u8::try_from(number).ok()?).ok())
            .find(|string| !self.notes.iter().any(|note| note.string == *string))
            .or(self.cursor_string)
    }

    /// The beat's notes as places, for the fingering.
    fn places(&self) -> Vec<Place> {
        self.notes
            .iter()
            .filter_map(|note| {
                Some(Place {
                    string: note.string,
                    fret: Fret::new(note.fret).ok()?,
                })
            })
            .collect()
    }
}

/// Where fret `fret`'s wire is between the nut (0) and the last fret (1), spaced as on a
/// real neck (each fret a semitone shorter).
fn fret_share(fret: u8) -> f32 {
    let length = |fret: u8| 1.0 - 0.5_f32.powf(f32::from(fret) / 12.0);
    length(fret) / length(FRETS)
}

/// The fretboard's geometry inside its rectangle: the open-string area left of the nut,
/// then the frets.
#[derive(Debug, Clone, Copy)]
struct Board {
    rect: Rect,
    strings: usize,
    /// Mirrored for a left-handed player: the nut at the right, string 1 still on top.
    left_handed: bool,
}

impl Board {
    /// Width of the area left of the nut, where open strings are marked.
    const OPEN: f32 = 34.0;

    /// `x` of a right-handed neck on this one.
    fn turned(self, x: f32) -> f32 {
        if self.left_handed {
            self.rect.left() + self.rect.right() - x
        } else {
            x
        }
    }

    /// The x of fret `fret`'s wire (the nut for 0).
    fn wire(self, fret: u8) -> f32 {
        let nut = self.rect.left() + Self::OPEN;
        self.turned(nut + (self.rect.right() - 8.0 - nut) * fret_share(fret))
    }

    /// The part with the frets, from the nut on.
    fn neck(self) -> Rect {
        let far = self.turned(self.rect.right());
        Rect::from_two_pos(
            pos2(self.wire(0), self.rect.top()),
            pos2(far, self.rect.bottom()),
        )
    }

    /// The y of the string at `index` (0 is string 1, at the top).
    fn string_y(self, index: usize) -> f32 {
        let gap = self.rect.height() / self.strings.max(1) as f32;
        self.rect.top() + gap * (index as f32 + 0.5)
    }

    /// Where a note on `fret` of the string at `index` is marked: between its fret's wires,
    /// or left of the nut for an open string.
    fn marker(self, index: usize, fret: u8) -> Pos2 {
        let x = match fret.checked_sub(1) {
            None => self.turned(self.rect.left() + Self::OPEN / 2.0),
            Some(before) => (self.wire(before) + self.wire(fret.min(FRETS))) / 2.0,
        };
        pos2(x, self.string_y(index))
    }

    /// The string (its index) and fret under `pos`, if it is on the board.
    fn hit(self, pos: Pos2) -> Option<(usize, u8)> {
        if !self.rect.contains(pos) || self.strings == 0 {
            return None;
        }
        let gap = self.rect.height() / self.strings as f32;
        let index = (((pos.y - self.rect.top()) / gap).floor().max(0.0) as usize)
            .min(self.strings.saturating_sub(1));
        // Measured as on a right-handed neck.
        let x = self.turned(pos.x);
        let fret = (0..=FRETS)
            .find(|fret| x <= self.turned(self.wire(*fret)))
            .unwrap_or(FRETS);
        Some((index, fret))
    }
}

/// Whether a MIDI pitch is a black key.
fn is_black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

/// The keyboard's keys inside `rect`: every key from [`LOWEST_KEY`] to [`HIGHEST_KEY`]
/// with its rectangle, white keys first (the black ones lie on top of them).
fn keys(rect: Rect) -> Vec<(u8, Rect)> {
    let whites = (LOWEST_KEY..=HIGHEST_KEY).filter(|p| !is_black(*p)).count();
    let width = rect.width() / whites.max(1) as f32;
    let mut white = Vec::new();
    let mut black = Vec::new();
    let mut x = rect.left();
    for pitch in LOWEST_KEY..=HIGHEST_KEY {
        if is_black(pitch) {
            black.push((
                pitch,
                Rect::from_min_size(
                    pos2(x - width * 0.3, rect.top()),
                    vec2(width * 0.6, rect.height() * 0.62),
                ),
            ));
        } else {
            white.push((
                pitch,
                Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height())),
            ));
            x += width;
        }
    }
    white.extend(black);
    white
}

/// The key under `pos`: a black key wins over the white ones it lies on.
fn key_at(rect: Rect, pos: Pos2) -> Option<u8> {
    keys(rect)
        .into_iter()
        .rev()
        .find(|(_, key)| key.contains(pos))
        .map(|(pitch, _)| pitch)
}

/// The kit part drum note `key` is mixed in.
fn drum_part(key: u8) -> DrumPart {
    DrumPart::at(gscore_audio::drum_part(key)).unwrap_or(DrumPart::Percussion)
}

/// What a click in a tool asks for.
enum Click {
    /// A fret on a string (toggled: a click on the note that is there removes it).
    Fret(StringNumber, u8),
    /// A drum of the map (toggled likewise), by its MIDI note.
    Drum(u8),
    /// A key of the keyboard (toggled likewise).
    Key(u8),
}

impl GuitarScoreApp {
    /// Opens `tool`'s window, or closes it when it is open (the toolbar buttons toggle).
    pub(super) fn toggle_note_tool(&mut self, tool: NoteTool) {
        if let Some(open) = self.note_tools.open.get_mut(tool.index()) {
            *open = !*open;
        }
    }

    /// The notes of the cursor's beat in the open document.
    fn beat_notes(&self) -> Option<BeatNotes> {
        let tab = self.tabs.get(self.active)?;
        let song = tab.document.song();
        let cursor = tab.document.editor().cursor();
        let track = song.staff(cursor.track, cursor.staff)?;
        let percussion = track.is_percussion();
        let tuning = track
            .tuning()
            .ok()
            .flatten()
            .or_else(|| track.note_tuning().ok().flatten())
            .unwrap_or_default();
        let mut strings: Vec<(StringNumber, u8)> = tuning
            .iter()
            .filter_map(|string| {
                let open = track.sounding_pitch_at(string.string, Fret::OPEN).ok()?;
                Some((string.string, open.get()))
            })
            .collect();
        strings.sort_by_key(|(string, _)| string.get());
        let at = cursor.position();
        let shown = |beat: &BeatView<'_>| -> Vec<ShownNote> {
            beat.notes()
                .filter_map(|note| {
                    let pitch = if percussion {
                        None
                    } else {
                        let pitch = track.sounding_pitch(&note).ok()?;
                        Some((pitch.get(), pitch.note_name().to_owned()))
                    };
                    Some(ShownNote {
                        string: note.string().ok()?,
                        fret: note.fret().ok()?.get(),
                        pitch,
                    })
                })
                .collect()
        };
        let notes = song
            .measure_at(at)
            .and_then(|measure| measure.voice(cursor.voice))
            .and_then(|voice| voice.beat(cursor.beat))
            .map(|beat| shown(&beat))
            .unwrap_or_default();
        let beside = match self.settings.fretboard_notes {
            FretboardNotes::Beat => Vec::new(),
            // The voice's next beat with notes, not far off (long rests: nothing to reach for).
            FretboardNotes::Next => (cursor.measure.get()..song.measure_count())
                .take(NEXT_BARS)
                .filter_map(|bar| track.measure(MeasureIndex::new(bar)))
                .enumerate()
                .filter_map(|(bar, measure)| Some((bar, measure.voice(cursor.voice)?)))
                .flat_map(|(bar, voice)| {
                    let from = if bar == 0 {
                        cursor.beat.get().saturating_add(1)
                    } else {
                        0
                    };
                    voice.beats().skip(from).collect::<Vec<_>>()
                })
                .find(|beat| beat.notes().len() > 0)
                .map(|beat| shown(&beat))
                .unwrap_or_default(),
            FretboardNotes::Bar => song
                .measure_at(at)
                .into_iter()
                .flat_map(|measure| measure.voices().collect::<Vec<_>>())
                .flat_map(|voice| voice.beats().collect::<Vec<_>>())
                .flat_map(|beat| shown(&beat))
                .collect(),
        };
        Some(BeatNotes {
            at,
            percussion,
            strings,
            string_count: track.string_count(),
            cursor_string: cursor.string_number(),
            new_beat: (song.beat(at).is_none() && cursor.beat.get() == 0)
                .then(|| tab.document.editor().new_beat_value()),
            notes,
            beside,
        })
    }

    /// The note tools' windows, while they are open.
    pub(super) fn show_note_tools(&mut self, ctx: &egui::Context) {
        if !self.note_tools.open.iter().any(|open| *open) {
            return;
        }
        let beat = self.beat_notes();
        let mut click = None;
        let mut left_handed = self.settings.fretboard_left_handed;
        let mut beside = self.settings.fretboard_notes;
        for tool in NoteTool::ALL {
            if !self.note_tools.is_open(tool) {
                continue;
            }
            let index = tool.index();
            let size = match tool {
                NoteTool::Fretboard => vec2(820.0, 226.0),
                NoteTool::Keyboard => vec2(820.0, 150.0),
                NoteTool::Drums => vec2(380.0, 440.0),
            };
            let screen = ctx.content_rect();
            // A place kept from last time stays on screen if the window is smaller now.
            let mut pos = self.note_tools.pos.get(index).copied().flatten().map(|at| {
                pos2(
                    at.x.min(screen.right() - 80.0).max(screen.left()),
                    at.y.min(screen.bottom() - 40.0).max(screen.top()),
                )
            });
            let at = *pos.get_or_insert_with(|| {
                // The fretboard along the bottom, the keyboard above it and the drum map
                // at the right, so the three do not cover each other or the page's top.
                let centered = (screen.center().x - size.x / 2.0).max(screen.left() + 8.0);
                let bottom = screen.bottom() - 130.0;
                let (x, y) = match tool {
                    NoteTool::Fretboard => (centered, bottom - 226.0),
                    NoteTool::Keyboard => (centered, bottom - 226.0 - 160.0),
                    NoteTool::Drums => (screen.right() - size.x - 24.0, screen.top() + 90.0),
                };
                pos2(x.max(screen.left() + 8.0), y.max(screen.top() + 80.0))
            });
            let mut close = false;
            egui::Window::new(tool.title())
                .id(tool.window_id())
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .current_pos(at)
                .frame(style::window_frame(ctx))
                .show(ctx, |ui| {
                    if style::window_title_bar(ui, tool.title(), &mut pos) {
                        close = true;
                    }
                    egui::Frame::new()
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_width(size.x - 24.0);
                            match (tool, &beat) {
                                (_, None) => {
                                    ui.label(RichText::new("Open a song to use this.").weak());
                                }
                                (NoteTool::Fretboard, Some(beat)) => {
                                    fretboard_options(ui, &mut left_handed, &mut beside);
                                    click = fretboard(ui, beat, left_handed).or(click.take());
                                }
                                (NoteTool::Keyboard, Some(beat)) => {
                                    click = keyboard(ui, beat).or(click.take());
                                }
                                (NoteTool::Drums, Some(beat)) => {
                                    click = drum_map(ui, beat).or(click.take());
                                }
                            }
                        });
                });
            if let Some(slot) = self.note_tools.pos.get_mut(index) {
                *slot = pos;
            }
            // Escape closes the window the user is looking at.
            close |= style::escape_closes(ctx, tool.window_id());
            if close && let Some(open) = self.note_tools.open.get_mut(index) {
                *open = false;
            }
        }
        if left_handed != self.settings.fretboard_left_handed
            || beside != self.settings.fretboard_notes
        {
            self.settings.fretboard_left_handed = left_handed;
            self.settings.fretboard_notes = beside;
            self.save_settings();
            ctx.request_repaint();
        }
        let (Some(click), Some(beat)) = (click, beat) else {
            return;
        };
        let step_entry = self
            .document()
            .is_some_and(|document| document.editor().step_entry());
        if step_entry {
            let chord = ctx.input(|input| input.modifiers.shift);
            let input = match click {
                Click::Fret(string, fret) => match Fret::new(fret) {
                    Ok(fret) => StepInput::Places(vec![Place { string, fret }]),
                    Err(_) => return,
                },
                Click::Drum(key) | Click::Key(key) => StepInput::Pitches(vec![key]),
            };
            self.enter_step(input, chord, true, ctx);
            return;
        }
        let place = match click {
            Click::Fret(string, fret) => Some((string, fret)),
            Click::Drum(key) => {
                // A drum that is hit already goes out again; else it goes on a string of
                // the kit the beat does not use yet (the cursor's, when all are used).
                let hit = beat.notes.iter().find(|note| note.fret == key);
                match hit {
                    Some(note) => Some((note.string, note.fret)),
                    None => beat.free_kit_string().map(|string| (string, key)),
                }
            }
            Click::Key(pitch) => {
                // A key that sounds already goes out again; else it goes where it is
                // easiest to reach.
                let sounding = beat
                    .notes
                    .iter()
                    .find(|note| note.pitch.as_ref().is_some_and(|(p, _)| *p == pitch));
                match sounding {
                    Some(note) => Some((note.string, note.fret)),
                    None => {
                        // Where the fingering puts it beside the beat's notes.
                        let placed = self.document().ok_or(None).and_then(|document| {
                            let song = document.song();
                            let cursor = document.editor().cursor();
                            let neck = Neck::of_staff(song, &cursor).map_err(Some)?;
                            let hand = gscore_edit::hand_before(song, &cursor);
                            neck.place_note(pitch, hand, &beat.places()).map_err(Some)
                        });
                        match placed {
                            Ok(place) => Some((place.string, place.fret.get())),
                            Err(error) => {
                                if let Some(error) = error {
                                    self.notice =
                                        Some(format!("{}.", capitalized(&error.to_string())));
                                }
                                None
                            }
                        }
                    }
                }
            }
        };
        let Some((string, fret)) = place else {
            return;
        };
        let there = beat
            .notes
            .iter()
            .any(|note| note.string == string && note.fret == fret);
        let command = if there {
            Command::ClearNote {
                at: beat.at,
                string,
            }
        } else {
            let Ok(fret) = Fret::new(fret) else {
                return;
            };
            let enter = Command::SetFret {
                at: beat.at,
                string,
                fret,
            };
            match beat.new_beat {
                // A bar without a beat gets the note's beat first, as one undo step.
                Some(duration) => Command::Batch {
                    commands: vec![
                        Command::InsertBeat {
                            at: beat.at,
                            duration,
                        },
                        enter,
                    ],
                },
                None => enter,
            }
        };
        self.apply_command(command, false);
        // A note put in is heard, like a typed fret; taking one out is silent.
        if !there {
            self.audition(beat.at, string, ctx);
        }
    }
}

/// `text` with its first letter in upper case.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// A weak line saying what a tool cannot show for this track.
fn not_for(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).color(style::tokens(ui).text_weak));
}

/// The row above the fretboard: which notes it shows, and which hand frets.
fn fretboard_options(ui: &mut egui::Ui, left_handed: &mut bool, beside: &mut FretboardNotes) {
    let tokens = style::tokens(ui);
    ui.horizontal(|ui| {
        for (notes, name, tip) in [
            (
                FretboardNotes::Beat,
                "Beat",
                "The notes of the cursor's beat",
            ),
            (
                FretboardNotes::Next,
                "Next beat",
                "The next beat's notes too, fainter",
            ),
            (
                FretboardNotes::Bar,
                "Whole bar",
                "The other notes of the bar too, fainter",
            ),
        ] {
            let button = style::choice_button(*beside == notes, name, tokens);
            if ui.add(button).on_hover_text(tip).clicked() {
                *beside = notes;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(style::switch(left_handed, "Left-handed"));
        });
    });
    ui.add_space(6.0);
}

/// The fretboard: the strings from string 1 at the top, the frets, and a circle with the
/// note's name on every note of the beat. Returns the place that was clicked.
fn fretboard(ui: &mut egui::Ui, beat: &BeatNotes, left_handed: bool) -> Option<Click> {
    if beat.percussion || beat.strings.is_empty() {
        not_for(
            ui,
            "The shown track has no strings (see the drum map or the keyboard).",
        );
        return None;
    }
    let tokens = style::tokens(ui);
    let height = (beat.strings.len() as f32 * 20.0).max(80.0);
    // The board, and a line below it for the fret numbers.
    let (whole, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height + NUMBERS), Sense::click());
    let rect = Rect::from_min_max(whole.min, pos2(whole.right(), whole.bottom() - NUMBERS));
    let board = Board {
        rect,
        strings: beat.strings.len(),
        left_handed,
    };
    let painter = ui.painter_at(whole);
    let wood = tokens.control;
    painter.rect_filled(board.neck(), 3.0, wood);
    // Position marks, as on a neck: one dot, two at the octaves.
    for fret in [3_u8, 5, 7, 9, 12, 15, 17, 19, 21, 24] {
        let x = (board.wire(fret.saturating_sub(1)) + board.wire(fret)) / 2.0;
        let dots: &[f32] = if fret % 12 == 0 { &[0.3, 0.7] } else { &[0.5] };
        for share in dots {
            painter.circle_filled(
                pos2(x, rect.top() + rect.height() * share),
                3.5,
                tokens.text_weak.gamma_multiply(0.45),
            );
        }
        painter.text(
            pos2(x, rect.bottom() + NUMBERS / 2.0),
            Align2::CENTER_CENTER,
            fret.to_string(),
            FontId::proportional(10.0),
            tokens.text_weak,
        );
    }
    for fret in 0..=FRETS {
        let x = board.wire(fret);
        let width = if fret == 0 { 4.0 } else { 1.5 };
        painter.line_segment(
            [pos2(x, rect.top() + 2.0), pos2(x, rect.bottom() - 2.0)],
            Stroke::new(width, tokens.text_weak),
        );
    }
    for index in 0..beat.strings.len() {
        let y = board.string_y(index);
        painter.line_segment(
            [pos2(rect.left() + 4.0, y), pos2(rect.right() - 4.0, y)],
            Stroke::new(1.0 + index as f32 * 0.25, tokens.text),
        );
    }
    let row = |note: &ShownNote| {
        let mut strings = beat.strings.iter();
        strings.position(|(string, _)| *string == note.string)
    };
    // The notes beside the beat first, so the beat's lie on top; each place once.
    let mut drawn: Vec<(usize, u8)> = Vec::new();
    for note in &beat.beside {
        let Some(index) = row(note) else {
            continue;
        };
        let taken = beat
            .notes
            .iter()
            .any(|own| own.string == note.string && own.fret == note.fret);
        if taken || drawn.contains(&(index, note.fret)) {
            continue;
        }
        drawn.push((index, note.fret));
        let center = board.marker(index, note.fret);
        painter.circle(
            center,
            8.5,
            wood,
            Stroke::new(1.5, tokens.accent.gamma_multiply(0.6)),
        );
        painter.text(
            center,
            Align2::CENTER_CENTER,
            note.pitch.as_ref().map_or("", |(_, name)| name.as_str()),
            FontId::proportional(10.0),
            tokens.text_weak,
        );
    }
    let mut summary = Vec::new();
    for note in &beat.notes {
        let Some(index) = row(note) else {
            continue;
        };
        let name = note.pitch.as_ref().map_or("", |(_, name)| name.as_str());
        let center = board.marker(index, note.fret);
        painter.circle_filled(center, 9.0, tokens.accent);
        painter.text(
            center,
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(10.0),
            tokens.on_accent,
        );
        summary.push(format!(
            "{name} on string {} fret {}",
            note.string.get(),
            note.fret
        ));
    }
    let label = if summary.is_empty() {
        "Fretboard: no notes".to_owned()
    } else {
        format!("Fretboard: {}", summary.join(", "))
    };
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let (index, fret) = response
        .clicked()
        .then(|| response.interact_pointer_pos())
        .flatten()
        .and_then(|pos| board.hit(pos))?;
    let (string, _) = beat.strings.get(index)?;
    Some(Click::Fret(*string, fret))
}

/// The keyboard: the keys of the beat's notes in the accent color. Returns the key that
/// was clicked.
fn keyboard(ui: &mut egui::Ui, beat: &BeatNotes) -> Option<Click> {
    if beat.percussion {
        not_for(ui, "The shown track is a drum kit (see the drum map).");
        return None;
    }
    let tokens = style::tokens(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::click());
    let painter = ui.painter_at(rect);
    let sounding: Vec<u8> = beat
        .notes
        .iter()
        .filter_map(|note| note.pitch.as_ref().map(|(pitch, _)| *pitch))
        .collect();
    for (pitch, key) in keys(rect) {
        let fill = if sounding.contains(&pitch) {
            tokens.accent
        } else if is_black(pitch) {
            Color32::from_gray(28)
        } else {
            Color32::from_gray(238)
        };
        painter.rect_filled(key.shrink(0.5), 2.0, fill);
        painter.rect_stroke(
            key.shrink(0.5),
            2.0,
            Stroke::new(1.0, Color32::from_gray(90)),
            egui::StrokeKind::Inside,
        );
        // Every C is named, so the octaves can be told apart.
        if pitch % 12 == 0 {
            painter.text(
                pos2(key.center().x, key.bottom() - 9.0),
                Align2::CENTER_CENTER,
                format!("C{}", i16::from(pitch / 12) - 1),
                FontId::proportional(8.5),
                Color32::from_gray(90),
            );
        }
    }
    let mut names: Vec<&str> = beat
        .notes
        .iter()
        .filter_map(|note| note.pitch.as_ref().map(|(_, name)| name.as_str()))
        .collect();
    names.dedup();
    let label = if names.is_empty() {
        "Keyboard: no notes".to_owned()
    } else {
        format!("Keyboard: {}", names.join(", "))
    };
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let pitch = response
        .clicked()
        .then(|| response.interact_pointer_pos())
        .flatten()
        .and_then(|pos| key_at(rect, pos))?;
    Some(Click::Key(pitch))
}

/// The drum map: every General MIDI drum note with its name and the kit part it is mixed
/// in; the notes of the cursor's beat are marked. On a drum track a click on a drum's name
/// puts it into the beat (or takes it out); returns that click.
fn drum_map(ui: &mut egui::Ui, beat: &BeatNotes) -> Option<Click> {
    let tokens = style::tokens(ui);
    let hit: Vec<u8> = if beat.percussion {
        beat.notes.iter().map(|note| note.fret).collect()
    } else {
        Vec::new()
    };
    if !beat.percussion {
        not_for(
            ui,
            "The shown track is not a drum kit; this is the map a drum track uses.",
        );
        ui.add_space(4.0);
    }
    let mut click = None;
    egui::ScrollArea::vertical()
        .max_height(360.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new("drum_map")
                .num_columns(3)
                .striped(true)
                .spacing([16.0, 3.0])
                .show(ui, |ui| {
                    for title in ["MIDI note", "Drum", "Kit part"] {
                        ui.label(RichText::new(title).strong());
                    }
                    ui.end_row();
                    for key in DRUM_KEYS {
                        let on = hit.contains(&key);
                        let ink = if on { tokens.accent } else { tokens.text };
                        let text = |text: String| {
                            let text = RichText::new(text).color(ink);
                            if on { text.strong() } else { text }
                        };
                        ui.label(text(key.to_string()));
                        if beat.percussion {
                            // The name is the row's button.
                            let name = ui
                                .add(egui::Button::selectable(on, gscore_model::drum_name(key)))
                                .on_hover_text(if on {
                                    "Take this drum out of the beat"
                                } else {
                                    "Put this drum into the beat"
                                });
                            if name.clicked() {
                                click = Some(Click::Drum(key));
                            }
                        } else {
                            ui.label(text(gscore_model::drum_name(key).to_owned()));
                        }
                        ui.label(text(drum_part(key).label().to_owned()));
                        ui.end_row();
                    }
                });
        });
    click
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn board() -> Board {
        Board {
            rect: Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 120.0)),
            strings: 6,
            left_handed: false,
        }
    }

    #[test]
    fn a_marker_is_found_again_by_a_click_on_it() {
        for left_handed in [false, true] {
            let board = Board {
                left_handed,
                ..board()
            };
            for index in 0..6 {
                for fret in 0..=FRETS {
                    assert_eq!(board.hit(board.marker(index, fret)), Some((index, fret)));
                }
            }
            assert_eq!(board.hit(pos2(0.0, 0.0)), None);
        }
    }

    #[test]
    fn a_left_handed_neck_has_its_nut_at_the_right() {
        let right = board();
        let left = Board {
            left_handed: true,
            ..right
        };
        assert!(right.wire(0) < right.wire(12) && left.wire(0) > left.wire(12));
        assert_eq!(left.string_y(0), right.string_y(0), "string 1 stays on top");
        assert!(left.neck().right() < left.marker(0, 0).x);
    }

    #[test]
    fn frets_get_narrower_up_the_neck() {
        assert_eq!(fret_share(0), 0.0);
        assert!((fret_share(FRETS) - 1.0).abs() < 1e-6);
        let width = |fret: u8| fret_share(fret) - fret_share(fret - 1);
        assert!(width(1) > width(12) && width(12) > width(24));
    }

    #[test]
    fn the_keyboard_finds_black_keys_on_top_of_white_ones() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(860.0, 100.0));
        for (pitch, key) in keys(rect) {
            let probe = pos2(key.center().x, key.top() + 10.0);
            assert_eq!(key_at(rect, probe), Some(pitch), "key {pitch}");
        }
        // Low on a white key, beside the black ones.
        assert_eq!(key_at(rect, pos2(1.0, 95.0)), Some(LOWEST_KEY));
        assert!(is_black(61) && !is_black(60));
    }

    #[test]
    fn the_drum_map_names_the_kit() {
        assert_eq!(gscore_model::drum_name(36), "Bass drum 1");
        assert_eq!(gscore_model::drum_name(81), "Open triangle");
        assert_eq!(gscore_model::drum_name(20), "Unnamed");
        assert_eq!(drum_part(36), DrumPart::Kick);
        assert_eq!(drum_part(38), DrumPart::Snare);
        assert_eq!(drum_part(42), DrumPart::HiHat);
        assert_eq!(drum_part(56), DrumPart::Percussion);
    }

    #[test]
    fn a_key_goes_where_the_fingering_puts_it_beside_the_beat() {
        let string = |number: u8| StringNumber::new(number).unwrap();
        let beat = BeatNotes {
            at: BeatPosition {
                track: gscore_model::TrackIndex::new(0),
                staff: gscore_model::StaffIndex::new(0),
                measure: MeasureIndex::new(0),
                voice: gscore_model::VoiceIndex::new(0),
                beat: gscore_model::BeatIndex::new(0),
            },
            percussion: false,
            string_count: 6,
            cursor_string: Some(string(6)),
            new_beat: None,
            // Standard tuning, string 1 (E4) first.
            strings: vec![
                (string(1), 64),
                (string(2), 59),
                (string(3), 55),
                (string(4), 50),
                (string(5), 45),
                (string(6), 40),
            ],
            beside: Vec::new(),
            notes: vec![ShownNote {
                string: string(1),
                fret: 0,
                pitch: Some((64, "E".to_owned())),
            }],
        };
        let neck = Neck::new(beat.strings.clone(), FRETS);
        let place_for = |pitch| {
            neck.place_note(pitch, None, &beat.places())
                .ok()
                .map(|place| (place.string, place.fret.get()))
        };
        // E4 is open on string 1, which is taken: fret 5 on string 2.
        assert_eq!(place_for(64), Some((string(2), 5)));
        // A2 is open on string 5.
        assert_eq!(place_for(45), Some((string(5), 0)));
        // Below the lowest string: nowhere.
        assert_eq!(place_for(30), None);
    }
}
