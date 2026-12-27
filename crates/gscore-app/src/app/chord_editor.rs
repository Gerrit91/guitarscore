//! The chord diagram dialog: a chord by its name or by root, type and bass, with the shapes
//! it has on the track's tuning, the easiest first; and the chosen diagram, edited by
//! clicking it (a click on the grid puts a finger there, a click above a string makes it
//! open or not played). It has as many strings as the track's instrument.

use egui::{Color32, Pos2, RichText, Sense, Stroke, Ui, vec2};
use gscore_edit::{Command, Cursor};
use gscore_model::{
    BeatPosition, CHORD_QUALITIES, ChordDiagram, ChordNotes, ChordPart, ChordSymbol, Fret,
    NoteKind, NoteView, Pitch, ShapeFilter, Song, StringNumber, Voicing, chord_barre, chord_degree,
    chord_name, chord_on_root, chord_shapes, chord_symbol, jazz_chord_name, note_name,
};

use super::edit_palette::PaletteSnapshot;
use super::shape_editor::Outcome;
use super::style;

/// Frets the diagram shows.
const FRETS: u8 = 5;
/// The most strings a diagram has.
const MAX_STRINGS: usize = 12;
/// The room for the list of shapes.
const LIST: egui::Vec2 = vec2(372.0, 318.0);
/// How the greyed out fields are had back.
const SWITCH_OFF: &str = "Switch off \u{201c}Name the chord from its notes\u{201d} to choose it";

/// The measures of a drawn diagram.
#[derive(Clone, Copy)]
struct Scale {
    /// Distance between two strings and two frets on screen.
    string_gap: f32,
    fret_gap: f32,
    /// The row above the grid for the open and not-played marks.
    marker_row: f32,
    /// Room left of the grid for the first fret's number.
    side: f32,
    dot: f32,
    marker: f32,
    line: f32,
    font: f32,
}

const LARGE: Scale = Scale {
    string_gap: 30.0,
    fret_gap: 34.0,
    marker_row: 26.0,
    side: 34.0,
    dot: 11.0,
    marker: 5.0,
    line: 1.6,
    font: 13.0,
};
const SMALL: Scale = Scale {
    string_gap: 9.0,
    fret_gap: 11.0,
    marker_row: 11.0,
    side: 20.0,
    dot: 3.4,
    marker: 2.4,
    line: 1.0,
    font: 9.5,
};

impl Scale {
    fn size(self, strings: usize) -> egui::Vec2 {
        vec2(
            strings.saturating_sub(1) as f32 * self.string_gap + 2.0 * self.side,
            self.marker_row + f32::from(FRETS) * self.fret_gap + 8.0,
        )
    }
}

/// The open chord diagram dialog.
#[derive(Debug, Clone)]
pub(super) struct ChordEditor {
    pos: Option<Pos2>,
    name: String,
    /// The name is found from the frets and follows them, instead of being given.
    naming: bool,
    /// The root chosen for the notes; `None` finds it.
    root: Option<u8>,
    /// Names are written in jazz symbols.
    jazz: bool,
    /// The fret at the top of the grid (0 and 1: the nut).
    base_fret: u8,
    /// One fret per string, from the lowest; -1 is x (not played), 0 an open string.
    frets: Vec<i8>,
    /// The frets are the beat's, or were set by hand: another chord does not replace them.
    own_frets: bool,
    /// The frets the window opened with.
    first_frets: Vec<i8>,
    /// The chord whose shapes are listed.
    chord: Option<ChordNotes>,
    filter: ShapeFilter,
    /// The chord and the filter `shapes` are for.
    listed: Option<(ChordNotes, ShapeFilter)>,
    shapes: Vec<Vec<i8>>,
    /// The open strings, the lowest first, and the last fret.
    open: Vec<Pitch>,
    last_fret: u8,
    /// Put the notes on the beat, too.
    write_notes: bool,
    /// The window was shown before: the name has had the keyboard.
    shown: bool,
    /// Why the notes there suggest no chord.
    why_not: Option<&'static str>,
}

/// The chord the left hand holds at the cursor's beat or, broken into single notes, in the
/// selected beats.
#[derive(Debug, Clone)]
pub(super) struct Held {
    /// The beat a diagram goes to: the cursor's, or the first selected one with notes.
    pub(super) at: BeatPosition,
    /// The frets of that beat alone, from the lowest string; -1 where it has no note.
    pub(super) beat: Vec<i8>,
    /// The frets of all the beats. Those of `beat` alone where they are no one shape: a
    /// string plays two different frets, or they are too far apart for a hand.
    pub(super) shape: Vec<i8>,
    /// The chord they make ("Am"), if they make one.
    pub(super) name: Option<String>,
    /// Why several notes suggest no chord.
    why_not: Option<&'static str>,
    /// Every note played: its beat, its string from the lowest (0) and its fret.
    places: Vec<(BeatPosition, usize, i8)>,
}

impl Held {
    /// Whether the notes are spread over several beats.
    fn several(&self) -> bool {
        self.places.iter().any(|(at, ..)| *at != self.at)
    }

    /// Whether any note is played on another fret than `shape` has on its string.
    fn differs(&self, shape: &[i8]) -> bool {
        self.places
            .iter()
            .any(|(_, string, fret)| shape.get(*string) != Some(fret))
    }

    /// What makes the notes those of `shape`: the beat's chord, or for notes one after the
    /// other the fret each one's string has in it.
    pub(super) fn changed_to(&self, shape: &[i8]) -> Vec<Command> {
        if !self.several() {
            return notes(self.at, &self.beat, shape);
        }
        let strings = self.beat.len();
        let moved = self.places.iter().filter_map(|(at, index, own)| {
            let fret = shape.get(*index).filter(|fret| *fret != own)?;
            let string = u8::try_from(strings.checked_sub(*index)?).ok()?;
            Some(Command::SetFret {
                at: *at,
                string: StringNumber::new(string).ok()?,
                fret: Fret::new(u8::try_from(*fret).ok()?).ok()?,
            })
        });
        moved.collect()
    }

    /// What `beats` hold on the cursor's staff.
    pub(super) fn of(song: &Song, cursor: Cursor, beats: &[BeatPosition]) -> Self {
        let track = song.track(cursor.track);
        let strings = track.map_or(6, |track| track.string_count()).max(1);
        // String 1 is the highest; a diagram starts at the lowest.
        let place = |note: &NoteView<'_>| {
            let string = strings.checked_sub(usize::from(note.string().ok()?.get()))?;
            Some((string, i8::try_from(note.fret().ok()?.get()).ok()?))
        };
        let mut played = beats
            .iter()
            .filter(|at| at.track == cursor.track && at.staff == cursor.staff)
            .filter_map(|at| Some((*at, song.beat(*at)?)))
            .filter(|(_, beat)| beat.notes().next().is_some())
            .peekable();
        let at = played.peek().map_or(cursor.position(), |(at, _)| *at);
        let mut beat = vec![-1; strings];
        let mut shape = beat.clone();
        let (mut own, mut all) = (Vec::new(), Vec::new());
        let mut one_shape = true;
        let mut places = Vec::new();
        for (position, view) in played {
            // A dead note sounds no pitch.
            for note in view.notes().filter(|note| note.kind() != NoteKind::Dead) {
                let first = position == at;
                if let Some(pitch) = track.and_then(|track| track.sounding_pitch(&note).ok()) {
                    all.push(pitch);
                    if first {
                        own.push(pitch);
                    }
                }
                let Some((string, fret)) = place(&note) else {
                    continue;
                };
                places.push((position, string, fret));
                if first && let Some(slot) = beat.get_mut(string) {
                    *slot = fret;
                }
                if let Some(slot) = shape.get_mut(string) {
                    // The same fret again is the same note of the chord.
                    one_shape &= *slot < 0 || *slot == fret;
                    *slot = fret;
                }
            }
        }
        let mut why_not = if !one_shape {
            Some("A string plays two different frets in the selection, so it is not one chord.")
        } else if !in_reach(&shape) {
            Some("The selected notes are too far apart for one hand.")
        } else {
            None
        };
        if why_not.is_some() {
            shape.clone_from(&beat);
            all = own;
        }
        let name = chord_name(&all);
        if name.is_none() && why_not.is_none() && all.len() > 1 {
            why_not = Some(
                "These notes make no chord with a common name. Choose its root, or type a name of your own.",
            );
        }
        Held {
            at,
            beat,
            shape,
            name,
            why_not,
            places,
        }
    }
}

/// Whether the diagram has room for the frets of `shape`.
fn in_reach(shape: &[i8]) -> bool {
    let fingers = || shape.iter().copied().filter(|fret| *fret > 0);
    let (low, high) = (fingers().min().unwrap_or(0), fingers().max().unwrap_or(0));
    high.saturating_sub(low) < i8::try_from(FRETS).unwrap_or(i8::MAX)
}

/// What a string sounds at a fret, if it is played.
fn sound((open, fret): (&Pitch, &i8)) -> Option<Pitch> {
    Pitch::new(open.get().checked_add(u8::try_from(*fret).ok()?)?).ok()
}

/// Where a click on the diagram lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    /// The mark above a string.
    Marker(usize),
    /// A fret on a string.
    Fret(usize, i8),
}

impl ChordEditor {
    /// A dialog on the cursor beat's diagram, or on what the hand holds there (or in the
    /// selected beats) and the chord it makes when there is none yet.
    pub(super) fn new(snapshot: &PaletteSnapshot) -> Self {
        let strings = snapshot.string_count.clamp(1, MAX_STRINGS);
        let mut frets = vec![-1; strings];
        let empty = snapshot.held.beat.iter().all(|fret| *fret < 0);
        let (name, base_fret) = match &snapshot.chord {
            Some(chord) => {
                for &(string, fret) in &chord.frets {
                    if let Some(slot) = frets.get_mut(usize::from(string)) {
                        *slot = fret;
                    }
                }
                (chord.name.clone(), chord.base_fret)
            }
            None => {
                for (slot, fret) in frets.iter_mut().zip(&snapshot.held.shape) {
                    *slot = *fret;
                }
                (String::new(), ChordDiagram::of_shape("", &frets).base_fret)
            }
        };
        let mut editor = ChordEditor {
            pos: None,
            // Notes are named as they are; a diagram keeps the name it has.
            naming: snapshot.chord.is_none() && !empty,
            root: None,
            jazz: false,
            name,
            base_fret,
            own_frets: frets.iter().any(|fret| *fret >= 0),
            first_frets: frets.clone(),
            frets,
            chord: None,
            filter: ShapeFilter::default(),
            listed: None,
            shapes: Vec::new(),
            open: snapshot.open_strings.clone(),
            last_fret: snapshot.last_fret,
            // As in Guitar Pro: notes the beat has stay.
            write_notes: empty,
            shown: false,
            why_not: snapshot.held.why_not.filter(|_| snapshot.chord.is_none()),
        };
        editor.read();
        editor
    }

    /// The fret for each string, from the lowest.
    pub(super) fn frets(&self) -> &[i8] {
        &self.frets
    }

    /// Whether the notes go on the beat with the diagram.
    pub(super) fn writes_notes(&self) -> bool {
        self.write_notes && !self.open.is_empty()
    }

    /// Reads the chord anew: from the frets while naming, from the name otherwise.
    fn read(&mut self) {
        if self.naming {
            self.name_notes();
        } else {
            self.chord = ChordNotes::parse(&self.name);
        }
        self.look_up();
    }

    /// What the strings sound.
    fn sounds(&self) -> Vec<Pitch> {
        let strings = self.open.iter().zip(&self.frets);
        strings.filter_map(sound).collect()
    }

    /// The notes played, the lowest first, each once.
    fn notes_played(&self) -> Vec<u8> {
        let mut sounds = self.sounds();
        sounds.sort_unstable_by_key(|pitch| pitch.get());
        let mut classes: Vec<u8> = Vec::new();
        for pitch in sounds {
            let class = pitch.get() % 12;
            if !classes.contains(&class) {
                classes.push(class);
            }
        }
        classes
    }

    /// Names the frets, on the root chosen, if any.
    fn name_notes(&mut self) {
        let sounds = self.sounds();
        let played = self.notes_played();
        let found = self
            .root
            .or_else(|| chord_symbol(&sounds).map(|chord| chord.root));
        let read = found.and_then(|root| Some((root, chord_on_root(&sounds, root)?.quality)));
        self.chord = read.map(|(root, quality)| {
            let above = |class: &u8| class.wrapping_add(12).wrapping_sub(root) % 12;
            let mut chord = match quality {
                Some(quality) => ChordNotes::from(ChordSymbol {
                    root,
                    quality,
                    bass: None,
                }),
                None => {
                    let notes: Vec<u8> = played.iter().map(above).collect();
                    ChordNotes::of_notes(root, &notes)
                }
            };
            if !played.contains(&root) {
                chord.set_part(0, ChordPart::Out);
            }
            // The lowest note is the bass.
            chord.bass = played.first().copied().filter(|bass| *bass != root);
            chord
        });
        self.name = self
            .chord
            .map(|chord| self.written(chord.name()))
            .unwrap_or_default();
    }

    /// `name` in the symbols chosen.
    fn written(&self, name: String) -> String {
        if self.jazz {
            jazz_chord_name(&name)
        } else {
            name
        }
    }

    /// A kind's `sign` in the symbols chosen.
    fn sign(&self, sign: &str) -> String {
        self.written(format!("C{sign}")).split_off(1)
    }

    /// Writes the name in the symbols chosen now. A name that is no chord stays.
    fn set_jazz(&mut self, jazz: bool) {
        self.jazz = jazz;
        if self.naming {
            self.read();
        } else if let Some(chord) = self.chord {
            self.name = self.written(chord.name());
        }
    }

    /// Switches naming from the notes on or off. On, it starts from the notes of the score, which may have
    /// changed since the diagram was made, unless the frets were changed here.
    fn set_naming(&mut self, naming: bool, held: &Held) {
        self.naming = naming;
        self.root = None;
        let several = held.shape.iter().filter(|fret| **fret >= 0).count() > 1;
        if naming && several && self.frets == self.first_frets {
            self.take(&held.shape);
            self.own_frets = true;
        }
        self.read();
    }

    /// Lists the shapes of the chord, and takes the easiest of a new chord unless the frets are
    /// the user's own.
    fn look_up(&mut self) {
        let Some(chord) = self.chord else {
            self.listed = None;
            self.shapes.clear();
            return;
        };
        if self
            .filter
            .top
            .is_some_and(|top| !chord.notes().contains(&top))
        {
            self.filter.top = None;
        }
        let wanted = Some((chord, self.filter));
        if self.listed == wanted {
            return;
        }
        let new = self.listed.is_none_or(|(listed, _)| listed != chord);
        self.listed = wanted;
        self.shapes = chord_shapes(&chord, &self.filter, &self.open, self.last_fret);
        if new
            && !self.own_frets
            && !self.naming
            && let Some(first) = self.shapes.first().cloned()
        {
            self.take(&first);
        }
    }

    /// Makes the note `note` semitones above the root the next thing it can be to the chord:
    /// played, played or not, left out.
    fn turn_note(&mut self, note: u8) {
        let Some(mut chord) = self.chord else {
            return;
        };
        chord.set_part(
            note,
            match chord.part(note) {
                ChordPart::Out => ChordPart::Must,
                ChordPart::Must => ChordPart::May,
                ChordPart::May => ChordPart::Out,
            },
        );
        self.set_chord(chord);
    }

    /// What each string's note is in the chord ("1", "b3"), if the chord is known.
    fn degrees(&self) -> Vec<Option<&'static str>> {
        let Some(chord) = self.chord else {
            return vec![None; self.frets.len()];
        };
        let notes = chord.notes();
        let strings = self.open.iter().zip(&self.frets);
        strings
            .map(|string| {
                let class = sound(string)?.get() % 12;
                let above = class.wrapping_add(12).wrapping_sub(chord.root) % 12;
                Some(chord_degree(above, &notes))
            })
            .collect()
    }

    fn take(&mut self, shape: &[i8]) {
        self.base_fret = ChordDiagram::of_shape("", shape).base_fret;
        self.frets = shape.to_vec();
        // The next chord chosen brings its own.
        self.own_frets = false;
    }

    /// Takes `chord`, chosen by its root, type, bass or notes, and names it. The diagram
    /// follows, also one that was there before: it stays where it has the chord already, goes
    /// to the shape next to it on the same root, and to the easiest one on another.
    fn set_chord(&mut self, chord: ChordNotes) {
        let same_root = self.chord.is_some_and(|now| now.root == chord.root);
        self.name = self.written(chord.name());
        self.naming = false;
        self.chord = Some(chord);
        let own_frets = std::mem::replace(&mut self.own_frets, true);
        self.look_up();
        self.own_frets = own_frets;
        if self.has_notes_of(&chord) {
            return;
        }
        let shape = if same_root {
            let shapes = self.shapes.iter();
            shapes.min_by_key(|shape| moves(&self.frets, shape))
        } else {
            self.shapes.first()
        };
        if let Some(shape) = shape.cloned() {
            self.take(&shape);
        }
    }

    /// Whether the frets play `chord`: all it must have, nothing it leaves out, on its bass.
    fn has_notes_of(&self, chord: &ChordNotes) -> bool {
        let played = self.notes_played();
        let has = |note: u8| played.contains(&(chord.root.wrapping_add(note) % 12));
        let bass = chord.bass;
        let extra = |note: u8| bass == Some(chord.root.wrapping_add(note) % 12);
        !played.is_empty()
            && bass.is_none_or(|bass| played.first() == Some(&bass))
            && (0..12).all(|note| match chord.part(note) {
                ChordPart::Must => has(note),
                ChordPart::May => true,
                ChordPart::Out => !has(note) || extra(note),
            })
    }

    /// The diagram as chosen.
    pub(super) fn diagram(&self) -> ChordDiagram {
        let mut diagram = ChordDiagram::new(self.name.trim());
        diagram.string_count = u8::try_from(self.frets.len()).unwrap_or(6).max(1);
        diagram.fret_count = FRETS;
        diagram.base_fret = self.base_fret;
        diagram.frets = self
            .frets
            .iter()
            .enumerate()
            .filter_map(|(string, &fret)| Some((u8::try_from(string).ok()?, fret)))
            .collect();
        if diagram.name.trim().is_empty() {
            diagram.name = "Chord".to_owned();
        }
        diagram
    }

    /// The first fret the grid shows.
    fn first_fret(&self) -> i8 {
        i8::try_from(self.base_fret.max(1)).unwrap_or(1)
    }

    /// What a click on `spot` does: a finger on a fret (a second click takes it off, leaving
    /// the string open); above a string, open and not played take turns.
    fn click(&mut self, spot: Spot) {
        match spot {
            Spot::Marker(string) => {
                if let Some(fret) = self.frets.get_mut(string) {
                    *fret = if *fret == 0 { -1 } else { 0 };
                }
            }
            Spot::Fret(string, value) => {
                if let Some(fret) = self.frets.get_mut(string) {
                    *fret = if *fret == value { 0 } else { value };
                }
            }
        }
        self.own_frets = true;
        // Without a name, the frets find one.
        self.naming |= self.name.trim().is_empty();
        if self.naming {
            self.read();
        }
    }

    /// Shows the window.
    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        snapshot: &PaletteSnapshot,
        jazz: &mut bool,
    ) -> Outcome {
        if !self.shown {
            self.jazz = *jazz;
            if self.naming {
                self.read();
            }
        } else if self.jazz != *jazz {
            self.set_jazz(*jazz);
        }
        let size = vec2(660.0, 616.0);
        let pos = *self
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        let mut outcome = Outcome::Open;
        egui::Window::new("Chord diagram")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, "Chord", &mut self.pos) {
                    outcome = Outcome::Cancel;
                }
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        self.body(ui, snapshot, jazz, &mut outcome);
                    });
            });
        outcome
    }

    fn body(
        &mut self,
        ui: &mut Ui,
        snapshot: &PaletteSnapshot,
        jazz: &mut bool,
        outcome: &mut Outcome,
    ) {
        ui.horizontal(|ui| self.chord_row(ui, outcome));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut naming = self.naming;
            let named = ui
                .add_enabled(
                    !self.open.is_empty(),
                    style::switch(&mut naming, "Name the chord from its notes"),
                )
                .on_hover_text(
                    "The name follows the notes. Choose another root to read them another way",
                );
            if named.clicked() {
                self.set_naming(naming, &snapshot.held);
            }
            ui.add_space(16.0);
            let symbols = ui
                .add(style::switch(jazz, "Jazz symbols"))
                .on_hover_text("C\u{394} for Cmaj7, C-7 for Cm7, C\u{f8} for Cm7b5");
            if symbols.clicked() {
                self.set_jazz(*jazz);
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| self.note_row(ui));
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LARGE.size(self.frets.len()).x.max(230.0));
                if let Some(spot) = self.diagram_ui(ui) {
                    self.click(spot);
                }
                self.first_fret_row(ui);
                ui.add_space(4.0);
                self.difference(ui, &snapshot.held);
                ui.label(
                    RichText::new(
                        "Click the grid to put a finger on a fret (again to take it off); \
                         click above a string to make it open (o) or not played (x).",
                    )
                    .weak()
                    .small(),
                );
            });
            ui.add_space(8.0);
            ui.vertical(|ui| self.shape_list(ui));
        });
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .button("Apply")
                .on_hover_text("Put this chord on the beat")
                .clicked()
            {
                *outcome = Outcome::Apply;
            }
            let played = self.frets.iter().any(|fret| *fret >= 0) && !self.open.is_empty();
            if ui
                .add_enabled(played, egui::Button::new("Listen"))
                .on_hover_text("Play the chord as it is here")
                .clicked()
            {
                *outcome = Outcome::Listen;
            }
            if ui
                .add_enabled(snapshot.chord.is_some(), egui::Button::new("Remove chord"))
                .on_hover_text("Take the diagram off the beat; its notes stay")
                .clicked()
            {
                *outcome = Outcome::Remove;
            }
            if ui.button("Cancel").clicked() {
                *outcome = Outcome::Cancel;
            }
            ui.add_space(8.0);
            let held = &snapshot.held;
            let (text, hint) = if held.beat.iter().all(|fret| *fret < 0) {
                (
                    "Write the notes into the tab",
                    "On: the empty beat gets the notes of the diagram. Off: only the diagram is \
                     put over it",
                )
            } else if held.several() {
                (
                    "Change the notes in the tab, too",
                    "On: every selected note moves to the fret the diagram has on its string. \
                     Off: the notes stay as they are",
                )
            } else {
                (
                    "Change the notes in the tab, too",
                    "On: the beat plays the notes of the diagram instead of its own. Off: its \
                     notes stay as they are",
                )
            };
            ui.add_enabled(
                !self.open.is_empty(),
                style::switch(&mut self.write_notes, text),
            )
            .on_hover_text(hint);
        });
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            *outcome = Outcome::Cancel;
        }
        if ui.input(|input| input.key_pressed(egui::Key::Enter) && input.modifiers.command) {
            *outcome = Outcome::Apply;
        }
    }

    /// The chord's name, and its root, type and bass to choose from.
    fn chord_row(&mut self, ui: &mut Ui, outcome: &mut Outcome) {
        let label = |ui: &Ui, response: &egui::Response, text: &str| {
            let text = text.to_owned();
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_label(text));
        };
        ui.label("Name");
        let response = ui.add(
            egui::TextEdit::singleline(&mut self.name)
                .hint_text("C, Am7, D/F#")
                .desired_width(110.0)
                .char_limit(64),
        );
        label(ui, &response, "Chord name");
        if !std::mem::replace(&mut self.shown, true) {
            response.request_focus();
        }
        if response.changed() {
            self.naming = false;
            self.read();
        }
        if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            *outcome = Outcome::Apply;
        }
        ui.add_space(8.0);
        let now = self.chord;
        let mut next = now.unwrap_or_else(|| {
            ChordNotes::from(ChordSymbol {
                root: 0,
                quality: 0,
                bass: None,
            })
        });
        let quality = now.and_then(|now| now.quality());
        let list = |id: &str, text: &str, width: f32| {
            egui::ComboBox::from_id_salt(id.to_owned())
                .selected_text(text.to_owned())
                .width(width)
                .height(320.0)
        };
        let shown = |text: &str| {
            if now.is_some() {
                text.to_owned()
            } else {
                "\u{2013}".to_owned()
            }
        };
        let mut chosen = false;
        ui.label("Root");
        let root = list("chord_root", &shown(note_name(next.root)), 48.0).show_ui(ui, |ui| {
            for root in 0..12 {
                let same = now.is_some_and(|now| now.root == root);
                if ui.selectable_label(same, note_name(root)).clicked() {
                    next.root = root;
                    self.root = Some(root);
                    next.bass = next.bass.filter(|bass| *bass != root);
                    chosen = true;
                }
            }
        });
        label(ui, &root.response, "Root");
        ui.label("Type");
        let kind = quality.and_then(|quality| CHORD_QUALITIES.get(quality));
        let kind = kind.map_or("\u{2013}", |kind| kind.label);
        let kind = ui
            .add_enabled_ui(!self.naming, |ui| {
                list("chord_type", kind, 170.0).show_ui(ui, |ui| {
                    for (index, kind) in CHORD_QUALITIES.iter().enumerate() {
                        let same = quality == Some(index);
                        let text = match kind.sign() {
                            "" => kind.label.to_owned(),
                            sign => format!("{} ({})", kind.label, self.sign(sign)),
                        };
                        if ui.selectable_label(same, text).clicked() {
                            next = ChordNotes::from(ChordSymbol {
                                root: next.root,
                                quality: index,
                                bass: next.bass,
                            });
                            chosen = true;
                        }
                    }
                })
            })
            .inner;
        label(ui, &kind.response, "Chord type");
        kind.response
            .on_hover_text("What kind of chord it is")
            .on_disabled_hover_text(format!(
                "The notes say what kind of chord it is. {SWITCH_OFF}"
            ));
        ui.label("Bass");
        let bass = shown(next.bass.map_or("Root", note_name));
        let bass = ui
            .add_enabled_ui(!self.naming, |ui| {
                list("chord_bass", &bass, 56.0).show_ui(ui, |ui| {
                    let others = (0..12).filter(|bass| *bass != next.root).map(Some);
                    for bass in std::iter::once(None).chain(others) {
                        let same = now.is_some_and(|now| now.bass == bass);
                        let text = bass.map_or("Root", note_name);
                        if ui.selectable_label(same, text).clicked() {
                            next.bass = bass;
                            chosen = true;
                        }
                    }
                })
            })
            .inner;
        label(ui, &bass.response, "Bass note");
        bass.response
            .on_hover_text("The lowest note of the chord")
            .on_disabled_hover_text(format!("The lowest note played is the bass. {SWITCH_OFF}"));
        if chosen && self.naming {
            self.read();
        } else if chosen {
            self.set_chord(next);
        }
    }

    /// The twelve notes above the root: which of them the chord has.
    fn note_row(&mut self, ui: &mut Ui) {
        ui.label("Notes");
        ui.spacing_mut().item_spacing.x = 4.0;
        let tokens = style::tokens(ui);
        let mut turned = None;
        for note in 0..12 {
            let part = self.chord.map_or(ChordPart::Out, |chord| chord.part(note));
            let mut notes = self.chord.map(|chord| chord.notes()).unwrap_or_default();
            notes.push(note);
            let name = chord_degree(note, &notes);
            let (fill, stroke, color) = match part {
                ChordPart::Must => (tokens.accent, tokens.accent, tokens.on_accent),
                ChordPart::May => (Color32::TRANSPARENT, tokens.accent, tokens.text),
                ChordPart::Out => (tokens.control, tokens.control, tokens.text_weak),
            };
            let button = egui::Button::new(RichText::new(name).color(color))
                .fill(fill)
                .stroke(Stroke::new(1.0, stroke))
                .min_size(vec2(42.0, 24.0));
            let response = ui.add_enabled(self.chord.is_some() && !self.naming, button);
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label(format!("Note {name}"));
            });
            let now = match part {
                ChordPart::Must => "is played. Click: it may be missing",
                ChordPart::May => "may be missing. Click: leave it out",
                ChordPart::Out => "is not played. Click: add it",
            };
            let why = if self.naming {
                format!("The frets say which notes are played. {SWITCH_OFF}")
            } else {
                "Type a chord or choose its root first".to_owned()
            };
            if response
                .on_hover_text(format!("{name} {now}"))
                .on_disabled_hover_text(why)
                .clicked()
            {
                turned = Some(note);
            }
        }
        if let Some(note) = turned {
            self.turn_note(note);
        }
    }

    /// Says that the tab plays something else than the diagram shows, and takes it over.
    fn difference(&mut self, ui: &mut Ui, held: &Held) {
        if self.write_notes || held.places.len() < 2 || !held.differs(&self.frets) {
            return;
        }
        let warn = style::tokens(ui).solo;
        ui.label(
            RichText::new(format!("The tab plays {} here.", text(&held.shape)))
                .color(warn)
                .small(),
        );
        if ui
            .small_button("Take the notes of the tab")
            .on_hover_text("The diagram shows what is played, and is named after it")
            .clicked()
        {
            self.take(&held.shape);
            self.own_frets = true;
            self.naming = true;
            self.root = None;
            self.read();
        }
        ui.add_space(4.0);
    }

    /// Which shapes are listed.
    fn filter_row(&mut self, ui: &mut Ui) {
        let mut filter = self.filter;
        ui.spacing_mut().item_spacing.x = 6.0;
        let list = |id: &str, text: String, width: f32| {
            egui::ComboBox::from_id_salt(id.to_owned())
                .selected_text(text)
                .width(width)
                .height(320.0)
        };
        let label = |ui: &Ui, response: &egui::Response, text: &'static str| {
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_label(text));
        };
        let (shown, _) = voicing_text(filter.voicing);
        let voicings = list("chord_voicing", shown.to_owned(), 92.0).show_ui(ui, |ui| {
            for voicing in [
                Voicing::All,
                Voicing::Rootless,
                Voicing::Shell,
                Voicing::Drop2,
                Voicing::Drop3,
            ] {
                let (name, hint) = voicing_text(voicing);
                ui.selectable_value(&mut filter.voicing, voicing, name)
                    .on_hover_text(hint);
            }
        });
        label(ui, &voicings.response, "Voicing");
        let from = |string: Option<usize>| match string {
            Some(string) => format!("From string {string}"),
            None => "Any strings".to_owned(),
        };
        let strings = list("chord_from", from(filter.from_string), 100.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut filter.from_string, None, from(None));
            for string in (2..=self.frets.len()).rev() {
                ui.selectable_value(&mut filter.from_string, Some(string), from(Some(string)));
            }
        });
        label(ui, &strings.response, "Lowest string");
        let notes = self.chord.map(|chord| chord.notes()).unwrap_or_default();
        let top = |note: Option<u8>| match note {
            Some(note) => format!("{} on top", chord_degree(note, &notes)),
            None => "Any top".to_owned(),
        };
        let tops = list("chord_top", top(filter.top), 76.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut filter.top, None, top(None));
            for &note in &notes {
                ui.selectable_value(&mut filter.top, Some(note), top(Some(note)));
            }
        });
        label(ui, &tops.response, "Highest note");
        if filter != self.filter {
            self.filter = filter;
            self.look_up();
        }
    }

    fn first_fret_row(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("First fret");
            let mut first = self.base_fret.max(1);
            let response = ui.add(egui::DragValue::new(&mut first).range(1..=24));
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label("First fret");
            });
            if response.changed() {
                self.base_fret = if first <= 1 { 0 } else { first };
            }
            response.on_hover_text("The fret at the top of the diagram; 1 shows the nut");
        });
    }

    /// The shapes of the chord, to click one.
    fn shape_list(&mut self, ui: &mut Ui) {
        let title = match (self.chord, self.shapes.len()) {
            (None, _) => "Shapes".to_owned(),
            (Some(chord), 1) => format!("1 shape for {}", self.written(chord.name())),
            (Some(chord), count) => {
                format!("{count} shapes for {}", self.written(chord.name()))
            }
        };
        ui.horizontal(|ui| {
            ui.label(title);
            let named = self.chord.is_some_and(|chord| chord.bass.is_some());
            let mut inversions = self.filter.inversions;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled(!named, egui::Checkbox::new(&mut inversions, "Inversions"))
                    .on_hover_text("Shapes with another note than the root as the lowest, too")
                    .on_disabled_hover_text("The chord names its bass");
            });
            if inversions != self.filter.inversions {
                self.filter.inversions = inversions;
                self.look_up();
            }
        });
        ui.horizontal(|ui| self.filter_row(ui));
        ui.add_space(4.0);
        let mut chosen = None;
        egui::ScrollArea::vertical()
            .id_salt("chord_shapes")
            .auto_shrink([false, false])
            .max_width(LIST.x)
            .max_height(LIST.y)
            .show(ui, |ui| {
                ui.set_width(LIST.x - 12.0);
                if self.shapes.is_empty() {
                    let text = if self.open.is_empty() {
                        "This track has no strings to play a chord on."
                    } else if self.chord.is_some() {
                        if self.filter == ShapeFilter::default() {
                            "No hand can play this chord on the track\u{2019}s tuning."
                        } else {
                            "No shape of this chord is like that. A shell needs a seventh or a \
                             sixth, a dropped voicing four different notes."
                        }
                    } else {
                        let why_not = self.why_not.filter(|_| self.name.is_empty());
                        why_not.unwrap_or(
                            "Type a chord or choose its root and type to see how it can be played.",
                        )
                    };
                    ui.label(RichText::new(text).weak());
                    return;
                }
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                ui.horizontal_wrapped(|ui| {
                    for shape in &self.shapes {
                        if tile(ui, shape, *shape == self.frets).clicked() {
                            chosen = Some(shape.clone());
                        }
                    }
                });
            });
        if let Some(shape) = chosen {
            self.take(&shape);
        }
    }

    /// The diagram, drawn as the score draws it; returns where it was clicked.
    fn diagram_ui(&self, ui: &mut Ui) -> Option<Spot> {
        let strings = self.frets.len().max(1);
        let (rect, response) = ui.allocate_exact_size(LARGE.size(strings), Sense::click());
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label("Chord diagram grid");
        });
        let tokens = style::tokens(ui);
        let ink = tokens.text;
        let painter = ui.painter();
        let degrees = self.degrees();
        let under = painter.add(egui::Shape::Noop);
        draw(
            painter,
            rect.min,
            LARGE,
            (&self.frets, &degrees),
            self.base_fret,
            tokens,
        );
        let left = rect.left() + LARGE.side;
        let grid_top = rect.top() + LARGE.marker_row;
        let marker_y = rect.top() + LARGE.marker_row / 2.0 - 2.0;
        let first = self.first_fret();
        let string_x = |string: usize| left + string as f32 * LARGE.string_gap;
        // Where a click would go: a faint finger, or a highlighted mark.
        let spot_at = |pos: Pos2| -> Option<Spot> {
            let string = ((pos.x - left) / LARGE.string_gap).round();
            if string < 0.0 || string >= strings as f32 {
                return None;
            }
            let string = string as usize;
            if (pos.x - string_x(string)).abs() > LARGE.string_gap / 2.0 {
                return None;
            }
            if pos.y < grid_top {
                return Some(Spot::Marker(string));
            }
            let row = ((pos.y - grid_top) / LARGE.fret_gap).floor();
            if row < 0.0 || row >= f32::from(FRETS) {
                return None;
            }
            Some(Spot::Fret(
                string,
                first.saturating_add(i8::try_from(row as i32).unwrap_or(0)),
            ))
        };
        if let Some(pos) = response.hover_pos()
            && let Some(spot) = spot_at(pos)
        {
            let faint = Color32::from_white_alpha(0).lerp_to_gamma(ink, 0.3);
            match spot {
                Spot::Fret(string, fret) if self.frets.get(string) != Some(&fret) => {
                    let row = fret.saturating_sub(first);
                    let y = grid_top + (f32::from(row) + 0.5) * LARGE.fret_gap;
                    painter.circle_filled(egui::pos2(string_x(string), y), LARGE.dot, faint);
                }
                Spot::Marker(string) => {
                    let center = egui::pos2(string_x(string), marker_y);
                    let glow = egui::Shape::circle_filled(center, LARGE.dot, tokens.control_hover);
                    painter.set(under, glow);
                }
                Spot::Fret(..) => {}
            }
        }
        response
            .clicked()
            .then(|| response.interact_pointer_pos())
            .flatten()
            .and_then(spot_at)
    }
}

/// How far the hand goes from one shape to another: the frets each finger moves, and a few for
/// a string that is played in one of them only.
fn moves(from: &[i8], to: &[i8]) -> u32 {
    let strings = from.iter().zip(to);
    strings
        .map(|(from, to)| {
            if (*from < 0) == (*to < 0) {
                u32::from(from.abs_diff(*to))
            } else {
                3
            }
        })
        .sum()
}

/// A voicing's name and what it is.
fn voicing_text(voicing: Voicing) -> (&'static str, &'static str) {
    match voicing {
        Voicing::All => (
            "All voicings",
            "Every shape a hand can play, the easiest first",
        ),
        Voicing::Rootless => (
            "Rootless",
            "Three or four different notes without the root, which the bass plays",
        ),
        Voicing::Shell => ("Shell", "Root, third and seventh (or sixth) alone"),
        Voicing::Drop2 => (
            "Drop 2",
            "Four notes close together, the second from the top an octave lower",
        ),
        Voicing::Drop3 => (
            "Drop 3",
            "Four notes close together, the third from the top an octave lower",
        ),
    }
}

/// Whether the diagram over the beat `at` shows other notes than are played there: a chord
/// with another fret, or the first note of an arpeggio that keeps to the diagram otherwise. A
/// melody under a chord is no mistake.
pub(super) fn diagram_differs(song: &Song, at: BeatPosition) -> bool {
    let Some(diagram) = song.beat(at).and_then(|beat| beat.chord_diagram()) else {
        return false;
    };
    let strings = usize::from(diagram.string_count);
    // Whether each note of a beat is on the diagram.
    let on_diagram = |beat: &gscore_model::BeatView<'_>| -> Vec<bool> {
        let notes = beat.notes().filter(|note| note.kind() != NoteKind::Dead);
        notes
            .filter_map(|note| {
                let string = strings.checked_sub(usize::from(note.string().ok()?.get()))?;
                let fret = i8::try_from(note.fret().ok()?.get()).ok()?;
                let mut own = diagram.frets.iter();
                Some(own.any(|(number, own)| usize::from(*number) == string && *own == fret))
            })
            .collect()
    };
    let Some(voice) = song
        .measure_at(at)
        .and_then(|measure| measure.voice(at.voice))
    else {
        return false;
    };
    let mut beats = voice.beats().skip(at.beat.get());
    let own = beats
        .next()
        .map(|beat| on_diagram(&beat))
        .unwrap_or_default();
    match own.as_slice() {
        [] | [true] => false,
        [false] => {
            let rest: Vec<bool> = beats
                .take_while(|beat| beat.chord_diagram().is_none())
                .flat_map(|beat| on_diagram(&beat))
                .collect();
            let kept = rest.iter().filter(|on| **on).count();
            // An arpeggio of this shape: nearly all that follows is on it.
            kept >= 2 && kept.saturating_mul(4) >= rest.len().saturating_mul(3)
        }
        notes => notes.contains(&false),
    }
}

/// One shape of the list.
fn tile(ui: &mut Ui, shape: &[i8], chosen: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(SMALL.size(shape.len()), Sense::click());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::accesskit::Role::Button);
        node.set_label(format!("Shape {}", text(shape)));
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let tokens = style::tokens(ui);
    let visuals = ui.visuals();
    if chosen {
        let stroke = Stroke::new(1.5, visuals.selection.stroke.color);
        let fill = visuals.selection.bg_fill.gamma_multiply(0.5);
        ui.painter()
            .rect(rect, 4.0, fill, stroke, egui::StrokeKind::Inside);
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4.0, tokens.control_hover);
    }
    let base = ChordDiagram::of_shape("", shape).base_fret;
    draw(
        ui.painter(),
        rect.min + vec2(0.0, 2.0),
        SMALL,
        (shape, &[]),
        base,
        tokens,
    );
    response.on_hover_text(text(shape))
}

/// Draws `frets` as a diagram that starts at `base_fret`, as the score draws it. A string
/// with a degree has it written in its dot; the root is in the accent color.
fn draw(
    painter: &egui::Painter,
    at: Pos2,
    scale: Scale,
    (frets, degrees): (&[i8], &[Option<&'static str>]),
    base_fret: u8,
    tokens: &style::Tokens,
) {
    let ink = tokens.text;
    let degree = |string: usize| degrees.get(string).copied().flatten();
    let write = |center: Pos2, degree: &str, color: Color32| {
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            degree,
            egui::FontId::proportional(scale.font - 2.0),
            color,
        );
    };
    let width = frets.len().saturating_sub(1) as f32 * scale.string_gap;
    let left = at.x + scale.side;
    let top = at.y + scale.marker_row;
    let bottom = top + f32::from(FRETS) * scale.fret_gap;
    let string_x = |string: usize| left + string as f32 * scale.string_gap;
    let thin = Stroke::new(1.0, ink);
    for string in 0..frets.len() {
        let x = string_x(string);
        painter.line_segment([egui::pos2(x, top), egui::pos2(x, bottom)], thin);
    }
    let at_nut = base_fret <= 1;
    for fret in 0..=FRETS {
        let y = top + f32::from(fret) * scale.fret_gap;
        let stroke = if fret == 0 && at_nut {
            Stroke::new(2.5 * scale.line, ink)
        } else {
            thin
        };
        painter.line_segment([egui::pos2(left, y), egui::pos2(left + width, y)], stroke);
    }
    if !at_nut {
        painter.text(
            egui::pos2(left - scale.dot - 2.5, top + scale.fret_gap / 2.0),
            egui::Align2::RIGHT_CENTER,
            base_fret.to_string(),
            egui::FontId::proportional(scale.font),
            ink,
        );
    }
    let first = i8::try_from(base_fret.max(1)).unwrap_or(1);
    let marker_y = at.y + scale.marker_row / 2.0 - scale.line;
    let stroke = Stroke::new(scale.line, ink);
    // One finger over several strings is one bar, as thick as the dots, which round its ends.
    if let Some((from, to, fret)) = chord_barre(frets) {
        let row = fret.saturating_sub(first);
        if (0..i8::try_from(FRETS).unwrap_or(5)).contains(&row) {
            let y = top + (f32::from(row) + 0.5) * scale.fret_gap;
            let ends = [egui::pos2(string_x(from), y), egui::pos2(string_x(to), y)];
            painter.line_segment(ends, Stroke::new(2.0 * scale.dot, ink));
        }
    }
    for (string, &fret) in frets.iter().enumerate() {
        let center = egui::pos2(string_x(string), marker_y);
        if fret < 0 {
            let half = scale.marker;
            for across in [vec2(half, half), vec2(half, -half)] {
                painter.line_segment([center - across, center + across], stroke);
            }
        } else if fret == 0 {
            match degree(string) {
                Some(degree) => {
                    let color = if degree == "1" { tokens.accent } else { ink };
                    painter.circle_stroke(center, scale.dot - 1.0, Stroke::new(scale.line, color));
                    write(center, degree, ink);
                }
                None => {
                    painter.circle_stroke(center, scale.marker * 1.1, stroke);
                }
            }
        } else {
            let row = fret.saturating_sub(first);
            if (0..i8::try_from(FRETS).unwrap_or(5)).contains(&row) {
                let y = top + (f32::from(row) + 0.5) * scale.fret_gap;
                let center = egui::pos2(center.x, y);
                match degree(string) {
                    Some("1") => {
                        painter.circle_filled(center, scale.dot, tokens.accent);
                        write(center, "1", tokens.on_accent);
                    }
                    Some(degree) => {
                        painter.circle_filled(center, scale.dot, ink);
                        write(center, degree, tokens.panel);
                    }
                    None => {
                        painter.circle_filled(center, scale.dot, ink);
                    }
                }
            }
        }
    }
}

/// A shape as guitarists write it, from the lowest string: "x02010", "10-12-12-11-10-10".
pub(super) fn text(shape: &[i8]) -> String {
    let frets = shape.iter().map(|fret| match fret {
        ..0 => "x".to_owned(),
        fret => fret.to_string(),
    });
    let apart = if shape.iter().any(|fret| *fret > 9) {
        "-"
    } else {
        ""
    };
    frets.collect::<Vec<_>>().join(apart)
}

/// Gives the beat at `at`, which is played as `before`, the notes of `shape` (both from the
/// lowest string).
pub(super) fn notes(at: BeatPosition, before: &[i8], shape: &[i8]) -> Vec<Command> {
    let strings = (1..=shape.len()).rev().zip(shape);
    let frets = strings.enumerate().filter_map(|(index, (string, fret))| {
        let string = StringNumber::new(u8::try_from(string).ok()?).ok()?;
        match u8::try_from(*fret) {
            Ok(fret) => Some(Command::SetFret {
                at,
                string,
                fret: Fret::new(fret).ok()?,
            }),
            Err(_) => {
                let there = before.get(index).is_some_and(|fret| *fret >= 0);
                there.then_some(Command::ClearNote { at, string })
            }
        }
    });
    // A beat never runs out of notes on the way: those that stay or come are set first.
    let (mut set, clear): (Vec<_>, Vec<_>) =
        frets.partition(|command| matches!(command, Command::SetFret { .. }));
    set.extend(clear);
    set
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn editor(beat: &[i8], name: Option<&str>, current: Option<ChordDiagram>) -> ChordEditor {
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_7], 1).unwrap();
        let cursor = Cursor::start(gscore_model::TrackIndex::new(0));
        let mut snapshot = PaletteSnapshot::of(&song, cursor, None);
        let open = [35, 40, 45, 50, 55, 59, 64].map(|pitch| Pitch::new(pitch).unwrap());
        snapshot.string_count = beat.len();
        snapshot.open_strings = open[7 - beat.len().min(7)..].to_vec();
        snapshot.held.beat = beat.to_vec();
        snapshot.held.shape = beat.to_vec();
        snapshot.held.name = name.map(str::to_owned);
        snapshot.chord = current;
        ChordEditor::new(&snapshot)
    }

    #[test]
    fn a_name_brings_its_easiest_shape() {
        let mut editor = editor(&[-1; 6], None, None);
        assert!(editor.shapes.is_empty() && editor.writes_notes());
        editor.name = "  Am  ".to_owned();
        editor.read();
        let diagram = editor.diagram();
        assert_eq!(diagram.name, "Am");
        assert_eq!(
            diagram.frets,
            [(0, -1), (1, 0), (2, 2), (3, 2), (4, 1), (5, 0)]
        );
        assert_eq!(diagram.string_count, 6);
        // Another chord brings another, also after a shape was chosen from the list.
        let barre = editor.shapes.iter().find(|shape| text(shape) == "577555");
        editor.take(&barre.unwrap().clone());
        assert_eq!(editor.diagram().base_fret, 5);
        editor.set_chord(ChordNotes::parse("D/A").unwrap());
        assert_eq!(editor.name, "D/A");
        assert_eq!(text(editor.frets()), "x00232");
        // No chord: the frets stay, the list is empty.
        editor.name = "Riff".to_owned();
        editor.read();
        assert!(editor.shapes.is_empty());
        assert_eq!(text(editor.frets()), "x00232");
    }

    #[test]
    fn the_diagram_has_the_tracks_strings_and_starts_from_the_beat() {
        // A seven-string track whose beat holds a shape high on the neck.
        let shape = [-1, 8, 10, 10, 9, 8, 8];
        let mut high = editor(&shape, Some("C"), None);
        assert_eq!(high.frets, shape);
        assert_eq!(high.base_fret, 8, "the grid starts at the shape");
        assert_eq!(high.name, "C", "named from the beat's notes");
        assert!(!high.writes_notes(), "the beat keeps its notes");
        assert!(!high.shapes.is_empty());
        high.name = "D".to_owned();
        high.naming = false;
        high.read();
        assert_eq!(
            high.frets, shape,
            "a name typed leaves the beat's own frets"
        );
        // An existing six-string diagram on a seven-string track gets the seventh string.
        let six = ChordDiagram::of_shape("E", &[0, 2, 2, 1, 0, 0]);
        let seven = editor(&[-1; 7], None, Some(six));
        assert_eq!(seven.frets, [0, 2, 2, 1, 0, 0, -1]);
        assert_eq!(seven.base_fret, 0);
    }

    /// The chord window on a selection of single notes, each (string, fret).
    fn broken(notes: &[(u8, u8)]) -> (PaletteSnapshot, ChordEditor) {
        use gscore_model::testing::{TestNote, song_with_notes};
        let notes: Vec<_> = notes
            .iter()
            .map(|(string, fret)| [TestNote::new(*string, *fret)])
            .collect();
        let beats: Vec<_> = notes.iter().map(|note| (8_u16, note.as_slice())).collect();
        let song = song_with_notes(&beats).unwrap();
        let first = Cursor::start(gscore_model::TrackIndex::new(0));
        let mut last = first;
        last.beat = gscore_model::BeatIndex::new(notes.len() - 1);
        let selection = gscore_edit::Selection::Beats {
            track: first.track,
            staff: first.staff,
            voice: first.voice,
            anchor: gscore_edit::BeatSpot::of(first),
            focus: gscore_edit::BeatSpot::of(last),
        };
        // The cursor is at the end of what was selected.
        let snapshot = PaletteSnapshot::of(&song, last, Some(selection));
        assert_eq!(snapshot.held.at, first.position());
        let editor = ChordEditor::new(&snapshot);
        (snapshot, editor)
    }

    #[test]
    fn a_broken_chord_is_put_together() {
        let am = [(5, 0), (4, 2), (3, 2), (2, 1), (1, 0), (2, 1), (3, 2)];
        let (_, editor) = broken(&am);
        assert_eq!(
            (editor.name.as_str(), &*text(editor.frets())),
            ("Am", "x02210")
        );
        assert!(!editor.writes_notes(), "the arpeggio stays as it is");
        // Two frets on one string are no one shape: nothing is suggested.
        let melody = [(5, 3), (4, 2), (3, 0), (2, 1), (2, 3), (2, 1), (3, 0)];
        let (_, editor) = broken(&melody);
        assert_eq!(
            (editor.name.as_str(), &*text(editor.frets())),
            ("", "x3xxxx")
        );
        assert!(editor.why_not.unwrap().contains("two different frets"));
        // Three open-position notes make a chord without its fifth.
        let (_, editor) = broken(&[(1, 1), (2, 0), (3, 0), (2, 0)]);
        assert_eq!(
            (editor.name.as_str(), &*text(editor.frets())),
            ("G7", "xxx001")
        );
        assert_eq!(editor.why_not, None);
        // Nor are frets no hand reaches.
        let (_, editor) = broken(&[(5, 12), (4, 2), (3, 2)]);
        assert_eq!(editor.name, "");
    }

    #[test]
    fn the_notes_are_read_on_another_root_and_bass() {
        // x02010: A, E, G, C, E.
        let mut editor = editor(&[-1, 0, 2, 0, 1, 0], None, None);
        assert!(editor.naming);
        assert_eq!(editor.name, "Am7");
        let degrees = |editor: &ChordEditor| {
            let shown = editor.degrees().into_iter();
            shown
                .map(|degree| degree.unwrap_or("x"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(degrees(&editor), "x 1 5 b7 b3 5");
        editor.root = Some(0);
        editor.read();
        assert_eq!(editor.name, "C6/A");
        assert_eq!(degrees(&editor), "x 6 3 5 1 3");
        // The bass is the lowest note.
        assert_eq!(editor.notes_played(), [9, 4, 7, 0]);
        editor.click(Spot::Marker(1));
        assert_eq!(editor.name, "C/E");
        editor.click(Spot::Marker(1));
        editor.click(Spot::Fret(3, 2));
        assert_eq!(editor.name, "C6/A");
        // A chord without a common name has one on the root chosen.
        assert_eq!(text(editor.frets()), "x02210");
        editor.root = Some(10);
        editor.read();
        assert!(editor.name.starts_with("Bb"), "{}", editor.name);
        assert!(editor.degrees()[1].is_some());
        assert_eq!(
            text(editor.frets()),
            "x02210",
            "naming never moves the frets"
        );
    }

    #[test]
    fn names_are_written_in_jazz_symbols() {
        let mut editor = editor(&[-1, 3, 2, 0, 0, 0], None, None);
        assert_eq!(editor.name, "Cmaj7");
        editor.set_jazz(true);
        assert_eq!(editor.name, "C\u{394}");
        editor.root = Some(9);
        editor.read();
        assert_eq!(editor.name, "A-9/C");
        // A name given is written anew, too, and still brings its shapes.
        editor.set_chord(ChordNotes::parse("Bm7b5").unwrap());
        assert_eq!(editor.name, "B\u{f8}");
        assert!(!editor.shapes.is_empty());
        editor.set_jazz(false);
        assert_eq!(editor.name, "Bm7b5");
        editor.name = "Em riff".to_owned();
        editor.read();
        editor.set_jazz(true);
        assert_eq!(editor.name, "Em riff");
    }

    #[test]
    fn naming_starts_from_the_notes_as_they_are_now() {
        // The diagram says Am, the beat was changed to C since.
        let old = ChordDiagram::of_shape("Am", &[-1, 0, 2, 2, 1, 0]);
        let shape = [-1, 3, 2, 0, 1, 0];
        let mut window = editor(&shape, None, Some(old.clone()));
        assert!(!window.naming);
        assert_eq!(
            (window.name.as_str(), &*text(window.frets())),
            ("Am", "x02210")
        );
        let mut held = Held {
            at: Cursor::start(gscore_model::TrackIndex::new(0)).position(),
            beat: shape.to_vec(),
            shape: shape.to_vec(),
            name: None,
            why_not: None,
            places: Vec::new(),
        };
        window.set_naming(true, &held);
        assert_eq!(
            (window.name.as_str(), &*text(window.frets())),
            ("C", "x32010")
        );
        // Off again, the name stays and can be changed.
        window.set_naming(false, &held);
        assert_eq!(window.name, "C");
        // One note of an arpeggio is not what the diagram is about.
        held.shape = vec![-1, 0, -1, -1, -1, -1];
        let mut window = editor(&held.shape, None, Some(old));
        window.set_naming(true, &held);
        assert_eq!(
            (window.name.as_str(), &*text(window.frets())),
            ("Am", "x02210")
        );
    }

    #[test]
    fn a_chord_is_changed_note_by_note() {
        let mut editor = editor(&[-1; 6], None, None);
        editor.turn_note(1);
        assert_eq!(editor.name, "", "there is no chord to change yet");
        editor.name = "G7".to_owned();
        editor.read();
        editor.turn_note(1);
        editor.turn_note(8);
        assert_eq!(editor.name, "G7(b9,b13)");
        let notes: Vec<_> = editor.degrees().into_iter().flatten().collect();
        assert!(notes.contains(&"b9") && notes.contains(&"b13"), "{notes:?}");
        // Played, maybe, left out.
        editor.turn_note(0);
        editor.turn_note(0);
        assert_eq!(editor.name, "G7(b9,b13)");
        assert!(!editor.degrees().contains(&Some("1")));
        // The filter lets go of a note the chord has no more.
        editor.filter.top = Some(1);
        editor.look_up();
        assert!(!editor.shapes.is_empty());
        editor.name = "G7".to_owned();
        editor.read();
        assert_eq!(editor.filter.top, None);
        editor.name = "G7alt".to_owned();
        editor.read();
        assert!(!editor.shapes.is_empty());
    }

    #[test]
    fn a_diagram_from_the_score_follows_the_chord_chosen() {
        let there = || Some(ChordDiagram::of_shape("Am7", &[5, 7, 5, 5, 5, 5]));
        let mut editor = editor(&[-1; 6], None, there());
        // The ninth is found close to where the hand is.
        editor.turn_note(2);
        assert_eq!(editor.name, "Am9");
        let near = editor.frets().to_vec();
        assert_ne!(near, [5, 7, 5, 5, 5, 5]);
        assert!(
            near.iter().all(|fret| *fret < 0 || (3..=8).contains(fret)),
            "{near:?}"
        );
        assert!(editor.degrees().contains(&Some("9")), "{near:?}");
        // It may be missing: the shape is right as it is. Left out, it goes.
        editor.turn_note(2);
        assert_eq!(editor.frets(), near);
        editor.turn_note(2);
        assert!(!editor.degrees().contains(&Some("9")));
        // Another root starts from the easiest shape.
        editor.set_chord(ChordNotes::parse("C").unwrap());
        assert_eq!(text(editor.frets()), "x32010");
    }

    #[test]
    fn the_notes_of_an_arpeggio_move_to_the_diagram() {
        let (snapshot, _) = broken(&[(5, 0), (4, 2), (3, 2), (2, 1), (3, 2)]);
        let moved = snapshot.held.changed_to(&[-1, 3, 2, 0, 1, 0]);
        let moved: Vec<_> = moved
            .iter()
            .map(|command| match command {
                Command::SetFret { at, string, fret } => (at.beat.get(), string.get(), fret.get()),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(moved, [(0, 5, 3), (2, 3, 0), (4, 3, 0)]);
        assert!(snapshot.held.changed_to(&[-1, 0, 2, 2, 1, 0]).is_empty());
    }

    #[test]
    fn a_diagram_that_says_something_else_is_found() {
        use gscore_model::testing::{TestNote, song_with_notes};
        let differs = |beats: &[&[(u8, u8)]]| {
            let beats: Vec<Vec<TestNote<'_>>> = beats
                .iter()
                .map(|notes| notes.iter().map(|(s, f)| TestNote::new(*s, *f)).collect())
                .collect();
            let beats: Vec<_> = beats
                .iter()
                .map(|notes| (8_u16, notes.as_slice()))
                .collect();
            let mut song = song_with_notes(&beats).unwrap();
            let at = Cursor::start(gscore_model::TrackIndex::new(0)).position();
            assert!(!diagram_differs(&song, at), "no diagram");
            let diagram = Some(ChordDiagram::of_shape("C", &[-1, 3, 2, 0, 1, 0]));
            let _ = Command::SetChordDiagram { at, diagram }
                .apply(&mut song)
                .unwrap();
            diagram_differs(&song, at)
        };
        // Strummed whole or in part, and with another bass.
        assert!(!differs(&[&[(5, 3), (4, 2), (3, 0), (2, 1), (1, 0)]]));
        assert!(!differs(&[&[(3, 0), (2, 1), (1, 0)]]));
        assert!(differs(&[&[(6, 3), (4, 2), (3, 0), (2, 1)]]));
        // An arpeggio, and the same with another root.
        assert!(!differs(&[&[(5, 3)], &[(4, 2)], &[(3, 0)], &[(2, 1)]]));
        assert!(differs(&[&[(5, 0)], &[(4, 2)], &[(3, 0)], &[(2, 1)]]));
        // A melody under the chord is no mistake.
        assert!(!differs(&[&[(1, 3)], &[(1, 5)], &[(1, 3)], &[(2, 1)]]));
        assert!(!differs(&[&[(1, 3)]]));
    }

    #[test]
    fn listening_plays_the_whole_chord() {
        let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).unwrap();
        let at = Cursor::start(gscore_model::TrackIndex::new(0)).position();
        let draft = notes(at, &[-1; 6], &[5, 7, 5, 5, 5, 5]);
        let target = draft.iter().find_map(crate::app::editing::listen_target);
        assert_eq!(target, Some(at));
        for command in &draft {
            let _ = command.apply(&mut song).unwrap();
        }
        let excerpt = gscore_play::Sequence::beat_excerpt(&song, at)
            .unwrap()
            .unwrap();
        let mut struck: Vec<u8> = excerpt
            .events
            .iter()
            .filter_map(|event| match event.event {
                gscore_play::MidiEvent::NoteOn { key, .. } => Some(key),
                _ => None,
            })
            .collect();
        struck.sort_unstable();
        assert_eq!(struck, [45, 52, 55, 60, 64, 69]);
    }

    #[test]
    fn clicks_put_fingers_on_and_take_them_off() {
        let mut editor = editor(&[-1; 6], None, None);
        editor.click(Spot::Fret(1, 3));
        assert_eq!(editor.frets[1], 3);
        editor.click(Spot::Fret(1, 2));
        assert_eq!(editor.frets[1], 2, "another fret moves the finger");
        editor.click(Spot::Fret(1, 2));
        assert_eq!(
            editor.frets[1], 0,
            "the same fret takes it off: open string"
        );
        editor.click(Spot::Marker(1));
        assert_eq!(editor.frets[1], -1, "open, then not played");
        editor.click(Spot::Marker(1));
        assert_eq!(editor.frets[1], 0);
        // The frets name themselves until a name is typed.
        for (string, fret) in [(2, 2), (3, 2)] {
            editor.click(Spot::Fret(string, fret));
        }
        assert_eq!(editor.name, "A5");
        editor.click(Spot::Fret(4, 1));
        assert_eq!(editor.name, "Am");
        editor.name = "Verse".to_owned();
        editor.naming = false;
        editor.click(Spot::Fret(4, 2));
        assert_eq!(editor.name, "Verse");
    }
}
