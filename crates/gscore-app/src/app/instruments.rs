//! The instruments a track can be: each with the sound, the strings, the staves and the
//! written pitch that go with it, in the groups the track window lists them in.

use gscore_model::{Clef, InstrumentSymbol, TrackStaves};

use super::written_pitch::WrittenPitch;

/// One instrument.
#[derive(Debug, Clone, Copy)]
pub(super) struct Instrument {
    pub(super) name: &'static str,
    pub(super) symbol: InstrumentSymbol,
    /// The General MIDI program, or the drum kit for drums.
    pub(super) program: u8,
    /// The open strings from the lowest up; empty for drums. An instrument without strings has
    /// some to write its notes on.
    pub(super) strings: &'static [u8],
    pub(super) staves: TrackStaves,
    pub(super) written: WrittenPitch,
    pub(super) clef: Clef,
    /// Written on a grand staff.
    pub(super) grand: bool,
}

impl Instrument {
    pub(super) fn drums(&self) -> bool {
        self.strings.is_empty()
    }

    /// Whether it is read from a tablature: only then its strings, tuning and capo mean
    /// something.
    pub(super) fn fretted(&self) -> bool {
        !self.drums() && self.staves.tablature()
    }
}

/// A group of the list.
pub(super) struct Group {
    pub(super) name: &'static str,
    pub(super) instruments: &'static [Instrument],
}

const GUITAR: &[u8] = &[40, 45, 50, 55, 59, 64];
const SEVEN: &[u8] = &[35, 40, 45, 50, 55, 59, 64];
const EIGHT: &[u8] = &[30, 35, 40, 45, 50, 55, 59, 64];
const BASS: &[u8] = &[28, 33, 38, 43];
/// For instruments that sound high above a guitar.
const HIGH: &[u8] = &[52, 57, 62, 67, 71, 76];
const FIFTHS: &[u8] = &[55, 62, 69, 76];

/// An instrument read from a staff with tablature below.
const fn fretted(
    name: &'static str,
    symbol: InstrumentSymbol,
    program: u8,
    strings: &'static [u8],
) -> Instrument {
    Instrument {
        name,
        symbol,
        program,
        strings,
        staves: TrackStaves::NOTATION_AND_TAB,
        written: WrittenPitch::GUITAR,
        clef: Clef::Treble,
        grand: false,
    }
}

const fn bass(
    name: &'static str,
    symbol: InstrumentSymbol,
    program: u8,
    strings: &'static [u8],
) -> Instrument {
    Instrument {
        clef: Clef::Bass,
        ..fretted(name, symbol, program, strings)
    }
}

/// An instrument read from a staff alone, that sounds as `written` says.
const fn staff(
    name: &'static str,
    symbol: InstrumentSymbol,
    program: u8,
    strings: &'static [u8],
    written: (i32, i32),
    clef: Clef,
) -> Instrument {
    Instrument {
        name,
        symbol,
        program,
        strings,
        staves: TrackStaves::NOTATION_ONLY,
        written: WrittenPitch::new(written.0, written.1),
        clef,
        grand: false,
    }
}

/// A keyboard for two hands.
const fn keys(name: &'static str, symbol: InstrumentSymbol, program: u8) -> Instrument {
    Instrument {
        grand: true,
        ..staff(name, symbol, program, GUITAR, C, Clef::Treble)
    }
}

const fn kit(name: &'static str, symbol: InstrumentSymbol, program: u8) -> Instrument {
    fretted(name, symbol, program, &[])
}

const C: (i32, i32) = (0, 0);

/// All of them.
pub(super) const GROUPS: &[Group] = &[
    Group {
        name: "Electric guitar",
        instruments: &[
            fretted("Clean guitar", InstrumentSymbol::ElectricGuitar, 27, GUITAR),
            fretted("Jazz guitar", InstrumentSymbol::JazzGuitar, 26, GUITAR),
            fretted(
                "Overdriven guitar",
                InstrumentSymbol::OverdrivenGuitar,
                29,
                GUITAR,
            ),
            fretted(
                "Distortion guitar",
                InstrumentSymbol::DistortionGuitar,
                30,
                GUITAR,
            ),
            fretted(
                "7-string guitar",
                InstrumentSymbol::SevenStringGuitar,
                30,
                SEVEN,
            ),
            fretted(
                "8-string guitar",
                InstrumentSymbol::EightStringGuitar,
                30,
                EIGHT,
            ),
            fretted(
                "Baritone guitar",
                InstrumentSymbol::BaritoneGuitar,
                27,
                &[35, 40, 45, 50, 54, 59],
            ),
            fretted("Muted guitar", InstrumentSymbol::MutedGuitar, 28, GUITAR),
            fretted(
                "Guitar harmonics",
                InstrumentSymbol::GuitarHarmonics,
                31,
                GUITAR,
            ),
        ],
    },
    Group {
        name: "Acoustic guitar",
        instruments: &[
            fretted("Steel guitar", InstrumentSymbol::AcousticGuitar, 25, GUITAR),
            fretted("Nylon guitar", InstrumentSymbol::NylonGuitar, 24, GUITAR),
            Instrument {
                written: WrittenPitch::new(0, 0),
                ..fretted("Ukulele", InstrumentSymbol::Ukulele, 24, &[67, 60, 64, 69])
            },
            fretted("Banjo", InstrumentSymbol::Banjo, 105, &[67, 50, 55, 59, 62]),
            Instrument {
                written: WrittenPitch::new(0, 0),
                ..fretted("Mandolin", InstrumentSymbol::Mandolin, 25, FIFTHS)
            },
            Instrument {
                written: WrittenPitch::new(0, 0),
                ..fretted("Dulcimer", InstrumentSymbol::Dulcimer, 15, &[50, 57, 62])
            },
        ],
    },
    Group {
        name: "Bass",
        instruments: &[
            bass("Fingered bass", InstrumentSymbol::Bass, 33, BASS),
            bass("Picked bass", InstrumentSymbol::PickedBass, 34, BASS),
            bass("Slap bass", InstrumentSymbol::SlapBass, 36, BASS),
            bass("Fretless bass", InstrumentSymbol::FretlessBass, 35, BASS),
            bass(
                "5-string bass",
                InstrumentSymbol::FiveStringBass,
                33,
                &[23, 28, 33, 38, 43],
            ),
            bass("Upright bass", InstrumentSymbol::UprightBass, 32, BASS),
            bass("Slap bass 2", InstrumentSymbol::SlapBassTwo, 37, BASS),
            bass("Synth bass 1", InstrumentSymbol::SynthBass, 38, BASS),
            bass("Synth bass 2", InstrumentSymbol::SynthBassTwo, 39, BASS),
        ],
    },
    Group {
        name: "Drums",
        instruments: &[
            kit("Drum kit", InstrumentSymbol::Drums, 0),
            kit("Room kit", InstrumentSymbol::RoomKit, 8),
            kit("Power kit", InstrumentSymbol::PowerKit, 16),
            kit("Electronic kit", InstrumentSymbol::ElectronicKit, 24),
            kit("TR-808 kit", InstrumentSymbol::DrumMachine, 25),
            kit("Jazz kit", InstrumentSymbol::JazzKit, 32),
            kit("Brush kit", InstrumentSymbol::BrushKit, 40),
            kit("Orchestra kit", InstrumentSymbol::OrchestraKit, 48),
            kit("Sound effects kit", InstrumentSymbol::EffectsKit, 56),
        ],
    },
    Group {
        name: "Keyboards",
        instruments: &[
            keys("Piano", InstrumentSymbol::Piano, 0),
            keys("Electric piano", InstrumentSymbol::ElectricPiano, 4),
            keys("Harpsichord", InstrumentSymbol::Harpsichord, 6),
            keys("Drawbar organ", InstrumentSymbol::Organ, 16),
            keys("Rock organ", InstrumentSymbol::RockOrgan, 18),
            keys("Accordion", InstrumentSymbol::Accordion, 21),
            keys("Synth lead", InstrumentSymbol::Synth, 81),
            keys("Synth pad", InstrumentSymbol::SynthPad, 89),
            keys("Bright piano", InstrumentSymbol::BrightPiano, 1),
            keys("Electric grand", InstrumentSymbol::ElectricGrand, 2),
            keys("Honky-tonk piano", InstrumentSymbol::HonkyTonk, 3),
            keys("Electric piano 2", InstrumentSymbol::ElectricPianoTwo, 5),
            keys("Clavinet", InstrumentSymbol::Clavinet, 7),
            Instrument {
                written: WrittenPitch::new(0, 1),
                strings: HIGH,
                ..keys("Celesta", InstrumentSymbol::Celesta, 8)
            },
            keys("Percussive organ", InstrumentSymbol::PercussiveOrgan, 17),
            keys("Church organ", InstrumentSymbol::ChurchOrgan, 19),
            keys("Reed organ", InstrumentSymbol::ReedOrgan, 20),
            keys("Tango accordion", InstrumentSymbol::Bandoneon, 23),
        ],
    },
    Group {
        name: "Voice",
        instruments: &[
            staff(
                "Voice",
                InstrumentSymbol::Voice,
                53,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Choir",
                InstrumentSymbol::Choir,
                52,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Synth choir",
                InstrumentSymbol::SynthChoir,
                54,
                GUITAR,
                C,
                Clef::Treble,
            ),
        ],
    },
    Group {
        name: "Strings",
        instruments: &[
            staff(
                "Violin",
                InstrumentSymbol::Violin,
                40,
                FIFTHS,
                C,
                Clef::Treble,
            ),
            staff(
                "Viola",
                InstrumentSymbol::Viola,
                41,
                &[48, 55, 62, 69],
                C,
                Clef::Alto,
            ),
            staff(
                "Cello",
                InstrumentSymbol::Cello,
                42,
                &[36, 43, 50, 57],
                C,
                Clef::Bass,
            ),
            staff(
                "Contrabass",
                InstrumentSymbol::Contrabass,
                43,
                BASS,
                (0, -1),
                Clef::Bass,
            ),
            staff(
                "String ensemble",
                InstrumentSymbol::StringEnsemble,
                48,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Slow strings",
                InstrumentSymbol::SlowStrings,
                49,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Tremolo strings",
                InstrumentSymbol::TremoloStrings,
                44,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Pizzicato strings",
                InstrumentSymbol::PizzicatoStrings,
                45,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Synth strings 1",
                InstrumentSymbol::SynthStrings,
                50,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Synth strings 2",
                InstrumentSymbol::SynthStringsTwo,
                51,
                GUITAR,
                C,
                Clef::Treble,
            ),
            keys("Harp", InstrumentSymbol::Harp, 46),
        ],
    },
    Group {
        name: "Brass",
        instruments: &[
            staff(
                "Trumpet",
                InstrumentSymbol::Trumpet,
                56,
                GUITAR,
                (-2, 0),
                Clef::Treble,
            ),
            staff(
                "French horn",
                InstrumentSymbol::FrenchHorn,
                60,
                GUITAR,
                (-7, 0),
                Clef::Treble,
            ),
            staff(
                "Trombone",
                InstrumentSymbol::Trombone,
                57,
                GUITAR,
                C,
                Clef::Bass,
            ),
            staff("Tuba", InstrumentSymbol::Tuba, 58, BASS, C, Clef::Bass),
            staff(
                "Muted trumpet",
                InstrumentSymbol::MutedTrumpet,
                59,
                GUITAR,
                (-2, 0),
                Clef::Treble,
            ),
            staff(
                "Brass ensemble",
                InstrumentSymbol::BrassEnsemble,
                61,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Synth brass 1",
                InstrumentSymbol::SynthBrass,
                62,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Synth brass 2",
                InstrumentSymbol::SynthBrassTwo,
                63,
                GUITAR,
                C,
                Clef::Treble,
            ),
        ],
    },
    Group {
        name: "Woodwinds",
        instruments: &[
            staff(
                "Flute",
                InstrumentSymbol::Flute,
                73,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff("Oboe", InstrumentSymbol::Oboe, 68, GUITAR, C, Clef::Treble),
            staff(
                "Clarinet",
                InstrumentSymbol::Clarinet,
                71,
                GUITAR,
                (-2, 0),
                Clef::Treble,
            ),
            staff(
                "Bassoon",
                InstrumentSymbol::Bassoon,
                70,
                SEVEN,
                C,
                Clef::Bass,
            ),
            staff(
                "Soprano sax",
                InstrumentSymbol::SopranoSax,
                64,
                GUITAR,
                (-2, 0),
                Clef::Treble,
            ),
            staff(
                "Alto sax",
                InstrumentSymbol::AltoSax,
                65,
                GUITAR,
                (-9, 0),
                Clef::Treble,
            ),
            staff(
                "Tenor sax",
                InstrumentSymbol::TenorSax,
                66,
                GUITAR,
                (-2, -1),
                Clef::Treble,
            ),
            staff(
                "Baritone sax",
                InstrumentSymbol::BaritoneSax,
                67,
                SEVEN,
                (-9, -1),
                Clef::Treble,
            ),
            staff(
                "Piccolo",
                InstrumentSymbol::Piccolo,
                72,
                HIGH,
                (0, 1),
                Clef::Treble,
            ),
            staff(
                "Recorder",
                InstrumentSymbol::Recorder,
                74,
                HIGH,
                (0, 1),
                Clef::Treble,
            ),
            staff(
                "English horn",
                InstrumentSymbol::EnglishHorn,
                69,
                GUITAR,
                (-7, 0),
                Clef::Treble,
            ),
            staff(
                "Pan flute",
                InstrumentSymbol::PanFlute,
                75,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Harmonica",
                InstrumentSymbol::Harmonica,
                22,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Ocarina",
                InstrumentSymbol::Ocarina,
                79,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Shakuhachi",
                InstrumentSymbol::Shakuhachi,
                77,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Whistle",
                InstrumentSymbol::Whistle,
                78,
                HIGH,
                (0, 1),
                Clef::Treble,
            ),
            staff(
                "Blown bottle",
                InstrumentSymbol::Bottle,
                76,
                GUITAR,
                C,
                Clef::Treble,
            ),
        ],
    },
    Group {
        name: "Percussion",
        instruments: &[
            staff(
                "Glockenspiel",
                InstrumentSymbol::Glockenspiel,
                9,
                HIGH,
                (0, 2),
                Clef::Treble,
            ),
            staff(
                "Vibraphone",
                InstrumentSymbol::Vibraphone,
                11,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Marimba",
                InstrumentSymbol::Marimba,
                12,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Xylophone",
                InstrumentSymbol::Xylophone,
                13,
                HIGH,
                (0, 1),
                Clef::Treble,
            ),
            staff(
                "Tubular bells",
                InstrumentSymbol::TubularBell,
                14,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Music box",
                InstrumentSymbol::MusicBox,
                10,
                HIGH,
                (0, 1),
                Clef::Treble,
            ),
            staff(
                "Tinkle bell",
                InstrumentSymbol::TinkleBell,
                112,
                HIGH,
                (0, 1),
                Clef::Treble,
            ),
            staff(
                "Steel drums",
                InstrumentSymbol::SteelDrums,
                114,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Timpani",
                InstrumentSymbol::Timpani,
                47,
                BASS,
                C,
                Clef::Bass,
            ),
            staff("Taiko", InstrumentSymbol::Taiko, 116, BASS, C, Clef::Bass),
            staff(
                "Melodic tom",
                InstrumentSymbol::MelodicTom,
                117,
                BASS,
                C,
                Clef::Bass,
            ),
            staff(
                "Synth drum",
                InstrumentSymbol::SynthDrum,
                118,
                BASS,
                C,
                Clef::Bass,
            ),
            staff(
                "Woodblock",
                InstrumentSymbol::Woodblock,
                115,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Agogo",
                InstrumentSymbol::Agogo,
                113,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Reverse cymbal",
                InstrumentSymbol::ReverseCymbal,
                119,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Orchestra hit",
                InstrumentSymbol::OrchestraHit,
                55,
                GUITAR,
                C,
                Clef::Treble,
            ),
        ],
    },
    Group {
        name: "World",
        instruments: &[
            Instrument {
                written: WrittenPitch::new(0, 0),
                ..fretted("Sitar", InstrumentSymbol::Sitar, 104, &[36, 43, 48, 53])
            },
            Instrument {
                written: WrittenPitch::new(0, 0),
                ..fretted("Shamisen", InstrumentSymbol::Shamisen, 106, &[48, 53, 60])
            },
            staff("Koto", InstrumentSymbol::Koto, 107, GUITAR, C, Clef::Treble),
            staff(
                "Kalimba",
                InstrumentSymbol::Kalimba,
                108,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Bagpipes",
                InstrumentSymbol::Bagpipes,
                109,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Fiddle",
                InstrumentSymbol::Fiddle,
                110,
                FIFTHS,
                C,
                Clef::Treble,
            ),
            staff(
                "Shanai",
                InstrumentSymbol::Shanai,
                111,
                GUITAR,
                C,
                Clef::Treble,
            ),
        ],
    },
    Group {
        name: "Synth sounds",
        instruments: &[
            keys("Square wave", InstrumentSymbol::SquareLead, 80),
            keys("Calliope", InstrumentSymbol::Calliope, 82),
            keys("Chiff lead", InstrumentSymbol::Chiff, 83),
            keys("Charang lead", InstrumentSymbol::Charang, 84),
            keys("Synth voice", InstrumentSymbol::SynthVoice, 85),
            keys("Fifths lead", InstrumentSymbol::Fifths, 86),
            keys("Brass and lead", InstrumentSymbol::BrassLead, 87),
            keys("Fantasia", InstrumentSymbol::Fantasia, 88),
            keys("Polysynth", InstrumentSymbol::Polysynth, 90),
            keys("Space vox", InstrumentSymbol::SpaceVox, 91),
            keys("Bowed glass", InstrumentSymbol::BowedGlass, 92),
            keys("Metal pad", InstrumentSymbol::MetalPad, 93),
            keys("Halo pad", InstrumentSymbol::HaloPad, 94),
            keys("Sweep pad", InstrumentSymbol::SweepPad, 95),
            keys("Ice rain", InstrumentSymbol::IceRain, 96),
            keys("Soundtrack", InstrumentSymbol::Soundtrack, 97),
            keys("Crystal", InstrumentSymbol::Crystal, 98),
            keys("Atmosphere", InstrumentSymbol::Atmosphere, 99),
            keys("Brightness", InstrumentSymbol::Brightness, 100),
            keys("Goblins", InstrumentSymbol::Goblins, 101),
            keys("Echo drops", InstrumentSymbol::EchoDrops, 102),
            keys("Sci-fi", InstrumentSymbol::SciFi, 103),
        ],
    },
    Group {
        name: "Sound effects",
        instruments: &[
            staff(
                "Guitar fret noise",
                InstrumentSymbol::FretNoise,
                120,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Breath noise",
                InstrumentSymbol::BreathNoise,
                121,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Seashore",
                InstrumentSymbol::Seashore,
                122,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff("Bird", InstrumentSymbol::Bird, 123, GUITAR, C, Clef::Treble),
            staff(
                "Telephone",
                InstrumentSymbol::Telephone,
                124,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Helicopter",
                InstrumentSymbol::Helicopter,
                125,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Applause",
                InstrumentSymbol::Applause,
                126,
                GUITAR,
                C,
                Clef::Treble,
            ),
            staff(
                "Gunshot",
                InstrumentSymbol::Gunshot,
                127,
                GUITAR,
                C,
                Clef::Treble,
            ),
        ],
    },
];

/// The symbols that stand for no instrument in particular.
pub(super) const GENERAL_SYMBOLS: [InstrumentSymbol; 2] =
    [InstrumentSymbol::Saxophone, InstrumentSymbol::Other];

/// Default symbols for MIDI programs. A track's string count can distinguish
/// instruments sharing a program. Sound lists pass zero for a generic row.
pub(super) fn program_symbol(program: u8, drums: bool, strings: usize) -> Option<InstrumentSymbol> {
    if drums {
        return GROUPS
            .iter()
            .flat_map(|group| group.instruments)
            .find(|own| own.drums() && own.program == program)
            .map(|own| own.symbol);
    }
    match (program, strings) {
        (24, 4) => Some(InstrumentSymbol::Ukulele),
        (25, 4) => Some(InstrumentSymbol::Mandolin),
        (30, 7) => Some(InstrumentSymbol::SevenStringGuitar),
        (30, 8) => Some(InstrumentSymbol::EightStringGuitar),
        (33, 5) => Some(InstrumentSymbol::FiveStringBass),
        _ => InstrumentSymbol::for_program(program),
    }
}

/// The place of the instrument with this symbol and program, best one with as many strings.
pub(super) fn place_of(
    symbol: InstrumentSymbol,
    program: u8,
    strings: usize,
) -> Option<(usize, usize)> {
    let groups = GROUPS.iter().enumerate();
    let all = groups.flat_map(|(group, own)| {
        let instruments = own.instruments.iter().enumerate();
        instruments.map(move |(index, own)| ((group, index), own))
    });
    let fitting = all.filter(|(_, own)| own.symbol == symbol && own.program == program);
    // The first of those that fit alike.
    let best = fitting.min_by_key(|(_, own)| !own.drums() && own.strings.len() != strings);
    best.map(|(place, _)| place)
}

/// The group with instruments of this symbol.
pub(super) fn group_of(symbol: InstrumentSymbol) -> usize {
    let has = |group: &Group| group.instruments.iter().any(|own| own.symbol == symbol);
    GROUPS.iter().position(has).unwrap_or(0)
}

/// The instrument at a place of the list; the first one beyond its end.
pub(super) fn at((group, instrument): (usize, usize)) -> Instrument {
    let group = GROUPS.get(group).or(GROUPS.first());
    let found = group.and_then(|own| own.instruments.get(instrument).or(own.instruments.first()));
    found
        .copied()
        .unwrap_or(kit("Drum kit", InstrumentSymbol::Drums, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every General MIDI sound and drum kit can be chosen, and every symbol belongs to an
    /// instrument, except the two general ones.
    #[test]
    fn every_sound_and_every_symbol_has_an_instrument() {
        let all = || GROUPS.iter().flat_map(|group| group.instruments);
        for program in 0..128 {
            assert!(
                all().any(|own| !own.drums() && own.program == program),
                "program {program}"
            );
        }
        for (program, name) in gscore_model::DRUM_KITS {
            assert!(
                all().any(|own| own.drums() && own.program == program),
                "{name}"
            );
        }
        for symbol in InstrumentSymbol::ALL {
            let general = GENERAL_SYMBOLS.contains(&symbol);
            assert_ne!(all().any(|own| own.symbol == symbol), general, "{symbol:?}");
        }
    }

    #[test]
    fn the_names_are_unique_and_the_strings_are_pitches() {
        let mut symbols = std::collections::BTreeSet::new();
        for own in GROUPS.iter().flat_map(|group| group.instruments) {
            assert!(symbols.insert(own.symbol), "shared symbol for {}", own.name);
        }
        let mut names: Vec<&str> = GROUPS
            .iter()
            .flat_map(|group| group.instruments.iter().map(|own| own.name))
            .collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
        for own in GROUPS.iter().flat_map(|group| group.instruments) {
            assert_eq!(
                own.symbol.kind() == gscore_model::InstrumentKind::Drums,
                own.drums(),
                "{}",
                own.name
            );
            assert!(own.strings.iter().all(|pitch| *pitch < 90), "{}", own.name);
            assert!(own.program < 128);
        }
    }
}
