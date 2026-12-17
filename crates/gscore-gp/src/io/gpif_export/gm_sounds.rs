//! The sound Guitar Pro 7 gives each General MIDI program when it converts a GP3-5 file:
//! its sound bank path, preset name, label and patch, the track's icon and playing style.
//! Read from Guitar Pro 7's own saves of files whose tracks play every program (names and
//! ids only; Guitar Pro's effect settings are not copied). A track written without a
//! sound of its own gets its program's, so Guitar Pro knows the instrument and plays it.

/// One program's sound, as Guitar Pro writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GmSound {
    /// The sound bank path (`Stringed/Electric Guitars/Clean Guitar`).
    pub path: &'static str,
    /// The preset's name.
    pub name: &'static str,
    /// The name shown for the sound.
    pub label: &'static str,
    /// The RSE sound bank patch that plays it.
    pub patch: &'static str,
    /// The track's icon.
    pub icon: u8,
    /// The track's playing style (`Default`, `StringedFinger`, ...).
    pub style: &'static str,
}

/// The drum kit, which Guitar Pro gives every drum track (program 0 on channel 10).
pub(crate) const DRUM_KIT: GmSound = GmSound {
    path: "Drums/Drums/Drumkit",
    name: "Drum Kit",
    label: "000 Drum Kit",
    patch: "Drumkit-Master",
    icon: 18,
    style: "Default",
};

/// The sound of `program` (clamped to 0-127), or the drum kit for a drum track.
pub(crate) fn gm_sound(program: i32, percussion: bool) -> &'static GmSound {
    if percussion {
        return &DRUM_KIT;
    }
    let index = usize::try_from(program.clamp(0, 127)).unwrap_or(0);
    GM_SOUNDS.get(index).unwrap_or(&DRUM_KIT)
}

/// By General MIDI program.
const GM_SOUNDS: [GmSound; 128] = [
    // 0
    GmSound {
        path: "Orchestra/Keyboard/Acoustic Piano",
        name: "Acoustic Grand Piano",
        label: "Acoustic Grand Piano",
        patch: "German-APiano",
        icon: 10,
        style: "Default",
    },
    // 1
    GmSound {
        path: "Orchestra/Keyboard/Acoustic Piano",
        name: "Bright Acoustic Piano",
        label: "Bright Acoustic Piano",
        patch: "German-APiano",
        icon: 10,
        style: "Default",
    },
    // 2
    GmSound {
        path: "Orchestra/Keyboard/Acoustic Piano",
        name: "Electric Grand Piano",
        label: "Electric Grand Piano",
        patch: "German-APiano",
        icon: 10,
        style: "Default",
    },
    // 3
    GmSound {
        path: "Orchestra/Keyboard/Acoustic Piano",
        name: "Honky Tonk Piano",
        label: "Honky Tonk Piano",
        patch: "German-APiano",
        icon: 10,
        style: "Default",
    },
    // 4
    GmSound {
        path: "Orchestra/Keyboard/Electric Piano",
        name: "Rhodes Piano",
        label: "Rhodes Piano",
        patch: "MarkI-EPiano",
        icon: 10,
        style: "Default",
    },
    // 5
    GmSound {
        path: "Orchestra/Keyboard/Electric Piano",
        name: "Chorused Piano",
        label: "Chorused Piano",
        patch: "200A-EPiano",
        icon: 10,
        style: "Default",
    },
    // 6
    GmSound {
        path: "Orchestra/Keyboard/Clavinet",
        name: "Harpsichord",
        label: "Harpsichord",
        patch: "Harpsichord-Key",
        icon: 10,
        style: "Default",
    },
    // 7
    GmSound {
        path: "Orchestra/Keyboard/Clavinet",
        name: "Clavinet",
        label: "Clavinet",
        patch: "Harpsichord-Key",
        icon: 10,
        style: "Default",
    },
    // 8
    GmSound {
        path: "Orchestra/Other/Celesta",
        name: "Celesta",
        label: "Celesta",
        patch: "Celesta-Tuned",
        icon: 17,
        style: "Default",
    },
    // 9
    GmSound {
        path: "Orchestra/Other/Celesta",
        name: "Glockenspiel",
        label: "Glockenspiel",
        patch: "Celesta-Tuned",
        icon: 17,
        style: "Default",
    },
    // 10
    GmSound {
        path: "Orchestra/Other/Vibraphone",
        name: "Music Box",
        label: "Music Box",
        patch: "Vibraphone-Tuned",
        icon: 17,
        style: "Default",
    },
    // 11
    GmSound {
        path: "Orchestra/Other/Vibraphone",
        name: "Vibraphone",
        label: "Vibraphone",
        patch: "Vibraphone-Tuned",
        icon: 17,
        style: "Default",
    },
    // 12
    GmSound {
        path: "Orchestra/Other/Xylophone",
        name: "Marimba",
        label: "Marimba",
        patch: "Xylophone-Tuned",
        icon: 17,
        style: "Default",
    },
    // 13
    GmSound {
        path: "Orchestra/Other/Xylophone",
        name: "Xylophone",
        label: "Xylophone",
        patch: "Xylophone-Tuned",
        icon: 17,
        style: "Default",
    },
    // 14
    GmSound {
        path: "Orchestra/Other/Vibraphone",
        name: "Tubular Bells",
        label: "Tubular Bells",
        patch: "Vibraphone-Tuned",
        icon: 17,
        style: "Default",
    },
    // 15
    GmSound {
        path: "Stringed/Other Stringed Instruments/Banjo",
        name: "Dulcimer",
        label: "Dulcimer",
        patch: "5-Banjo",
        icon: 8,
        style: "Default",
    },
    // 16
    GmSound {
        path: "Orchestra/Keyboard/Organ",
        name: "Hammond Organ",
        label: "Hammond Organ",
        patch: "Jazz-Organ",
        icon: 10,
        style: "Default",
    },
    // 17
    GmSound {
        path: "Orchestra/Keyboard/Organ",
        name: "Percussive Organ",
        label: "Percussive Organ",
        patch: "Jazz-Organ",
        icon: 10,
        style: "Default",
    },
    // 18
    GmSound {
        path: "Orchestra/Keyboard/Organ",
        name: "Rock Organ",
        label: "Rock Organ",
        patch: "Jazz-Organ",
        icon: 10,
        style: "Default",
    },
    // 19
    GmSound {
        path: "Orchestra/Keyboard/Organ",
        name: "Church Organ",
        label: "Church Organ",
        patch: "Ballad-Organ",
        icon: 10,
        style: "Default",
    },
    // 20
    GmSound {
        path: "Orchestra/Winds/Other Winds",
        name: "Reed Organ",
        label: "Reed Organ",
        patch: "Oboe-Solo",
        icon: 10,
        style: "Default",
    },
    // 21
    GmSound {
        path: "Stringed/Acoustic Guitars/Steel Guitar",
        name: "Accordion",
        label: "Accordion",
        patch: "Accordion",
        icon: 10,
        style: "Default",
    },
    // 22
    GmSound {
        path: "Orchestra/Winds/Harmonica",
        name: "Harmonica",
        label: "Harmonica",
        patch: "Harmonica",
        icon: 15,
        style: "Default",
    },
    // 23
    GmSound {
        path: "Stringed/Acoustic Guitars/Steel Guitar",
        name: "Tango Accordion",
        label: "Tango Accordion",
        patch: "Bandoneon",
        icon: 10,
        style: "Default",
    },
    // 24
    GmSound {
        path: "Stringed/Acoustic Guitars/Nylon Guitar",
        name: "Acoustic Guitar (nylon)",
        label: "Acoustic Guitar (nylon)",
        patch: "Concerto-Nylon",
        icon: 23,
        style: "Default",
    },
    // 25
    GmSound {
        path: "Stringed/Acoustic Guitars/Steel Guitar",
        name: "Acoustic Guitar (steel)",
        label: "Acoustic Guitar (steel)",
        patch: "D-Steel",
        icon: 1,
        style: "Default",
    },
    // 26
    GmSound {
        path: "Stringed/Electric Guitars/Jazz Guitar",
        name: "Electric Guitar (jazz)",
        label: "Electric Guitar (jazz)",
        patch: "ES-Guitar",
        icon: 24,
        style: "Default",
    },
    // 27
    GmSound {
        path: "Stringed/Electric Guitars/Clean Guitar",
        name: "Electric Guitar (clean)",
        label: "Electric Guitar (clean)",
        patch: "Strat-Guitar",
        icon: 4,
        style: "Default",
    },
    // 28
    GmSound {
        path: "Stringed/Electric Guitars/Clean Guitar",
        name: "Electric Guitar (muted)",
        label: "Electric Guitar (muted)",
        patch: "Strat-Guitar",
        icon: 4,
        style: "Default",
    },
    // 29
    GmSound {
        path: "Stringed/Electric Guitars/Overdrive Guitar",
        name: "Overdriven Guitar",
        label: "Overdriven Guitar",
        patch: "Strat-Guitar",
        icon: 4,
        style: "Default",
    },
    // 30
    GmSound {
        path: "Stringed/Electric Guitars/Distortion Guitar",
        name: "Distortion Guitar_Edit",
        label: "Distortion Guitar",
        patch: "Classic-Guitar",
        icon: 24,
        style: "Default",
    },
    // 31
    GmSound {
        path: "Stringed/Electric Guitars/Distortion Guitar",
        name: "Guitar Harmonics",
        label: "Guitar Harmonics",
        patch: "Classic-Guitar",
        icon: 24,
        style: "Default",
    },
    // 32
    GmSound {
        path: "Stringed/Basses/Acoustic Bass",
        name: "Acoustic Bass",
        label: "Acoustic Bass",
        patch: "Acoustic-Bass",
        icon: 5,
        style: "Default",
    },
    // 33
    GmSound {
        path: "Stringed/Basses/Clean Bass",
        name: "Electric Bass (finger)",
        label: "Electric Bass (finger)",
        patch: "Pre-Bass",
        icon: 5,
        style: "StringedFinger",
    },
    // 34
    GmSound {
        path: "Stringed/Basses/Clean Bass",
        name: "Electric Bass (pick)",
        label: "Electric Bass (pick)",
        patch: "Pre-Bass",
        icon: 5,
        style: "StringedPick",
    },
    // 35
    GmSound {
        path: "Stringed/Basses/Fretless Bass",
        name: "Fretless Bass",
        label: "Fretless Bass",
        patch: "Fretless-Bass",
        icon: 5,
        style: "Default",
    },
    // 36
    GmSound {
        path: "Stringed/Basses/Slap Bass",
        name: "Slap Bass 1",
        label: "Slap Bass 1",
        patch: "Modern-Bass",
        icon: 5,
        style: "BassSlap",
    },
    // 37
    GmSound {
        path: "Stringed/Basses/Slap Bass",
        name: "Slap Bass 2",
        label: "Slap Bass 2",
        patch: "Pre-Bass",
        icon: 5,
        style: "BassSlap",
    },
    // 38
    GmSound {
        path: "Stringed/Basses/Synth Bass",
        name: "Synth Bass1",
        label: "Synth Bass",
        patch: "FMSyn-Bass",
        icon: 12,
        style: "Default",
    },
    // 39
    GmSound {
        path: "Orchestra/Synth/Bass",
        name: "Synth Bass2",
        label: "Giorgio",
        patch: "Dep-Bass",
        icon: 12,
        style: "Default",
    },
    // 40
    GmSound {
        path: "Orchestra/Strings/Violin",
        name: "Violin",
        label: "Violin",
        patch: "Violin-Solo",
        icon: 11,
        style: "Default",
    },
    // 41
    GmSound {
        path: "Orchestra/Strings/Viola",
        name: "Viola",
        label: "Viola",
        patch: "Viola-Solo",
        icon: 11,
        style: "Default",
    },
    // 42
    GmSound {
        path: "Orchestra/Strings/Cello",
        name: "Cello",
        label: "Cello",
        patch: "Cello-Solo",
        icon: 11,
        style: "Default",
    },
    // 43
    GmSound {
        path: "Orchestra/Strings/Contrabass",
        name: "Contrabass",
        label: "Contrabass",
        patch: "Contrabass-Solo",
        icon: 11,
        style: "Default",
    },
    // 44
    GmSound {
        path: "Orchestra/Strings/Violin",
        name: "Tremolo Strings",
        label: "Tremolo Strings",
        patch: "Violin1-Ensemble",
        icon: 11,
        style: "Default",
    },
    // 45
    GmSound {
        path: "Orchestra/Strings/Violin",
        name: "Pizzicato Strings",
        label: "Pizzicato Strings",
        patch: "Violin1-Ensemble-Pizz",
        icon: 11,
        style: "Default",
    },
    // 46
    GmSound {
        path: "Orchestra/Strings/Harp",
        name: "Harp",
        label: "Harp",
        patch: "Harp-Solo",
        icon: 10,
        style: "Default",
    },
    // 47
    GmSound {
        path: "Orchestra/Other/Timpani",
        name: "Timpani",
        label: "Timpani",
        patch: "TimpaniHi-Tuned",
        icon: 20,
        style: "Default",
    },
    // 48
    GmSound {
        path: "Orchestra/Strings/Violin",
        name: "String Ensemble 1",
        label: "String Ensemble 1",
        patch: "Violin1-Ensemble",
        icon: 11,
        style: "Default",
    },
    // 49
    GmSound {
        path: "Orchestra/Strings/Violin",
        name: "String Ensemble 2",
        label: "String Ensemble 2",
        patch: "Violin1-Ensemble",
        icon: 11,
        style: "Default",
    },
    // 50
    GmSound {
        path: "Orchestra/Strings/Violin",
        name: "SynthStrings 1",
        label: "SynthStrings 1",
        patch: "Violin1-Ensemble",
        icon: 11,
        style: "Default",
    },
    // 51
    GmSound {
        path: "Orchestra/Strings/Violin",
        name: "SynthStrings 2",
        label: "SynthStrings 2",
        patch: "Lucid-Pad",
        icon: 11,
        style: "Default",
    },
    // 52
    GmSound {
        path: "Orchestra/Other/Singer",
        name: "Choir Aahs",
        label: "Choir Aahs",
        patch: "Vocal-Pad",
        icon: 16,
        style: "Default",
    },
    // 53
    GmSound {
        path: "Orchestra/Other/Singer",
        name: "Voice Oohs",
        label: "Voice Oohs",
        patch: "MetaChoir-Pad",
        icon: 16,
        style: "Default",
    },
    // 54
    GmSound {
        path: "Orchestra/Other/Singer",
        name: "Synth Voice",
        label: "Synth Voice",
        patch: "MetaChoir-Pad",
        icon: 16,
        style: "Default",
    },
    // 55
    GmSound {
        path: "Orchestra/Synth/Pad",
        name: "Orchestra Hit",
        label: "Orchestra Hit",
        patch: "OBStrings-Pad",
        icon: 12,
        style: "Default",
    },
    // 56
    GmSound {
        path: "Orchestra/Winds/Trumpet",
        name: "Trumpet",
        label: "Trumpet",
        patch: "Trumpet-Solo",
        icon: 13,
        style: "Default",
    },
    // 57
    GmSound {
        path: "Orchestra/Winds/Trombone",
        name: "Trombone",
        label: "Solo",
        patch: "Trombone-Solo",
        icon: 13,
        style: "Default",
    },
    // 58
    GmSound {
        path: "Orchestra/Winds/Tuba",
        name: "Tuba",
        label: "Tuba",
        patch: "BassTuba-Solo",
        icon: 13,
        style: "Default",
    },
    // 59
    GmSound {
        path: "Orchestra/Winds/Trumpet",
        name: "Muted Trumpet",
        label: "Muted Trumpet",
        patch: "Trumpet-Sordino-Solo",
        icon: 13,
        style: "Default",
    },
    // 60
    GmSound {
        path: "Orchestra/Winds/Other Winds",
        name: "French Horn",
        label: "French Horn",
        patch: "FrenchHorn-Solo",
        icon: 13,
        style: "Default",
    },
    // 61
    GmSound {
        path: "Orchestra/Winds/Other Winds",
        name: "Brass Section",
        label: "Brass Section",
        patch: "Trumpet-Ensemble",
        icon: 13,
        style: "Default",
    },
    // 62
    GmSound {
        path: "Orchestra/Synth/Brass",
        name: "Synth Brass 1",
        label: "Synth Brass 1",
        patch: "Simple-Brass",
        icon: 13,
        style: "Default",
    },
    // 63
    GmSound {
        path: "Orchestra/Synth/Brass",
        name: "Synth Brass 2",
        label: "Synth Brass 2",
        patch: "Matrix-Brass",
        icon: 13,
        style: "Default",
    },
    // 64
    GmSound {
        path: "Orchestra/Winds/Saxophone",
        name: "Soprano Sax",
        label: "Soprano Sax",
        patch: "Soprano-Sax",
        icon: 14,
        style: "Default",
    },
    // 65
    GmSound {
        path: "Orchestra/Winds/Saxophone",
        name: "Alto Sax",
        label: "Alto Sax",
        patch: "Alto-Sax",
        icon: 14,
        style: "Default",
    },
    // 66
    GmSound {
        path: "Orchestra/Winds/Saxophone",
        name: "Tenor Sax",
        label: "Tenor Sax",
        patch: "Tenor-Sax",
        icon: 14,
        style: "Default",
    },
    // 67
    GmSound {
        path: "Orchestra/Winds/Saxophone",
        name: "Baritone Sax",
        label: "Baritone Sax",
        patch: "Baritone-Sax",
        icon: 14,
        style: "Default",
    },
    // 68
    GmSound {
        path: "Orchestra/Winds/Other Winds",
        name: "Oboe",
        label: "Oboe",
        patch: "Oboe-Solo",
        icon: 14,
        style: "Default",
    },
    // 69
    GmSound {
        path: "Orchestra/Winds/Other Winds",
        name: "English Horn",
        label: "English Horn",
        patch: "EnglishHorn-Solo",
        icon: 14,
        style: "Default",
    },
    // 70
    GmSound {
        path: "Orchestra/Winds/Bassoon",
        name: "Bassoon",
        label: "Bassoon",
        patch: "Bassoon-Solo",
        icon: 14,
        style: "Default",
    },
    // 71
    GmSound {
        path: "Orchestra/Winds/Clarinet",
        name: "Clarinet",
        label: "Clarinet",
        patch: "Clarinet-Solo",
        icon: 14,
        style: "Default",
    },
    // 72
    GmSound {
        path: "Orchestra/Winds/Flute",
        name: "Piccolo",
        label: "Piccolo",
        patch: "Piccolo-Solo",
        icon: 14,
        style: "Default",
    },
    // 73
    GmSound {
        path: "Orchestra/Winds/Flute",
        name: "Flute",
        label: "Flute",
        patch: "Flute-Solo",
        icon: 15,
        style: "Default",
    },
    // 74
    GmSound {
        path: "Orchestra/Winds/Flute",
        name: "Recorder",
        label: "Recorder",
        patch: "Recorder-Solo",
        icon: 15,
        style: "Default",
    },
    // 75
    GmSound {
        path: "Orchestra/Winds/Flute",
        name: "Pan Flute",
        label: "Pan Flute",
        patch: "Flute-Solo",
        icon: 15,
        style: "Default",
    },
    // 76
    GmSound {
        path: "Orchestra/Winds/Flute",
        name: "Blown Bottle",
        label: "Blown Bottle",
        patch: "Recorder-Solo",
        icon: 15,
        style: "Default",
    },
    // 77
    GmSound {
        path: "Orchestra/Winds/Flute",
        name: "Shakuhachi",
        label: "Shakuhachi",
        patch: "Flute-Solo",
        icon: 15,
        style: "Default",
    },
    // 78
    GmSound {
        path: "Orchestra/Winds/Flute",
        name: "Whistle",
        label: "Whistle",
        patch: "Recorder-Solo",
        icon: 15,
        style: "Default",
    },
    // 79
    GmSound {
        path: "Orchestra/Winds/Flute",
        name: "Ocarina",
        label: "Ocarina",
        patch: "Flute-Solo",
        icon: 15,
        style: "Default",
    },
    // 80
    GmSound {
        path: "Orchestra/Synth/Lead",
        name: "Lead 1 (square)",
        label: "Lead 1 (square)",
        patch: "Classic-Lead",
        icon: 12,
        style: "Default",
    },
    // 81
    GmSound {
        path: "Orchestra/Synth/Lead",
        name: "Lead 2 (sawtooth)",
        label: "Lead 2 (sawtooth)",
        patch: "Classic-Lead",
        icon: 12,
        style: "Default",
    },
    // 82
    GmSound {
        path: "Orchestra/Synth/Lead",
        name: "Lead 3 (calliope)",
        label: "Lead 3 (calliope)",
        patch: "Bottle-Pad",
        icon: 12,
        style: "Default",
    },
    // 83
    GmSound {
        path: "Orchestra/Synth/Lead",
        name: "Lead 4 (chiff)",
        label: "Lead 4 (chiff)",
        patch: "Brassy-Lead",
        icon: 12,
        style: "Default",
    },
    // 84
    GmSound {
        path: "Orchestra/Synth/Lead",
        name: "Lead 5 (charang)",
        label: "Lead 5 (charang)",
        patch: "Classic-Lead",
        icon: 12,
        style: "Default",
    },
    // 85
    GmSound {
        path: "Orchestra/Synth/Lead",
        name: "Lead 6 (voice)",
        label: "Lead 6 (voice)",
        patch: "Vox-Pad",
        icon: 12,
        style: "Default",
    },
    // 86
    GmSound {
        path: "Orchestra/Synth/Lead",
        name: "Lead 7 (fifths)",
        label: "Lead 7 (fifths)",
        patch: "Classic-Lead",
        icon: 12,
        style: "Default",
    },
    // 87
    GmSound {
        path: "Orchestra/Synth/Lead",
        name: "Lead 8 (bass+lead)",
        label: "Lead 8 (bass+lead)",
        patch: "Classic-Lead",
        icon: 12,
        style: "Default",
    },
    // 88
    GmSound {
        path: "Orchestra/Synth/Pad",
        name: "Pad 1 (new age)",
        label: "Pad 1 (new age)",
        patch: "Intimacy-Pad",
        icon: 12,
        style: "Default",
    },
    // 89
    GmSound {
        path: "Orchestra/Synth/Pad",
        name: "Pad 2 (warm)",
        label: "Pad 2 (warm)",
        patch: "Vox-Pad",
        icon: 12,
        style: "Default",
    },
    // 90
    GmSound {
        path: "Orchestra/Synth/Pad",
        name: "Pad 3 (polysynth)",
        label: "Pad 3 (polysynth)",
        patch: "Brassy-Lead",
        icon: 12,
        style: "Default",
    },
    // 91
    GmSound {
        path: "Orchestra/Synth/Pad",
        name: "Pad 4 (choir)",
        label: "Pad 4 (choir)",
        patch: "Vocal-Pad",
        icon: 12,
        style: "Default",
    },
    // 92
    GmSound {
        path: "Orchestra/Synth/Pad",
        name: "Pad 5 (bowed)",
        label: "Pad 5 (bowed)",
        patch: "Lush-Pad",
        icon: 12,
        style: "Default",
    },
    // 93
    GmSound {
        path: "Orchestra/Synth/Pad",
        name: "Pad 6 (metallic)",
        label: "Pad 6 (metallic)",
        patch: "Lucid-Pad",
        icon: 12,
        style: "Default",
    },
    // 94
    GmSound {
        path: "Orchestra/Synth/Pad",
        name: "Pad 7 (halo)",
        label: "Pad",
        patch: "Vocal-Pad",
        icon: 12,
        style: "Default",
    },
    // 95
    GmSound {
        path: "Orchestra/Synth/Pad",
        name: "Pad 8 (sweep)",
        label: "Pad",
        patch: "Rosin-Pad",
        icon: 12,
        style: "Default",
    },
    // 96
    GmSound {
        path: "Orchestra/Synth/Sequencer",
        name: "FX1 (rain)",
        label: "FX1 (rain)",
        patch: "Harpy-Seq",
        icon: 21,
        style: "Default",
    },
    // 97
    GmSound {
        path: "Orchestra/Other/Celesta",
        name: "FX2 (soundtrack)",
        label: "FX2 (soundtrack)",
        patch: "Mini-Pad",
        icon: 21,
        style: "Default",
    },
    // 98
    GmSound {
        path: "Orchestra/Synth/Sequencer",
        name: "FX3 (crystal)",
        label: "FX3 (crystal)",
        patch: "Bottle-Pad",
        icon: 21,
        style: "Default",
    },
    // 99
    GmSound {
        path: "Orchestra/Synth/Sequencer",
        name: "FX4 (atmosphere)",
        label: "FX4 (atmosphere)",
        patch: "Rubber-Lead",
        icon: 21,
        style: "Default",
    },
    // 100
    GmSound {
        path: "Orchestra/Synth/Lead",
        name: "FX5 (brightness)",
        label: "FX5 (brightness)",
        patch: "Celesta-Tuned",
        icon: 21,
        style: "Default",
    },
    // 101
    GmSound {
        path: "Orchestra/Synth/Lead",
        name: "FX6 (goblin)",
        label: "FX6 (goblin)",
        patch: "Recorder-Solo",
        icon: 21,
        style: "Default",
    },
    // 102
    GmSound {
        path: "Orchestra/Synth/Lead",
        name: "FX7 (echoes)",
        label: "FX7 (echoes)",
        patch: "Recorder-Solo",
        icon: 21,
        style: "Default",
    },
    // 103
    GmSound {
        path: "Orchestra/Synth/Brass",
        name: "FX8 (sci-fi)",
        label: "FX8 (sci-fi)",
        patch: "Simple-Brass",
        icon: 21,
        style: "Default",
    },
    // 104
    GmSound {
        path: "Stringed/Electric Guitars/Clean Guitar",
        name: "Sitar",
        label: "Sitar",
        patch: "Electric-Sitar",
        icon: 4,
        style: "Default",
    },
    // 105
    GmSound {
        path: "Stringed/Other Stringed Instruments/Banjo",
        name: "Banjo",
        label: "Banjo",
        patch: "5-Banjo",
        icon: 8,
        style: "Default",
    },
    // 106
    GmSound {
        path: "Stringed/Other Stringed Instruments/Ukulele",
        name: "Shamisen",
        label: "Shamisen",
        patch: "CC-Ukulele",
        icon: 7,
        style: "Default",
    },
    // 107
    GmSound {
        path: "Stringed/Other Stringed Instruments/Banjo",
        name: "Koto",
        label: "Koto",
        patch: "5-Banjo",
        icon: 8,
        style: "Default",
    },
    // 108
    GmSound {
        path: "Orchestra/Other/Xylophone",
        name: "Kalimba",
        label: "Kalimba",
        patch: "Xylophone-Tuned",
        icon: 17,
        style: "Default",
    },
    // 109
    GmSound {
        path: "Orchestra/Keyboard/Acoustic Piano",
        name: "Bagpipe",
        label: "Bagpipe",
        patch: "Bagpipe",
        icon: 14,
        style: "Default",
    },
    // 110
    GmSound {
        path: "Orchestra/Strings/Violin",
        name: "Fiddle",
        label: "Fiddle",
        patch: "Violin-Solo",
        icon: 11,
        style: "Default",
    },
    // 111
    GmSound {
        path: "Orchestra/Keyboard/Acoustic Piano",
        name: "Shanai",
        label: "Shanai",
        patch: "Oboe-Solo",
        icon: 15,
        style: "Default",
    },
    // 112
    GmSound {
        path: "Orchestra/Other/Celesta",
        name: "Tinkle Bell",
        label: "Tinkle Bell",
        patch: "Celesta-Tuned",
        icon: 17,
        style: "Default",
    },
    // 113
    GmSound {
        path: "Orchestra/Other/Celesta",
        name: "Agogo",
        label: "Agogo",
        patch: "Xylophone-Tuned",
        icon: 19,
        style: "Default",
    },
    // 114
    GmSound {
        path: "Orchestra/Other/Vibraphone",
        name: "Steel Drums",
        label: "Steel Drums",
        patch: "Vibraphone-Tuned",
        icon: 17,
        style: "Default",
    },
    // 115
    GmSound {
        path: "Orchestra/Other/Xylophone",
        name: "Woodblock",
        label: "Woodblock",
        patch: "Xylophone-Tuned",
        icon: 19,
        style: "Default",
    },
    // 116
    GmSound {
        path: "Orchestra/Other/Xylophone",
        name: "Taiko Drum",
        label: "Taiko Drum",
        patch: "Xylophone-Tuned",
        icon: 20,
        style: "Default",
    },
    // 117
    GmSound {
        path: "Orchestra/Other/Xylophone",
        name: "Melodic Tom",
        label: "Melodic Tom",
        patch: "Xylophone-Tuned",
        icon: 20,
        style: "Default",
    },
    // 118
    GmSound {
        path: "Orchestra/Other/Xylophone",
        name: "Synth Drum",
        label: "Synth Drum",
        patch: "Xylophone-Tuned",
        icon: 20,
        style: "Default",
    },
    // 119
    GmSound {
        path: "Orchestra/Other/Celesta",
        name: "Reverse Cymbal",
        label: "Reverse Cymbal",
        patch: "Celesta-Tuned",
        icon: 19,
        style: "Default",
    },
    // 120
    GmSound {
        path: "Stringed/Acoustic Guitars/Steel Guitar",
        name: "Guitar Fret Noise",
        label: "Guitar Fret Noise",
        patch: "D-Steel",
        icon: 21,
        style: "Default",
    },
    // 121
    GmSound {
        path: "Orchestra/Keyboard/Acoustic Piano",
        name: "Breathe Noise",
        label: "Breathe Noise",
        patch: "Recorder-Solo",
        icon: 21,
        style: "Default",
    },
    // 122
    GmSound {
        path: "Orchestra/Keyboard/Acoustic Piano",
        name: "Seashore",
        label: "Seashore",
        patch: "Recorder-Solo",
        icon: 21,
        style: "Default",
    },
    // 123
    GmSound {
        path: "Orchestra/Keyboard/Acoustic Piano",
        name: "Birdtweet",
        label: "Birdtweet",
        patch: "Recorder-Solo",
        icon: 21,
        style: "Default",
    },
    // 124
    GmSound {
        path: "Drums/Idiophone Percussion/Maracas",
        name: "Telephone Ring",
        label: "Telephone Ring",
        patch: "Celesta-Tuned",
        icon: 21,
        style: "Default",
    },
    // 125
    GmSound {
        path: "Orchestra/Keyboard/Acoustic Piano",
        name: "Helicopter_edit",
        label: "Helicopter",
        patch: "Recorder-Solo",
        icon: 21,
        style: "Default",
    },
    // 126
    GmSound {
        path: "Drums/Idiophone Percussion/Hand Clap",
        name: "Applause",
        label: "Applause",
        patch: "GroupHandClap-Percu",
        icon: 21,
        style: "Default",
    },
    // 127
    GmSound {
        path: "Drums/Idiophone Percussion/Maracas",
        name: "Gunshot",
        label: "Gunshot",
        patch: "TimpaniHi-Tuned",
        icon: 21,
        style: "Default",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_have_guitar_pros_sounds() {
        assert_eq!(
            gm_sound(30, false).path,
            "Stringed/Electric Guitars/Distortion Guitar"
        );
        assert_eq!(gm_sound(30, false).patch, "Classic-Guitar");
        assert_eq!(gm_sound(33, false).style, "StringedFinger");
        assert_eq!(gm_sound(0, false).name, "Acoustic Grand Piano");
        assert_eq!(gm_sound(30, true), &DRUM_KIT);
        assert_eq!(gm_sound(200, false), gm_sound(127, false));
        assert!(
            GM_SOUNDS
                .iter()
                .all(|sound| !sound.path.is_empty() && !sound.patch.is_empty())
        );
    }

    /// A GP5 track (program 26, jazz guitar) saved as GP7 plays Guitar Pro's own sound
    /// for its program, with its icon, instead of a MIDI sound Guitar Pro shows as "?".
    #[test]
    fn a_gp5_track_is_saved_with_guitar_pros_sound() {
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/basic/note_lengths.gp5"
        ));
        let mut song = crate::model::Song::default();
        song.read_gp5(bytes).expect("read");
        let xml = song.write_gpif().expect("written");
        let sound = gm_sound(26, false);
        assert_eq!(sound.path, "Stringed/Electric Guitars/Jazz Guitar");
        for expected in [
            format!("<Path>{}</Path>", sound.path),
            format!("<SoundbankPatch>{}</SoundbankPatch>", sound.patch),
            format!("<IconId>{}</IconId>", sound.icon),
            "<AudioEngineState>RSE</AudioEngineState>".to_owned(),
            "<ForcedSound>-1</ForcedSound>".to_owned(),
            "<UseOneChannelPerString/>".to_owned(),
            "<Pickups>".to_owned(),
            "<EffectChain>".to_owned(),
            "<Type>DSPParam_11</Type>".to_owned(),
            format!("{};{};User", sound.path, sound.name),
        ] {
            assert!(xml.contains(&expected), "{expected} missing");
        }
        assert!(!xml.contains("Midi/"));
        // Every program's generated preset has the pickup/effect data Guitar Pro's RSE
        // needs; a bare patch name plays nothing there.
        for program in 0..128 {
            let rse = super::super::gm_sounds_rse::rse(program, false);
            assert!(rse.contains("<EffectChain>"), "program {program}");
            assert!(rse.contains("<Pickups>"), "program {program}");
        }
        assert!(super::super::gm_sounds_rse::rse(0, true).contains("<EffectChain>"));
    }

    /// A sound written by an older build has only the patch; saving it again completes it.
    #[test]
    fn a_bare_generated_sound_is_completed() {
        let sound = gm_sound(29, false);
        let bare = format!(
            "<Sounds><Sound><Name>{}</Name><Path>{}</Path>\
             <RSE><SoundbankPatch>{}</SoundbankPatch></RSE></Sound></Sounds>",
            sound.name, sound.path, sound.patch
        );
        assert!(super::super::bare_sound(&bare, sound));
        let full = super::super::generated_sound_xml(sound, 29, false);
        assert!(full.contains("<Pickups>"), "{full}");
        assert!(full.contains("<EffectChain>"), "{full}");
        assert!(!super::super::bare_sound(&full, sound));
        // Another preset's patch is left alone.
        assert!(!super::super::bare_sound(&bare, gm_sound(30, false)));
        // A file's own label ("Drum Kit", not the generated "000 Drum Kit") means its
        // sound is the file's, not one an older build wrote: it is kept verbatim.
        let own_label = "<Sounds><Sound><Name>Drum Kit</Name>\
             <Label><![CDATA[Drum Kit]]></Label><Path>Drums/Drums/Drumkit</Path>\
             <Role>User</Role><MIDI><LSB>0</LSB><MSB>0</MSB><Program>0</Program></MIDI>\
             <RSE><SoundbankPatch>Drumkit-Master</SoundbankPatch></RSE></Sound></Sounds>";
        assert!(!super::super::bare_sound(own_label, gm_sound(0, true)));
        // What an older GuitarScore build wrote for the kit (its generated label, no
        // effect chain) is still completed.
        let old_drum = "<Sounds><Sound><Name>Drum Kit</Name>\
             <Label><![CDATA[000 Drum Kit]]></Label><Path>Drums/Drums/Drumkit</Path>\
             <Role>User</Role><MIDI><LSB>0</LSB><MSB>0</MSB><Program>0</Program></MIDI>\
             <RSE><SoundbankPatch>Drumkit-Master</SoundbankPatch></RSE></Sound></Sounds>";
        assert!(super::super::bare_sound(old_drum, gm_sound(0, true)));
    }
}
