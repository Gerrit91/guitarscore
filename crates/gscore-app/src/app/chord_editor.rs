//! The chord diagram dialog: a chord by its name or by root, type and bass, with the shapes
//! it has on the track's tuning, the easiest first; and the chosen diagram, edited by
//! clicking it (a click on the grid puts a finger there, a click above a string makes it
//! open or not played). It has as many strings as the track's instrument.

use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Ui, vec2};
use gscore_edit::{Command, Cursor};
use gscore_model::{
    BeatPosition, CHORD_QUALITIES, ChordDiagram, ChordSymbol, Fret, NoteView, Pitch, Song,
    StringNumber, chord_name, chord_shapes, note_name,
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
    dot: 9.0,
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
    /// The name is the one found for the frets, not one given to them: it follows them.
    found_name: bool,
    /// The fret at the top of the grid (0 and 1: the nut).
    base_fret: u8,
    /// One fret per string, from the lowest; -1 is x (not played), 0 an open string.
    frets: Vec<i8>,
    /// The frets are the beat's, or were set by hand: another chord does not replace them.
    own_frets: bool,
    /// The chord whose shapes are listed.
    chord: Option<ChordSymbol>,
    shapes: Vec<Vec<i8>>,
    /// The open strings, the lowest first, and the last fret.
    open: Vec<Pitch>,
    last_fret: u8,
    /// Put the notes on the beat, too.
    write_notes: bool,
    /// The window was shown before: the name has had the keyboard.
    shown: bool,
}

/// The chord the left hand holds at the cursor's beat or, broken into single notes, in the
/// selected beats.
#[derive(Debug, Clone)]
pub(super) struct Held {
    /// The beat a diagram goes to: the cursor's, or the first selected one with notes.
    pub(super) at: BeatPosition,
    /// The frets of that beat alone, from the lowest string; -1 where it has no note.
    pub(super) beat: Vec<i8>,
    /// The frets of all the beats, a string's most played one; none where they are too far
    /// apart for a hand.
    pub(super) shape: Vec<i8>,
    /// The chord they make ("Am"), if they make one.
    pub(super) name: Option<String>,
    /// Every string (from the lowest, 0) and fret played.
    places: Vec<(usize, i8)>,
}

impl Held {
    /// What `beats` hold on the cursor's staff, a track with the open strings `open`.
    pub(super) fn of(song: &Song, cursor: Cursor, beats: &[BeatPosition], open: &[Pitch]) -> Self {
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
        let mut count = 0_usize;
        // How often each place is played, in the order they come.
        let mut often: Vec<((usize, i8), usize)> = Vec::new();
        let mut pitches = Vec::new();
        for (position, view) in played {
            count = count.saturating_add(1);
            for note in view.notes() {
                let pitch = track.and_then(|track| track.sounding_pitch(&note).ok());
                if let Some(pitch) = pitch.filter(|pitch| !pitches.contains(pitch)) {
                    pitches.push(pitch);
                }
                let Some(place) = place(&note) else {
                    continue;
                };
                if position == at
                    && let Some(slot) = beat.get_mut(place.0)
                {
                    *slot = place.1;
                }
                match often.iter_mut().find(|(own, _)| *own == place) {
                    Some((_, times)) => *times = times.saturating_add(1),
                    None => often.push((place, 1)),
                }
            }
        }
        let places = often.iter().map(|(place, _)| *place).collect();
        let whole = chord_name(&pitches);
        if count <= 1 {
            let shape = beat.clone();
            return Held {
                at,
                beat,
                shape,
                name: whole,
                places,
            };
        }
        // The first of those played most: a melody passes by, the chord stays.
        let mut shape = vec![-1; strings];
        let mut most = vec![0_usize; strings];
        for ((string, fret), times) in often {
            if let (Some(slot), Some(most)) = (shape.get_mut(string), most.get_mut(string))
                && times > *most
            {
                *slot = fret;
                *most = times;
            }
        }
        let sounds = open.iter().zip(&shape).filter_map(sound);
        let name = chord_name(&sounds.collect::<Vec<_>>()).filter(|_| in_reach(&shape));
        if name.is_none() && (whole.is_some() || !in_reach(&shape)) {
            shape.fill(-1);
        }
        let name = name.or(whole);
        Held {
            at,
            beat,
            shape,
            name,
            places,
        }
    }

    /// The shape, if one hand holds it.
    pub(super) fn shape_played(&self) -> Option<Vec<i8>> {
        let any = self.shape.iter().any(|fret| *fret >= 0);
        (any && in_reach(&self.shape)).then(|| self.shape.clone())
    }

    /// The one of `shapes` with most of the notes played; the first of them among equals.
    pub(super) fn nearest<'a>(&self, shapes: &'a [Vec<i8>]) -> Option<&'a Vec<i8>> {
        let shared = |shape: &[i8]| {
            let has = |(string, fret): &&(usize, i8)| shape.get(*string) == Some(fret);
            self.places.iter().filter(has).count()
        };
        shapes.iter().rev().max_by_key(|shape| shared(shape))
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
                let name = snapshot.held.name.clone().unwrap_or_default();
                (name, ChordDiagram::of_shape("", &frets).base_fret)
            }
        };
        let mut editor = ChordEditor {
            pos: None,
            found_name: snapshot.chord.is_none(),
            name,
            base_fret,
            own_frets: frets.iter().any(|fret| *fret >= 0),
            frets,
            chord: None,
            shapes: Vec::new(),
            open: snapshot.open_strings.clone(),
            last_fret: snapshot.last_fret,
            // As in Guitar Pro: notes the beat has stay.
            write_notes: empty,
            shown: false,
        };
        editor.look_up();
        // Notes no hand holds at once: the shape that has most of them.
        if !editor.own_frets
            && let Some(shape) = snapshot.held.nearest(&editor.shapes).cloned()
        {
            editor.take(&shape);
        }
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

    /// Lists the shapes of the chord named, and takes the easiest unless the frets are the
    /// user's own.
    fn look_up(&mut self) {
        let chord = ChordSymbol::parse(&self.name);
        if chord == self.chord {
            return;
        }
        self.chord = chord;
        self.shapes = chord
            .map(|chord| chord_shapes(chord, &self.open, self.last_fret))
            .unwrap_or_default();
        if !self.own_frets
            && let Some(first) = self.shapes.first().cloned()
        {
            self.take(&first);
        }
    }

    fn take(&mut self, shape: &[i8]) {
        self.base_fret = ChordDiagram::of_shape("", shape).base_fret;
        self.frets = shape.to_vec();
        // The next chord chosen brings its own.
        self.own_frets = false;
    }

    /// Names the chord by root, type and bass.
    fn set_chord(&mut self, chord: ChordSymbol) {
        self.name = chord.name();
        self.found_name = false;
        self.look_up();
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
        if self.found_name || self.name.trim().is_empty() {
            let sounds = self.open.iter().zip(&self.frets).filter_map(sound);
            self.name = chord_name(&sounds.collect::<Vec<_>>()).unwrap_or_default();
            self.found_name = true;
            self.look_up();
        }
    }

    /// Shows the window.
    pub(super) fn show(&mut self, ctx: &egui::Context, snapshot: &PaletteSnapshot) -> Outcome {
        let size = vec2(660.0, 520.0);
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
                        self.body(ui, snapshot, &mut outcome);
                    });
            });
        outcome
    }

    fn body(&mut self, ui: &mut Ui, snapshot: &PaletteSnapshot, outcome: &mut Outcome) {
        ui.horizontal(|ui| self.chord_row(ui, outcome));
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LARGE.size(self.frets.len()).x.max(230.0));
                if let Some(spot) = self.diagram_ui(ui) {
                    self.click(spot);
                }
                self.first_fret_row(ui);
                ui.add_space(4.0);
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
            ui.add_enabled(
                !self.open.is_empty(),
                egui::Checkbox::new(&mut self.write_notes, "Write the notes, too"),
            )
            .on_hover_text("The beat gets the notes of the diagram instead of its own");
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
            self.found_name = false;
            self.look_up();
        }
        if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            *outcome = Outcome::Apply;
        }
        ui.add_space(8.0);
        let now = self.chord;
        let mut next = now.unwrap_or(ChordSymbol {
            root: 0,
            quality: 0,
            bass: None,
        });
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
                    next.bass = next.bass.filter(|bass| *bass != root);
                    chosen = true;
                }
            }
        });
        label(ui, &root.response, "Root");
        ui.label("Type");
        let kind = CHORD_QUALITIES
            .get(next.quality)
            .map_or("", |kind| kind.label);
        let kind = list("chord_type", &shown(kind), 170.0).show_ui(ui, |ui| {
            for (index, kind) in CHORD_QUALITIES.iter().enumerate() {
                let same = now.is_some_and(|now| now.quality == index);
                let text = match kind.sign() {
                    "" => kind.label.to_owned(),
                    sign => format!("{} ({sign})", kind.label),
                };
                if ui.selectable_label(same, text).clicked() {
                    next.quality = index;
                    chosen = true;
                }
            }
        });
        label(ui, &kind.response, "Chord type");
        ui.label("Bass");
        let bass = shown(next.bass.map_or("Root", note_name));
        let bass = list("chord_bass", &bass, 56.0).show_ui(ui, |ui| {
            let others = (0..12).filter(|bass| *bass != next.root).map(Some);
            for bass in std::iter::once(None).chain(others) {
                let same = now.is_some_and(|now| now.bass == bass);
                let text = bass.map_or("Root", note_name);
                if ui.selectable_label(same, text).clicked() {
                    next.bass = bass;
                    chosen = true;
                }
            }
        });
        label(ui, &bass.response, "Bass note");
        if chosen {
            self.set_chord(next);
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
            (Some(chord), 1) => format!("1 shape for {}", chord.name()),
            (Some(chord), count) => {
                format!("{count} shapes for {}, the easiest first", chord.name())
            }
        };
        ui.label(title);
        ui.add_space(2.0);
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
                        "No hand can play this chord on the track\u{2019}s tuning."
                    } else {
                        "Type a chord or choose its root and type to see how it can be played."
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
        draw(painter, rect.min, LARGE, &self.frets, self.base_fret, ink);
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
                    painter.circle_filled(egui::pos2(string_x(string), y), 9.0, faint);
                }
                Spot::Marker(string) => {
                    let center = egui::pos2(string_x(string), marker_y);
                    painter.rect_filled(
                        Rect::from_center_size(center, vec2(18.0, 18.0)),
                        4.0,
                        tokens.control_hover,
                    );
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
        shape,
        base,
        tokens.text,
    );
    response.on_hover_text(text(shape))
}

/// Draws `frets` as a diagram that starts at `base_fret`, as the score draws it.
fn draw(
    painter: &egui::Painter,
    at: Pos2,
    scale: Scale,
    frets: &[i8],
    base_fret: u8,
    ink: Color32,
) {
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
    for (string, &fret) in frets.iter().enumerate() {
        let center = egui::pos2(string_x(string), marker_y);
        if fret < 0 {
            let half = scale.marker;
            for across in [vec2(half, half), vec2(half, -half)] {
                painter.line_segment([center - across, center + across], stroke);
            }
        } else if fret == 0 {
            painter.circle_stroke(center, scale.marker * 1.1, stroke);
        } else {
            let row = fret.saturating_sub(first);
            if (0..i8::try_from(FRETS).unwrap_or(5)).contains(&row) {
                let y = top + (f32::from(row) + 0.5) * scale.fret_gap;
                painter.circle_filled(egui::pos2(center.x, y), scale.dot, ink);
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
        editor.look_up();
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
        editor.set_chord(ChordSymbol::parse("D/A").unwrap());
        assert_eq!(editor.name, "D/A");
        assert_eq!(text(editor.frets()), "x00232");
        // No chord: the frets stay, the list is empty.
        editor.name = "Riff".to_owned();
        editor.look_up();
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
        high.set_chord(ChordSymbol::parse("D").unwrap());
        assert_eq!(
            high.frets, shape,
            "the beat's own frets stay until a shape is chosen"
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
        // A melody note on a string of the chord does not count.
        let melody = [(5, 3), (4, 2), (3, 0), (2, 1), (2, 3), (2, 1), (3, 0)];
        let (_, editor) = broken(&melody);
        assert_eq!(
            (editor.name.as_str(), &*text(editor.frets())),
            ("C", "x3201x")
        );
        // Up one string: no hand holds that, but it is a chord with a shape near it.
        let (snapshot, editor) = broken(&[(1, 5), (1, 8), (1, 12), (1, 17)]);
        assert_eq!(snapshot.held.shape_played(), None);
        assert_eq!(editor.name, "Am");
        assert!(editor.shapes.contains(&editor.frets));
        assert!(
            [5, 8, 12, 17].contains(&editor.frets[5]),
            "{:?}",
            editor.frets
        );
        // A run is no chord: nothing is suggested.
        let (_, editor) = broken(&[(6, 1), (6, 2), (6, 3), (6, 4), (6, 5), (6, 6)]);
        assert_eq!(editor.name, "");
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
        editor.found_name = false;
        editor.click(Spot::Fret(4, 2));
        assert_eq!(editor.name, "Verse");
    }
}
