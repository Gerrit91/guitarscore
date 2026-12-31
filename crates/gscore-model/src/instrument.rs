//! What kind of instrument a track is, which decides whether a tuning and tablature apply.

/// The broad kind of a track's instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstrumentKind {
    /// A string instrument written as tablature: guitar, bass, banjo, ukulele, mandolin.
    Strings,
    /// A drum kit or other percussion; "frets" are MIDI drum notes.
    Drums,
    /// Anything else (voice, piano, synthesizer, brass, ...): no tuning, no real tab.
    Other,
}

// Keep the picker order, file IDs, accessible names and optional zero-based
// General MIDI program together. Percussion has a separate program bank.
macro_rules! instrument_symbols {
    ($($symbol:ident, $id:literal, $name:literal $(, $program:literal)?;)+) => {
        /// A track's display symbol, saved independently of its sound as `GuitarScoreSymbol`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum InstrumentSymbol {
            $(#[doc = $name] $symbol,)+
        }

        impl InstrumentSymbol {
            /// Every symbol in picker order.
            pub const ALL: [Self; 145] = [$(Self::$symbol,)+];

            /// The stable ID stored in the track.
            pub fn id(self) -> &'static str {
                match self { $(Self::$symbol => $id,)+ }
            }

            /// Reads the stored symbol if this version knows its ID.
            pub fn from_id(id: &str) -> Option<Self> {
                match id { $($id => Some(Self::$symbol),)+ _ => None }
            }

            /// The name for tooltips and screen readers.
            pub fn name(self) -> &'static str {
                match self { $(Self::$symbol => $name,)+ }
            }

            /// The default symbol for a melodic General MIDI program.
            pub fn for_program(program: u8) -> Option<Self> {
                match program { $($($program => Some(Self::$symbol),)?)+ _ => None }
            }
        }
    };
}

instrument_symbols! {
    ElectricGuitar, "electricGuitar", "Electric guitar", 27;
    JazzGuitar, "jazzGuitar", "Jazz guitar", 26;
    OverdrivenGuitar, "overdrivenGuitar", "Overdriven guitar", 29;
    DistortionGuitar, "distortionGuitar", "Distortion guitar", 30;
    SevenStringGuitar, "sevenStringGuitar", "7-string guitar";
    EightStringGuitar, "eightStringGuitar", "8-string guitar";
    BaritoneGuitar, "baritoneGuitar", "Baritone guitar";
    AcousticGuitar, "acousticGuitar", "Acoustic guitar", 25;
    NylonGuitar, "nylonGuitar", "Nylon guitar", 24;
    Ukulele, "ukulele", "Ukulele";
    Banjo, "banjo", "Banjo", 105;
    Mandolin, "mandolin", "Mandolin";
    Bass, "electricBass", "Bass", 33;
    PickedBass, "pickedBass", "Picked bass", 34;
    SlapBass, "slapBass", "Slap bass", 36;
    FretlessBass, "fretlessBass", "Fretless bass", 35;
    FiveStringBass, "fiveStringBass", "5-string bass";
    UprightBass, "uprightBass", "Upright bass", 32;
    Drums, "drumKit", "Drums";
    RoomKit, "roomKit", "Room kit";
    PowerKit, "powerKit", "Power kit";
    ElectronicKit, "electronicKit", "Electronic kit";
    DrumMachine, "drumMachine", "TR-808 kit";
    JazzKit, "jazzKit", "Jazz kit";
    BrushKit, "brushKit", "Brush kit";
    Piano, "acousticPiano", "Piano", 0;
    ElectricPiano, "electricPiano", "Electric piano", 4;
    Harpsichord, "harpsichord", "Harpsichord", 6;
    Organ, "organ", "Organ", 16;
    RockOrgan, "rockOrgan", "Rock organ", 18;
    Accordion, "accordion", "Accordion", 21;
    Synth, "padSynthesizer", "Synthesizer", 81;
    SynthPad, "synthPad", "Synth pad", 89;
    Voice, "voice", "Voice", 53;
    Choir, "choir", "Choir", 52;
    Violin, "violin", "Violin", 40;
    Viola, "viola", "Viola", 41;
    Cello, "cello", "Cello", 42;
    Contrabass, "contrabass", "Contrabass", 43;
    StringEnsemble, "stringEnsemble", "String ensemble", 48;
    Trumpet, "trumpet", "Trumpet", 56;
    FrenchHorn, "frenchHorn", "French horn", 60;
    Trombone, "trombone", "Trombone", 57;
    Tuba, "tuba", "Tuba", 58;
    Flute, "flute", "Flute", 73;
    Oboe, "oboe", "Oboe", 68;
    Clarinet, "clarinet", "Clarinet", 71;
    Bassoon, "bassoon", "Bassoon", 70;
    SopranoSax, "sopranoSax", "Soprano sax", 64;
    AltoSax, "altoSax", "Alto sax", 65;
    TenorSax, "tenorSax", "Tenor sax", 66;
    BaritoneSax, "baritoneSax", "Baritone sax", 67;
    Saxophone, "saxophone", "Saxophone";
    Other, "other", "Other instrument";
    BrightPiano, "brightPiano", "Bright piano", 1;
    ElectricGrand, "electricGrand", "Electric grand", 2;
    HonkyTonk, "honkyTonk", "Honky-tonk piano", 3;
    ElectricPianoTwo, "electricPianoTwo", "Electric piano 2", 5;
    Clavinet, "clavinet", "Clavinet", 7;
    Celesta, "celesta", "Celesta", 8;
    Glockenspiel, "glockenspiel", "Glockenspiel", 9;
    MusicBox, "musicBox", "Music box", 10;
    Vibraphone, "vibraphone", "Vibraphone", 11;
    Marimba, "marimba", "Marimba", 12;
    Xylophone, "xylophone", "Xylophone", 13;
    TubularBell, "tubularBell", "Tubular bells", 14;
    Dulcimer, "dulcimer", "Dulcimer", 15;
    PercussiveOrgan, "percussiveOrgan", "Percussive organ", 17;
    ChurchOrgan, "churchOrgan", "Church organ", 19;
    ReedOrgan, "reedOrgan", "Reed organ", 20;
    Harmonica, "harmonica", "Harmonica", 22;
    Bandoneon, "bandoneon", "Tango accordion", 23;
    MutedGuitar, "mutedGuitar", "Muted guitar", 28;
    GuitarHarmonics, "guitarHarmonics", "Guitar harmonics", 31;
    SlapBassTwo, "slapBassTwo", "Slap bass 2", 37;
    SynthBass, "synthBass", "Synth bass 1", 38;
    SynthBassTwo, "synthBassTwo", "Synth bass 2", 39;
    TremoloStrings, "tremoloStrings", "Tremolo strings", 44;
    PizzicatoStrings, "pizzicatoStrings", "Pizzicato strings", 45;
    Harp, "harp", "Orchestral harp", 46;
    Timpani, "timpani", "Timpani", 47;
    SlowStrings, "slowStrings", "Slow strings", 49;
    SynthStrings, "synthStrings", "Synth strings 1", 50;
    SynthStringsTwo, "synthStringsTwo", "Synth strings 2", 51;
    SynthChoir, "synthChoir", "Synth choir", 54;
    OrchestraHit, "orchestraHit", "Orchestra hit", 55;
    MutedTrumpet, "mutedTrumpet", "Muted trumpet", 59;
    BrassEnsemble, "brassEnsemble", "Brass ensemble", 61;
    SynthBrass, "synthBrass", "Synth brass 1", 62;
    SynthBrassTwo, "synthBrassTwo", "Synth brass 2", 63;
    EnglishHorn, "englishHorn", "English horn", 69;
    Piccolo, "piccolo", "Piccolo", 72;
    Recorder, "recorder", "Recorder", 74;
    PanFlute, "panFlute", "Pan flute", 75;
    Bottle, "bottle", "Blown bottle", 76;
    Shakuhachi, "shakuhachi", "Shakuhachi", 77;
    Whistle, "whistle", "Whistle", 78;
    Ocarina, "ocarina", "Ocarina", 79;
    SquareLead, "squareLead", "Square wave", 80;
    Calliope, "calliope", "Calliope", 82;
    Chiff, "chiff", "Chiff lead", 83;
    Charang, "charang", "Charang lead", 84;
    SynthVoice, "synthVoice", "Synth voice", 85;
    Fifths, "fifths", "Fifths lead", 86;
    BrassLead, "brassLead", "Brass and lead", 87;
    Fantasia, "fantasia", "Fantasia", 88;
    Polysynth, "polysynth", "Polysynth", 90;
    SpaceVox, "spaceVox", "Space vox", 91;
    BowedGlass, "bowedGlass", "Bowed glass", 92;
    MetalPad, "metalPad", "Metal pad", 93;
    HaloPad, "haloPad", "Halo pad", 94;
    SweepPad, "sweepPad", "Sweep pad", 95;
    IceRain, "iceRain", "Ice rain", 96;
    Soundtrack, "soundtrack", "Soundtrack", 97;
    Crystal, "crystal", "Crystal", 98;
    Atmosphere, "atmosphere", "Atmosphere", 99;
    Brightness, "brightness", "Brightness", 100;
    Goblins, "goblins", "Goblins", 101;
    EchoDrops, "echoDrops", "Echo drops", 102;
    SciFi, "sciFi", "Sci-fi", 103;
    Sitar, "sitar", "Sitar", 104;
    Shamisen, "shamisen", "Shamisen", 106;
    Koto, "koto", "Koto", 107;
    Kalimba, "kalimba", "Kalimba", 108;
    Bagpipes, "bagpipes", "Bagpipes", 109;
    Fiddle, "fiddle", "Fiddle", 110;
    Shanai, "shanai", "Shanai", 111;
    TinkleBell, "tinkleBell", "Tinkle bell", 112;
    Agogo, "agogo", "Agogo", 113;
    SteelDrums, "steelDrums", "Steel drums", 114;
    Woodblock, "woodblock", "Woodblock", 115;
    Taiko, "taiko", "Taiko", 116;
    MelodicTom, "melodicTom", "Melodic tom", 117;
    SynthDrum, "synthDrum", "Synth drum", 118;
    ReverseCymbal, "reverseCymbal", "Reverse cymbal", 119;
    FretNoise, "fretNoise", "Guitar fret noise", 120;
    BreathNoise, "breathNoise", "Breath noise", 121;
    Seashore, "seashore", "Seashore", 122;
    Bird, "bird", "Bird", 123;
    Telephone, "telephone", "Telephone", 124;
    Helicopter, "helicopter", "Helicopter", 125;
    Applause, "applause", "Applause", 126;
    Gunshot, "gunshot", "Gunshot", 127;
    OrchestraKit, "orchestraKit", "Orchestra kit";
    EffectsKit, "effectsKit", "Sound effects kit";
}

impl InstrumentSymbol {
    /// The broad kind the symbol belongs to, for deciding whether a tuning applies.
    pub fn kind(self) -> InstrumentKind {
        match self {
            InstrumentSymbol::ElectricGuitar
            | InstrumentSymbol::AcousticGuitar
            | InstrumentSymbol::Bass
            | InstrumentSymbol::Mandolin
            | InstrumentSymbol::UprightBass
            | InstrumentSymbol::Cello
            | InstrumentSymbol::JazzGuitar
            | InstrumentSymbol::OverdrivenGuitar
            | InstrumentSymbol::DistortionGuitar
            | InstrumentSymbol::SevenStringGuitar
            | InstrumentSymbol::EightStringGuitar
            | InstrumentSymbol::BaritoneGuitar
            | InstrumentSymbol::NylonGuitar
            | InstrumentSymbol::PickedBass
            | InstrumentSymbol::SlapBass
            | InstrumentSymbol::FretlessBass
            | InstrumentSymbol::FiveStringBass
            | InstrumentSymbol::Viola
            | InstrumentSymbol::Contrabass
            | InstrumentSymbol::StringEnsemble
            | InstrumentSymbol::Violin
            | InstrumentSymbol::Banjo
            | InstrumentSymbol::MutedGuitar
            | InstrumentSymbol::GuitarHarmonics
            | InstrumentSymbol::SlapBassTwo
            | InstrumentSymbol::Fiddle
            | InstrumentSymbol::Shamisen
            | InstrumentSymbol::Sitar
            | InstrumentSymbol::Dulcimer
            | InstrumentSymbol::Ukulele => InstrumentKind::Strings,
            InstrumentSymbol::Drums
            | InstrumentSymbol::RoomKit
            | InstrumentSymbol::PowerKit
            | InstrumentSymbol::ElectronicKit
            | InstrumentSymbol::DrumMachine
            | InstrumentSymbol::JazzKit
            | InstrumentSymbol::BrushKit
            | InstrumentSymbol::OrchestraKit
            | InstrumentSymbol::EffectsKit => InstrumentKind::Drums,
            _ => InstrumentKind::Other,
        }
    }
}

/// The standard General MIDI name of a program (0 is Acoustic Grand Piano, 25 Steel
/// String Guitar), as shown to the user. Values above 127 have no name.
pub fn program_name(program: u8) -> &'static str {
    gscore_gp::CHANNEL_DEFAULT_NAMES
        .get(usize::from(program))
        .copied()
        .unwrap_or("Unknown")
}

/// The General MIDI drum kits SoundFonts put in the percussion bank (bank 128).
pub const DRUM_KITS: [(u8, &str); 9] = [
    (0, "Standard"),
    (8, "Room"),
    (16, "Power"),
    (24, "Electronic"),
    (25, "TR-808"),
    (32, "Jazz"),
    (40, "Brush"),
    (48, "Orchestra"),
    (56, "Sound effects"),
];

/// The name of the percussion bank's kit `program` ("Standard", "Room", ...), or
/// "Drum kit" for a program the bank has no kit at. On a drum track the program number is
/// a kit, not a General MIDI instrument.
pub fn drum_kit_name(program: u8) -> &'static str {
    DRUM_KITS
        .iter()
        .find(|(kit, _)| *kit == program)
        .map_or("Drum kit", |(_, name)| *name)
}

/// The kind of a track's instrument, from its GP7 instrument type id (if the format stores
/// one) and its percussion flag.
pub(crate) fn classify(track: &gscore_gp::Track) -> InstrumentKind {
    if track.percussion_track {
        InstrumentKind::Drums
    } else if track.is_string_instrument() {
        InstrumentKind::Strings
    } else {
        InstrumentKind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classify(instrument_type: Option<&str>, percussion_track: bool) -> InstrumentKind {
        super::classify(&gscore_gp::Track {
            instrument_type: instrument_type.map(str::to_owned),
            percussion_track,
            ..Default::default()
        })
    }

    #[test]
    fn classifies_gp7_instrument_types() {
        let cases = [
            ("electricGuitar", InstrumentKind::Strings),
            ("steelGuitar", InstrumentKind::Strings),
            ("electricBass", InstrumentKind::Strings),
            ("banjo", InstrumentKind::Strings),
            ("ukulele", InstrumentKind::Strings),
            ("voice", InstrumentKind::Other),
            ("acousticPiano", InstrumentKind::Other),
            ("padSynthesizer", InstrumentKind::Other),
            ("trumpet", InstrumentKind::Other),
            ("bassClarinet", InstrumentKind::Other),
            ("bassoon", InstrumentKind::Other),
            ("", InstrumentKind::Other),
        ];
        for (type_id, expected) in cases {
            assert_eq!(classify(Some(type_id), false), expected, "{type_id}");
        }
    }

    #[test]
    fn percussion_flag_and_missing_type() {
        assert_eq!(classify(Some("drumKit"), true), InstrumentKind::Drums);
        assert_eq!(classify(None, true), InstrumentKind::Drums);
        assert_eq!(classify(None, false), InstrumentKind::Strings);
    }

    #[test]
    fn each_general_midi_program_has_its_own_symbol() {
        let mut seen = std::collections::BTreeSet::new();
        for program in 0..=127 {
            let symbol = InstrumentSymbol::for_program(program).unwrap();
            assert!(seen.insert(symbol), "{program}");
            assert_ne!(symbol.kind(), InstrumentKind::Drums);
        }
        assert_eq!(InstrumentSymbol::for_program(128), None);
    }

    #[test]
    fn every_symbol_id_is_unique_and_reads_back() {
        let mut ids = Vec::new();
        for symbol in InstrumentSymbol::ALL {
            assert!(!ids.contains(&symbol.id()), "{symbol:?}");
            ids.push(symbol.id());
            assert_eq!(InstrumentSymbol::from_id(symbol.id()), Some(symbol));
        }
        assert_eq!(InstrumentSymbol::from_id("not a symbol"), None);
    }
}
