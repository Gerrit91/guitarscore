//! The effects half of the edit palette: the note and beat effect matrix, and the bend and
//! whammy shape editors. It shows the state of the note under the cursor and applies a
//! click to every note or beat in the selection as commands.

mod dialogs;
mod rasgueado_editor;
pub(in crate::app) use dialogs::finger_key;
mod editors;

use egui::vec2;
use gscore_edit::{ActionId, Command, VoiceAction};
use gscore_model::{
    AccentKind, Accidental, Barre, BeamJoin, BeatEffect, BeatPosition, BeatView, BendKind,
    BendPoint, BendShape, Fade, Finger, Golpe, Grace, Hairpin, Hand, Harmonic, HarmonicKind,
    Highlight, Legato, NoteEffect, NoteView, OctaveSign, Ornament, Rasgueado, SlapKind, SlideKind,
    StringNumber, Stroke, StrokeDirection, StrokeKind, TremoloSpeed, Trill, TrillSpeed, Vibrato,
    Wah, WhammyShape,
};

use super::beat_text_editor::BeatTextEditor;
use super::chord_editor::ChordEditor;
use super::edit_effects::dialogs::{TremoloEditor, TrillEditor};
use super::edit_palette::PaletteSnapshot;
use super::grace_editor::GraceEditor;
use super::harmonic_editor::HarmonicEditor;

use super::lyrics_editor::LyricsEditor;
use super::shape_editor::ShapeEditor;
use super::style;
use super::tile_faces::BeamFace;
use super::tiles::{self, Face};

/// The effects of the note under the cursor.
#[derive(Debug, Clone)]
pub(super) struct NoteState {
    dead: bool,
    hammer: bool,
    ghost: bool,
    palm_mute: bool,
    let_ring: bool,
    staccato: bool,
    trill: Option<Trill>,
    tremolo_picking: Option<TremoloSpeed>,
    left_hand_tap: bool,
    string_number: bool,
    finger_left: Option<Finger>,
    finger_right: Option<Finger>,
    accent: Option<AccentKind>,
    vibrato: Option<Vibrato>,
    harmonic: Option<Harmonic>,
    slides: Vec<SlideKind>,
    bend: Option<BendShape>,
    grace: Option<Grace>,
    ornament: Option<Ornament>,
    /// How it is written, and the pitch written; `None` for a drum.
    spelling: Option<(gscore_model::Spelling, i32)>,
    /// The note's fret (0 when it has none), for the harmonic and grace note editors.
    fret: u8,
    highlight: Option<Highlight>,
}

impl NoteState {
    pub(super) fn of(
        note: &NoteView<'_>,
        staff: Option<(gscore_model::TrackView<'_>, i8)>,
    ) -> Self {
        NoteState {
            dead: note.kind() == gscore_model::NoteKind::Dead,
            hammer: note.is_hammer(),
            ghost: note.is_ghost(),
            palm_mute: note.is_palm_muted(),
            let_ring: note.is_let_ring(),
            staccato: note.is_staccato(),
            trill: note.trill(),
            tremolo_picking: note.tremolo_speed(),
            left_hand_tap: note.is_left_hand_tapped(),
            string_number: note.shows_string_number(),
            finger_left: note.finger(Hand::Left),
            finger_right: note.finger(Hand::Right),
            accent: note.accent(),
            vibrato: note.vibrato(),
            harmonic: note.harmonic(),
            slides: note.slides().collect(),
            bend: note.bend_shape(),
            grace: note.grace(),
            ornament: note.ornament(),
            spelling: staff.and_then(|(staff, key)| {
                let pitch = staff.shown_pitch(note).ok()?;
                Some((staff.spelling(note, key)?, pitch))
            }),
            fret: note.fret().map_or(0, |fret| fret.get()),
            highlight: note.highlight(),
        }
    }
}

/// The effects of the beat under the cursor.
#[derive(Debug, Clone)]
pub(super) struct BeatState {
    pick: Option<StrokeDirection>,
    brush: Option<Stroke>,
    arpeggio: Option<Stroke>,
    slap: Option<SlapKind>,
    fade: Option<Fade>,
    hairpin: Option<Hairpin>,
    dead_slapped: bool,
    rasgueado: Option<Rasgueado>,
    wah: Option<Wah>,
    barre: Option<Barre>,
    golpe: Option<Golpe>,
    highlight: Option<Highlight>,
    slashed: bool,
    timer: bool,
    stem_up: Option<bool>,
    beam: BeamJoin,
    whammy: Option<WhammyShape>,
    legato: Option<Legato>,
    vibrato: Option<Vibrato>,
    octave: Option<OctaveSign>,
}

impl BeatState {
    pub(super) fn of(beat: &BeatView<'_>) -> Self {
        BeatState {
            pick: beat.pick_stroke(),
            brush: beat.stroke(StrokeKind::Brush),
            arpeggio: beat.stroke(StrokeKind::Arpeggio),
            slap: beat.slap(),
            fade: beat.fade(),
            hairpin: beat.hairpin(),
            dead_slapped: beat.is_dead_slapped(),
            rasgueado: beat.rasgueado(),
            wah: beat.wah(),
            barre: beat.barre(),
            golpe: beat.golpe(),
            highlight: beat.highlight(),
            slashed: beat.is_slashed(),
            timer: beat.has_timer(),
            stem_up: beat.user_stem_up(),
            beam: beat.beam_join(),
            whammy: beat.whammy_shape(),
            legato: beat.legato(),
            vibrato: beat.vibrato(),
            octave: beat.octave(),
        }
    }
}

/// The effects matrix and the shape editors.
#[derive(Debug, Default)]
pub(super) struct EffectsState {
    bend: Option<ShapeEditor>,
    whammy: Option<ShapeEditor>,
    harmonic: Option<HarmonicEditor>,
    grace: Option<GraceEditor>,
    trill: Option<TrillEditor>,
    tremolo: Option<TremoloEditor>,
    barre: Option<dialogs::BarreEditor>,
    rasgueado: Option<rasgueado_editor::RasgueadoEditor>,
    beat_text: Option<BeatTextEditor>,
    chord: Option<ChordEditor>,
    lyrics: Option<LyricsEditor>,
    finger_left: Option<dialogs::FingerEditor>,
    finger_right: Option<dialogs::FingerEditor>,
    /// The brush or arpeggio dialog, while it is open.
    stroke: Option<dialogs::StrokeEditor>,
    /// What the lyrics dialog asks of the score this frame.
    lyrics_preview: Option<LyricsPreview>,
    /// The lyrics tile was clicked while the dialog is open: it closes as with Cancel.
    lyrics_closing: bool,
    /// A finger chosen with a key while a fingering window is open (`Some(None)`: none).
    finger_key: Option<Option<Finger>>,
}

/// What the lyrics dialog asks of the score: it shows what is typed at once.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum LyricsPreview {
    /// Show this line as typed (merged into the line's undo step).
    Show(Command),
    /// The dialog closed with Apply: the next edit is a new undo step.
    Done,
    /// The dialog was cancelled: undo back to this depth.
    Revert(usize),
}

/// What an effect tile (or its key) does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fx {
    Dead,
    Ghost,
    Hammer,
    PalmMute,
    LetRing,
    Staccato,
    Trill,
    Tremolo,
    Slide(SlideKind),
    Bend,
    Vibrato(Vibrato),
    Accent(AccentKind),
    Harmonic(HarmonicKind),
    /// Any harmonic: the tile that opens the harmonic editor.
    AnyHarmonic,
    /// A grace note: the tile opens the grace note dialog.
    Grace,
    Pick(StrokeDirection),
    Brush(StrokeDirection),
    Arpeggio(StrokeDirection),
    Slap(SlapKind),
    FadeIn,
    FadeOut,
    VolumeSwell,
    /// A crescendo or decrescendo over the selected beats.
    Hairpin(Hairpin),
    /// An octave sign over or under the beat.
    Octave(OctaveSign),
    DeadSlapped,
    Rasgueado,
    /// The wah pedal's position, a sign only.
    Wah(Wah),
    /// A barre: the tile opens the barre window.
    Barre,
    /// The color behind the selected beats, or behind the note under the cursor.
    Highlight(Highlight),
    /// Takes that color away.
    NoHighlight,
    /// The sign of a golpe.
    Golpe(Golpe),
    /// The beat is written as a slash.
    Slashed,
    /// The time the beat is first played at.
    Timer,
    /// The sustain pedal, held over all the selected beats.
    Pedal,
    /// The direction of the beat's stem, up or not.
    Stem(bool),
    /// How the beat's beam goes on to the next beat.
    Beam(BeamJoin),
    /// A mordent or a turn.
    Ornament(Ornament),
    /// The accidental the note is written with.
    Accidental(Accidental),
    /// The next accidental the note can be written with.
    ChangeAccidental,
    LeftHandTap,
    StringNumber,
    FingerLeft,
    FingerRight,
    /// The chord diagram editor is beat-level and opens a dialog.
    ChordDiagram,
    Whammy,
    Legato,
    BeatVibrato(Vibrato),
}

impl Fx {
    /// Whether the effect joins a note to the next note on its string (a slide, hammer-on
    /// or pick slide). Over a selection, a run of notes makes one link between each pair,
    /// not one more after the last.
    fn links_to_next(self) -> bool {
        matches!(
            self,
            Fx::Hammer
                | Fx::Slide(
                    SlideKind::ShiftSlideTo
                        | SlideKind::LegatoSlideTo
                        | SlideKind::PickSlideDown
                        | SlideKind::PickSlideUp
                )
        )
    }

    /// Whether the effect belongs to a note (else to a beat).
    /// Whether it turns a beat's stem.
    pub(super) fn turns_stem(self) -> bool {
        matches!(self, Fx::Stem(_))
    }

    pub(super) fn on_note(self) -> bool {
        matches!(
            self,
            Fx::Dead
                | Fx::Ghost
                | Fx::Hammer
                | Fx::PalmMute
                | Fx::LetRing
                | Fx::Staccato
                | Fx::Trill
                | Fx::Tremolo
                | Fx::Slide(_)
                | Fx::Bend
                | Fx::Vibrato(_)
                | Fx::Accent(_)
                | Fx::Harmonic(_)
                | Fx::AnyHarmonic
                | Fx::Grace
                | Fx::Ornament(_)
                | Fx::Accidental(_)
                | Fx::ChangeAccidental
                | Fx::LeftHandTap
                | Fx::StringNumber
                | Fx::FingerLeft
                | Fx::FingerRight
        )
    }
}

impl Fx {
    /// The brush or arpeggio dialog this effect opens, with the direction to start at.
    pub(super) fn stroke_target(self) -> Option<(dialogs::StrokeEditorKind, StrokeDirection)> {
        match self {
            Fx::Brush(direction) => Some((dialogs::StrokeEditorKind::Brush, direction)),
            Fx::Arpeggio(direction) => Some((dialogs::StrokeEditorKind::Arpeggio, direction)),
            _ => None,
        }
    }
}

/// One effect tile: its action (for the key and the description), face and effect.
#[derive(Debug, Clone, Copy)]
pub(super) struct FxItem {
    pub(super) action: ActionId,
    pub(super) face: Face<'static>,
    pub(super) fx: Fx,
}

const fn glyph(text: &'static str, size: f32, baseline: f32) -> Face<'static> {
    Face::Glyph {
        text,
        size,
        baseline,
    }
}

const fn item(action: ActionId, face: Face<'static>, fx: Fx) -> FxItem {
    FxItem { action, face, fx }
}

/// Note techniques, in palette order (SMuFL glyphs where the font has one).
const NOTE_ITEMS: &[FxItem] = &[
    item(
        ActionId::ToggleDeadNote,
        glyph("\u{E0A9}", 34.0, 0.0),
        Fx::Dead,
    ),
    item(
        ActionId::ToggleGhostNote,
        glyph("\u{E0CE}", 40.0, 0.0),
        Fx::Ghost,
    ),
    item(ActionId::ToggleHammer, Face::Hammer, Fx::Hammer),
    item(
        ActionId::ToggleAccent,
        glyph("\u{E4A0}", 44.0, 4.0),
        Fx::Accent(AccentKind::Normal),
    ),
    item(
        ActionId::ToggleHeavyAccent,
        glyph("\u{E4AC}", 40.0, 5.0),
        Fx::Accent(AccentKind::Heavy),
    ),
    item(
        ActionId::ToggleStaccato,
        glyph("\u{E4A2}", 60.0, 3.0),
        Fx::Staccato,
    ),
    item(ActionId::TogglePalmMute, Face::Text("P.M."), Fx::PalmMute),
    item(
        ActionId::ToggleLetRing,
        Face::Word("let\nring"),
        Fx::LetRing,
    ),
    // Held over beats, but it rings like let ring.
    item(
        ActionId::ToggleSustainPedal,
        glyph("\u{E650}", 22.0, 5.0),
        Fx::Pedal,
    ),
    item(
        ActionId::ToggleVibrato,
        glyph("\u{EAB2}\u{EAB2}\u{EAB2}", 30.0, 3.0),
        Fx::Vibrato(Vibrato::Slight),
    ),
    item(
        ActionId::ToggleWideVibrato,
        glyph("\u{EAB3}\u{EAB3}", 28.0, 4.0),
        Fx::Vibrato(Vibrato::Wide),
    ),
    item(
        ActionId::ToggleTrill,
        Face::GlyphMore {
            text: "\u{E566}",
            size: 30.0,
            baseline: 5.0,
        },
        Fx::Trill,
    ),
    item(
        ActionId::ToggleTremoloPicking,
        Face::GlyphMore {
            text: "\u{E222}",
            size: 28.0,
            baseline: 4.0,
        },
        Fx::Tremolo,
    ),
    item(
        ActionId::ToggleUpperMordent,
        glyph("\u{E56C}", 27.0, 3.0),
        Fx::Ornament(Ornament::UpperMordent),
    ),
    item(
        ActionId::ToggleLowerMordent,
        glyph("\u{E56D}", 27.0, 3.0),
        Fx::Ornament(Ornament::LowerMordent),
    ),
    item(
        ActionId::ToggleTurn,
        glyph("\u{E567}", 34.0, 4.0),
        Fx::Ornament(Ornament::Turn),
    ),
    item(
        ActionId::ToggleInvertedTurn,
        glyph("\u{E568}", 34.0, 4.0),
        Fx::Ornament(Ornament::InvertedTurn),
    ),
    item(
        ActionId::ToggleLeftHandTap,
        Face::CircledText("T"),
        Fx::LeftHandTap,
    ),
    item(
        ActionId::ToggleStringNumber,
        Face::CircledText("6"),
        Fx::StringNumber,
    ),
    item(
        ActionId::EditLeftFinger,
        Face::TextMore("L.H."),
        Fx::FingerLeft,
    ),
    item(
        ActionId::EditRightFinger,
        Face::TextMore("R.H."),
        Fx::FingerRight,
    ),
];

/// Slides.
const SLIDE_ITEMS: &[FxItem] = &[
    item(
        ActionId::ToggleShiftSlide,
        Face::SlideTo { legato: false },
        Fx::Slide(SlideKind::ShiftSlideTo),
    ),
    item(
        ActionId::ToggleLegatoSlide,
        Face::SlideTo { legato: true },
        Fx::Slide(SlideKind::LegatoSlideTo),
    ),
    item(
        ActionId::ToggleSlideInBelow,
        Face::Slide { from: -1, to: 0 },
        Fx::Slide(SlideKind::IntoFromBelow),
    ),
    item(
        ActionId::ToggleSlideInAbove,
        Face::Slide { from: 1, to: 0 },
        Fx::Slide(SlideKind::IntoFromAbove),
    ),
    item(
        ActionId::ToggleSlideOutDown,
        Face::Slide { from: 0, to: -1 },
        Fx::Slide(SlideKind::OutDownwards),
    ),
    item(
        ActionId::ToggleSlideOutUp,
        Face::Slide { from: 0, to: 1 },
        Fx::Slide(SlideKind::OutUpwards),
    ),
    item(
        ActionId::TogglePickSlideDown,
        Face::PickSlide { down: true },
        Fx::Slide(SlideKind::PickSlideDown),
    ),
    item(
        ActionId::TogglePickSlideUp,
        Face::PickSlide { down: false },
        Fx::Slide(SlideKind::PickSlideUp),
    ),
];

/// The bend, the whammy bar (a beat effect, but its neighbour) and the harmonics.
const PITCH_ITEMS: &[FxItem] = &[
    item(ActionId::ToggleBend, Face::BendMore, Fx::Bend),
    item(ActionId::ToggleWhammy, Face::WhammyMore, Fx::Whammy),
    // One tile for every harmonic: it opens the harmonic editor.
    item(
        ActionId::ToggleNaturalHarmonic,
        Face::GlyphMore {
            text: "\u{E0DD}",
            size: 42.0,
            baseline: 0.0,
        },
        Fx::AnyHarmonic,
    ),
    // A slashed grace note: it opens the grace note dialog.
    item(
        ActionId::GraceNote,
        Face::GlyphMore {
            text: "\u{E560}",
            size: 40.0,
            baseline: 6.0,
        },
        Fx::Grace,
    ),
];

/// The harmonics, each with its key (their palette tile is the one harmonic tile).
const HARMONIC_ITEMS: &[FxItem] = &[
    item(
        ActionId::ToggleNaturalHarmonic,
        glyph("\u{E0DD}", 42.0, 0.0),
        Fx::Harmonic(HarmonicKind::Natural),
    ),
    item(
        ActionId::ToggleArtificialHarmonic,
        Face::Text("A.H."),
        Fx::Harmonic(HarmonicKind::Artificial),
    ),
    item(
        ActionId::ToggleTappedHarmonic,
        Face::Text("T.H."),
        Fx::Harmonic(HarmonicKind::Tapped),
    ),
    item(
        ActionId::TogglePinchHarmonic,
        Face::Text("P.H."),
        Fx::Harmonic(HarmonicKind::Pinch),
    ),
    item(
        ActionId::ToggleSemiHarmonic,
        Face::Text("S.H."),
        Fx::Harmonic(HarmonicKind::Semi),
    ),
];

/// Beat techniques.
const BEAT_ITEMS: &[FxItem] = &[
    item(
        ActionId::TogglePickDown,
        glyph("\u{E610}", 34.0, 4.0),
        Fx::Pick(StrokeDirection::Down),
    ),
    item(
        ActionId::TogglePickUp,
        glyph("\u{E612}", 34.0, 7.0),
        Fx::Pick(StrokeDirection::Up),
    ),
    item(
        ActionId::ToggleBrushDown,
        glyph("\u{E634}", 15.0, 10.0),
        Fx::Brush(StrokeDirection::Down),
    ),
    item(
        ActionId::ToggleBrushUp,
        glyph("\u{E635}", 15.0, 10.0),
        Fx::Brush(StrokeDirection::Up),
    ),
    item(
        ActionId::ToggleArpeggioDown,
        Face::Arpeggio { up: true },
        Fx::Arpeggio(StrokeDirection::Down),
    ),
    item(
        ActionId::ToggleArpeggioUp,
        Face::Arpeggio { up: false },
        Fx::Arpeggio(StrokeDirection::Up),
    ),
    item(ActionId::ToggleDeadSlapped, Face::DeadSlap, Fx::DeadSlapped),
    item(
        ActionId::EditChordDiagram,
        Face::ChordGrid,
        Fx::ChordDiagram,
    ),
    item(
        ActionId::ToggleRasgueado,
        Face::Word("rasg."),
        Fx::Rasgueado,
    ),
    item(
        ActionId::ToggleTapping,
        Face::Word("tap"),
        Fx::Slap(SlapKind::Tapping),
    ),
    item(
        ActionId::ToggleSlapping,
        Face::Word("slap"),
        Fx::Slap(SlapKind::Slapping),
    ),
    item(
        ActionId::TogglePopping,
        Face::Word("pop"),
        Fx::Slap(SlapKind::Popping),
    ),
    item(ActionId::ToggleLegato, Face::Slur, Fx::Legato),
    item(
        ActionId::ToggleBeatVibrato,
        glyph("\u{EAB2}\u{EAB2}\u{EAB2}", 30.0, 3.0),
        Fx::BeatVibrato(Vibrato::Slight),
    ),
    item(
        ActionId::ToggleWahOpen,
        glyph("\u{E83D}", 52.0, 7.0),
        Fx::Wah(Wah::Open),
    ),
    item(
        ActionId::ToggleWahClosed,
        glyph("\u{E83F}", 52.0, 7.0),
        Fx::Wah(Wah::Closed),
    ),
    item(ActionId::EditBarre, Face::TextMore("B V"), Fx::Barre),
    item(
        ActionId::ToggleGolpeFinger,
        Face::Golpe { below: false },
        Fx::Golpe(Golpe::Finger),
    ),
    item(
        ActionId::ToggleGolpeThumb,
        Face::Golpe { below: true },
        Fx::Golpe(Golpe::Thumb),
    ),
];

/// How a beat is written: as a slash, its stem and its beam.
const WRITING_ITEMS: &[FxItem] = &[
    item(
        ActionId::ToggleStemUp,
        Face::Stem { up: true },
        Fx::Stem(true),
    ),
    item(
        ActionId::ToggleStemDown,
        Face::Stem { up: false },
        Fx::Stem(false),
    ),
    item(
        ActionId::ToggleBeamJoin,
        Face::Beam(BeamFace::Joined),
        Fx::Beam(BeamJoin::Join),
    ),
    item(
        ActionId::ToggleBeamSplit,
        Face::Beam(BeamFace::Split),
        Fx::Beam(BeamJoin::Split),
    ),
    item(
        ActionId::ToggleBeamSplitSecondary,
        Face::Beam(BeamFace::Outer),
        Fx::Beam(BeamJoin::SplitSecondary),
    ),
    item(ActionId::ToggleSlashed, Face::Slash, Fx::Slashed),
    item(ActionId::ToggleTimer, Face::Text("0:00"), Fx::Timer),
];

/// The colors to lay behind beats and notes.
const HIGHLIGHT_ITEMS: &[FxItem] = &[
    item(
        ActionId::HighlightYellow,
        Face::Highlight(Some(Highlight::Yellow)),
        Fx::Highlight(Highlight::Yellow),
    ),
    item(
        ActionId::HighlightOrange,
        Face::Highlight(Some(Highlight::Orange)),
        Fx::Highlight(Highlight::Orange),
    ),
    item(
        ActionId::HighlightRed,
        Face::Highlight(Some(Highlight::Red)),
        Fx::Highlight(Highlight::Red),
    ),
    item(
        ActionId::HighlightGreen,
        Face::Highlight(Some(Highlight::Green)),
        Fx::Highlight(Highlight::Green),
    ),
    item(
        ActionId::HighlightBlue,
        Face::Highlight(Some(Highlight::Blue)),
        Fx::Highlight(Highlight::Blue),
    ),
    item(
        ActionId::HighlightPurple,
        Face::Highlight(Some(Highlight::Purple)),
        Fx::Highlight(Highlight::Purple),
    ),
    item(
        ActionId::RemoveHighlight,
        Face::Highlight(None),
        Fx::NoHighlight,
    ),
];

/// The accidental a note is written with, its pitch unchanged.
const ACCIDENTAL_ITEMS: &[FxItem] = &[
    item(
        ActionId::ChangeAccidental,
        Face::Enharmonic,
        Fx::ChangeAccidental,
    ),
    item(
        ActionId::ToggleSharp,
        glyph("\u{E262}", 25.0, 0.0),
        Fx::Accidental(Accidental::Sharp),
    ),
    item(
        ActionId::ToggleFlat,
        glyph("\u{E260}", 25.0, 4.0),
        Fx::Accidental(Accidental::Flat),
    ),
    item(
        ActionId::ToggleNatural,
        glyph("\u{E261}", 25.0, 0.0),
        Fx::Accidental(Accidental::Natural),
    ),
    item(
        ActionId::ToggleDoubleSharp,
        glyph("\u{E263}", 27.0, 0.0),
        Fx::Accidental(Accidental::DoubleSharp),
    ),
    item(
        ActionId::ToggleDoubleFlat,
        glyph("\u{E264}", 25.0, 4.0),
        Fx::Accidental(Accidental::DoubleFlat),
    ),
];

/// The octave signs: they change where notes are written, so they sit in Note input.
const OCTAVE_ITEMS: &[FxItem] = &[
    item(
        ActionId::ToggleOttava,
        Face::Octave {
            number: "8",
            suffix: "va",
        },
        Fx::Octave(OctaveSign::Ottava),
    ),
    item(
        ActionId::ToggleOttavaBassa,
        Face::Octave {
            number: "8",
            suffix: "vb",
        },
        Fx::Octave(OctaveSign::OttavaBassa),
    ),
    item(
        ActionId::ToggleQuindicesima,
        Face::Octave {
            number: "15",
            suffix: "ma",
        },
        Fx::Octave(OctaveSign::Quindicesima),
    ),
    item(
        ActionId::ToggleQuindicesimaBassa,
        Face::Octave {
            number: "15",
            suffix: "mb",
        },
        Fx::Octave(OctaveSign::QuindicesimaBassa),
    ),
];

/// What an octave sign is for.
fn octave_tip(sign: OctaveSign) -> &'static str {
    match sign {
        OctaveSign::Ottava => {
            "Makes very high notes easier to read: the staff shows them an octave lower, and the \
             8va over them says to play an octave higher.\nSound and tablature stay the same."
        }
        OctaveSign::OttavaBassa => {
            "Makes very low notes easier to read: the staff shows them an octave higher, and the \
             8vb under them says to play an octave lower.\nSound and tablature stay the same."
        }
        OctaveSign::Quindicesima => {
            "Like 8va, for even higher notes: the staff shows them two octaves lower than they \
             are played.\nSound and tablature stay the same."
        }
        OctaveSign::QuindicesimaBassa => {
            "Like 8vb, for even lower notes: the staff shows them two octaves higher than they \
             are played.\nSound and tablature stay the same."
        }
    }
}

/// The octave sign tiles, at the end of Note input: 8va, 8vb, 15ma and 15mb.
pub(super) fn octave_tiles(
    ui: &mut egui::Ui,
    snapshot: &PaletteSnapshot,
    hint: &dyn Fn(ActionId) -> String,
    commands: &mut Vec<Command>,
) {
    effect_tiles(ui, OCTAVE_ITEMS, snapshot, hint, commands);
}

/// The hairpins, beside the dynamics they lead to.
const HAIRPIN_ITEMS: &[FxItem] = &[
    item(
        ActionId::ToggleCrescendo,
        Face::Crescendo,
        Fx::Hairpin(Hairpin::Crescendo),
    ),
    item(
        ActionId::ToggleDecrescendo,
        Face::Decrescendo,
        Fx::Hairpin(Hairpin::Decrescendo),
    ),
];

/// The fades: dynamics, so they sit in the dynamics section of the palette.
const FADE_ITEMS: &[FxItem] = &[
    item(ActionId::ToggleFadeIn, Face::FadeIn, Fx::FadeIn),
    item(ActionId::ToggleFadeOut, Face::FadeOut, Fx::FadeOut),
    item(
        ActionId::ToggleVolumeSwell,
        Face::VolumeSwell,
        Fx::VolumeSwell,
    ),
];

/// The hairpin and fade tiles, in the dynamics section: crescendo and decrescendo over the
/// selected beats, then a note's fade-in, fade-out and volume swell.
pub(super) fn hairpin_and_fade_tiles(
    ui: &mut egui::Ui,
    snapshot: &PaletteSnapshot,
    hint: &dyn Fn(ActionId) -> String,
    commands: &mut Vec<Command>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 3.0);
        effect_tiles(ui, HAIRPIN_ITEMS, snapshot, hint, commands);
        effect_tiles(ui, FADE_ITEMS, snapshot, hint, commands);
    });
}

/// Beat effect tiles for `items`, in the current row.
fn effect_tiles(
    ui: &mut egui::Ui,
    items: &[FxItem],
    snapshot: &PaletteSnapshot,
    hint: &dyn Fn(ActionId) -> String,
    commands: &mut Vec<Command>,
) {
    let enabled = !snapshot.beats.is_empty();
    for item in items {
        let label = item.action.label();
        let mut tip = format!("{label}{}", hint(item.action));
        if let Fx::Highlight(_) = item.fx {
            tip.push_str(
                "\nMarks the note under the cursor, or all of the selected beats. \
                 Also in print; a second click takes it away.",
            );
        }
        if let Fx::Octave(sign) = item.fx {
            tip.push('\n');
            tip.push_str(octave_tip(sign));
        }
        if !enabled {
            tip.push_str("\nPut the cursor on a beat first.");
        }
        let on = is_on_for_targets(item.fx, snapshot);
        let tile = if matches!(item.face, Face::Highlight(_)) {
            tiles::color_tile(ui, item.face, on, enabled, label, &tip)
        } else {
            tiles::tile(ui, item.face, on, enabled, label, &tip)
        };
        if tile.clicked() {
            commands.extend(fx_commands(item.fx, snapshot));
        }
    }
}

/// The tile that opens the highlight colors, with the switch that shows them on the page.
pub(super) fn highlight_tile(
    ui: &mut egui::Ui,
    snapshot: &PaletteSnapshot,
    shown: &mut bool,
    hint: &dyn Fn(ActionId) -> String,
    commands: &mut Vec<Command>,
) {
    let on = HIGHLIGHT_ITEMS
        .iter()
        .any(|item| is_on_for_targets(item.fx, snapshot))
        || tiles::menu_open(ui);
    let tip = "Highlight: a color behind the note under the cursor or the selected beats, also \
               in print";
    let tile = tiles::dialog_tile(ui, Face::Palette, on, true, "Highlight", tip);
    egui::Popup::menu(&tile).show(|ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            effect_tiles(ui, HIGHLIGHT_ITEMS, snapshot, hint, commands);
        });
        let action = ActionId::ToggleHighlightsShown;
        ui.checkbox(shown, action.label()).on_hover_text(format!(
            "{}{}, on the page and in print",
            action.label(),
            hint(action)
        ));
    });
}

/// Every effect tile's face, for the test that they fit their tiles.
#[cfg(test)]
pub(super) fn faces() -> Vec<Face<'static>> {
    [
        NOTE_ITEMS,
        SLIDE_ITEMS,
        PITCH_ITEMS,
        HARMONIC_ITEMS,
        BEAT_ITEMS,
        WRITING_ITEMS,
        ACCIDENTAL_ITEMS,
        HIGHLIGHT_ITEMS,
        HAIRPIN_ITEMS,
        FADE_ITEMS,
        OCTAVE_ITEMS,
    ]
    .into_iter()
    .flatten()
    .map(|item| item.face)
    .chain([Face::Palette])
    .collect()
}

/// The effect item bound to `action`, for a key press.
pub(super) fn fx_item(action: ActionId) -> Option<&'static FxItem> {
    // The harmonic keys first: the harmonic tile shares the natural harmonic's action.
    [
        HARMONIC_ITEMS,
        NOTE_ITEMS,
        SLIDE_ITEMS,
        PITCH_ITEMS,
        HAIRPIN_ITEMS,
        FADE_ITEMS,
        OCTAVE_ITEMS,
        BEAT_ITEMS,
        WRITING_ITEMS,
        ACCIDENTAL_ITEMS,
        HIGHLIGHT_ITEMS,
    ]
    .into_iter()
    .flatten()
    .find(|item| item.action == action)
}

/// Whether the effect bound to `action` is on for the selected notes or beats, as its
/// palette tile shows it; `None` for an action without a tile.
pub(super) fn action_is_on(action: ActionId, snapshot: &PaletteSnapshot) -> Option<bool> {
    match action.voice_action() {
        Some(VoiceAction::Choose(voice)) => return Some(snapshot.cursor.voice == voice),
        Some(VoiceAction::Multivoice) => return Some(snapshot.multi_voice),
        _ => {}
    }
    fx_item(action).map(|item| is_on_for_targets(item.fx, snapshot))
}

/// The beat state when the cursor is on no beat.
fn no_beat() -> BeatState {
    BeatState {
        pick: None,
        brush: None,
        arpeggio: None,
        slap: None,
        fade: None,
        hairpin: None,
        dead_slapped: false,
        rasgueado: None,
        wah: None,
        barre: None,
        golpe: None,
        highlight: None,
        slashed: false,
        timer: false,
        stem_up: None,
        beam: BeamJoin::Auto,
        whammy: None,
        legato: None,
        vibrato: None,
        octave: None,
    }
}

/// Whether `fx` is on for one note or beat.
fn is_on(fx: Fx, note: Option<&NoteState>, beat: &BeatState) -> bool {
    let note_on = |test: fn(&NoteState) -> bool| note.is_some_and(test);
    match fx {
        Fx::Dead => note_on(|n| n.dead),
        Fx::Ghost => note_on(|n| n.ghost),
        Fx::Hammer => note_on(|n| n.hammer),
        Fx::PalmMute => note_on(|n| n.palm_mute),
        Fx::LetRing => note_on(|n| n.let_ring),
        Fx::Staccato => note_on(|n| n.staccato),
        Fx::Trill => note_on(|n| n.trill.is_some()),
        Fx::Tremolo => note_on(|n| n.tremolo_picking.is_some()),
        Fx::LeftHandTap => note_on(|n| n.left_hand_tap),
        Fx::StringNumber => note_on(|n| n.string_number),
        Fx::FingerLeft => note_on(|n| n.finger_left.is_some()),
        Fx::FingerRight => note_on(|n| n.finger_right.is_some()),
        Fx::Bend => note_on(|n| n.bend.is_some()),
        Fx::Slide(kind) => note.is_some_and(|n| n.slides.contains(&kind)),
        Fx::Vibrato(kind) => note.is_some_and(|n| n.vibrato == Some(kind)),
        Fx::Accent(kind) => note.is_some_and(|n| n.accent == Some(kind)),
        Fx::Harmonic(kind) => note.is_some_and(|n| n.harmonic.is_some_and(|h| h.kind == kind)),
        Fx::AnyHarmonic => note.is_some_and(|n| n.harmonic.is_some()),
        Fx::Grace => note.is_some_and(|n| n.grace.is_some()),
        Fx::Pick(direction) => beat.pick == Some(direction),
        Fx::Brush(direction) => beat
            .brush
            .is_some_and(|stroke| stroke.direction == direction),
        Fx::Arpeggio(direction) => beat
            .arpeggio
            .is_some_and(|stroke| stroke.direction == direction),
        Fx::Slap(kind) => beat.slap == Some(kind),
        Fx::FadeIn => beat.fade == Some(Fade::In),
        Fx::FadeOut => beat.fade == Some(Fade::Out),
        Fx::VolumeSwell => beat.fade == Some(Fade::Swell),
        Fx::Hairpin(hairpin) => beat.hairpin == Some(hairpin),
        Fx::Octave(sign) => beat.octave == Some(sign),
        Fx::DeadSlapped => beat.dead_slapped,
        Fx::Rasgueado => beat.rasgueado.is_some(),
        Fx::Wah(wah) => beat.wah == Some(wah),
        Fx::Barre => beat.barre.is_some(),
        Fx::Golpe(golpe) => beat.golpe == Some(golpe),
        Fx::Highlight(color) => note.map_or(beat.highlight, |note| note.highlight) == Some(color),
        Fx::NoHighlight => false,
        Fx::Slashed => beat.slashed,
        Fx::Timer => beat.timer,
        Fx::Stem(up) => beat.stem_up == Some(up),
        Fx::Beam(join) => beat.beam == join,
        Fx::Ornament(ornament) => note.is_some_and(|n| n.ornament == Some(ornament)),
        Fx::ChangeAccidental => note
            .and_then(|n| n.spelling)
            .is_some_and(|(spelling, _)| spelling.chosen),
        Fx::Accidental(accidental) => note
            .and_then(|n| n.spelling)
            .is_some_and(|(spelling, _)| spelling.chosen && spelling.accidental == accidental),
        Fx::Whammy => beat.whammy.is_some(),
        Fx::Legato => beat.legato.is_some(),
        Fx::BeatVibrato(kind) => beat.vibrato == Some(kind),
        Fx::ChordDiagram | Fx::Pedal => false,
    }
}

/// Whether two note targets are notes of the same line: the same string in the same voice
/// of the same staff of the same track. A link joins such neighbours.
fn same_line(a: &(BeatPosition, StringNumber), b: &(BeatPosition, StringNumber)) -> bool {
    a.0.track == b.0.track && a.0.staff == b.0.staff && a.0.voice == b.0.voice && a.1 == b.1
}

/// The indices of `targets` that a link effect applies to (see [`Fx::links_to_next`]): every
/// selected note except the last on its line, unless it is the only note on that line, which
/// then links on to the next note after the selection. Notes picked with several cursors are no
/// run: each links on.
fn link_origins(snapshot: &PaletteSnapshot) -> Vec<usize> {
    let targets = &snapshot.note_targets;
    if snapshot.several {
        return (0..targets.len()).collect();
    }
    run_origins(targets)
}

fn run_origins(targets: &[(BeatPosition, StringNumber)]) -> Vec<usize> {
    (0..targets.len())
        .filter(|&index| {
            let Some(target) = targets.get(index) else {
                return false;
            };
            let earlier = targets
                .iter()
                .take(index)
                .any(|other| same_line(other, target));
            let later = targets
                .iter()
                .skip(index.saturating_add(1))
                .any(|other| same_line(other, target));
            later || !earlier
        })
        .collect()
}

impl NoteState {
    /// Whether the note's pitch can be written with `accidental`.
    fn takes(&self, accidental: Accidental) -> bool {
        self.spelling
            .is_some_and(|(_, pitch)| Accidental::choices(pitch).any(|a| a == accidental))
    }

    /// The accidental after the note's own: between its single ones (F sharp, G flat), or
    /// for a note with only one of them, on to the double ones.
    fn next_accidental(&self) -> Option<Accidental> {
        let (spelling, pitch) = self.spelling?;
        let double = |a: &Accidental| a.semitones().abs() == 2;
        let all: Vec<_> = Accidental::choices(pitch).collect();
        let single: Vec<_> = all.iter().copied().filter(|a| !double(a)).collect();
        let round = if single.len() > 1 { single } else { all };
        let after = round.iter().skip_while(|a| **a != spelling.accidental);
        after.skip(1).chain(&round).next().copied()
    }
}

/// Whether `fx` is on for the selection: every note it applies to (note effects) or every
/// selected beat (beat effects) has it. Then a click takes it off them all; otherwise a
/// click puts it on them all. Without targets it is off. A link effect is on for the notes
/// that can start one, so the target note at the end of a run does not count.
fn is_on_for_targets(fx: Fx, snapshot: &PaletteSnapshot) -> bool {
    if fx == Fx::ChordDiagram {
        return snapshot.chord.is_some();
    }
    if fx == Fx::Pedal {
        let pedals = &snapshot.pedals;
        return !pedals.is_empty() && pedals.iter().all(|(_, _, held)| *held);
    }
    let none = no_beat();
    if fx.links_to_next() {
        let origins = link_origins(snapshot);
        return !origins.is_empty()
            && origins.iter().all(|&index| {
                snapshot
                    .target_states
                    .get(index)
                    .is_some_and(|state| is_on(fx, Some(state), &none))
            });
    }
    if fx.on_note() || (matches!(fx, Fx::Highlight(_)) && highlights_notes(snapshot)) {
        !snapshot.target_states.is_empty()
            && snapshot
                .target_states
                .iter()
                .all(|note| is_on(fx, Some(note), &none))
    } else {
        !snapshot.beat_states.is_empty()
            && snapshot
                .beat_states
                .iter()
                .all(|beat| is_on(fx, None, beat))
    }
}

/// Whether a highlight goes behind single notes: with nothing selected, those under the
/// cursors. A selection is highlighted whole, and so is the beat of a cursor on no note.
fn highlights_notes(snapshot: &PaletteSnapshot) -> bool {
    snapshot.selection.is_none()
        && !snapshot.note_targets.is_empty()
        && (snapshot.note_exists || snapshot.several)
}

/// The commands that switch `fx` on the selected notes or beats: on when it is off at the
/// cursor, off when it is on.
pub(super) fn fx_commands(fx: Fx, snapshot: &PaletteSnapshot) -> Vec<Command> {
    let on = is_on_for_targets(fx, snapshot);
    let mut commands = Vec::new();
    let targets = &snapshot.note_targets;
    let beats = &snapshot.beats;
    let note_effect = match fx {
        Fx::Highlight(color) => {
            let color = (!on).then_some(color);
            if highlights_notes(snapshot) {
                apply_note(&mut commands, targets, NoteEffect::Highlight(color));
            } else {
                apply_beat(&mut commands, beats, BeatEffect::Highlight(color));
            }
            return commands;
        }
        Fx::NoHighlight => {
            let states = snapshot.beat_states.iter().zip(beats);
            let colored = states.filter(|(beat, _)| beat.highlight.is_some());
            let colored: Vec<BeatPosition> = colored.map(|(_, at)| *at).collect();
            apply_beat(&mut commands, &colored, BeatEffect::Highlight(None));
            let states = snapshot.target_states.iter().zip(targets);
            let colored = states.filter(|(note, _)| note.highlight.is_some());
            let colored: Vec<_> = colored.map(|(_, target)| *target).collect();
            apply_note(&mut commands, &colored, NoteEffect::Highlight(None));
            return commands;
        }
        Fx::Dead => {
            for (at, string) in targets {
                commands.push(Command::SetDeadNote {
                    at: *at,
                    string: *string,
                    dead: !on,
                });
            }
            return commands;
        }
        Fx::Accidental(accidental) => {
            // The notes it can be written on; the others stay.
            let notes = targets.iter().zip(&snapshot.target_states);
            let fitting = notes.filter(|(_, note)| on || note.takes(accidental));
            let fitting: Vec<_> = fitting.map(|(target, _)| *target).collect();
            let accidental = (!on).then_some(accidental);
            apply_note(&mut commands, &fitting, NoteEffect::Accidental(accidental));
            return commands;
        }
        Fx::ChangeAccidental => {
            for (target, note) in targets.iter().zip(&snapshot.target_states) {
                if let Some(next) = note.next_accidental() {
                    let effect = NoteEffect::Accidental(Some(next));
                    apply_note(&mut commands, &[*target], effect);
                }
            }
            return commands;
        }
        Fx::Harmonic(kind) => {
            // Another kind keeps where each note's string is touched.
            for (target, note) in targets.iter().zip(&snapshot.target_states) {
                let node = note.harmonic.and_then(|own| own.node);
                let effect = NoteEffect::Harmonic((!on).then_some(Harmonic { kind, node }));
                apply_note(&mut commands, &[*target], effect);
            }
            return commands;
        }
        Fx::Ghost => Some(NoteEffect::Ghost(!on)),
        Fx::Hammer => Some(NoteEffect::Hammer(!on)),
        Fx::PalmMute => Some(NoteEffect::PalmMute(!on)),
        Fx::LetRing => Some(NoteEffect::LetRing(!on)),
        Fx::Staccato => Some(NoteEffect::Staccato(!on)),
        Fx::Trill => Some(NoteEffect::Trill((!on).then_some(Trill {
            fret: None,
            speed: TrillSpeed::Sixteenth,
        }))),
        Fx::Tremolo => Some(NoteEffect::TremoloPicking(
            (!on).then_some(TremoloSpeed::Sixteenth),
        )),
        Fx::LeftHandTap => Some(NoteEffect::LeftHandTap(!on)),
        Fx::StringNumber => Some(NoteEffect::StringNumber(!on)),
        Fx::Slide(kind) => Some(NoteEffect::Slide(kind, !on)),
        Fx::Bend => Some(NoteEffect::Bend(if on {
            None
        } else {
            BendShape::new(BendKind::Up, default_bend()).ok()
        })),
        Fx::Vibrato(kind) => Some(NoteEffect::Vibrato((!on).then_some(kind))),
        Fx::Accent(kind) => Some(NoteEffect::Accent((!on).then_some(kind))),
        Fx::Ornament(ornament) => Some(NoteEffect::Ornament((!on).then_some(ornament))),
        _ => None,
    };
    if let Some(effect) = note_effect {
        if fx.links_to_next() && !on {
            // A run of selected notes makes a link between each pair; the last note on a
            // line is the target of the one before it, not another slide's start.
            let linked: Vec<(BeatPosition, StringNumber)> = link_origins(snapshot)
                .into_iter()
                .filter_map(|index| targets.get(index).copied())
                .collect();
            apply_note(&mut commands, &linked, effect);
        } else {
            apply_note(&mut commands, targets, effect);
        }
        return commands;
    }
    match fx {
        Fx::Legato => {
            // A run: the first beat starts it, the last ends it, the ones between do both.
            let last = beats.len().saturating_sub(1);
            for (index, at) in beats.iter().enumerate() {
                let legato = (!on).then_some(Legato {
                    origin: index < last || beats.len() == 1 || snapshot.several,
                    destination: index > 0 && !snapshot.several,
                });
                commands.push(Command::SetBeatEffect {
                    at: *at,
                    effect: BeatEffect::Legato(legato),
                });
            }
        }
        Fx::Pick(direction) => {
            apply_beat(
                &mut commands,
                beats,
                BeatEffect::PickStroke((!on).then_some(direction)),
            );
        }
        Fx::Brush(direction) => {
            apply_beat(
                &mut commands,
                beats,
                BeatEffect::BrushStroke((!on).then_some(Stroke::brush(direction))),
            );
        }
        Fx::Slap(kind) => apply_beat(
            &mut commands,
            beats,
            BeatEffect::Slap((!on).then_some(kind)),
        ),
        Fx::FadeIn => apply_beat(&mut commands, beats, BeatEffect::FadeIn(!on)),
        Fx::FadeOut => apply_beat(&mut commands, beats, BeatEffect::FadeOut(!on)),
        Fx::VolumeSwell => apply_beat(&mut commands, beats, BeatEffect::VolumeSwell(!on)),
        Fx::Hairpin(hairpin) => apply_beat(
            &mut commands,
            beats,
            BeatEffect::Hairpin((!on).then_some(hairpin)),
        ),
        Fx::Octave(sign) => apply_beat(
            &mut commands,
            beats,
            BeatEffect::Octave((!on).then_some(sign)),
        ),
        Fx::Arpeggio(direction) => apply_beat(
            &mut commands,
            beats,
            BeatEffect::Arpeggio((!on).then_some(Stroke::arpeggio(direction))),
        ),
        Fx::DeadSlapped => apply_beat(&mut commands, beats, BeatEffect::DeadSlapped(!on)),
        Fx::Wah(wah) => apply_beat(&mut commands, beats, BeatEffect::Wah((!on).then_some(wah))),
        Fx::Golpe(golpe) => apply_beat(
            &mut commands,
            beats,
            BeatEffect::Golpe((!on).then_some(golpe)),
        ),
        Fx::Timer => apply_beat(&mut commands, beats, BeatEffect::Timer(!on)),
        Fx::Slashed => apply_beat(&mut commands, beats, BeatEffect::Slashed(!on)),
        Fx::Pedal => {
            let pedals = snapshot.pedals.iter();
            commands.extend(
                pedals.map(|(track, span, _)| gscore_edit::pedal_command(*track, *span, !on)),
            );
        }
        // A key does no more than the tile.
        Fx::Stem(_) if !snapshot.stems_turn => {}
        Fx::Stem(up) => apply_beat(&mut commands, beats, BeatEffect::Stem((!on).then_some(up))),
        Fx::Beam(join) => {
            let join = if on { BeamJoin::Auto } else { join };
            apply_beat(&mut commands, beats, BeatEffect::Beam(join));
        }
        Fx::Whammy => {
            let shape = if on {
                None
            } else {
                WhammyShape::new(default_whammy()).ok()
            };
            apply_beat(&mut commands, beats, BeatEffect::Whammy(shape));
        }
        Fx::BeatVibrato(kind) => {
            apply_beat(
                &mut commands,
                beats,
                BeatEffect::Vibrato((!on).then_some(kind)),
            );
        }
        _ => {}
    }
    commands
}

impl EffectsState {
    /// Draws the effect tiles; clicks turn into commands (the bend tile opens the bend
    /// editor). `hint` gives an action's keys for the tooltips (" (P)").
    pub(super) fn panel(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &PaletteSnapshot,
        voices: super::edit_palette::VoiceRow<'_>,
        hint: &dyn Fn(ActionId) -> String,
        commands: &mut Vec<Command>,
    ) {
        let note = snapshot.note_state.as_ref();
        let beat = snapshot.beat_state.clone().unwrap_or_else(no_beat);
        let has_notes = !snapshot.note_targets.is_empty();
        let has_beats = !snapshot.beats.is_empty();
        // The bend and whammy tiles open their editors.
        let mut open = None;
        let mut row = |ui: &mut egui::Ui, items: &[FxItem], commands: &mut Vec<Command>| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 3.0);
                for item in items {
                    let enabled = if let Fx::Accidental(accidental) = item.fx {
                        let notes = &snapshot.target_states;
                        notes.iter().any(|note| note.takes(accidental))
                    } else if item.fx.on_note() {
                        has_notes
                    } else {
                        has_beats && (snapshot.stems_turn || !item.fx.turns_stem())
                    };
                    let label = if item.fx == Fx::AnyHarmonic {
                        "Harmonic"
                    } else {
                        item.action.label()
                    };
                    let tip = if enabled {
                        format!("{label}{}", hint(item.action))
                    } else if has_notes && item.fx.on_note() {
                        format!(
                            "{label}{}\nNo letter gives this pitch with it.",
                            hint(item.action)
                        )
                    } else if item.fx.on_note() {
                        format!(
                            "{label}{}\nPut the cursor on a note first.",
                            hint(item.action)
                        )
                    } else if has_beats {
                        format!(
                            "{label}{}\nTablature stems keep their side. Show standard \
                             notation to turn a stem.",
                            hint(item.action)
                        )
                    } else {
                        format!(
                            "{label}{}\nPut the cursor on a beat first.",
                            hint(item.action)
                        )
                    };
                    let on = is_on_for_targets(item.fx, snapshot);
                    // These tiles open a dialog; the others toggle the effect. The dialog
                    // tiles carry the corner mark.
                    let opens = item.fx.stroke_target().is_some()
                        || matches!(
                            item.fx,
                            Fx::Bend
                                | Fx::Whammy
                                | Fx::AnyHarmonic
                                | Fx::Grace
                                | Fx::Trill
                                | Fx::Tremolo
                                | Fx::FingerLeft
                                | Fx::FingerRight
                                | Fx::ChordDiagram
                                | Fx::Barre
                                | Fx::Rasgueado
                        );
                    let response = if opens {
                        let open = self.shows(item.fx);
                        tiles::window_tile(ui, item.face, on, open, enabled, label, &tip)
                    } else {
                        tiles::tile(ui, item.face, on, enabled, label, &tip)
                    };
                    if response.clicked() {
                        if opens {
                            open = Some(item.fx);
                        } else {
                            commands.extend(fx_commands(item.fx, snapshot));
                        }
                    }
                }
            });
        };
        style::section(ui, "note_effects", "Techniques", |ui| {
            row(ui, NOTE_ITEMS, commands);
            row(ui, SLIDE_ITEMS, commands);
            row(ui, PITCH_ITEMS, commands);
            if let Some(state) = note
                && let Some(bend) = &state.bend
            {
                ui.label(
                    egui::RichText::new(format!(
                        "Bend {} · {}",
                        bend_name(bend.kind),
                        quarter_tones(bend)
                    ))
                    .weak(),
                );
            }
            if let Some(shape) = &beat.whammy {
                ui.label(
                    egui::RichText::new(format!("Whammy · {}", quarter_tones_shape(&shape.points)))
                        .weak(),
                );
            }
        });
        style::section(ui, "beat_effects", "Strokes and beat", |ui| {
            row(ui, BEAT_ITEMS, commands);
        });
        style::section(ui, "writing", "Notation", |ui| {
            let shown = super::edit_palette::voice_row(ui, snapshot, voices, hint, commands);
            row(ui, WRITING_ITEMS, commands);
            row(ui, ACCIDENTAL_ITEMS, commands);
            super::edit_palette::string_tiles(ui, snapshot, shown, hint, commands);
        });
        match open {
            Some(fx) if self.shows(fx) => self.close(fx),
            Some(Fx::Bend) => self.open_bend(snapshot),
            Some(Fx::Whammy) => self.open_whammy(snapshot),
            Some(Fx::AnyHarmonic) => self.open_harmonic(snapshot),
            Some(Fx::Grace) => self.open_grace(snapshot),
            Some(Fx::Trill) => self.open_trill(snapshot),
            Some(Fx::Tremolo) => self.open_tremolo(snapshot),
            Some(Fx::FingerLeft) => self.open_finger(snapshot, Hand::Left),
            Some(Fx::FingerRight) => self.open_finger(snapshot, Hand::Right),
            Some(Fx::ChordDiagram) => self.open_chord(snapshot),
            Some(Fx::Barre) => self.open_barre(snapshot),
            Some(Fx::Rasgueado) => self.open_rasgueado(snapshot),
            Some(fx) if fx.stroke_target().is_some() => {
                if let Some((kind, direction)) = fx.stroke_target() {
                    self.open_stroke(snapshot, kind, direction);
                }
            }
            _ => {}
        }
    }
}

/// Adds one effect to every note.
fn apply_note(
    commands: &mut Vec<Command>,
    targets: &[(BeatPosition, StringNumber)],
    effect: NoteEffect,
) {
    for (at, string) in targets {
        commands.push(Command::SetNoteEffect {
            at: *at,
            string: *string,
            effect: effect.clone(),
        });
    }
}

/// Adds one effect to every beat.
fn apply_beat(commands: &mut Vec<Command>, beats: &[BeatPosition], effect: BeatEffect) {
    for at in beats {
        commands.push(Command::SetBeatEffect {
            at: *at,
            effect: effect.clone(),
        });
    }
}

/// A full-step bend, like the editor's "Bend" preset: up to 4 quarter tones by the middle
/// of the note, then held.
fn default_bend() -> Vec<BendPoint> {
    vec![
        BendPoint {
            position: 0,
            value: 0,
        },
        BendPoint {
            position: 6,
            value: 4,
        },
        BendPoint {
            position: 12,
            value: 4,
        },
    ]
}

/// A dip of two steps, like the editor's "Dip" preset.
fn default_whammy() -> Vec<BendPoint> {
    vec![
        BendPoint {
            position: 0,
            value: 0,
        },
        BendPoint {
            position: 6,
            value: -8,
        },
        BendPoint {
            position: 12,
            value: 0,
        },
    ]
}

fn bend_name(kind: BendKind) -> &'static str {
    match kind {
        BendKind::Up => "up",
        BendKind::Release => "release",
    }
}

fn quarter_tones(bend: &BendShape) -> String {
    let highest = bend
        .points
        .iter()
        .map(|point| point.value)
        .max_by_key(|value| value.unsigned_abs())
        .unwrap_or(0);
    format!("{} quarter tones", highest)
}

fn quarter_tones_shape(points: &[BendPoint]) -> String {
    let highest = points
        .iter()
        .map(|point| point.value)
        .max_by_key(|value| value.unsigned_abs())
        .unwrap_or(0);
    format!("{highest} quarter tones")
}
