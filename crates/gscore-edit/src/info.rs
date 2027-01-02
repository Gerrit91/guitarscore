//! Metadata for every editing command: id, aliases, label, help text and parameters.

/// One parameter of a command.
#[derive(Debug, Clone, Copy)]
pub struct ParamInfo {
    /// The key as written in a command line (`track=1`).
    pub name: &'static str,
    /// Whether the parameter must be given.
    pub required: bool,
    /// The value used when the parameter is omitted, if any.
    pub default: Option<&'static str>,
    /// What the parameter means.
    pub help: &'static str,
}

/// A command's metadata, as listed by `gscore-cli commands` and shown in the UI.
#[derive(Debug, Clone, Copy)]
pub struct CommandInfo {
    /// The command id `apply` and command lines use.
    pub id: &'static str,
    /// Other accepted ids for the same command.
    pub aliases: &'static [&'static str],
    /// A short, imperative label.
    pub label: &'static str,
    /// What the command does.
    pub help: &'static str,
    /// The parameters, in the order they are normally written.
    pub params: &'static [ParamInfo],
}

const TRACK: ParamInfo = ParamInfo {
    name: "track",
    required: false,
    default: Some("1"),
    help: "Track, 1-based",
};

const CLEF_LAST: ParamInfo = ParamInfo {
    name: "last",
    required: false,
    default: Some("until the next clef change"),
    help: "The last measure it changes, 1-based",
};

const MEASURE: ParamInfo = ParamInfo {
    name: "measure",
    required: true,
    default: None,
    help: "Measure, 1-based",
};

const VOICE: ParamInfo = ParamInfo {
    name: "voice",
    required: false,
    default: Some("1"),
    help: "Voice, 1-based",
};

const BEAT: ParamInfo = ParamInfo {
    name: "beat",
    required: true,
    default: None,
    help: "Beat, 1-based",
};

const STRING: ParamInfo = ParamInfo {
    name: "string",
    required: true,
    default: None,
    help: "String, 1-based (1 = highest)",
};

const FRET: ParamInfo = ParamInfo {
    name: "fret",
    required: true,
    default: None,
    help: "Fret, 0 to 127",
};

const DURATION: ParamInfo = ParamInfo {
    name: "duration",
    required: true,
    default: None,
    help: "Note length: 1/4, 1/8., 1/16.., optionally *3:2 for a tuplet",
};

const NAME: ParamInfo = ParamInfo {
    name: "name",
    required: true,
    default: None,
    help: "Text without spaces (the command line has no quoting)",
};

const FROM: ParamInfo = ParamInfo {
    name: "from",
    required: true,
    default: None,
    help: "Track to move, 1-based",
};

const TO: ParamInfo = ParamInfo {
    name: "to",
    required: true,
    default: None,
    help: "Where it ends up, 1-based",
};

const VOLUME: ParamInfo = ParamInfo {
    name: "volume",
    required: true,
    default: None,
    help: "Volume, 0 to 127",
};

const PAN: ParamInfo = ParamInfo {
    name: "pan",
    required: true,
    default: None,
    help: "Pan, 0 (left) to 127 (right), 64 is the middle",
};

const REVERB: ParamInfo = ParamInfo {
    name: "reverb",
    required: true,
    default: None,
    help: "Reverb send, 0 (dry) to 127",
};

const CHORUS: ParamInfo = ParamInfo {
    name: "chorus",
    required: true,
    default: None,
    help: "Chorus send, 0 (none) to 127",
};

const MUTE: ParamInfo = ParamInfo {
    name: "mute",
    required: true,
    default: None,
    help: "true or false",
};

const SOLO: ParamInfo = ParamInfo {
    name: "solo",
    required: true,
    default: None,
    help: "true or false",
};

const COLOR: ParamInfo = ParamInfo {
    name: "color",
    required: true,
    default: None,
    help: "Color as rrggbb in hexadecimal",
};

const PROGRAM: ParamInfo = ParamInfo {
    name: "program",
    required: true,
    default: None,
    help: "General MIDI program, 0 to 127",
};

const DRUMS: ParamInfo = ParamInfo {
    name: "drums",
    required: true,
    default: None,
    help: "true for a drum kit, false for a pitched instrument",
};

const CAPO: ParamInfo = ParamInfo {
    name: "capo",
    required: true,
    default: None,
    help: "Capo fret, 0 (none) to 127",
};

const STRINGS: ParamInfo = ParamInfo {
    name: "strings",
    required: true,
    default: None,
    help: "Number of strings, 1 to 12",
};

const PITCH: ParamInfo = ParamInfo {
    name: "pitch",
    required: true,
    default: None,
    help: "Open-string pitch: a note name (E2, C#4, Bb3) or a MIDI number 0 to 127",
};

const FIELD: ParamInfo = ParamInfo {
    name: "field",
    required: true,
    default: None,
    help: "Song field: title, subtitle, artist, album, lyricist, composer, copyright, \
           tab_author, instructions or notes",
};

const TEXT: ParamInfo = ParamInfo {
    name: "text",
    required: true,
    default: None,
    help: "The new text (with spaces or line breaks: `%%` first, then `%20` or `%0A`, such as `%%My%20Song`)",
};

const TEMPO: ParamInfo = ParamInfo {
    name: "tempo",
    required: true,
    default: None,
    help: "Tempo in quarter notes per minute, 1 to 1000",
};

const TIE: ParamInfo = ParamInfo {
    name: "tie",
    required: true,
    default: None,
    help: "true to tie the note to the previous one, false to untie it",
};

const GRACE: ParamInfo = ParamInfo {
    name: "grace",
    required: true,
    default: None,
    help: "true to make the beat a grace beat, false to make it an ordinary beat",
};

const DYNAMIC: ParamInfo = ParamInfo {
    name: "dynamic",
    required: true,
    default: None,
    help: "ppp, pp, p, mp, mf, f, ff or fff",
};

const DEAD: ParamInfo = ParamInfo {
    name: "dead",
    required: true,
    default: None,
    help: "true for a dead (muted, x) note, false for a normal one",
};

const NUMERATOR: ParamInfo = ParamInfo {
    name: "numerator",
    required: true,
    default: None,
    help: "Beats per measure, 1 to 64",
};

const DENOMINATOR: ParamInfo = ParamInfo {
    name: "denominator",
    required: true,
    default: None,
    help: "Note value of one beat: 1, 2, 4, 8, 16, 32, 64 or 128",
};

const KEY: ParamInfo = ParamInfo {
    name: "key",
    required: true,
    default: None,
    help: "Number of sharps (positive) or flats (negative), -7 to 7",
};

const MINOR: ParamInfo = ParamInfo {
    name: "minor",
    required: true,
    default: None,
    help: "true for a minor key, false for a major one",
};

const TITLE: ParamInfo = ParamInfo {
    name: "title",
    required: true,
    default: None,
    help: "Section title (with spaces: `%%` first, then `%20` for each, such as `%%My%20Song`)",
};

const SECTION_COLOR: ParamInfo = ParamInfo {
    name: "color",
    required: false,
    default: Some("ff0000"),
    help: "Marker color as rrggbb in hexadecimal",
};

const START: ParamInfo = ParamInfo {
    name: "start",
    required: true,
    default: None,
    help: "true to start a repeat at the measure, false for none",
};

const END: ParamInfo = ParamInfo {
    name: "end",
    required: true,
    default: None,
    help: "How many times the section is played again, 1 to 127, or 0 for none",
};

const ENDINGS: ParamInfo = ParamInfo {
    name: "endings",
    required: true,
    default: None,
    help: "Alternative endings as a bit set (1 = ending 1, 3 = endings 1 and 2), 0 for none",
};

const DOUBLE_BAR: ParamInfo = ParamInfo {
    name: "double_bar",
    required: true,
    default: None,
    help: "true for a double barline at the end of the measure, false for a normal one",
};

const CLEF: ParamInfo = ParamInfo {
    name: "clef",
    required: true,
    default: None,
    help: "treble, bass, alto or tenor",
};

const SIMILE_MARK: ParamInfo = ParamInfo {
    name: "mark",
    required: true,
    default: None,
    help: "none, simple, first_of_double or second_of_double",
};

const PICKUP: ParamInfo = ParamInfo {
    name: "pickup",
    required: true,
    default: None,
    help: "true for a pickup bar, false for a whole bar",
};

const FREE_TIME: ParamInfo = ParamInfo {
    name: "free_time",
    required: true,
    default: None,
    help: "true for free time (no metronome), false for normal time",
};

const FEEL: ParamInfo = ParamInfo {
    name: "feel",
    required: true,
    default: None,
    help: "none, eighth, sixteenth, dotted_eighth, dotted_sixteenth, scottish_eighth or scottish_sixteenth",
};

const DIRECTIONS: ParamInfo = ParamInfo {
    name: "directions",
    required: true,
    default: None,
    help: "none, or ids joined by commas: coda, double_coda, segno, segno_segno, fine, \
           da_capo, da_capo_al_coda, da_capo_al_double_coda, da_capo_al_fine, da_segno, \
           da_segno_al_coda, da_segno_al_double_coda, da_segno_al_fine, da_segno_segno, \
           da_segno_segno_al_coda, da_segno_segno_al_double_coda, da_segno_segno_al_fine, \
           da_coda, da_double_coda",
};

const FERMATA: ParamInfo = ParamInfo {
    name: "fermata",
    required: true,
    default: None,
    help: "none, very_short, short, medium, long or very_long",
};

const FERMATA_AT: ParamInfo = ParamInfo {
    name: "at",
    required: false,
    default: Some("0"),
    help: "Where in the measure the fermata stands, from its start in whole notes (0, 1/4, \
           3/4, ...): over the beat starting there",
};

const EFFECT: ParamInfo = ParamInfo {
    name: "effect",
    required: true,
    default: None,
    help: "Effect id (hammer, bend, slide, harmonic, ghost, accent, palm_mute, ...)",
};

const EFFECT_VALUE: ParamInfo = ParamInfo {
    name: "value",
    required: true,
    default: None,
    help: "The effect's state: true/false, an id such as heavy, or a bend shape",
};

pub(crate) const SET_FRET: CommandInfo = CommandInfo {
    id: "set_fret",
    aliases: &["enter_fret"],
    label: "Set a fret",
    help: "Puts a note at this fret on one string, replacing any note already there but \
           keeping its effects.",
    params: &[TRACK, MEASURE, VOICE, BEAT, STRING, FRET],
};

pub(crate) const CLEAR_NOTE: CommandInfo = CommandInfo {
    id: "clear_note",
    aliases: &[],
    label: "Remove a note",
    help: "Removes the note on one string. Removing the last note turns the beat into a rest.",
    params: &[TRACK, MEASURE, VOICE, BEAT, STRING],
};

pub(crate) const MOVE_NOTE: CommandInfo = CommandInfo {
    id: "move_note",
    aliases: &[],
    label: "Move a note",
    help: "Moves the note on one string up or down by semitones, with its effects and the notes \
           tied to it. It stays on its string where it can.",
    params: &[TRACK, MEASURE, VOICE, BEAT, STRING, SEMITONES],
};

pub(crate) const SET_DURATION: CommandInfo = CommandInfo {
    id: "set_duration",
    aliases: &[],
    label: "Set the beat length",
    help: "Sets the length of one beat (its note value, dots and tuplet).",
    params: &[TRACK, MEASURE, VOICE, BEAT, DURATION],
};

pub(crate) const PASTE_BEATS: CommandInfo = CommandInfo {
    id: "paste_beats",
    aliases: &[],
    label: "Paste beats",
    help: "Insert a copied run of beats into one voice.",
    params: &[
        TRACK,
        MEASURE,
        VOICE,
        BEAT,
        ParamInfo {
            name: "music",
            required: true,
            default: None,
            help: "Versioned music data from a paste command",
        },
    ],
};

pub(crate) const PASTE_NOTE: CommandInfo = CommandInfo {
    id: "paste_note",
    aliases: &[],
    label: "Paste a note",
    help: "Put one copied note, with its effects, on a string of a beat.",
    params: &[
        TRACK,
        MEASURE,
        VOICE,
        BEAT,
        STRING,
        ParamInfo {
            name: "music",
            required: true,
            default: None,
            help: "Versioned music data from a paste command",
        },
    ],
};

pub(crate) const INSERT_BEAT: CommandInfo = CommandInfo {
    id: "insert_beat",
    aliases: &[],
    label: "Insert a beat",
    help: "Inserts a rest beat before the given beat. Use one past the last beat to append.",
    params: &[TRACK, MEASURE, VOICE, BEAT, DURATION],
};

pub(crate) const DELETE_BEAT: CommandInfo = CommandInfo {
    id: "delete_beat",
    aliases: &[],
    label: "Delete a beat",
    help: "Removes one beat from a voice.",
    params: &[TRACK, MEASURE, VOICE, BEAT],
};

pub(crate) const INSERT_MEASURE: CommandInfo = CommandInfo {
    id: "insert_measure",
    aliases: &[],
    label: "Insert a measure",
    help: "Inserts a rest-filled measure in every track, keeping the time signature in \
           effect. Use one past the last measure to append.",
    params: &[MEASURE],
};

pub(crate) const DELETE_MEASURE: CommandInfo = CommandInfo {
    id: "delete_measure",
    aliases: &[],
    label: "Delete a measure",
    help: "Removes one measure from every track. The last remaining measure cannot be \
           deleted.",
    params: &[MEASURE],
};

const COUNT: ParamInfo = ParamInfo {
    name: "count",
    required: true,
    default: None,
    help: "How many measures",
};

const MEASURE_TO: ParamInfo = ParamInfo {
    name: "to",
    required: true,
    default: None,
    help: "Where the first moved measure ends up, 1-based",
};

pub(crate) const MOVE_MEASURES: CommandInfo = CommandInfo {
    id: "move_measures",
    aliases: &[],
    label: "Move measures",
    help: "Moves measures in every track to another place, each with everything it holds \
           (notes, signatures, tempo, section, repeats, directions); `to` is the first \
           moved measure's final 1-based position.",
    params: &[MEASURE, COUNT, MEASURE_TO],
};

pub(crate) const INSERT_TRACK: CommandInfo = CommandInfo {
    id: "insert_track",
    aliases: &[],
    label: "Insert a track",
    help: "Inserts a new, rest-filled track before the given one; one past the last track \
           appends.",
    params: &[TRACK],
};

pub(crate) const DELETE_TRACK: CommandInfo = CommandInfo {
    id: "delete_track",
    aliases: &[],
    label: "Delete a track",
    help: "Removes a track. The last remaining track cannot be deleted.",
    params: &[TRACK],
};

pub(crate) const DUPLICATE_TRACK: CommandInfo = CommandInfo {
    id: "duplicate_track",
    aliases: &[],
    label: "Duplicate a track",
    help: "Copies a track (notes, tuning, color and sound) directly after it.",
    params: &[TRACK],
};

pub(crate) const MOVE_TRACK: CommandInfo = CommandInfo {
    id: "move_track",
    aliases: &[],
    label: "Move a track",
    help: "Moves a track to another position; `to` is its final 1-based position.",
    params: &[FROM, TO],
};

pub(crate) const RENAME_TRACK: CommandInfo = CommandInfo {
    id: "rename_track",
    aliases: &[],
    label: "Rename a track",
    help: "Gives a track a new name. The command line cannot pass spaces.",
    params: &[TRACK, NAME],
};

const SHORT_NAME: ParamInfo = ParamInfo {
    name: "short_name",
    required: true,
    default: None,
    help: "The short name written before the track's staves (empty uses the name)",
};

pub(crate) const SET_TRACK_SHORT_NAME: CommandInfo = CommandInfo {
    id: "set_track_short_name",
    aliases: &[],
    label: "Set a track's short name",
    help: "Sets the short name written before the track's staves when several tracks are \
           shown (\"el.guit.\"); empty uses the name.",
    params: &[TRACK, SHORT_NAME],
};

pub(crate) const SET_TRACK_COLOR: CommandInfo = CommandInfo {
    id: "set_track_color",
    aliases: &[],
    label: "Set the track color",
    help: "Sets the color a track is shown in, as 24-bit rrggbb.",
    params: &[TRACK, COLOR],
};

const SYMBOL: ParamInfo = ParamInfo {
    name: "symbol",
    required: true,
    default: None,
    help: "Instrument symbol: electricGuitar, acousticGuitar, electricBass, drumKit, \
           acousticPiano, organ, padSynthesizer, voice, violin, trumpet, saxophone, flute, \
           banjo, ukulele or other",
};

pub(crate) const SET_TRACK_SYMBOL: CommandInfo = CommandInfo {
    id: "set_track_symbol",
    aliases: &[],
    label: "Set the track symbol",
    help: "Sets the instrument symbol the track is shown with (independent of its sound).",
    params: &[TRACK, SYMBOL],
};

pub(crate) const SET_TRACK_INSTRUMENT: CommandInfo = CommandInfo {
    id: "set_track_instrument",
    aliases: &[],
    label: "Set the instrument",
    help: "Sets which instrument the track is, as Guitar Pro stores it. Guitars and basses have \
           strings and a tuning, a piano or a trumpet only notes. Its sound does not change.",
    params: &[
        TRACK,
        ParamInfo {
            name: "instrument",
            required: true,
            default: None,
            help: "An instrument symbol, as for set_track_symbol",
        },
    ],
};

const SOUND_STATE: ParamInfo = ParamInfo {
    name: "state",
    required: true,
    default: None,
    help: "GuitarScore's own sound state for the track (an opaque payload), or `none` to \
           clear it",
};

pub(crate) const SET_TRACK_SOUND: CommandInfo = CommandInfo {
    id: "set_track_sound",
    aliases: &[],
    label: "Set the track sound state",
    help: "Sets GuitarScore's own sound settings for a track (what plays it, its tone and \
           chain, its sends); the app saves them in the song's notes.",
    params: &[TRACK, SOUND_STATE],
};

const SOUND_PLACE: ParamInfo = ParamInfo {
    name: "to",
    required: true,
    default: None,
    help: "The sound's new place, 1-based (1 makes it the track's own sound)",
};

const SOUND: ParamInfo = ParamInfo {
    name: "sound",
    required: true,
    default: None,
    help: "Sound, 1-based (1 is the track's own sound)",
};

const POSITION: ParamInfo = ParamInfo {
    name: "position",
    required: true,
    default: None,
    help: "Place in the bar, in thousandths (0 is its start, 1000 its end)",
};

const PATH: ParamInfo = ParamInfo {
    name: "path",
    required: false,
    default: Some("none"),
    help: "The sound's RSE path, or none",
};

pub(crate) const ADD_TRACK_SOUND: CommandInfo = CommandInfo {
    id: "add_track_sound",
    aliases: &[],
    label: "Add a track sound",
    help: "Adds a further sound to a track. The track's own sound is sound 1. A name the track has already gets a number.",
    params: &[TRACK, NAME, PROGRAM, PATH],
};

pub(crate) const RENAME_TRACK_SOUND: CommandInfo = CommandInfo {
    id: "rename_track_sound",
    aliases: &[],
    label: "Rename a track sound",
    help: "Renames one of a track's sounds. A name another one has gets a number.",
    params: &[TRACK, SOUND, NAME],
};

pub(crate) const SET_TRACK_SOUND_PROGRAM: CommandInfo = CommandInfo {
    id: "set_track_sound_program",
    aliases: &[],
    label: "Set a sound's program",
    help: "Sets the General MIDI program one of a track's sounds plays.",
    params: &[TRACK, SOUND, PROGRAM],
};

pub(crate) const DELETE_TRACK_SOUND: CommandInfo = CommandInfo {
    id: "delete_track_sound",
    aliases: &[],
    label: "Delete a track sound",
    help: "Deletes one of a track's sounds and its switches; a track keeps at least one. \
           When sound 1 is deleted, sound 2 becomes the track's own.",
    params: &[TRACK, SOUND],
};

pub(crate) const MOVE_TRACK_SOUND: CommandInfo = CommandInfo {
    id: "move_track_sound",
    aliases: &[],
    label: "Move a track sound",
    help: "Moves one of a track's sounds to another place in its list; the switches follow \
           it, so the song plays as before. The sound at place 1 is the track's own.",
    params: &[TRACK, SOUND, SOUND_PLACE],
};

pub(crate) const SET_SOUND_SWITCH: CommandInfo = CommandInfo {
    id: "set_sound_switch",
    aliases: &[],
    label: "Switch a track's sound",
    help: "Makes a track play one of its sounds from a point in a bar.",
    params: &[TRACK, MEASURE, POSITION, SOUND, PATH],
};

pub(crate) const REMOVE_SOUND_SWITCH: CommandInfo = CommandInfo {
    id: "remove_sound_switch",
    aliases: &[],
    label: "Remove a sound switch",
    help: "Removes the sound switch at a point in a bar.",
    params: &[TRACK, MEASURE, POSITION],
};

const MESSAGES: ParamInfo = ParamInfo {
    name: "messages",
    required: true,
    default: None,
    help: "What is sent: `PC 12` (program) and `CC 69=2` (controller and value), with commas \
           between them",
};

pub(crate) const SET_MIDI_POINT: CommandInfo = CommandInfo {
    id: "set_midi_point",
    aliases: &[],
    label: "Send MIDI messages",
    help: "Sends messages to your MIDI device at a point in a bar; the track's sound stays.",
    params: &[TRACK, MEASURE, POSITION, MESSAGES],
};

pub(crate) const REMOVE_MIDI_POINT: CommandInfo = CommandInfo {
    id: "remove_midi_point",
    aliases: &[],
    label: "Remove MIDI messages",
    help: "Removes the MIDI messages at a point in a bar.",
    params: &[TRACK, MEASURE, POSITION],
};

const MIX_TARGET: ParamInfo = ParamInfo {
    name: "target",
    required: true,
    default: None,
    help: "What changes: `volume` or `pan`",
};

const MIX_VALUE: ParamInfo = ParamInfo {
    name: "value",
    required: true,
    default: None,
    help: "The value from there on, 0 to 127 (a pan's middle is 64)",
};

const GRADUAL: ParamInfo = ParamInfo {
    name: "gradual",
    required: true,
    default: None,
    help: "`true`: the value moves evenly to the next change; `false`: it stays until then",
};

pub(crate) const SET_MIX_POINT: CommandInfo = CommandInfo {
    id: "set_mix_point",
    aliases: &[],
    label: "Change volume or pan in a bar",
    help: "Makes a track's volume or pan change at a point in a bar. The song's very start \
           has the mixer's value; a change there only says whether it moves gradually.",
    params: &[TRACK, MEASURE, POSITION, MIX_TARGET, MIX_VALUE, GRADUAL],
};

const MIX_ON: ParamInfo = ParamInfo {
    name: "on",
    required: true,
    default: None,
    help: "`true`: they are heard; `false`: they stay in the song and the mixer's value holds",
};

pub(crate) const SWITCH_MIX_POINTS: CommandInfo = CommandInfo {
    id: "switch_mix_points",
    aliases: &[],
    label: "Switch volume or pan automation",
    help: "Switches all volume or pan changes of a track on or off without removing them.",
    params: &[TRACK, MIX_TARGET, MIX_ON],
};

pub(crate) const REMOVE_MIX_POINT: CommandInfo = CommandInfo {
    id: "remove_mix_point",
    aliases: &[],
    label: "Remove a volume or pan change",
    help: "Removes a track's volume or pan change at a point in a bar.",
    params: &[TRACK, MEASURE, POSITION, MIX_TARGET],
};

const PEDAL_TO: ParamInfo = ParamInfo {
    name: "to",
    required: false,
    default: Some("the same bar"),
    help: "the bar where the pedal comes up",
};
const PEDAL_TO_POSITION: ParamInfo = ParamInfo {
    name: "to_position",
    required: false,
    default: Some("1000"),
    help: "the place in that bar, in thousandths (1000 is its end)",
};
const PEDAL_ON: ParamInfo = ParamInfo {
    name: "on",
    required: true,
    default: None,
    help: "`true`: the pedal is held down there; `false`: it stays up",
};

pub(crate) const SET_PEDAL: CommandInfo = CommandInfo {
    id: "set_pedal",
    aliases: &["sustain_pedal"],
    label: "Sustain pedal",
    help: "Holds a track's sustain pedal down from one place to another, or lifts it there. \
           The notes ring on until it comes up.",
    params: &[
        TRACK,
        MEASURE,
        POSITION,
        PEDAL_TO,
        PEDAL_TO_POSITION,
        PEDAL_ON,
    ],
};

pub(crate) const SET_MASTER_POINT: CommandInfo = CommandInfo {
    id: "set_master_point",
    aliases: &[],
    label: "Change the master volume or pan in a bar",
    help: "Makes the master's volume or pan change at a point in a bar. The song's very start \
           has the master's own value; a change there only says whether it moves gradually.",
    params: &[MEASURE, POSITION, MIX_TARGET, MIX_VALUE, GRADUAL],
};

pub(crate) const SWITCH_MASTER_POINTS: CommandInfo = CommandInfo {
    id: "switch_master_points",
    aliases: &[],
    label: "Switch the master's volume or pan automation",
    help: "Switches all changes of the master's volume or pan on or off without removing them.",
    params: &[MIX_TARGET, MIX_ON],
};

pub(crate) const REMOVE_MASTER_POINT: CommandInfo = CommandInfo {
    id: "remove_master_point",
    aliases: &[],
    label: "Remove a master volume or pan change",
    help: "Removes the master's volume or pan change at a point in a bar.",
    params: &[MEASURE, POSITION, MIX_TARGET],
};

pub(crate) const SET_TEMPO_POINT: CommandInfo = CommandInfo {
    id: "set_tempo_point",
    aliases: &[],
    label: "Change the tempo in a bar",
    help: "Makes the tempo change at a point in a bar; at the song's start it is the song's \
           tempo.",
    params: &[MEASURE, POSITION, TEMPO, GRADUAL],
};

const TEMPO_LABEL: ParamInfo = ParamInfo {
    name: "label",
    required: true,
    default: None,
    help: "What is written before the tempo, such as `rit.`; empty for nothing \
           (with spaces: `%%` first, then `%20` for each, such as `%%My%20Song`)",
};

const TEMPO_HIDDEN: ParamInfo = ParamInfo {
    name: "hidden",
    required: true,
    default: None,
    help: "`true`: the tempo is played and not written in the score; `false`: it is written",
};

pub(crate) const SET_TEMPO_LABEL: CommandInfo = CommandInfo {
    id: "set_tempo_label",
    aliases: &[],
    label: "Label a tempo change",
    help: "Says what the score writes at a tempo change, or hides it there.",
    params: &[MEASURE, POSITION, TEMPO_LABEL, TEMPO_HIDDEN],
};

pub(crate) const REMOVE_TEMPO_POINT: CommandInfo = CommandInfo {
    id: "remove_tempo_point",
    aliases: &[],
    label: "Remove a tempo change",
    help: "Removes the tempo change at a point in a bar. The song's start keeps its tempo.",
    params: &[MEASURE, POSITION],
};

const SONG_SOUND_STATE: ParamInfo = ParamInfo {
    name: "state",
    required: true,
    default: None,
    help: "GuitarScore's own sound settings for the whole song (the mixer's buses, an \
           opaque payload), or `none` to clear them",
};

pub(crate) const SET_SONG_SOUND: CommandInfo = CommandInfo {
    id: "set_song_sound",
    aliases: &[],
    label: "Set the song sound state",
    help: "Sets GuitarScore's own song-wide sound settings (the mixer's reverb and \
           compressor buses); the app saves them in the song's notes.",
    params: &[SONG_SOUND_STATE],
};

const SONG_MEDIA_STATE: ParamInfo = ParamInfo {
    name: "state",
    required: true,
    default: None,
    help: "GuitarScore's recording/video source and sync points (an opaque payload), or \
           `none` to clear them",
};

pub(crate) const SET_SONG_MEDIA: CommandInfo = CommandInfo {
    id: "set_song_media",
    aliases: &[],
    label: "Set the linked media state",
    help: "Sets GuitarScore's own recording/video source, volume and score sync points; the \
           app saves them in the song's notes block.",
    params: &[SONG_MEDIA_STATE],
};

pub(crate) const SET_TRACK_VOLUME: CommandInfo = CommandInfo {
    id: "set_track_volume",
    aliases: &[],
    label: "Set the track volume",
    help: "Sets a track's volume; other tracks keep theirs even if they shared a channel.",
    params: &[TRACK, VOLUME],
};

const STAVES: ParamInfo = ParamInfo {
    name: "staves",
    required: true,
    default: None,
    help: "both (notation and tab), tab or notation",
};

pub(crate) const SET_TRACK_STAVES: CommandInfo = CommandInfo {
    id: "set_track_staves",
    aliases: &[],
    label: "Choose the shown staves",
    help: "Shows standard notation and tablature, only the tablature, or only notation.",
    params: &[TRACK, STAVES],
};

pub(crate) const SET_GRAND_STAFF: CommandInfo = CommandInfo {
    id: "set_grand_staff",
    aliases: &[],
    label: "Write on a grand staff",
    help: "Writes the track on two staves, the notes below middle C on the lower one, or on one \
           staff again.",
    params: &[
        TRACK,
        ParamInfo {
            name: "on",
            required: true,
            default: None,
            help: "true for a grand staff, false for one staff",
        },
    ],
};

pub(crate) const SET_MASTER_VOLUME: CommandInfo = CommandInfo {
    id: "set_master_volume",
    aliases: &[],
    label: "Set the master volume",
    help: "Scales every track's volume: 97 (Guitar Pro's default) plays each at its own \
           volume, lower is quieter, higher louder, 0 is silent.",
    params: &[VOLUME],
};

pub(crate) const SET_MASTER_PAN: CommandInfo = CommandInfo {
    id: "set_master_pan",
    aliases: &[],
    label: "Set the master pan",
    help: "Shifts every track's pan: 64 leaves them, lower moves all left, higher right.",
    params: &[PAN],
};

pub(crate) const SET_TRACK_PAN: CommandInfo = CommandInfo {
    id: "set_track_pan",
    aliases: &[],
    label: "Set the track pan",
    help: "Sets a track's pan: 0 is left, 64 the middle and 127 right.",
    params: &[TRACK, PAN],
};

pub(crate) const SET_TRACK_REVERB: CommandInfo = CommandInfo {
    id: "set_track_reverb",
    aliases: &[],
    label: "Set the track reverb",
    help: "Sets how much of a track goes to the synthesizer's reverb (MIDI controller 91).",
    params: &[TRACK, REVERB],
};

pub(crate) const SET_TRACK_CHORUS: CommandInfo = CommandInfo {
    id: "set_track_chorus",
    aliases: &[],
    label: "Set the track chorus",
    help: "Sets how much of a track goes to the synthesizer's chorus (MIDI controller 93).",
    params: &[TRACK, CHORUS],
};

pub(crate) const SET_TRACK_LET_RING: CommandInfo = CommandInfo {
    id: "set_track_let_ring",
    aliases: &[],
    label: "Let a track ring throughout",
    help: "Every note rings on without a let ring mark, except palm muted, staccato and dead \
           notes. Not for drums.",
    params: &[
        TRACK,
        ParamInfo {
            name: "on",
            required: true,
            default: None,
            help: "true to let every note ring, false for only the marked ones",
        },
    ],
};

pub(crate) const SET_TRACK_MUTE: CommandInfo = CommandInfo {
    id: "set_track_mute",
    aliases: &[],
    label: "Mute or unmute a track",
    help: "A muted track does not play.",
    params: &[TRACK, MUTE],
};

pub(crate) const SET_TRACK_SOLO: CommandInfo = CommandInfo {
    id: "set_track_solo",
    aliases: &[],
    label: "Solo or unsolo a track",
    help: "While any track is soloed, only soloed tracks play.",
    params: &[TRACK, SOLO],
};

pub(crate) const SET_TRACK_PROGRAM: CommandInfo = CommandInfo {
    id: "set_track_program",
    aliases: &[],
    label: "Set the track sound",
    help: "Sets the General MIDI program (the SoundFont preset) a track plays with.",
    params: &[TRACK, PROGRAM],
};

pub(crate) const SET_TRACK_DRUMS: CommandInfo = CommandInfo {
    id: "set_track_drums",
    aliases: &[],
    label: "Make a track a drum kit",
    help: "A drum kit's notes are General MIDI drum sounds on the percussion channel.",
    params: &[TRACK, DRUMS],
};

pub(crate) const SET_TRACK_CAPO: CommandInfo = CommandInfo {
    id: "set_track_capo",
    aliases: &[],
    label: "Set the track capo",
    help: "Sets the capo fret: 0 means no capo.",
    params: &[TRACK, CAPO],
};

pub(crate) const SET_TRACK_WRITTEN_PITCH: CommandInfo = CommandInfo {
    id: "set_track_written_pitch",
    aliases: &[],
    label: "Set how the instrument is written",
    help: "Sets how far the track sounds from the notes on its staff: -2 semitones for a B flat \
           trumpet, -9 for an alto saxophone, octave -1 for a guitar. The tab and the sound stay.",
    params: &[
        TRACK,
        ParamInfo {
            name: "semitones",
            required: true,
            default: None,
            help: "Semitones from the written to the sounding note, -11 to 11",
        },
        ParamInfo {
            name: "octave",
            required: false,
            default: Some("0"),
            help: "Octaves from the written to the sounding note, -3 to 3",
        },
    ],
};

pub(crate) const SET_CONCERT_TONE: CommandInfo = CommandInfo {
    id: "set_concert_tone",
    aliases: &["concert_tone"],
    label: "Set concert tone",
    help: "Shows the notes that sound on every staff instead of the ones written for \
           transposing instruments. A guitar stays an octave up.",
    params: &[ParamInfo {
        name: "on",
        required: true,
        default: None,
        help: "true or false",
    }],
};

pub(crate) const SET_TRACK_STRINGS: CommandInfo = CommandInfo {
    id: "set_track_strings",
    aliases: &[],
    label: "Set the string count",
    help: "Changes how many strings a track has. Removing strings that still hold notes \
           is refused; added strings are tuned in fourths below the lowest.",
    params: &[TRACK, STRINGS],
};

pub(crate) const SET_TRACK_TUNING_NAME: CommandInfo = CommandInfo {
    id: "set_track_tuning_name",
    aliases: &[],
    label: "Name a tuning",
    help: "Names the track's tuning, as shown above the score; an empty name leaves it to be \
           named by its notes.",
    params: &[TRACK, NAME],
};
pub(crate) const SET_TRACK_TUNING: CommandInfo = CommandInfo {
    id: "set_track_tuning",
    aliases: &[],
    label: "Change the strings, keep the notes",
    help: "Gives the track other open strings and a capo. Its notes keep their pitch and get new \
           strings and frets.",
    params: &[
        TRACK,
        ParamInfo {
            name: "strings",
            required: true,
            default: None,
            help: "the open strings from the lowest up, such as E1,A1,D2,G2",
        },
        ParamInfo {
            name: "capo",
            required: false,
            default: Some("0"),
            help: "the capo fret, 0 for none",
        },
    ],
};

pub(crate) const SET_TRACK_STRING_PITCH: CommandInfo = CommandInfo {
    id: "set_track_string_pitch",
    aliases: &[],
    label: "Tune one string",
    help: "Sets the open pitch of one string, as a note name (E2, C#4) or a MIDI number.",
    params: &[TRACK, STRING, PITCH],
};

pub(crate) const SET_SONG_TEXT: CommandInfo = CommandInfo {
    id: "set_song_text",
    aliases: &[],
    label: "Set song information",
    help: "Sets one text field of the song (title, artist, notes, ...).",
    params: &[FIELD, TEXT],
};

const fn page_mm(name: &'static str, default: &'static str, help: &'static str) -> ParamInfo {
    ParamInfo {
        name,
        required: false,
        default: Some(default),
        help,
    }
}

const PAGE_PARAMS: &[ParamInfo] = &[
    page_mm(
        "width",
        "210",
        "Paper width in mm, 70 to 1000 (wider than tall is landscape)",
    ),
    page_mm("height", "297", "Paper height in mm, 70 to 1000"),
    page_mm("top", "15", "Top margin in mm, 0 to 200"),
    page_mm("right", "10", "Right margin in mm, 0 to 200"),
    page_mm("bottom", "10", "Bottom margin in mm, 0 to 200"),
    page_mm("left", "10", "Left margin in mm, 0 to 200"),
    page_mm("scale", "100", "Score size in percent, 50 to 200"),
    page_mm(
        "page_numbers",
        "true",
        "Page numbers at the bottom: true or false",
    ),
    page_mm(
        "copyright",
        "true",
        "The copyright on the first page: true or false",
    ),
    page_mm(
        "header",
        "false",
        "Title and artist atop later pages: true or false",
    ),
    page_mm(
        "tab_rhythm",
        "false",
        "Stems and beams under the tab with standard notation too: true or false",
    ),
    page_mm(
        "chord_list",
        "false",
        "The track's chords at the top of the score: true or false",
    ),
    page_mm(
        "diagrams",
        "true",
        "Diagrams with the chords over the beats, not the names alone: true or false",
    ),
    page_mm(
        "bar_numbers",
        "all",
        "The bars with a number: all, line (the first of each line) or none",
    ),
    page_mm(
        "lyrics",
        "below",
        "Where the lyrics are: below or above the staff, or hidden",
    ),
    page_mm("dynamics", "true", "Dynamics in the score: true or false"),
    page_mm(
        "slide_text",
        "true",
        "\"sl.\" at legato slides: true or false",
    ),
    page_mm(
        "concert_tone",
        "false",
        "The notes that sound, not those written for the instrument: true or false",
    ),
    page_mm(
        "standard_reading",
        "false",
        "Shifted tunings and capos written as standard tuning is read: true or false",
    ),
    page_mm(
        "tab_voices",
        "below,below,hidden,hidden",
        "Where the tab writes the rhythm of voices 1 to 4: above, below or hidden",
    ),
    page_mm(
        "first_indent",
        "0",
        "Indent of the first line in millimetres",
    ),
    page_mm(
        "line_space",
        "100",
        "Space between two lines in percent of the usual one, 0 to 300",
    ),
];

pub(crate) const SET_PAGE_SETUP: CommandInfo = CommandInfo {
    id: "set_page_setup",
    aliases: &[],
    label: "Set up the page",
    help: "Sets the paper size, margins, score size, what the header and footer show, and the tab's rhythm.",
    params: PAGE_PARAMS,
};

pub(crate) const SET_PAGE_LINE: CommandInfo = CommandInfo {
    id: "set_page_line",
    aliases: &[],
    label: "Set a line of the header or footer",
    help: "Writes a line around the music: its text, where it stands, its font's size and \
           whether it is shown. Names between percent signs are filled in: TITLE, SUBTITLE, \
           ARTIST, ALBUM, WORDS, MUSIC, COPYRIGHT, TABBER, PAGE and PAGES. What is left out is \
           as Guitar Pro has it.",
    params: &[
        ParamInfo {
            name: "line",
            required: true,
            default: None,
            help: "title, subtitle, artist, album, words, music, words_and_music, tab_author, \
                   copyright, page_number (of every page), later_page_number or running_header",
        },
        ParamInfo {
            name: "text",
            required: false,
            default: Some("Guitar Pro's own"),
            help: "The text, such as \"%TITLE% (live)\"",
        },
        ParamInfo {
            name: "align",
            required: false,
            default: Some("Guitar Pro's own"),
            help: "left, center or right",
        },
        ParamInfo {
            name: "size",
            required: false,
            default: Some("Guitar Pro's own"),
            help: "The font's size in points, 4 to 72",
        },
        ParamInfo {
            name: "bold",
            required: false,
            default: Some("Guitar Pro's own"),
            help: "true or false",
        },
        ParamInfo {
            name: "shown",
            required: false,
            default: Some("true"),
            help: "true or false",
        },
    ],
};

const BREAK: ParamInfo = ParamInfo {
    name: "break",
    required: true,
    default: None,
    help: "line (new line), page (new page) or none",
};

pub(crate) const SET_SYSTEM_BREAK: CommandInfo = CommandInfo {
    id: "set_system_break",
    aliases: &["set_line_break"],
    label: "Set a line break",
    help: "Starts a new line or page at the measure (not the first), or removes the break.",
    params: &[TRACK, MEASURE, BREAK],
};

const BARS: ParamInfo = ParamInfo {
    name: "bars",
    required: true,
    default: None,
    help: "At most this many bars per line, 1 to 32, or auto",
};

pub(crate) const SET_BARS_PER_SYSTEM: CommandInfo = CommandInfo {
    id: "set_bars_per_system",
    aliases: &["set_bars_per_line"],
    label: "Set the bars per line",
    help: "Limits how many bars a line of the track holds; auto fits as many as the width allows.",
    params: &[TRACK, BARS],
};

const STAFF: ParamInfo = ParamInfo {
    name: "staff",
    required: false,
    default: Some("1"),
    help: "Staff of the track, 1-based (a piano has two)",
};

const WIDTH: ParamInfo = ParamInfo {
    name: "width",
    required: true,
    default: None,
    help: "Bar width in percent of its natural width, 25 to 400, or auto",
};

const OFFSET: ParamInfo = ParamInfo {
    name: "offset",
    required: true,
    default: None,
    help: "Beat offset in hundredths of a staff space, -400 to 400 (negative moves it left), or 0",
};

pub(crate) const SET_MEASURE_SCALE: CommandInfo = CommandInfo {
    id: "set_measure_scale",
    aliases: &["set_bar_width"],
    label: "Set a bar's width",
    help: "Guitar Pro's design mode: makes a bar narrower or wider than its natural width. \
Without track, every track's bar at that measure changes; with one, that staff's own bar \
overrides the song's.",
    params: &[TRACK, STAFF, MEASURE, WIDTH],
};

pub(crate) const SET_BEAT_SPACING: CommandInfo = CommandInfo {
    id: "set_beat_spacing",
    aliases: &["move_beat"],
    label: "Move a beat's column",
    help: "Guitar Pro's design mode: moves a beat (and the columns after it) left or right, \
to make a bar easier to read. The offset is in hundredths of a staff space; 0 puts it back.",
    params: &[TRACK, MEASURE, VOICE, BEAT, OFFSET],
};

const MARK: ParamInfo = ParamInfo {
    name: "mark",
    required: true,
    default: None,
    help: "hammer, hammer_notation, grace_hammer, grace_hammer_notation, slide, bend, release, \
text, dynamic, chord, section, tempo, vibrato, accent, tuplet and more: every sign in the score",
};

const MARK_STRING: ParamInfo = ParamInfo {
    name: "string",
    required: false,
    default: Some("needed for a note's mark"),
    help: "String of the mark's note, 1-based (only for hammer, slide, bend, release, \
slur, finger and string_number)",
};

const MARK_X: ParamInfo = ParamInfo {
    name: "x",
    required: true,
    default: None,
    help: "How far right of its usual place, in hundredths of a staff space, or none to put it back",
};

const MARK_Y: ParamInfo = ParamInfo {
    name: "y",
    required: false,
    default: Some("needed unless x is none"),
    help: "How far under the staff line (negative: over it), in hundredths of a staff space",
};

const MARK_LINE: ParamInfo = ParamInfo {
    name: "line",
    required: false,
    default: Some("needed unless x is none"),
    help: "The staff line it is measured from: notation_top, notation_bottom, tab_top or \
tab_bottom",
};

const MARK_STAVES: ParamInfo = ParamInfo {
    name: "staves",
    required: false,
    default: Some("needed unless x is none; then every choice of staves"),
    help: "The staves it is for, as set_track_staves names them. With others shown the mark is \
at its usual place",
};

const MARK_START: ParamInfo = ParamInfo {
    name: "start",
    required: false,
    default: Some("0,0"),
    help: "For a slur or a line: how far right and down its left end is of its place on it, in \
hundredths of a staff space, with a comma",
};

const MARK_END: ParamInfo = ParamInfo {
    name: "end",
    required: false,
    default: Some("0,0"),
    help: "The same for its right end",
};

pub(crate) const MOVE_MARK: CommandInfo = CommandInfo {
    id: "move_mark",
    aliases: &[],
    label: "Move a mark",
    help: "Design mode: moves a mark of a beat (an H or P, a text, a slur, ...) to a place of \
its own. It stays there until the beat gets other strings or another length.",
    params: &[
        TRACK,
        STAFF,
        MEASURE,
        VOICE,
        BEAT,
        MARK,
        MARK_STRING,
        MARK_X,
        MARK_Y,
        MARK_LINE,
        MARK_STAVES,
        MARK_START,
        MARK_END,
    ],
};

const ON: ParamInfo = ParamInfo {
    name: "on",
    required: true,
    default: None,
    help: "true to start a line at the measure, false to remove the break",
};

pub(crate) const SET_SCORE_LINE_BREAK: CommandInfo = CommandInfo {
    id: "set_score_line_break",
    aliases: &[],
    label: "Set a line break of all tracks",
    help: "Starts a new line at the measure (not the first) when every track is shown \
           together, or removes that break; each track's own breaks stay.",
    params: &[MEASURE, ON],
};

const LINE_BARS: ParamInfo = ParamInfo {
    name: "bars",
    required: false,
    default: Some("the song's"),
    help: "Bars on every line, 1 to 32, or auto for as many as read well",
};
const LINE_EVEN: ParamInfo = ParamInfo {
    name: "even",
    required: false,
    default: Some("the song's"),
    help: "Whether every bar of a line is equally wide: true or false",
};
const LINE_START: ParamInfo = ParamInfo {
    name: "start",
    required: false,
    default: Some("the song's"),
    help: "Where a section starts: flow (on the line before it), line or page",
};
const LINE_LAST: ParamInfo = ParamInfo {
    name: "last",
    required: false,
    default: Some("the song's"),
    help: "Bars left over at a section's end: auto (up to half a line joins the line before), \
           stretch, join or short",
};
const LINE_FOR: ParamInfo = ParamInfo {
    name: "for",
    required: false,
    default: Some("song"),
    help: "What the rules hold for: song (all tracks, and score views without their own), \
           track1 (a track alone) or view1 (a score view)",
};
const LINE_ON: ParamInfo = ParamInfo {
    name: "on",
    required: false,
    default: Some("true"),
    help: "false to take out everything set for it, also for its sections and by hand: all as in \
           what it is based on",
};
pub(crate) const SET_LINE_RULES: CommandInfo = CommandInfo {
    id: "set_line_rules",
    aliases: &[],
    label: "Arrange the song's lines",
    help: "Sets how many bars every line holds, whether they are equally wide and where sections \
           start. The lines are worked out from these rules after every edit.",
    params: &[
        LINE_FOR, LINE_BARS, LINE_EVEN, LINE_START, LINE_LAST, LINE_ON,
    ],
};

pub(crate) const SET_LINE_BASE: CommandInfo = CommandInfo {
    id: "set_line_base",
    aliases: &[],
    label: "Base a view's lines on others",
    help: "Says whose rules hold for the lines of a track alone or a score view where it has none \
           of its own, also when those change later.",
    params: &[
        ParamInfo {
            name: "for",
            required: true,
            default: None,
            help: "track1 (a track alone) or view1 (a score view)",
        },
        ParamInfo {
            name: "base",
            required: true,
            default: None,
            help: "auto (nobody's: automatic), song (all tracks) or view1 (a score view)",
        },
    ],
};

pub(crate) const SET_SECTION_LINE_RULES: CommandInfo = CommandInfo {
    id: "set_section_line_rules",
    aliases: &[],
    label: "Arrange a section's lines",
    help: "Sets the same for the section that starts at the measure. What is left out follows the \
           song's rules.",
    params: &[
        LINE_FOR, MEASURE, LINE_BARS, LINE_EVEN, LINE_START, LINE_LAST,
    ],
};

pub(crate) const SET_LINE_BARS: CommandInfo = CommandInfo {
    id: "set_line_bars",
    aliases: &[],
    label: "Set the bars of one line",
    help: "Gives one line of the section that starts at the measure (or, at bar 1, of the bars \
           before the first section) a number of bars of its own. The section's other lines \
           follow its rules.",
    params: &[
        LINE_FOR,
        MEASURE,
        ParamInfo {
            name: "line",
            required: true,
            default: None,
            help: "Which of the section's lines, from 1",
        },
        ParamInfo {
            name: "bars",
            required: false,
            default: Some("as the rules say"),
            help: "How many bars it holds, 1 to 32",
        },
    ],
};

pub(crate) const TAKE_FILE_LINES: CommandInfo = CommandInfo {
    id: "take_file_lines",
    aliases: &[],
    label: "Use the lines saved in the file",
    help: "Arranges the lines as the program that wrote the file did, Guitar Pro for example: a \
           number of bars for each section, and one of their own for lines that differ.",
    params: &[LINE_FOR],
};

const SEMITONES: ParamInfo = ParamInfo {
    name: "semitones",
    required: true,
    default: None,
    help: "Semitones to transpose by: 1 to 12 up, or -1 to -12 down",
};

pub(crate) const TRANSPOSE_SONG: CommandInfo = CommandInfo {
    id: "transpose_song",
    aliases: &["transpose"],
    label: "Transpose the song",
    help: "Moves what every track sounds like by the given semitones (up to an octave) while \
           the written notes and the tablature stay as they are, as Guitar Pro's track \
           transpose does; drum kits stay as they are. Each press adds to the last.",
    params: &[SEMITONES],
};

pub(crate) const SET_TRANSPOSITION: CommandInfo = CommandInfo {
    id: "set_transposition",
    aliases: &[],
    label: "Set the transposition",
    help: "Sets what every track sounds like relative to what is written, in semitones \
           (0 to -12 or 1 to 12). The written notes, the tablature and the score stay as \
           they are; drum kits stay as they are.",
    params: &[SEMITONES],
};

pub(crate) const TRANSPOSE_TRACK: CommandInfo = CommandInfo {
    id: "transpose_track",
    aliases: &[],
    label: "Transpose a track",
    help: "Moves what one track sounds like by the given semitones (up to an octave) while \
           its written notes stay as they are.",
    params: &[TRACK, SEMITONES],
};

pub(crate) const TRANSPOSE_NOTES: CommandInfo = CommandInfo {
    id: "transpose_notes",
    aliases: &[],
    label: "Transpose the notes",
    help: "Moves the notes themselves on the fretboard by the given semitones, re-fingered \
           onto the strings, so the tablature shows the new pitches. Without `track` it is \
           the whole song. A note that would leave the strings makes the edit fail.",
    params: &[TRACK, SEMITONES],
};

pub(crate) const TRANSPOSE_TUNINGS: CommandInfo = CommandInfo {
    id: "transpose_tunings",
    aliases: &["retune"],
    label: "Transpose the tunings",
    help: "Changes every instrument's open strings by the given semitones (a guitar from E \
           standard to Eb standard, say) and keeps the fret numbers and the tablature, so \
           the same fingerings sound an interval lower or higher. Tracks with no real \
           tuning (voice, piano, synth) have their notes moved; drum kits stay. Without \
           `track` it is the whole song, and its key signatures move by the same interval.",
    params: &[TRACK, SEMITONES],
};

pub(crate) const SET_TRANSPOSE_ACTIVE: CommandInfo = CommandInfo {
    id: "set_transpose_active",
    aliases: &[],
    label: "Switch the transposition on or off",
    help: "Off, the song sounds as written; on, it sounds transposed. The transposition \
           itself is kept (it is not a listening aid in the file).",
    params: &[ON],
};

pub(crate) const SET_TEMPO: CommandInfo = CommandInfo {
    id: "set_tempo",
    aliases: &[],
    label: "Set the tempo",
    help: "Sets the initial tempo in quarter notes per minute.",
    params: &[TEMPO],
};

pub(crate) const SET_BEAT_REST: CommandInfo = CommandInfo {
    id: "set_beat_rest",
    aliases: &["make_rest"],
    label: "Make the beat a rest",
    help: "Removes the beat's notes and leaves a rest of the same length.",
    params: &[TRACK, MEASURE, VOICE, BEAT],
};

pub(crate) const PASTE_TIE: CommandInfo = CommandInfo {
    id: "paste_tie",
    aliases: &[],
    label: "Restore a copied tie",
    help: "Marks an existing note as tied without filling earlier beats.",
    params: &[TRACK, MEASURE, VOICE, BEAT, STRING],
};

pub(crate) const SET_TIE: CommandInfo = CommandInfo {
    id: "set_tie",
    aliases: &[],
    label: "Tie or untie a note",
    help: "Ties a note to the last one on the same string, or removes the tie. Beats in \
           between (rests, other bars) get the note as ties too, so it is held all the way.",
    params: &[TRACK, MEASURE, VOICE, BEAT, STRING, TIE],
};

pub(crate) const SET_BEAT_TIE: CommandInfo = CommandInfo {
    id: "set_beat_tie",
    aliases: &[],
    label: "Tie or untie a whole beat",
    help: "Ties every note of the beat to the note on its string in the last chord before \
           it, so a chord continues as one (beats in between get the chord as ties too); \
           removes those ties again.",
    params: &[TRACK, MEASURE, VOICE, BEAT, TIE],
};

pub(crate) const SET_GRACE_BEAT: CommandInfo = CommandInfo {
    id: "set_grace_beat",
    aliases: &[],
    label: "Make a beat a grace beat",
    help: "Makes a beat a grace beat, whose notes ornament the next beat and take no time \
           (Guitar Pro's grace notes written as a beat of their own), or an ordinary beat \
           again.",
    params: &[TRACK, MEASURE, VOICE, BEAT, GRACE],
};

pub(crate) const SET_BEAT_TEXT: CommandInfo = CommandInfo {
    id: "set_beat_text",
    aliases: &[],
    label: "Set the text above a beat",
    help: "Writes text above a beat (Guitar Pro's beat text); an empty text removes it.",
    params: &[TRACK, MEASURE, VOICE, BEAT, TEXT],
};

pub(crate) const SET_LYRIC_LINE: CommandInfo = CommandInfo {
    id: "set_lyric_line",
    aliases: &[],
    label: "Set a lyric line",
    help: "Sets one of the five lyric lines: where its text starts and the syllables, \
           separated by spaces; an empty text removes the line.",
    params: &[
        ParamInfo {
            name: "line",
            required: true,
            default: None,
            help: "Lyric line, 1 to 5",
        },
        MEASURE,
        TEXT,
        ParamInfo {
            name: "track",
            required: false,
            default: Some("the lyric track"),
            help: "Track, 1-based (every track has its own lyrics); without it the track \
                   GP3-5 files carry lyrics on",
        },
    ],
};

pub(crate) const SET_CHORD_DIAGRAM: CommandInfo = CommandInfo {
    id: "set_chord_diagram",
    aliases: &[],
    label: "Set a chord diagram",
    help: "Sets the chord shape shown above a beat (name, base fret and a fret or x per \
           string); without a diagram it is removed.",
    params: &[
        TRACK,
        MEASURE,
        VOICE,
        BEAT,
        ParamInfo {
            name: "name",
            required: true,
            default: None,
            help: "The chord's name, such as C or Gb7/#11",
        },
        ParamInfo {
            name: "base",
            required: false,
            default: Some("0"),
            help: "The fret at the top of the diagram; 0 shows the nut",
        },
        ParamInfo {
            name: "frets",
            required: true,
            default: None,
            help: "A fret or x per string, lowest string first, separated by commas; \
                   string:fret pairs (string 0 the lowest) for a diagram with gaps",
        },
        ParamInfo {
            name: "strings",
            required: false,
            default: Some("6"),
            help: "How many strings the diagram shows",
        },
        ParamInfo {
            name: "shown_frets",
            required: false,
            default: Some("5"),
            help: "How many frets the diagram shows",
        },
        ParamInfo {
            name: "fingers",
            required: false,
            default: Some("none"),
            help: "The finger on each string, lowest string first, separated by commas: 1 to 4, \
                   t for the thumb, x for none",
        },
        ParamInfo {
            name: "show_fingers",
            required: false,
            default: Some("true with fingers"),
            help: "Whether the fingers are written under the diagram",
        },
        ParamInfo {
            name: "show_diagram",
            required: false,
            default: Some("true"),
            help: "Whether the score shows the grid, or the name alone",
        },
        ParamInfo {
            name: "show_name",
            required: false,
            default: Some("true"),
            help: "Whether the score shows the chord's name",
        },
    ],
};

pub(crate) const SET_DEAD_NOTE: CommandInfo = CommandInfo {
    id: "set_dead_note",
    aliases: &[],
    label: "Make a note dead",
    help: "Makes a note a dead (muted, x) note, or a normal note again.",
    params: &[TRACK, MEASURE, VOICE, BEAT, STRING, DEAD],
};

pub(crate) const SET_DYNAMIC: CommandInfo = CommandInfo {
    id: "set_dynamic",
    aliases: &[],
    label: "Set the dynamic",
    help: "Sets how loud a beat's notes are played (ppp to fff); later notes keep theirs.",
    params: &[TRACK, MEASURE, VOICE, BEAT, DYNAMIC],
};

pub(crate) const SET_MEASURE_TEMPO: CommandInfo = CommandInfo {
    id: "set_measure_tempo",
    aliases: &[],
    label: "Set the tempo at a measure",
    help: "Sets the tempo the measure starts at (a tempo change).",
    params: &[MEASURE, TEMPO],
};

pub(crate) const SET_TIME_SIGNATURE: CommandInfo = CommandInfo {
    id: "set_time_signature",
    aliases: &[],
    label: "Set the time signature",
    help: "Sets the time signature from the measure on, in every track, up to the next \
           measure that has a different one.",
    params: &[MEASURE, NUMERATOR, DENOMINATOR],
};

pub(crate) const SET_TIME_SIGNATURE_HERE: CommandInfo = CommandInfo {
    id: "set_time_signature_here",
    aliases: &[],
    label: "Set one bar's time signature",
    help: "Sets exactly this measure's time signature, in every track; the bars after it \
           keep theirs. Pasting bars uses it so a pasted signature does not run on.",
    params: &[MEASURE, NUMERATOR, DENOMINATOR],
};

pub(crate) const SET_KEY_SIGNATURE: CommandInfo = CommandInfo {
    id: "set_key_signature",
    aliases: &[],
    label: "Set the key signature",
    help: "Sets the key signature from the measure on, in every track, up to the next \
           measure that has a different one.",
    params: &[MEASURE, KEY, MINOR],
};

pub(crate) const SET_SECTION: CommandInfo = CommandInfo {
    id: "set_section",
    aliases: &[],
    label: "Set a section marker",
    help: "Names a section that starts at the measure.",
    params: &[MEASURE, TITLE, SECTION_COLOR],
};

pub(crate) const CLEAR_SECTION: CommandInfo = CommandInfo {
    id: "clear_section",
    aliases: &[],
    label: "Remove a section marker",
    help: "Removes the section marker at the measure, if there is one.",
    params: &[MEASURE],
};

pub(crate) const SET_REPEAT: CommandInfo = CommandInfo {
    id: "set_repeat",
    aliases: &["set_repeats"],
    label: "Set repeat signs and endings",
    help: "Sets the repeat start, the repeat end with how many times it plays again, and the \
           alternative endings of a measure.",
    params: &[MEASURE, START, END, ENDINGS],
};

pub(crate) const SET_DOUBLE_BAR: CommandInfo = CommandInfo {
    id: "set_double_bar",
    aliases: &["set_double_barline"],
    label: "Set a double barline",
    help: "Ends the measure with a double barline, which divides sections of the score.",
    params: &[MEASURE, DOUBLE_BAR],
};

pub(crate) const SET_FEEL: CommandInfo = CommandInfo {
    id: "set_feel",
    aliases: &["set_triplet_feel"],
    label: "Set the feel",
    help: "Sets how notes swing from the measure on, up to the next measure with another \
           feel: straight, triplet, dotted or Scottish (dotted and Scottish need GP7/GPX).",
    params: &[MEASURE, FEEL],
};

const VIEW: ParamInfo = ParamInfo {
    name: "view",
    required: true,
    default: None,
    help: "Score view, 1-based (one past the last adds a view)",
};

const VIEW_NAME: ParamInfo = ParamInfo {
    name: "name",
    required: true,
    default: None,
    help: "The view's name",
};

const VIEW_TRACKS: ParamInfo = ParamInfo {
    name: "tracks",
    required: true,
    default: None,
    help: "The tracks shown, top to bottom, each with its staves: 3:tab,1:both",
};

const HIDE_EMPTY: ParamInfo = ParamInfo {
    name: "hide_empty",
    required: false,
    default: Some("false"),
    help: "true to leave a track out of a line where it has no note",
};

const VISIBLE: ParamInfo = ParamInfo {
    name: "visible",
    required: true,
    default: None,
    help: "true or false",
};

pub(crate) const SET_SCORE_VIEW: CommandInfo = CommandInfo {
    id: "set_score_view",
    aliases: &[],
    label: "Set a score view",
    help: "Sets a named view of the score: which tracks it shows, in what order, with \
           which staves, and whether empty staves are left out; one past the last view adds \
           one. The app saves the views in the song's notes.",
    params: &[VIEW, VIEW_NAME, VIEW_TRACKS, HIDE_EMPTY],
};

pub(crate) const DELETE_SCORE_VIEW: CommandInfo = CommandInfo {
    id: "delete_score_view",
    aliases: &[],
    label: "Delete a score view",
    help: "Removes a named view of the score; the tracks stay as they are.",
    params: &[VIEW],
};

pub(crate) const SET_TRACK_VISIBLE: CommandInfo = CommandInfo {
    id: "set_track_visible",
    aliases: &[],
    label: "Show or hide a track in all tracks",
    help: "Whether the track is shown when all tracks are shown together (Guitar Pro's eye \
           in its track list); one track always stays shown.",
    params: &[TRACK, VISIBLE],
};

const MULTI_VOICE_ON: ParamInfo = ParamInfo {
    name: "on",
    required: true,
    default: None,
    help: "true: every voice, false: only the cursor's",
};

pub(crate) const SET_MULTI_VOICE: CommandInfo = CommandInfo {
    id: "set_multi_voice",
    aliases: &["multivoice"],
    label: "Multi-voice editing",
    help: "Guitar Pro's multivoice mode, saved with the song: every voice is shown black and \
           can be edited. Off, only the cursor's voice can; the others are gray.",
    params: &[MULTI_VOICE_ON],
};

pub(crate) const SET_DIRECTIONS: CommandInfo = CommandInfo {
    id: "set_directions",
    aliases: &["set_direction"],
    label: "Set the jumps and codas",
    help: "Sets the measure's navigation signs: where the music jumps to (segno, coda, fine) \
           and where it jumps from (D.C., D.S., to coda), or none.",
    params: &[MEASURE, DIRECTIONS],
};

pub(crate) const SET_FERMATA: CommandInfo = CommandInfo {
    id: "set_fermata",
    aliases: &["set_fermatas"],
    label: "Set a fermata",
    help: "Puts a fermata of the chosen length over a beat of the measure, or removes it.",
    params: &[MEASURE, FERMATA_AT, FERMATA],
};

pub(crate) const SET_CLEF: CommandInfo = CommandInfo {
    id: "set_clef",
    aliases: &[],
    label: "Set the clef",
    help: "Sets the clef of one track's standard-notation staff from a measure on, until \
           the next clef change.",
    params: &[TRACK, MEASURE, CLEF, CLEF_LAST],
};

pub(crate) const SET_PICKUP: CommandInfo = CommandInfo {
    id: "set_pickup",
    aliases: &["pickup", "upbeat", "anacrusis"],
    label: "Set the pickup bar",
    help: "Makes the song's first bar a pickup bar (an upbeat): it lasts only as long as its \
           notes, and the next bar follows at once.",
    params: &[PICKUP],
};

pub(crate) const SET_FREE_TIME: CommandInfo = CommandInfo {
    id: "set_free_time",
    aliases: &["set_free"],
    label: "Set free time",
    help: "Makes the measure free time (no metronome), or normal time again.",
    params: &[MEASURE, FREE_TIME],
};

pub(crate) const SET_SIMILE_MARK: CommandInfo = CommandInfo {
    id: "set_simile_mark",
    aliases: &["set_bar_repeat"],
    label: "Set a bar-repetition mark",
    help: "Repeats the previous bar (simple) or, in a pair, the previous two bars.",
    params: &[TRACK, MEASURE, SIMILE_MARK],
};

pub(crate) const SET_NOTE_EFFECT: CommandInfo = CommandInfo {
    id: "set_note_effect",
    aliases: &[],
    label: "Set a note effect",
    help: "Sets or clears one effect of a note, leaving its other effects alone.",
    params: &[TRACK, MEASURE, VOICE, BEAT, STRING, EFFECT, EFFECT_VALUE],
};

const HELD_BEND_VALUE: ParamInfo = ParamInfo {
    name: "value",
    required: true,
    default: None,
    help: "The bend over the whole held note (kind:position:value,..., positions 0 to 12 over \
           its length), or none",
};

pub(crate) const SET_HELD_BEND: CommandInfo = CommandInfo {
    id: "set_held_bend",
    aliases: &[],
    label: "Bend a held note",
    help: "Bends the whole note a note is held through by ties (over barlines) with one \
           shape, stored in pieces as Guitar Pro stores it, or clears every piece's bend.",
    params: &[TRACK, MEASURE, VOICE, BEAT, STRING, HELD_BEND_VALUE],
};

const RANGE_TRACK: ParamInfo = ParamInfo {
    name: "track",
    required: false,
    default: Some("every track"),
    help: "Track, 1-based; left out, every track (needed with `from_beat`)",
};

const RANGE_STAFF: ParamInfo = ParamInfo {
    name: "staff",
    required: false,
    default: Some("1"),
    help: "Staff of the track for a beat range, 1-based",
};

const RANGE_VOICE: ParamInfo = ParamInfo {
    name: "voice",
    required: false,
    default: Some("1"),
    help: "Voice for a beat range, 1-based",
};

const RANGE_FROM: ParamInfo = ParamInfo {
    name: "from",
    required: true,
    default: None,
    help: "First measure of the range, 1-based",
};

const RANGE_TO: ParamInfo = ParamInfo {
    name: "to",
    required: true,
    default: None,
    help: "Last measure of the range, 1-based",
};

const FROM_BEAT: ParamInfo = ParamInfo {
    name: "from_beat",
    required: false,
    default: Some("whole measures"),
    help: "First beat in the first measure, 1-based: makes the range a run of beats of one \
           voice (whole measures without it)",
};

const TO_BEAT: ParamInfo = ParamInfo {
    name: "to_beat",
    required: false,
    default: Some("whole measures"),
    help: "Last beat in the last measure, 1-based (with `from_beat`)",
};

const FILTER_STRINGS: ParamInfo = ParamInfo {
    name: "strings",
    required: false,
    default: Some("every string"),
    help: "Strings, 1-based (1 the highest), comma-separated such as 5,6; left out, every \
           string",
};

const FRETS: ParamInfo = ParamInfo {
    name: "frets",
    required: false,
    default: Some("0-127"),
    help: "Lowest and highest fret, both included, such as 0-3",
};

const CHORDS: ParamInfo = ParamInfo {
    name: "chords",
    required: false,
    default: Some("take"),
    help: "skip to leave chords out (beats with two or more notes), take to include them",
};

const PALM_MUTE_ON: ParamInfo = ParamInfo {
    name: "on",
    required: true,
    default: None,
    help: "true to palm mute the notes, false to take their palm mutes off",
};

pub(crate) const SET_PALM_MUTES: CommandInfo = CommandInfo {
    id: "set_palm_mutes",
    aliases: &["palm_mute"],
    label: "Set palm mutes",
    help: "Palm mutes every note of a range that is on the given strings and within the \
           fret range, or takes their palm mutes off: \"the low E and A strings up to fret \
           3\" in bars 5 to 12, say. Drum tracks are left alone. One undo step.",
    params: &[
        RANGE_TRACK,
        RANGE_STAFF,
        RANGE_VOICE,
        RANGE_FROM,
        FROM_BEAT,
        RANGE_TO,
        TO_BEAT,
        FILTER_STRINGS,
        FRETS,
        CHORDS,
        PALM_MUTE_ON,
    ],
};

const LET_RING_ON: ParamInfo = ParamInfo {
    name: "on",
    required: true,
    default: None,
    help: "true to let the notes ring, false to take that off them",
};

pub(crate) const SET_LET_RINGS: CommandInfo = CommandInfo {
    id: "set_let_rings",
    aliases: &[],
    label: "Set let ring on many notes",
    help: "Lets every note of a range ring that is on the given strings and within the fret \
           range, or takes that off them: strings 1 to 3 in bars 5 to 12, say. Drum tracks \
           are left alone. One undo step.",
    params: &[
        RANGE_TRACK,
        RANGE_STAFF,
        RANGE_VOICE,
        RANGE_FROM,
        FROM_BEAT,
        RANGE_TO,
        TO_BEAT,
        FILTER_STRINGS,
        FRETS,
        CHORDS,
        LET_RING_ON,
    ],
};

const DIRECTION: ParamInfo = ParamInfo {
    name: "direction",
    required: true,
    default: None,
    help: "higher (the string that sounds higher) or lower",
};

const KEEP: ParamInfo = ParamInfo {
    name: "keep",
    required: false,
    default: Some("pitch"),
    help: "What stays: pitch (on another fret) or fret (at another pitch)",
};

pub(crate) const MOVE_TO_STRING: CommandInfo = CommandInfo {
    id: "move_to_string",
    aliases: &[],
    label: "Move notes to the next string",
    help: "Moves the notes of a range that are on the given strings to the string beside \
           theirs, at the same pitch or with `keep=fret` on the same fret, with their \
           effects. Notes joined by a tie, a hammer-on, a pull-off or a slide move along. Those that \
           cannot be played there stay. One undo step.",
    params: &[
        RANGE_TRACK,
        RANGE_STAFF,
        RANGE_VOICE,
        RANGE_FROM,
        FROM_BEAT,
        RANGE_TO,
        TO_BEAT,
        FILTER_STRINGS,
        FRETS,
        CHORDS,
        DIRECTION,
        KEEP,
    ],
};

const TO_FRETS: ParamInfo = ParamInfo {
    name: "to_frets",
    required: true,
    default: None,
    help: "The frets to play in: the lowest and the highest, such as 5-9",
};

const TO_STRINGS: ParamInfo = ParamInfo {
    name: "to_strings",
    required: false,
    default: Some("every string"),
    help: "The strings to play on, 1-based (1 the highest), comma-separated such as 1,2",
};

pub(crate) const REFINGER: CommandInfo = CommandInfo {
    id: "refinger",
    aliases: &[],
    label: "Play notes in other frets",
    help: "Moves the notes of a range that are on the given strings and frets to the strings \
           where they lie in `to_frets`, or as near to them as they can be played, on \
           `to_strings` when given, at the same pitch and with their effects. Notes joined by a tie, a hammer-on, a pull-off \
           or a slide stay on one string, and a chord stays within a hand's span. One undo \
           step.",
    params: &[
        RANGE_TRACK,
        RANGE_STAFF,
        RANGE_VOICE,
        RANGE_FROM,
        FROM_BEAT,
        RANGE_TO,
        TO_BEAT,
        FILTER_STRINGS,
        FRETS,
        CHORDS,
        TO_FRETS,
        TO_STRINGS,
    ],
};

const FROM_VOICE: ParamInfo = ParamInfo {
    name: "from_voice",
    required: false,
    default: Some("the range's voice, else 1"),
    help: "The voice the notes are in, 1 to 4",
};

const TO_VOICE: ParamInfo = ParamInfo {
    name: "to_voice",
    required: true,
    default: None,
    help: "The other voice, 1 to 4",
};

pub(crate) const MOVE_TO_VOICE: CommandInfo = CommandInfo {
    id: "move_to_voice",
    aliases: &[],
    label: "Move notes to another voice",
    help: "Moves the notes of a range from one voice to another. They keep their time, length \
           and effects, and rests take their places. Notes joined by a tie, a hammer-on, a \
           pull-off or a slide move along. Where the other voice has a beat of the same \
           length at that time, they join it as a chord; where it plays another rhythm or \
           has a note on the string, nothing moves. One undo step.",
    params: &[
        RANGE_TRACK,
        RANGE_STAFF,
        RANGE_VOICE,
        RANGE_FROM,
        FROM_BEAT,
        RANGE_TO,
        TO_BEAT,
        FILTER_STRINGS,
        FRETS,
        CHORDS,
        FROM_VOICE,
        TO_VOICE,
    ],
};

pub(crate) const SWAP_VOICES: CommandInfo = CommandInfo {
    id: "swap_voices",
    aliases: &[],
    label: "Swap two voices",
    help: "Swaps two voices in whole bars: each takes the other's notes and rests. Bars \
           joined to them by a tie, a hammer-on or a slide are swapped too. One undo step.",
    params: &[
        RANGE_TRACK,
        RANGE_STAFF,
        RANGE_VOICE,
        RANGE_FROM,
        FROM_BEAT,
        RANGE_TO,
        TO_BEAT,
        FROM_VOICE,
        TO_VOICE,
    ],
};

const CLEAR_VOICE: ParamInfo = ParamInfo {
    name: "clear_voice",
    required: false,
    default: Some("every voice after the first"),
    help: "The voice to merge into voice 1, 2 to 4",
};

pub(crate) const CLEAR_VOICES: CommandInfo = CommandInfo {
    id: "clear_voices",
    aliases: &[],
    label: "Clear voices",
    help: "Merges one voice, or every voice after the first, into voice 1 in whole bars. Notes \
           go there as with `move_to_voice`, and rests disappear. Where voice 1 has another \
           rhythm or a note on the string, nothing changes. One undo step.",
    params: &[
        RANGE_TRACK,
        RANGE_STAFF,
        RANGE_VOICE,
        RANGE_FROM,
        FROM_BEAT,
        RANGE_TO,
        TO_BEAT,
        CLEAR_VOICE,
    ],
};

const PASSAGE_SEMITONES: ParamInfo = ParamInfo {
    name: "semitones",
    required: false,
    default: Some("none"),
    help: "How many semitones every note moves, -12 to 12 (this or `steps`)",
};

const PASSAGE_STEPS: ParamInfo = ParamInfo {
    name: "steps",
    required: false,
    default: Some("none"),
    help: "How many steps along the scale of the key, -7 to 7: 2 is a third up, -3 a fourth \
           down",
};

const PASSAGE_WHAT: ParamInfo = ParamInfo {
    name: "what",
    required: false,
    default: Some("both"),
    help: "`notes`, `chords` (the chord names alone) or `both`",
};

pub(crate) const TRANSPOSE_PASSAGE: CommandInfo = CommandInfo {
    id: "transpose_passage",
    aliases: &[],
    label: "Transpose a passage",
    help: "Moves the notes of a range by `semitones`, or by `steps` of the scale of each bar's \
           key, as a harmony is written. They find their places on the strings; notes tied to \
           them move along, and so do the chords over them, unless `what` says otherwise. \
           Drum kits stay. One undo step.",
    params: &[
        RANGE_TRACK,
        RANGE_STAFF,
        RANGE_VOICE,
        RANGE_FROM,
        FROM_BEAT,
        RANGE_TO,
        TO_BEAT,
        PASSAGE_SEMITONES,
        PASSAGE_STEPS,
        PASSAGE_WHAT,
    ],
};

pub(crate) const FIX_BARS: CommandInfo = CommandInfo {
    id: "fix_bars",
    aliases: &[],
    label: "Fill bars with rests",
    help: "Makes the bars of a range as long as their time signature: a bar that is too short \
           gets rests at its end, one that is too long loses the rests it ends with. Notes \
           always stay, so a bar whose notes alone are too long is left as it is. One undo \
           step.",
    params: &[
        RANGE_TRACK,
        RANGE_STAFF,
        RANGE_VOICE,
        RANGE_FROM,
        FROM_BEAT,
        RANGE_TO,
        TO_BEAT,
    ],
};

pub(crate) const SET_BEAT_EFFECT: CommandInfo = CommandInfo {
    id: "set_beat_effect",
    aliases: &[],
    label: "Set a beat effect",
    help: "Sets or clears one effect of a whole beat (stroke, slap, whammy, ...).",
    params: &[TRACK, MEASURE, VOICE, BEAT, EFFECT, EFFECT_VALUE],
};

pub(crate) const BATCH: CommandInfo = CommandInfo {
    id: "batch",
    aliases: &[],
    label: "Several edits at once",
    help: "A group of edits applied and undone as one step (used by the palette and paste).",
    params: &[],
};

pub(crate) const UNDO: CommandInfo = CommandInfo {
    id: "undo",
    aliases: &[],
    label: "Undo",
    help: "Undoes the last applied edit.",
    params: &[],
};

pub(crate) const REDO: CommandInfo = CommandInfo {
    id: "redo",
    aliases: &[],
    label: "Redo",
    help: "Re-applies the last undone edit.",
    params: &[],
};

/// Every command, in the order `gscore-cli commands` prints them.
pub const COMMANDS: &[CommandInfo] = &[
    SET_FRET,
    CLEAR_NOTE,
    MOVE_NOTE,
    SET_DURATION,
    INSERT_BEAT,
    PASTE_BEATS,
    PASTE_NOTE,
    DELETE_BEAT,
    INSERT_MEASURE,
    DELETE_MEASURE,
    MOVE_MEASURES,
    INSERT_TRACK,
    DELETE_TRACK,
    DUPLICATE_TRACK,
    MOVE_TRACK,
    RENAME_TRACK,
    SET_TRACK_SHORT_NAME,
    SET_TRACK_COLOR,
    SET_TRACK_SYMBOL,
    SET_TRACK_INSTRUMENT,
    SET_TRACK_SOUND,
    ADD_TRACK_SOUND,
    RENAME_TRACK_SOUND,
    SET_TRACK_SOUND_PROGRAM,
    DELETE_TRACK_SOUND,
    MOVE_TRACK_SOUND,
    SET_SOUND_SWITCH,
    REMOVE_SOUND_SWITCH,
    SET_MIDI_POINT,
    REMOVE_MIDI_POINT,
    SET_MIX_POINT,
    REMOVE_MIX_POINT,
    SET_PEDAL,
    SWITCH_MIX_POINTS,
    SET_MASTER_POINT,
    REMOVE_MASTER_POINT,
    SWITCH_MASTER_POINTS,
    SET_TEMPO_POINT,
    SET_TEMPO_LABEL,
    REMOVE_TEMPO_POINT,
    SET_SONG_SOUND,
    SET_SONG_MEDIA,
    SET_TRACK_VOLUME,
    SET_TRACK_PAN,
    SET_TRACK_REVERB,
    SET_TRACK_CHORUS,
    SET_TRACK_STAVES,
    SET_GRAND_STAFF,
    SET_MASTER_VOLUME,
    SET_MASTER_PAN,
    SET_TRACK_LET_RING,
    SET_TRACK_MUTE,
    SET_TRACK_SOLO,
    SET_TRACK_PROGRAM,
    SET_TRACK_DRUMS,
    SET_TRACK_CAPO,
    SET_TRACK_WRITTEN_PITCH,
    SET_CONCERT_TONE,
    SET_TRACK_STRINGS,
    SET_TRACK_TUNING,
    SET_TRACK_STRING_PITCH,
    SET_TRACK_TUNING_NAME,
    SET_SONG_TEXT,
    SET_PAGE_SETUP,
    SET_PAGE_LINE,
    SET_SYSTEM_BREAK,
    SET_BARS_PER_SYSTEM,
    SET_MEASURE_SCALE,
    SET_BEAT_SPACING,
    MOVE_MARK,
    SET_SCORE_LINE_BREAK,
    SET_LINE_RULES,
    SET_SECTION_LINE_RULES,
    SET_LINE_BASE,
    SET_LINE_BARS,
    TAKE_FILE_LINES,
    SET_TEMPO,
    TRANSPOSE_SONG,
    TRANSPOSE_TRACK,
    SET_TRANSPOSITION,
    TRANSPOSE_NOTES,
    TRANSPOSE_TUNINGS,
    SET_TRANSPOSE_ACTIVE,
    SET_BEAT_REST,
    SET_TIE,
    PASTE_TIE,
    SET_BEAT_TIE,
    SET_GRACE_BEAT,
    SET_BEAT_TEXT,
    SET_LYRIC_LINE,
    SET_CHORD_DIAGRAM,
    SET_DEAD_NOTE,
    SET_DYNAMIC,
    SET_MEASURE_TEMPO,
    SET_TIME_SIGNATURE,
    SET_TIME_SIGNATURE_HERE,
    SET_KEY_SIGNATURE,
    SET_SECTION,
    CLEAR_SECTION,
    SET_REPEAT,
    SET_DOUBLE_BAR,
    SET_FEEL,
    SET_FERMATA,
    SET_DIRECTIONS,
    SET_SCORE_VIEW,
    DELETE_SCORE_VIEW,
    SET_TRACK_VISIBLE,
    SET_MULTI_VOICE,
    SET_CLEF,
    SET_PICKUP,
    SET_FREE_TIME,
    SET_SIMILE_MARK,
    SET_NOTE_EFFECT,
    SET_HELD_BEND,
    SET_PALM_MUTES,
    SET_LET_RINGS,
    MOVE_TO_STRING,
    REFINGER,
    TRANSPOSE_PASSAGE,
    FIX_BARS,
    MOVE_TO_VOICE,
    SWAP_VOICES,
    CLEAR_VOICES,
    SET_BEAT_EFFECT,
    BATCH,
    UNDO,
    REDO,
];

/// The command with this id or alias, if any.
pub fn find_command(id: &str) -> Option<&'static CommandInfo> {
    COMMANDS
        .iter()
        .find(|info| info.id == id || info.aliases.contains(&id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn ids_and_aliases_are_unique() {
        let mut seen = BTreeSet::new();
        for info in COMMANDS {
            assert!(seen.insert(info.id), "duplicate id {}", info.id);
            for alias in info.aliases {
                assert!(seen.insert(*alias), "duplicate alias {alias}");
            }
        }
    }

    #[test]
    fn parameter_metadata_is_consistent() {
        for info in COMMANDS {
            assert!(!info.label.is_empty(), "{}", info.id);
            assert!(!info.help.is_empty(), "{}", info.id);
            let mut names = BTreeSet::new();
            for param in info.params {
                assert!(names.insert(param.name), "{}: {}", info.id, param.name);
                assert!(
                    !(param.required && param.default.is_some()),
                    "{}: {} is required and has a default",
                    info.id,
                    param.name
                );
                assert!(
                    param.required || param.default.is_some(),
                    "{}: optional {} has no default",
                    info.id,
                    param.name
                );
            }
        }
    }

    #[test]
    fn every_command_is_found_by_id_and_alias() {
        for info in COMMANDS {
            assert_eq!(find_command(info.id).map(|found| found.id), Some(info.id));
            for alias in info.aliases {
                assert_eq!(find_command(alias).map(|found| found.id), Some(info.id));
            }
        }
        assert!(find_command("not_a_command").is_none());
    }
}
