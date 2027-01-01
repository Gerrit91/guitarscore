//! Interactive actions: what a key press (or a menu entry) asks the editor to do. Unlike a
//! [`crate::Command`], an action has no explicit position; it works at the cursor. One action
//! may run one model command, move the cursor, or ask the application for something
//! (play, save) that the editor itself cannot do.
//!
//! The ids are the ones the keymap file binds keys to (`docs/workflow.md`).

use std::fmt;

use gscore_model::VoiceIndex;

/// What an action id stands for. `EnterFret` takes its digit from the key that was typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ActionId {
    /// Move to the previous beat (into the previous measure at its start).
    CursorLeft,
    /// Move to the next beat; at the end of an unfinished measure, add a rest beat; at the
    /// end of the last measure, add a measure.
    CursorRight,
    /// Move to the next higher string (towards string 1).
    CursorUpString,
    /// Move to the next lower string.
    CursorDownString,
    /// On standard notation, move to the next line or space up and leave the note where it
    /// is; on the tablature as `CursorUpString`.
    CursorLineUp,
    /// The same down.
    CursorLineDown,
    /// Write the note of the cursor's line (standard notation).
    EnterNote,
    /// Move to the first beat of the previous measure.
    PreviousMeasure,
    /// Move to the first beat of the next measure.
    NextMeasure,
    /// Move to the first bar of the previous section (the current section's start when the
    /// cursor is inside one). Guitar Pro's Previous Section.
    PreviousSection,
    /// Move to the first bar of the next section. Guitar Pro's Next Section.
    NextSection,
    /// Show the previous track of the song, at the same time in the bar.
    PreviousTrack,
    /// Show the next track of the song, at the same time in the bar.
    NextTrack,
    /// Move to the first beat of the track (the start of the song).
    CursorHome,
    /// Move to the last beat of the track's last measure (its start when it is empty).
    CursorEnd,
    /// Move to the first beat of the cursor's measure (its start when it is empty).
    CursorMeasureStart,
    /// Move to the last beat of the cursor's measure (its start when it is empty).
    CursorMeasureEnd,
    /// Select every bar of the song, in every track.
    SelectAll,
    /// Extend the beat selection to the first beat of the track.
    SelectHome,
    /// Extend the beat selection to the last beat of the track.
    SelectEnd,
    /// Type a fret digit on the cursor's string; a second digit soon after makes two-digit
    /// frets.
    EnterFret,
    /// Remove the note on the cursor's string.
    ClearNote,
    /// Halve the beat's note value (a quarter becomes an eighth).
    DurationShorter,
    /// Double the beat's note value (a quarter becomes a half).
    DurationLonger,
    /// Insert a rest beat before the cursor.
    InsertBeat,
    /// Delete what the cursor is on: the note on its string, or the whole beat when that
    /// string has none.
    Delete,
    /// Remove the beat at the cursor.
    DeleteBeat,
    /// Insert a measure before the cursor's measure, in every track.
    InsertMeasure,
    /// Remove the cursor's measure from every track.
    DeleteMeasure,
    /// Copy the selection.
    Copy,
    /// Copy the selected bars from every track, whatever track the selection is in.
    CopyAllTracks,
    /// Cut the selection.
    Cut,
    /// Paste at the cursor.
    Paste,
    /// Paste the copied bars before or after the selection, asking which first.
    PasteAround,
    /// Undo the last edit.
    Undo,
    /// Redo the last undone edit.
    Redo,
    /// Start or pause playback.
    PlayPause,
    /// Play from the song's first beat, wherever the cursor or a selection is.
    PlayFromStart,
    /// Stop playback.
    Stop,
    /// Save the file.
    Save,
    /// Save every tab with unsaved changes, one at a time.
    SaveAll,
    /// Close every tab, asking about unsaved changes.
    CloseAll,
    /// Show the next tab.
    NextTab,
    /// Show the previous tab.
    PreviousTab,
    /// Extend the beat selection one beat to the left (the cursor moves with it).
    SelectLeft,
    /// Extend the beat selection one beat to the right (the cursor moves with it).
    SelectRight,
    /// Select the cursor's whole beat (every string).
    SelectBeat,
    /// Extend the beat selection to the line above: the beat at the same place on the
    /// system before (the page's layout decides; see [`crate::Request::SelectLine`]).
    /// With nothing selected, it first selects the cursor's whole beat.
    SelectLineUp,
    /// Extend the beat selection to the line below.
    SelectLineDown,
    /// Palette: Whole note.
    NoteWhole,
    /// Palette: Half note.
    NoteHalf,
    /// Palette: Quarter note.
    NoteQuarter,
    /// Palette: Eighth note.
    NoteEighth,
    /// Palette: 16th note.
    NoteSixteenth,
    /// Palette: 32nd note.
    NoteThirtySecond,
    /// Palette: 64th note.
    NoteSixtyFourth,
    /// Palette: Dotted.
    ToggleDot,
    /// Palette: Double dotted.
    ToggleDoubleDot,
    /// Palette: Triplet.
    TupletThree,
    /// Palette: Quintuplet (5:4).
    TupletFive,
    /// Palette: Septuplet (7:4).
    TupletSeven,
    /// Palette: Sextuplet (6:4).
    TupletSix,
    /// Palette: any tuplet (opens the tuplet dialog).
    TupletOther,
    /// Palette: Rest.
    MakeRest,
    /// Palette: Tie.
    ToggleTie,
    /// Palette: tie the whole beat to the previous one.
    TieBeat,
    /// The cursor's note, or the selected ones, to the higher string at the same pitch.
    NoteToHigherString,
    /// The same to the lower string.
    NoteToLowerString,
    /// The cursor's note, or the selected ones, to the higher string on the same fret.
    FretToHigherString,
    /// The same to the lower string.
    FretToLowerString,
    /// Write in voice 1: the cursor goes to it.
    VoiceOne,
    /// Write in voice 2: the cursor goes to it.
    VoiceTwo,
    /// Write in voice 3: the cursor goes to it.
    VoiceThree,
    /// Write in voice 4: the cursor goes to it.
    VoiceFour,
    /// Move the cursor's note, or the selected ones, to voice 1.
    MoveToVoiceOne,
    /// Move the cursor's note, or the selected ones, to voice 2.
    MoveToVoiceTwo,
    /// Move the cursor's note, or the selected ones, to voice 3.
    MoveToVoiceThree,
    /// Move the cursor's note, or the selected ones, to voice 4.
    MoveToVoiceFour,
    /// Swap the cursor's voice with voice 1 in its bar or the selected bars.
    SwapWithVoiceOne,
    /// Swap the cursor's voice with voice 2 in its bar or the selected bars.
    SwapWithVoiceTwo,
    /// Swap the cursor's voice with voice 3 in its bar or the selected bars.
    SwapWithVoiceThree,
    /// Swap the cursor's voice with voice 4 in its bar or the selected bars.
    SwapWithVoiceFour,
    /// Guitar Pro's multivoice mode: every voice black and open to edits, or only one.
    ToggleMultivoice,
    /// Palette: text written above the beat (opens the beat text dialog).
    EditBeatText,
    /// Palette: name the section that starts at the cursor's bar (opens the section
    /// dialog; the title is blank when the bar starts none). Guitar Pro's Edit Section.
    EditSection,
    /// Palette: the bar's key signature (opens the key dialog). Guitar Pro's Key signature.
    KeySignature,
    /// Palette: the bar's time signature (opens the time dialog). Guitar Pro's Time signature.
    TimeSignature,
    /// Palette: a fermata on the bar (opens the fermata dialog). Guitar Pro's Fermata.
    Fermata,
    /// Palette: lyrics (opens the lyrics dialog).
    EditLyrics,
    /// Palette: chord diagram (opens the chord diagram dialog).
    EditChordDiagram,
    /// Palette: left-hand fingering (opens the fingering dialog).
    EditLeftFinger,
    /// Palette: right-hand fingering (opens the fingering dialog).
    EditRightFinger,
    /// Palette: Dead note.
    ToggleDeadNote,
    /// Palette: Ghost note.
    ToggleGhostNote,
    /// Palette: Hammer-on / pull-off.
    ToggleHammer,
    /// Palette: Shift slide.
    ToggleShiftSlide,
    /// Palette: Legato slide.
    ToggleLegatoSlide,
    /// Palette: Slide in from below.
    ToggleSlideInBelow,
    /// Palette: Slide in from above.
    ToggleSlideInAbove,
    /// Palette: Slide out downwards.
    ToggleSlideOutDown,
    /// Palette: Slide out upwards.
    ToggleSlideOutUp,
    /// Palette: Bend.
    ToggleBend,
    /// Palette: Vibrato.
    ToggleVibrato,
    /// Palette: Wide vibrato.
    ToggleWideVibrato,
    /// Palette: Accent.
    ToggleAccent,
    /// Palette: Heavy accent.
    ToggleHeavyAccent,
    /// Palette: Staccato.
    ToggleStaccato,
    /// Palette: Palm mute.
    TogglePalmMute,
    /// Palette: Let ring.
    ToggleLetRing,
    /// Palette: Trill.
    ToggleTrill,
    /// Palette: Tremolo picking.
    ToggleTremoloPicking,
    /// Palette: Grace note (opens the grace note dialog).
    GraceNote,
    /// Palette: Natural harmonic.
    ToggleNaturalHarmonic,
    /// Palette: Artificial harmonic.
    ToggleArtificialHarmonic,
    /// Palette: Tapped harmonic.
    ToggleTappedHarmonic,
    /// Palette: Pinch harmonic.
    TogglePinchHarmonic,
    /// Palette: Semi harmonic.
    ToggleSemiHarmonic,
    /// Palette: Pick downstroke.
    TogglePickDown,
    /// Palette: Pick upstroke.
    TogglePickUp,
    /// Palette: Brush (strum) down.
    ToggleBrushDown,
    /// Palette: Brush (strum) up.
    ToggleBrushUp,
    /// Palette: Tapping.
    ToggleTapping,
    /// Palette: Slap.
    ToggleSlapping,
    /// Palette: Pop.
    TogglePopping,
    /// Palette: Fade in.
    ToggleFadeIn,
    /// Palette: Fade out.
    ToggleFadeOut,
    /// Palette: Volume swell (in and out again).
    ToggleVolumeSwell,
    /// Palette: Crescendo (a hairpin over the selected beats).
    ToggleCrescendo,
    /// Palette: Decrescendo.
    ToggleDecrescendo,
    /// Palette: 8va (sounds an octave higher than written).
    ToggleOttava,
    /// Palette: 8vb (sounds an octave lower than written).
    ToggleOttavaBassa,
    /// Palette: 15ma (sounds two octaves higher than written).
    ToggleQuindicesima,
    /// Palette: 15mb (sounds two octaves lower than written).
    ToggleQuindicesimaBassa,
    /// Palette: Whammy bar.
    ToggleWhammy,
    /// Palette: Legato (beat slur).
    ToggleLegato,
    /// Palette: Beat vibrato.
    ToggleBeatVibrato,
    /// Palette: Arpeggio (rolled chord) down.
    ToggleArpeggioDown,
    /// Palette: Arpeggio (rolled chord) up.
    ToggleArpeggioUp,
    /// Palette: Dead slapped beat.
    ToggleDeadSlapped,
    /// Palette: Rasgueado.
    ToggleRasgueado,
    /// Palette: the sign for an open wah pedal.
    ToggleWahOpen,
    /// Palette: the sign for a closed wah pedal.
    ToggleWahClosed,
    /// Palette: a mordent with the note above.
    ToggleUpperMordent,
    /// Palette: a mordent with the note below.
    ToggleLowerMordent,
    /// Palette: a turn, from the note above.
    ToggleTurn,
    /// Palette: a turn from the note below.
    ToggleInvertedTurn,
    /// Palette: the sign of a golpe with a finger.
    ToggleGolpeFinger,
    /// Palette: the sign of a golpe with the thumb.
    ToggleGolpeThumb,
    /// Palette: a barre over the beats (opens the barre window).
    EditBarre,
    /// Palette: hold the sustain pedal over the selected beats.
    ToggleSustainPedal,
    /// Palette: write the time the beat is played at over it.
    ToggleTimer,
    /// Palette: a yellow color behind the selected beats or the note.
    HighlightYellow,
    /// Palette: a orange color behind the selected beats or the note.
    HighlightOrange,
    /// Palette: a red color behind the selected beats or the note.
    HighlightRed,
    /// Palette: a green color behind the selected beats or the note.
    HighlightGreen,
    /// Palette: a blue color behind the selected beats or the note.
    HighlightBlue,
    /// Palette: a purple color behind the selected beats or the note.
    HighlightPurple,
    /// Palette: no color there.
    RemoveHighlight,
    /// Show the highlights on the page and in print, or hide them.
    ToggleHighlightsShown,
    /// Palette: write the beat as a slash.
    ToggleSlashed,
    /// Palette: the beat's stem up, or as the notes decide.
    ToggleStemUp,
    /// Palette: the beat's stem down, or as the notes decide.
    ToggleStemDown,
    /// Palette: join the beam to the next beat.
    ToggleBeamJoin,
    /// Palette: break the beam after the beat.
    ToggleBeamSplit,
    /// Palette: break the beams after the first one.
    ToggleBeamSplitSecondary,
    /// Palette: write the note with another accidental (F sharp as G flat).
    ChangeAccidental,
    /// Palette: write the note with a sharp.
    ToggleSharp,
    /// Palette: write the note with a flat.
    ToggleFlat,
    /// Palette: write the note without a sharp or flat.
    ToggleNatural,
    /// Palette: write the note with a double sharp.
    ToggleDoubleSharp,
    /// Palette: write the note with a double flat.
    ToggleDoubleFlat,
    /// Palette: Left-hand tap.
    ToggleLeftHandTap,
    /// Palette: Circled string number.
    ToggleStringNumber,
    /// Palette: Pick slide down.
    TogglePickSlideDown,
    /// Palette: Pick slide up.
    TogglePickSlideUp,
    /// Palette: Trill with a fret and speed (opens the trill dialog).
    TrillOther,
    /// Palette: Tremolo picking at a chosen speed (opens the tremolo dialog).
    TremoloOther,
    /// Zoom in.
    ZoomIn,
    /// Zoom out.
    ZoomOut,
    /// Back to actual size.
    ZoomReset,
    /// Switch the window to full screen and back.
    ToggleFullscreen,
    /// In the diff view, choose the previous changed, inserted or removed bar.
    PreviousChange,
    /// In the diff view, choose the next changed, inserted or removed bar.
    NextChange,
    /// Show the mixer in the bottom panel instead of the measure grid, and back.
    ToggleMixer,
    /// Open the Sound automation window: a track's sounds and the switches between them.
    SoundAutomation,
    /// Guitar Pro's design mode: dashed guides and drag handles over the page's layout.
    ToggleDesignMode,
    /// Clear the bar widths, moved beats and moved marks the design mode made in the song.
    ResetDesign,
    /// Add a track below the cursor's (opens the new track dialog).
    AddTrack,
    /// Switch between the practice view (phones and tablets) and the full interface.
    TogglePracticeView,
    /// Scroll the score back by one view (up, or left in the horizontal views); the cursor
    /// stays.
    ScrollPageUp,
    /// Scroll the score on by one view (down, or right in the horizontal views); the
    /// cursor stays.
    ScrollPageDown,
    /// Play the song a semitone higher (the written notes stay).
    TransposeUpSemitone,
    /// Play the song a semitone lower (the written notes stay).
    TransposeDownSemitone,
    /// Play the song an octave higher (the written notes stay).
    TransposeUpOctave,
    /// Play the song an octave lower (the written notes stay).
    TransposeDownOctave,
    /// Switch the song's transposition on or off (a listening aid).
    ToggleTransposition,
    /// Show every track of the song together, or only the cursor's track again.
    ToggleMultitrack,
    /// Open the edit history window.
    ShowHistory,
    /// Start a new song.
    NewSong,
    /// Open a file.
    OpenFile,
    /// Save under another name.
    SaveAs,
    /// Print the score.
    Print,
    /// Open the settings window.
    OpenSettings,
    /// Find and run an action by name.
    CommandPalette,
    /// Close the active tab (asking about unsaved changes first).
    CloseTab,
    /// Quit the app (asking about unsaved changes first).
    Quit,
    /// Switch step entry on or off: every note or chord entered moves the cursor on.
    ToggleStepEntry,
    /// Step entry: leave the mode (the step-entry keys only).
    LeaveStepEntry,
    /// Step entry: a note by its name (`c` to `b`), on the string the fingering picks; the
    /// letter comes from the key, as `enter_fret`'s digit does.
    StepNote,
    /// Step entry: a note by its name added to the beat entered last (a chord).
    StepChordNote,
    /// Step entry: a fret on the cursor's string that keeps the beat open for more notes
    /// (a chord); the digit comes from the key.
    EnterChordFret,
    /// Step entry: a rest of the entry length.
    StepRest,
    /// Step entry: the note entered last a semitone higher.
    StepSemitoneUp,
    /// Step entry: the note entered last a semitone lower.
    StepSemitoneDown,
    /// Step entry: the note entered last an octave higher.
    StepOctaveUp,
    /// Step entry: the note entered last an octave lower.
    StepOctaveDown,
    /// Step entry: the note entered last on the next higher string with the same pitch.
    StepStringUp,
    /// Step entry: the note entered last on the next lower string with the same pitch.
    StepStringDown,
}

/// What an action does with the voices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceAction {
    /// The cursor goes to this voice.
    Choose(VoiceIndex),
    /// Notes go to this voice.
    Move(VoiceIndex),
    /// The cursor's voice and this one are swapped.
    Swap(VoiceIndex),
    /// Every voice is open to edits, or only the cursor's.
    Multivoice,
}

impl ActionId {
    /// How this action moves notes to the string beside theirs, if it does.
    pub fn string_step(self) -> Option<gscore_model::StringStep> {
        use gscore_model::StringStep;
        Some(match self {
            ActionId::NoteToHigherString => StringStep::HIGHER,
            ActionId::NoteToLowerString => StringStep::LOWER,
            ActionId::FretToHigherString => StringStep::HIGHER.on_same_fret(),
            ActionId::FretToLowerString => StringStep::LOWER.on_same_fret(),
            _ => return None,
        })
    }

    /// What this action does with the voices, if it is about them.
    pub fn voice_action(self) -> Option<VoiceAction> {
        Some(match self {
            ActionId::VoiceOne => VoiceAction::Choose(VoiceIndex::new(0)),
            ActionId::VoiceTwo => VoiceAction::Choose(VoiceIndex::new(1)),
            ActionId::VoiceThree => VoiceAction::Choose(VoiceIndex::new(2)),
            ActionId::VoiceFour => VoiceAction::Choose(VoiceIndex::new(3)),
            ActionId::MoveToVoiceOne => VoiceAction::Move(VoiceIndex::new(0)),
            ActionId::MoveToVoiceTwo => VoiceAction::Move(VoiceIndex::new(1)),
            ActionId::MoveToVoiceThree => VoiceAction::Move(VoiceIndex::new(2)),
            ActionId::MoveToVoiceFour => VoiceAction::Move(VoiceIndex::new(3)),
            ActionId::SwapWithVoiceOne => VoiceAction::Swap(VoiceIndex::new(0)),
            ActionId::SwapWithVoiceTwo => VoiceAction::Swap(VoiceIndex::new(1)),
            ActionId::SwapWithVoiceThree => VoiceAction::Swap(VoiceIndex::new(2)),
            ActionId::SwapWithVoiceFour => VoiceAction::Swap(VoiceIndex::new(3)),
            ActionId::ToggleMultivoice => VoiceAction::Multivoice,
            _ => return None,
        })
    }

    /// True for the actions bound only while step entry is on: their keys (letters among
    /// them) run other actions otherwise.
    pub fn step_entry_only(self) -> bool {
        matches!(
            self,
            ActionId::LeaveStepEntry
                | ActionId::StepNote
                | ActionId::StepChordNote
                | ActionId::EnterChordFret
                | ActionId::StepRest
                | ActionId::StepSemitoneUp
                | ActionId::StepSemitoneDown
                | ActionId::StepOctaveUp
                | ActionId::StepOctaveDown
                | ActionId::StepStringUp
                | ActionId::StepStringDown
        )
    }

    /// True for actions whose keys are fixed because the key is their parameter: the
    /// digits of `enter_fret` and `enter_chord_fret`, the letters of `step_note` and
    /// `step_chord_note`. They cannot be rebound one key at a time.
    pub fn has_fixed_keys(self) -> bool {
        matches!(
            self,
            ActionId::EnterFret
                | ActionId::EnterChordFret
                | ActionId::StepNote
                | ActionId::StepChordNote
        )
    }

    /// True for the edit palette's actions (note values, rests, ties, effects). The app runs
    /// them like a click on their palette tile; the editor itself does nothing for them.
    pub fn is_palette(self) -> bool {
        matches!(
            self,
            ActionId::NoteWhole
                | ActionId::NoteHalf
                | ActionId::NoteQuarter
                | ActionId::NoteEighth
                | ActionId::NoteSixteenth
                | ActionId::NoteThirtySecond
                | ActionId::NoteSixtyFourth
                | ActionId::ToggleDot
                | ActionId::ToggleDoubleDot
                | ActionId::TupletThree
                | ActionId::TupletFive
                | ActionId::TupletSeven
                | ActionId::TupletSix
                | ActionId::TupletOther
                | ActionId::MakeRest
                | ActionId::ToggleTie
                | ActionId::TieBeat
                | ActionId::NoteToHigherString
                | ActionId::NoteToLowerString
                | ActionId::FretToHigherString
                | ActionId::FretToLowerString
                | ActionId::EditBeatText
                | ActionId::EditSection
                | ActionId::KeySignature
                | ActionId::TimeSignature
                | ActionId::Fermata
                | ActionId::EditLyrics
                | ActionId::EditChordDiagram
                | ActionId::EditLeftFinger
                | ActionId::EditRightFinger
                | ActionId::ToggleDeadNote
                | ActionId::ToggleGhostNote
                | ActionId::ToggleHammer
                | ActionId::ToggleShiftSlide
                | ActionId::ToggleLegatoSlide
                | ActionId::ToggleSlideInBelow
                | ActionId::ToggleSlideInAbove
                | ActionId::ToggleSlideOutDown
                | ActionId::ToggleSlideOutUp
                | ActionId::ToggleBend
                | ActionId::ToggleVibrato
                | ActionId::ToggleWideVibrato
                | ActionId::ToggleAccent
                | ActionId::ToggleHeavyAccent
                | ActionId::ToggleStaccato
                | ActionId::TogglePalmMute
                | ActionId::ToggleLetRing
                | ActionId::ToggleTrill
                | ActionId::ToggleTremoloPicking
                | ActionId::GraceNote
                | ActionId::ToggleNaturalHarmonic
                | ActionId::ToggleArtificialHarmonic
                | ActionId::ToggleTappedHarmonic
                | ActionId::TogglePinchHarmonic
                | ActionId::ToggleSemiHarmonic
                | ActionId::TogglePickDown
                | ActionId::TogglePickUp
                | ActionId::ToggleBrushDown
                | ActionId::ToggleBrushUp
                | ActionId::ToggleTapping
                | ActionId::ToggleSlapping
                | ActionId::TogglePopping
                | ActionId::ToggleFadeIn
                | ActionId::ToggleFadeOut
                | ActionId::ToggleVolumeSwell
                | ActionId::ToggleCrescendo
                | ActionId::ToggleDecrescendo
                | ActionId::ToggleOttava
                | ActionId::ToggleOttavaBassa
                | ActionId::ToggleQuindicesima
                | ActionId::ToggleQuindicesimaBassa
                | ActionId::ToggleWhammy
                | ActionId::ToggleLegato
                | ActionId::ToggleBeatVibrato
                | ActionId::ToggleArpeggioDown
                | ActionId::ToggleArpeggioUp
                | ActionId::ToggleDeadSlapped
                | ActionId::ToggleRasgueado
                | ActionId::ToggleWahOpen
                | ActionId::ToggleWahClosed
                | ActionId::ToggleUpperMordent
                | ActionId::ToggleLowerMordent
                | ActionId::ToggleTurn
                | ActionId::ToggleInvertedTurn
                | ActionId::ToggleGolpeFinger
                | ActionId::ToggleGolpeThumb
                | ActionId::EditBarre
                | ActionId::ToggleSustainPedal
                | ActionId::ToggleTimer
                | ActionId::HighlightYellow
                | ActionId::HighlightOrange
                | ActionId::HighlightRed
                | ActionId::HighlightGreen
                | ActionId::HighlightBlue
                | ActionId::HighlightPurple
                | ActionId::RemoveHighlight
                | ActionId::ToggleSlashed
                | ActionId::ToggleStemUp
                | ActionId::ToggleStemDown
                | ActionId::ToggleBeamJoin
                | ActionId::ToggleBeamSplit
                | ActionId::ToggleBeamSplitSecondary
                | ActionId::ChangeAccidental
                | ActionId::ToggleSharp
                | ActionId::ToggleFlat
                | ActionId::ToggleNatural
                | ActionId::ToggleDoubleSharp
                | ActionId::ToggleDoubleFlat
                | ActionId::ToggleLeftHandTap
                | ActionId::ToggleStringNumber
                | ActionId::TogglePickSlideDown
                | ActionId::TogglePickSlideUp
                | ActionId::TrillOther
                | ActionId::TremoloOther
        )
    }
}

/// An action id with its text form and a label for menus and help.
#[derive(Debug, Clone, Copy)]
pub struct ActionInfo {
    /// The action.
    pub action: ActionId,
    /// The id the keymap file uses.
    pub id: &'static str,
    /// A short, imperative label.
    pub label: &'static str,
}

/// Every action, in the order help lists them.
pub const ACTIONS: &[ActionInfo] = &[
    info(ActionId::CursorLeft, "cursor_left", "Previous beat"),
    info(ActionId::CursorRight, "cursor_right", "Next beat"),
    info(
        ActionId::CursorUpString,
        "cursor_up_string",
        "Higher string",
    ),
    info(
        ActionId::CursorDownString,
        "cursor_down_string",
        "Lower string",
    ),
    info(
        ActionId::CursorLineUp,
        "cursor_line_up",
        "Cursor up without the note",
    ),
    info(
        ActionId::CursorLineDown,
        "cursor_line_down",
        "Cursor down without the note",
    ),
    info(ActionId::EnterNote, "enter_note", "Enter note"),
    info(
        ActionId::PreviousMeasure,
        "previous_measure",
        "Previous measure",
    ),
    info(ActionId::NextMeasure, "next_measure", "Next measure"),
    info(
        ActionId::PreviousSection,
        "previous_section",
        "Previous section",
    ),
    info(ActionId::NextSection, "next_section", "Next section"),
    info(ActionId::PreviousTrack, "previous_track", "Previous track"),
    info(ActionId::NextTrack, "next_track", "Next track"),
    info(ActionId::CursorHome, "cursor_home", "Start of track"),
    info(ActionId::CursorEnd, "cursor_end", "End of track"),
    info(
        ActionId::CursorMeasureStart,
        "cursor_measure_start",
        "Start of bar",
    ),
    info(
        ActionId::CursorMeasureEnd,
        "cursor_measure_end",
        "End of bar",
    ),
    info(ActionId::SelectAll, "select_all", "Select all bars"),
    info(ActionId::SelectHome, "select_home", "Select to start"),
    info(ActionId::SelectEnd, "select_end", "Select to end"),
    info(ActionId::EnterFret, "enter_fret", "Enter fret"),
    info(ActionId::ClearNote, "clear_note", "Clear note"),
    info(
        ActionId::DurationShorter,
        "duration_shorter",
        "Shorter note",
    ),
    info(ActionId::DurationLonger, "duration_longer", "Longer note"),
    info(ActionId::InsertBeat, "insert_beat", "Insert beat"),
    info(ActionId::Delete, "delete", "Delete note or beat"),
    info(ActionId::DeleteBeat, "delete_beat", "Delete beat"),
    info(ActionId::InsertMeasure, "insert_measure", "Insert measure"),
    info(ActionId::DeleteMeasure, "delete_measure", "Delete measure"),
    info(ActionId::Copy, "copy", "Copy"),
    info(
        ActionId::CopyAllTracks,
        "copy_all_tracks",
        "Copy every track's bars",
    ),
    info(ActionId::Cut, "cut", "Cut"),
    info(ActionId::Paste, "paste", "Paste"),
    info(
        ActionId::PasteAround,
        "paste_around",
        "Paste before or after…",
    ),
    info(ActionId::Undo, "undo", "Undo"),
    info(ActionId::Redo, "redo", "Redo"),
    info(ActionId::PlayPause, "play_pause", "Play/pause"),
    info(
        ActionId::PlayFromStart,
        "play_from_start",
        "Play from the beginning",
    ),
    info(ActionId::Stop, "stop", "Stop"),
    info(ActionId::Save, "save", "Save"),
    info(ActionId::SaveAll, "save_all", "Save All"),
    info(ActionId::NextTab, "next_tab", "Next tab"),
    info(ActionId::PreviousTab, "previous_tab", "Previous tab"),
    info(ActionId::CloseAll, "close_all", "Close all tabs"),
    info(ActionId::SelectLeft, "select_left", "Extend selection left"),
    info(
        ActionId::SelectRight,
        "select_right",
        "Extend selection right",
    ),
    info(ActionId::SelectBeat, "select_beat", "Select whole beat"),
    info(
        ActionId::SelectLineUp,
        "select_line_up",
        "Extend selection a line up",
    ),
    info(
        ActionId::SelectLineDown,
        "select_line_down",
        "Extend selection a line down",
    ),
    info(ActionId::NoteWhole, "note_whole", "Whole note"),
    info(ActionId::NoteHalf, "note_half", "Half note"),
    info(ActionId::NoteQuarter, "note_quarter", "Quarter note"),
    info(ActionId::NoteEighth, "note_eighth", "Eighth note"),
    info(ActionId::NoteSixteenth, "note_sixteenth", "16th note"),
    info(
        ActionId::NoteThirtySecond,
        "note_thirty_second",
        "32nd note",
    ),
    info(ActionId::NoteSixtyFourth, "note_sixty_fourth", "64th note"),
    info(ActionId::ToggleDot, "toggle_dot", "Dotted"),
    info(
        ActionId::ToggleDoubleDot,
        "toggle_double_dot",
        "Double dotted",
    ),
    info(ActionId::TupletThree, "tuplet_three", "Triplet"),
    info(ActionId::TupletFive, "tuplet_five", "Quintuplet (5:4)"),
    info(ActionId::TupletSeven, "tuplet_seven", "Septuplet (7:4)"),
    info(ActionId::TupletSix, "tuplet_six", "Sextuplet (6:4)"),
    info(ActionId::TupletOther, "tuplet_other", "Tuplet…"),
    info(ActionId::MakeRest, "make_rest", "Rest"),
    info(ActionId::ToggleTie, "toggle_tie", "Tie"),
    info(ActionId::TieBeat, "tie_beat", "Tie beat"),
    info(ActionId::VoiceOne, "voice_1", "Voice 1"),
    info(ActionId::VoiceTwo, "voice_2", "Voice 2"),
    info(ActionId::VoiceThree, "voice_3", "Voice 3"),
    info(ActionId::VoiceFour, "voice_4", "Voice 4"),
    info(
        ActionId::MoveToVoiceOne,
        "move_to_voice_1",
        "Move to voice 1",
    ),
    info(
        ActionId::MoveToVoiceTwo,
        "move_to_voice_2",
        "Move to voice 2",
    ),
    info(
        ActionId::MoveToVoiceThree,
        "move_to_voice_3",
        "Move to voice 3",
    ),
    info(
        ActionId::MoveToVoiceFour,
        "move_to_voice_4",
        "Move to voice 4",
    ),
    info(
        ActionId::SwapWithVoiceOne,
        "swap_with_voice_1",
        "Swap with voice 1",
    ),
    info(
        ActionId::SwapWithVoiceTwo,
        "swap_with_voice_2",
        "Swap with voice 2",
    ),
    info(
        ActionId::SwapWithVoiceThree,
        "swap_with_voice_3",
        "Swap with voice 3",
    ),
    info(
        ActionId::SwapWithVoiceFour,
        "swap_with_voice_4",
        "Swap with voice 4",
    ),
    info(
        ActionId::ToggleMultivoice,
        "toggle_multivoice",
        "Multi-voice editing",
    ),
    info(
        ActionId::NoteToHigherString,
        "note_to_higher_string",
        "Move to the higher string",
    ),
    info(
        ActionId::NoteToLowerString,
        "note_to_lower_string",
        "Move to the lower string",
    ),
    info(
        ActionId::FretToHigherString,
        "fret_to_higher_string",
        "Move to the higher string, same fret",
    ),
    info(
        ActionId::FretToLowerString,
        "fret_to_lower_string",
        "Move to the lower string, same fret",
    ),
    info(ActionId::EditBeatText, "edit_beat_text", "Beat text…"),
    info(ActionId::EditSection, "edit_section", "Section…"),
    info(ActionId::KeySignature, "key_signature", "Key signature…"),
    info(ActionId::TimeSignature, "time_signature", "Time signature…"),
    info(ActionId::Fermata, "fermata", "Fermata…"),
    info(ActionId::EditLyrics, "edit_lyrics", "Lyrics…"),
    info(
        ActionId::EditChordDiagram,
        "edit_chord_diagram",
        "Chord diagram…",
    ),
    info(
        ActionId::EditLeftFinger,
        "edit_left_finger",
        "Left-hand fingering…",
    ),
    info(
        ActionId::EditRightFinger,
        "edit_right_finger",
        "Right-hand fingering…",
    ),
    info(ActionId::ToggleDeadNote, "toggle_dead_note", "Dead note"),
    info(ActionId::ToggleGhostNote, "toggle_ghost_note", "Ghost note"),
    info(
        ActionId::ToggleHammer,
        "toggle_hammer",
        "Hammer-on / pull-off",
    ),
    info(
        ActionId::ToggleShiftSlide,
        "toggle_shift_slide",
        "Shift slide",
    ),
    info(
        ActionId::ToggleLegatoSlide,
        "toggle_legato_slide",
        "Legato slide",
    ),
    info(
        ActionId::ToggleSlideInBelow,
        "toggle_slide_in_below",
        "Slide in from below",
    ),
    info(
        ActionId::ToggleSlideInAbove,
        "toggle_slide_in_above",
        "Slide in from above",
    ),
    info(
        ActionId::ToggleSlideOutDown,
        "toggle_slide_out_down",
        "Slide out downwards",
    ),
    info(
        ActionId::ToggleSlideOutUp,
        "toggle_slide_out_up",
        "Slide out upwards",
    ),
    info(ActionId::ToggleBend, "toggle_bend", "Bend"),
    info(ActionId::ToggleVibrato, "toggle_vibrato", "Vibrato"),
    info(
        ActionId::ToggleWideVibrato,
        "toggle_wide_vibrato",
        "Wide vibrato",
    ),
    info(ActionId::ToggleAccent, "toggle_accent", "Accent"),
    info(
        ActionId::ToggleHeavyAccent,
        "toggle_heavy_accent",
        "Heavy accent",
    ),
    info(ActionId::ToggleStaccato, "toggle_staccato", "Staccato"),
    info(ActionId::TogglePalmMute, "toggle_palm_mute", "Palm mute"),
    info(ActionId::ToggleLetRing, "toggle_let_ring", "Let ring"),
    info(ActionId::ToggleTrill, "toggle_trill", "Trill"),
    info(
        ActionId::ToggleTremoloPicking,
        "toggle_tremolo_picking",
        "Tremolo picking",
    ),
    info(ActionId::GraceNote, "grace_note", "Grace note"),
    info(
        ActionId::ToggleNaturalHarmonic,
        "toggle_natural_harmonic",
        "Natural harmonic",
    ),
    info(
        ActionId::ToggleArtificialHarmonic,
        "toggle_artificial_harmonic",
        "Artificial harmonic",
    ),
    info(
        ActionId::ToggleTappedHarmonic,
        "toggle_tapped_harmonic",
        "Tapped harmonic",
    ),
    info(
        ActionId::TogglePinchHarmonic,
        "toggle_pinch_harmonic",
        "Pinch harmonic",
    ),
    info(
        ActionId::ToggleSemiHarmonic,
        "toggle_semi_harmonic",
        "Semi harmonic",
    ),
    info(
        ActionId::TogglePickDown,
        "toggle_pick_down",
        "Pick downstroke",
    ),
    info(ActionId::TogglePickUp, "toggle_pick_up", "Pick upstroke"),
    info(
        ActionId::ToggleBrushDown,
        "toggle_brush_down",
        "Brush (strum) down",
    ),
    info(
        ActionId::ToggleBrushUp,
        "toggle_brush_up",
        "Brush (strum) up",
    ),
    info(ActionId::ToggleTapping, "toggle_tapping", "Tapping"),
    info(ActionId::ToggleSlapping, "toggle_slapping", "Slap"),
    info(ActionId::TogglePopping, "toggle_popping", "Pop"),
    info(ActionId::ToggleFadeIn, "toggle_fade_in", "Fade in"),
    info(ActionId::ToggleFadeOut, "toggle_fade_out", "Fade out"),
    info(
        ActionId::ToggleVolumeSwell,
        "toggle_volume_swell",
        "Volume swell",
    ),
    info(ActionId::ToggleCrescendo, "toggle_crescendo", "Crescendo"),
    info(
        ActionId::ToggleDecrescendo,
        "toggle_decrescendo",
        "Decrescendo",
    ),
    info(
        ActionId::ToggleOttava,
        "toggle_8va",
        "8va: written an octave lower",
    ),
    info(
        ActionId::ToggleOttavaBassa,
        "toggle_8vb",
        "8vb: written an octave higher",
    ),
    info(
        ActionId::ToggleQuindicesima,
        "toggle_15ma",
        "15ma: written two octaves lower",
    ),
    info(
        ActionId::ToggleQuindicesimaBassa,
        "toggle_15mb",
        "15mb: written two octaves higher",
    ),
    info(ActionId::ToggleWhammy, "toggle_whammy", "Whammy bar"),
    info(
        ActionId::ToggleLegato,
        "toggle_legato",
        "Legato (beat slur)",
    ),
    info(
        ActionId::ToggleBeatVibrato,
        "toggle_beat_vibrato",
        "Beat vibrato",
    ),
    info(
        ActionId::ToggleArpeggioDown,
        "toggle_arpeggio_down",
        "Arpeggio down",
    ),
    info(
        ActionId::ToggleArpeggioUp,
        "toggle_arpeggio_up",
        "Arpeggio up",
    ),
    info(
        ActionId::ToggleDeadSlapped,
        "toggle_dead_slapped",
        "Dead slapped",
    ),
    info(ActionId::ToggleRasgueado, "toggle_rasgueado", "Rasgueado…"),
    info(ActionId::ToggleWahOpen, "toggle_wah_open", "Wah open"),
    info(ActionId::ToggleWahClosed, "toggle_wah_closed", "Wah closed"),
    info(
        ActionId::ToggleUpperMordent,
        "toggle_upper_mordent",
        "Upper mordent",
    ),
    info(
        ActionId::ToggleLowerMordent,
        "toggle_lower_mordent",
        "Lower mordent",
    ),
    info(ActionId::ToggleTurn, "toggle_turn", "Turn"),
    info(
        ActionId::ToggleInvertedTurn,
        "toggle_inverted_turn",
        "Inverted turn",
    ),
    info(
        ActionId::ToggleGolpeFinger,
        "toggle_golpe_finger",
        "Golpe with a finger",
    ),
    info(
        ActionId::ToggleGolpeThumb,
        "toggle_golpe_thumb",
        "Golpe with the thumb",
    ),
    info(ActionId::EditBarre, "edit_barre", "Barre…"),
    info(
        ActionId::ToggleSustainPedal,
        "toggle_sustain_pedal",
        "Sustain pedal",
    ),
    info(ActionId::ToggleTimer, "toggle_timer", "Timer"),
    info(
        ActionId::HighlightYellow,
        "highlight_yellow",
        "Highlight yellow",
    ),
    info(
        ActionId::HighlightOrange,
        "highlight_orange",
        "Highlight orange",
    ),
    info(ActionId::HighlightRed, "highlight_red", "Highlight red"),
    info(
        ActionId::HighlightGreen,
        "highlight_green",
        "Highlight green",
    ),
    info(ActionId::HighlightBlue, "highlight_blue", "Highlight blue"),
    info(
        ActionId::HighlightPurple,
        "highlight_purple",
        "Highlight purple",
    ),
    info(
        ActionId::RemoveHighlight,
        "remove_highlight",
        "Remove highlight",
    ),
    info(
        ActionId::ToggleHighlightsShown,
        "toggle_highlights_shown",
        "Show highlights",
    ),
    info(ActionId::ToggleSlashed, "toggle_slashed", "Slash"),
    info(ActionId::ToggleStemUp, "toggle_stem_up", "Stem up"),
    info(ActionId::ToggleStemDown, "toggle_stem_down", "Stem down"),
    info(ActionId::ToggleBeamJoin, "toggle_beam_join", "Join beam"),
    info(ActionId::ToggleBeamSplit, "toggle_beam_split", "Break beam"),
    info(
        ActionId::ToggleBeamSplitSecondary,
        "toggle_beam_split_secondary",
        "Break inner beams",
    ),
    info(
        ActionId::ChangeAccidental,
        "change_accidental",
        "Change accidental",
    ),
    info(ActionId::ToggleSharp, "toggle_sharp", "Sharp"),
    info(ActionId::ToggleFlat, "toggle_flat", "Flat"),
    info(ActionId::ToggleNatural, "toggle_natural", "Natural"),
    info(
        ActionId::ToggleDoubleSharp,
        "toggle_double_sharp",
        "Double sharp",
    ),
    info(
        ActionId::ToggleDoubleFlat,
        "toggle_double_flat",
        "Double flat",
    ),
    info(
        ActionId::ToggleLeftHandTap,
        "toggle_left_hand_tap",
        "Left-hand tap",
    ),
    info(
        ActionId::ToggleStringNumber,
        "toggle_string_number",
        "String number",
    ),
    info(
        ActionId::TogglePickSlideDown,
        "toggle_pick_slide_down",
        "Pick slide down",
    ),
    info(
        ActionId::TogglePickSlideUp,
        "toggle_pick_slide_up",
        "Pick slide up",
    ),
    info(ActionId::TrillOther, "trill_other", "Trill…"),
    info(ActionId::TremoloOther, "tremolo_other", "Tremolo…"),
    info(ActionId::ZoomIn, "zoom_in", "Zoom in"),
    info(ActionId::ZoomOut, "zoom_out", "Zoom out"),
    info(ActionId::ZoomReset, "zoom_reset", "Actual size"),
    info(
        ActionId::ScrollPageUp,
        "scroll_page_up",
        "Scroll a page back",
    ),
    info(
        ActionId::ScrollPageDown,
        "scroll_page_down",
        "Scroll a page on",
    ),
    info(
        ActionId::ToggleFullscreen,
        "toggle_fullscreen",
        "Full screen",
    ),
    info(
        ActionId::PreviousChange,
        "previous_change",
        "Previous change",
    ),
    info(ActionId::NextChange, "next_change", "Next change"),
    info(ActionId::ToggleMixer, "toggle_mixer", "Mixer"),
    info(
        ActionId::SoundAutomation,
        "sound_automation",
        "Sound automation…",
    ),
    info(
        ActionId::ToggleDesignMode,
        "toggle_design_mode",
        "Design mode",
    ),
    info(
        ActionId::ResetDesign,
        "reset_design",
        "Reset the layout made by hand",
    ),
    info(ActionId::AddTrack, "add_track", "Add track…"),
    info(
        ActionId::TogglePracticeView,
        "toggle_practice_view",
        "Practice view",
    ),
    info(
        ActionId::TransposeUpSemitone,
        "transpose_up_semitone",
        "Transpose up a semitone",
    ),
    info(
        ActionId::TransposeDownSemitone,
        "transpose_down_semitone",
        "Transpose down a semitone",
    ),
    info(
        ActionId::TransposeUpOctave,
        "transpose_up_octave",
        "Transpose up an octave",
    ),
    info(
        ActionId::TransposeDownOctave,
        "transpose_down_octave",
        "Transpose down an octave",
    ),
    info(
        ActionId::ToggleTransposition,
        "toggle_transposition",
        "Transposition on/off",
    ),
    info(
        ActionId::ToggleMultitrack,
        "toggle_multitrack",
        "All tracks",
    ),
    info(ActionId::ShowHistory, "show_history", "History…"),
    info(ActionId::NewSong, "new_song", "New"),
    info(ActionId::OpenFile, "open_file", "Open…"),
    info(ActionId::SaveAs, "save_as", "Save As…"),
    info(ActionId::Print, "print", "Print…"),
    info(ActionId::OpenSettings, "open_settings", "Settings…"),
    info(
        ActionId::CommandPalette,
        "command_palette",
        "Command palette…",
    ),
    info(ActionId::CloseTab, "close_tab", "Close tab"),
    info(ActionId::Quit, "quit", "Quit"),
    info(ActionId::ToggleStepEntry, "toggle_step_entry", "Step entry"),
    info(
        ActionId::LeaveStepEntry,
        "leave_step_entry",
        "Leave step entry",
    ),
    info(ActionId::StepNote, "step_note", "Note by name"),
    info(
        ActionId::StepChordNote,
        "step_chord_note",
        "Add note by name to the chord",
    ),
    info(
        ActionId::EnterChordFret,
        "enter_chord_fret",
        "Enter fret into the chord",
    ),
    info(ActionId::StepRest, "step_rest", "Enter rest"),
    info(
        ActionId::StepSemitoneUp,
        "step_semitone_up",
        "Last note a semitone up",
    ),
    info(
        ActionId::StepSemitoneDown,
        "step_semitone_down",
        "Last note a semitone down",
    ),
    info(
        ActionId::StepOctaveUp,
        "step_octave_up",
        "Last note an octave up",
    ),
    info(
        ActionId::StepOctaveDown,
        "step_octave_down",
        "Last note an octave down",
    ),
    info(
        ActionId::StepStringUp,
        "step_string_up",
        "Last note to the higher string",
    ),
    info(
        ActionId::StepStringDown,
        "step_string_down",
        "Last note to the lower string",
    ),
];

const fn info(action: ActionId, id: &'static str, label: &'static str) -> ActionInfo {
    ActionInfo { action, id, label }
}

impl ActionId {
    /// The action with keymap id `id`, if there is one.
    pub fn from_id(id: &str) -> Option<ActionId> {
        ACTIONS.iter().find(|a| a.id == id).map(|a| a.action)
    }

    /// This action's metadata.
    pub fn info(self) -> &'static ActionInfo {
        // Every variant has an entry (tested); the fallback is never used.
        static UNKNOWN: ActionInfo = info(ActionId::EnterFret, "?", "?");
        ACTIONS
            .iter()
            .find(|a| a.action == self)
            .unwrap_or(&UNKNOWN)
    }

    /// The keymap id.
    pub fn id(self) -> &'static str {
        self.info().id
    }

    /// The label.
    pub fn label(self) -> &'static str {
        self.info().label
    }
}

impl fmt::Display for ActionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

/// A note name: the letters C to B, without accidental.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Letter {
    /// C.
    C,
    /// D.
    D,
    /// E.
    E,
    /// F.
    F,
    /// G.
    G,
    /// A.
    A,
    /// B.
    B,
}

impl Letter {
    /// The letter a typed character names (either case), if it names one.
    pub fn from_char(c: char) -> Option<Letter> {
        Some(match c.to_ascii_lowercase() {
            'c' => Letter::C,
            'd' => Letter::D,
            'e' => Letter::E,
            'f' => Letter::F,
            'g' => Letter::G,
            'a' => Letter::A,
            'b' => Letter::B,
            _ => return None,
        })
    }

    /// Its position from C (C is 0, B is 6).
    pub fn index(self) -> usize {
        match self {
            Letter::C => 0,
            Letter::D => 1,
            Letter::E => 2,
            Letter::F => 3,
            Letter::G => 4,
            Letter::A => 5,
            Letter::B => 6,
        }
    }

    /// The pitch class of the natural note (C is 0).
    pub fn pitch_class(self) -> u8 {
        match self {
            Letter::C => 0,
            Letter::D => 2,
            Letter::E => 4,
            Letter::F => 5,
            Letter::G => 7,
            Letter::A => 9,
            Letter::B => 11,
        }
    }
}

/// An action ready to run: the id plus what the key supplied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Any action without a parameter.
    Plain(ActionId),
    /// A fret digit (0-9).
    Digit(u8),
    /// Step entry: a fret digit that keeps the beat open for a chord.
    ChordDigit(u8),
    /// Step entry: a note by name, as a new beat or (`chord`) added to the last one.
    Note {
        /// The note's letter.
        letter: Letter,
        /// Whether it joins the beat entered last.
        chord: bool,
    },
}

impl Action {
    /// The action's id.
    pub fn id(self) -> ActionId {
        match self {
            Action::Plain(id) => id,
            Action::Digit(_) => ActionId::EnterFret,
            Action::ChordDigit(_) => ActionId::EnterChordFret,
            Action::Note { chord: false, .. } => ActionId::StepNote,
            Action::Note { chord: true, .. } => ActionId::StepChordNote,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_round_trip() {
        for (i, a) in ACTIONS.iter().enumerate() {
            assert_eq!(ActionId::from_id(a.id), Some(a.action));
            assert_eq!(a.action.id(), a.id);
            assert!(
                ACTIONS
                    .iter()
                    .skip(i + 1)
                    .all(|b| b.id != a.id && b.action != a.action)
            );
        }
        assert_eq!(ActionId::from_id("no_such_action"), None);
        assert_eq!(ACTIONS.len(), 218, "one entry per ActionId variant");
    }
}
