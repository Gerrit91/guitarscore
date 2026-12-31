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
        self.symbol == InstrumentSymbol::Drums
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

const fn bass(name: &'static str, program: u8, strings: &'static [u8]) -> Instrument {
    Instrument {
        clef: Clef::Bass,
        ..fretted(name, InstrumentSymbol::Bass, program, strings)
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

const fn kit(name: &'static str, program: u8) -> Instrument {
    fretted(name, InstrumentSymbol::Drums, program, &[])
}

const C: (i32, i32) = (0, 0);

/// All of them.
pub(super) const GROUPS: &[Group] = &[
    Group {
        name: "Electric guitar",
        instruments: &[
            fretted("Clean guitar", InstrumentSymbol::ElectricGuitar, 27, GUITAR),
            fretted("Jazz guitar", InstrumentSymbol::ElectricGuitar, 26, GUITAR),
            fretted(
                "Overdriven guitar",
                InstrumentSymbol::ElectricGuitar,
                29,
                GUITAR,
            ),
            fretted(
                "Distortion guitar",
                InstrumentSymbol::ElectricGuitar,
                30,
                GUITAR,
            ),
            fretted(
                "7-string guitar",
                InstrumentSymbol::ElectricGuitar,
                30,
                SEVEN,
            ),
            fretted(
                "8-string guitar",
                InstrumentSymbol::ElectricGuitar,
                30,
                EIGHT,
            ),
            fretted(
                "Baritone guitar",
                InstrumentSymbol::ElectricGuitar,
                27,
                &[35, 40, 45, 50, 54, 59],
            ),
        ],
    },
    Group {
        name: "Acoustic guitar",
        instruments: &[
            fretted("Steel guitar", InstrumentSymbol::AcousticGuitar, 25, GUITAR),
            fretted("Nylon guitar", InstrumentSymbol::AcousticGuitar, 24, GUITAR),
            Instrument {
                written: WrittenPitch::new(0, 0),
                ..fretted("Ukulele", InstrumentSymbol::Ukulele, 24, &[67, 60, 64, 69])
            },
            fretted("Banjo", InstrumentSymbol::Banjo, 105, &[67, 50, 55, 59, 62]),
            Instrument {
                written: WrittenPitch::new(0, 0),
                ..fretted("Mandolin", InstrumentSymbol::AcousticGuitar, 25, FIFTHS)
            },
        ],
    },
    Group {
        name: "Bass",
        instruments: &[
            bass("Fingered bass", 33, BASS),
            bass("Picked bass", 34, BASS),
            bass("Slap bass", 36, BASS),
            bass("Fretless bass", 35, BASS),
            bass("5-string bass", 33, &[23, 28, 33, 38, 43]),
            bass("Upright bass", 32, BASS),
        ],
    },
    Group {
        name: "Drums",
        instruments: &[
            kit("Drum kit", 0),
            kit("Room kit", 8),
            kit("Power kit", 16),
            kit("Electronic kit", 24),
            kit("TR-808 kit", 25),
            kit("Jazz kit", 32),
            kit("Brush kit", 40),
        ],
    },
    Group {
        name: "Keyboards",
        instruments: &[
            keys("Piano", InstrumentSymbol::Piano, 0),
            keys("Electric piano", InstrumentSymbol::Piano, 4),
            keys("Harpsichord", InstrumentSymbol::Piano, 6),
            keys("Drawbar organ", InstrumentSymbol::Organ, 16),
            keys("Rock organ", InstrumentSymbol::Organ, 18),
            keys("Accordion", InstrumentSymbol::Organ, 21),
            keys("Synth lead", InstrumentSymbol::Synth, 81),
            keys("Synth pad", InstrumentSymbol::Synth, 89),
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
                InstrumentSymbol::Voice,
                52,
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
                InstrumentSymbol::Violin,
                41,
                &[48, 55, 62, 69],
                C,
                Clef::Alto,
            ),
            staff(
                "Cello",
                InstrumentSymbol::Violin,
                42,
                &[36, 43, 50, 57],
                C,
                Clef::Bass,
            ),
            staff(
                "Contrabass",
                InstrumentSymbol::Violin,
                43,
                BASS,
                (0, -1),
                Clef::Bass,
            ),
            staff(
                "String ensemble",
                InstrumentSymbol::Violin,
                48,
                GUITAR,
                C,
                Clef::Treble,
            ),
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
                InstrumentSymbol::Trumpet,
                60,
                GUITAR,
                (-7, 0),
                Clef::Treble,
            ),
            staff(
                "Trombone",
                InstrumentSymbol::Trumpet,
                57,
                GUITAR,
                C,
                Clef::Bass,
            ),
            staff("Tuba", InstrumentSymbol::Trumpet, 58, BASS, C, Clef::Bass),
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
            staff("Oboe", InstrumentSymbol::Flute, 68, GUITAR, C, Clef::Treble),
            staff(
                "Clarinet",
                InstrumentSymbol::Flute,
                71,
                GUITAR,
                (-2, 0),
                Clef::Treble,
            ),
            staff("Bassoon", InstrumentSymbol::Flute, 70, SEVEN, C, Clef::Bass),
            staff(
                "Soprano sax",
                InstrumentSymbol::Saxophone,
                64,
                GUITAR,
                (-2, 0),
                Clef::Treble,
            ),
            staff(
                "Alto sax",
                InstrumentSymbol::Saxophone,
                65,
                GUITAR,
                (-9, 0),
                Clef::Treble,
            ),
            staff(
                "Tenor sax",
                InstrumentSymbol::Saxophone,
                66,
                GUITAR,
                (-2, -1),
                Clef::Treble,
            ),
            staff(
                "Baritone sax",
                InstrumentSymbol::Saxophone,
                67,
                SEVEN,
                (-9, -1),
                Clef::Treble,
            ),
        ],
    },
];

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
    found.copied().unwrap_or(kit("Drum kit", 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_unique_and_the_strings_are_pitches() {
        let mut names: Vec<&str> = GROUPS
            .iter()
            .flat_map(|group| group.instruments.iter().map(|own| own.name))
            .collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
        for own in GROUPS.iter().flat_map(|group| group.instruments) {
            assert_eq!(own.strings.is_empty(), own.drums(), "{}", own.name);
            assert!(own.strings.iter().all(|pitch| *pitch < 90), "{}", own.name);
            assert!(own.program < 128);
        }
    }
}
