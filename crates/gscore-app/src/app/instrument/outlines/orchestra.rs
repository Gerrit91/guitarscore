//! Guitar articulations, strings, brass and wind programs.

use super::Part;

/// A violin without its bow, at the left. Each program of strings adds its own mark.
pub(super) const VIOL: &[Part] = &[
    Part::Fill(&[
        "M 30 30 C 18 30 12 36.4 14.4 46 L 12 50.3 C 21.6 49.3 21.6 63.2 10.8 62.1 C 14.4 66.4 8.4 69.6 8.4 77.1 C 8.4 97.4 51.6 97.4 51.6 77.1 C 51.6 69.6 45.6 66.4 49.2 62.1 C 38.4 63.2 38.4 49.3 48 50.3 L 45.6 46 C 48 36.4 42 30 30 30 Z",
        "M 20.4 61 L 25.2 61 L 22.8 73.9 L 18 73.9 Z M 39.6 61 L 34.8 61 L 37.2 73.9 L 42 73.9 Z",
    ]),
    Part::Line("M 30 7 L 30 35 M 22 14 L 38 14", 7.0),
];

/// One kettle drum, for the timpani and the orchestra kit.
pub(super) const TIMPANI_DRUM: &[Part] = &[
    Part::Line("M 9 30 L 91 30", 8.0),
    Part::Fill(&[
        "M 13 37 L 87 37 C 86 65 70 78 50 78 C 30 78 14 65 13 37 Z",
        "M 28 37 L 33 37 L 33 52 L 28 52 Z M 47.5 37 L 52.5 37 L 52.5 52 L 47.5 52 Z M 67 37 L 72 37 L 72 52 L 67 52 Z",
    ]),
    Part::Line("M 21 66 L 14 91 M 79 66 L 86 91 M 50 76 L 50 91", 6.0),
];

pub(super) const MUTED_GUITAR: &[Part] = &[
    Part::Placed(super::fretted::ELECTRIC_GUITAR, 1.0, (0.0, 0.0)),
    Part::Line("M 66 62 L 90 86 M 90 62 L 66 86", 7.0),
];

pub(super) const GUITAR_HARMONICS: &[Part] = &[
    Part::Placed(super::fretted::ELECTRIC_GUITAR, 1.0, (0.0, 0.0)),
    Part::Fill(&[
        "M 26 3 L 31.7 18.3 L 47 24 L 31.7 29.7 L 26 45 L 20.3 29.7 L 5 24 L 20.3 18.3 Z",
    ]),
];

pub(super) const SLAP_BASS_TWO: &[Part] = &[
    Part::Placed(super::fretted::BASS, 1.0, (0.0, 0.0)),
    Part::Fill(&["M 82.8 53 L 60 76.2 L 74.8 76.2 L 69.2 93 L 96 68.2 L 80 68.2 Z"]),
];

pub(super) const SYNTH_BASS: &[Part] = &[
    Part::Placed(super::fretted::BASS, 1.0, (0.0, 0.0)),
    Part::Line(
        "M 60 86 L 71.3 66 L 71.3 86 L 82.7 66 L 82.7 86 L 94 66",
        5.5,
    ),
];

pub(super) const SYNTH_BASS_TWO: &[Part] = &[
    Part::Placed(super::fretted::BASS, 1.0, (0.0, 0.0)),
    Part::Line(
        "M 60 86 L 67.5 86 L 67.5 66 L 78.7 66 L 78.7 86 L 88.9 86 L 88.9 66 L 94 66",
        5.5,
    ),
];

pub(super) const TREMOLO_STRINGS: &[Part] = &[
    Part::Placed(VIOL, 1.0, (0.0, 0.0)),
    Part::Line("M 65 43 L 92 33 M 65 57 L 92 47 M 65 71 L 92 61", 7.0),
];

pub(super) const PIZZICATO_STRINGS: &[Part] = &[
    Part::Placed(VIOL, 1.0, (0.0, 0.0)),
    Part::Line("M 62 34 L 74 20 M 66 50 L 90 47 M 64 66 L 80 77", 6.5),
];

pub(super) const HARP: &[Part] = &[
    Part::Fill(&[
        "M 7 11 C 37 8 36 45 67 19 L 85 6 L 91 14 C 71 38 68 74 28 92 L 13 92 L 13 24 Z",
        "M 22 25 C 44 42 51 43 71 28 C 61 48 50 69 22 79 Z",
    ]),
    Part::Line("M 33 30 L 33 78 M 45 35 L 45 68 M 57 33 L 57 56", 4.0),
];

pub(super) const TIMPANI: &[Part] = &[
    Part::Placed(TIMPANI_DRUM, 1.0, (0.0, 3.0)),
    Part::Line("M 21 7 L 41 20 M 79 7 L 59 20", 5.0),
    Part::Fill(&[
        "M 35.5 19 C 35.5 15.4 38.4 12.5 42 12.5 C 45.6 12.5 48.5 15.4 48.5 19 C 48.5 22.6 45.6 25.5 42 25.5 C 38.4 25.5 35.5 22.6 35.5 19 Z",
    ]),
    Part::Fill(&[
        "M 51.5 19 C 51.5 15.4 54.4 12.5 58 12.5 C 61.6 12.5 64.5 15.4 64.5 19 C 64.5 22.6 61.6 25.5 58 25.5 C 54.4 25.5 51.5 22.6 51.5 19 Z",
    ]),
];

pub(super) const SLOW_STRINGS: &[Part] = &[
    Part::Placed(VIOL, 1.0, (0.0, 0.0)),
    Part::Line("M 94 34 L 62 50 L 94 66", 6.0),
];

pub(super) const SYNTH_STRINGS: &[Part] = &[
    Part::Placed(VIOL, 1.0, (0.0, 0.0)),
    Part::Line("M 62 62 L 73 40 L 73 62 L 84 40 L 84 62 L 95 40", 5.5),
];

pub(super) const SYNTH_STRINGS_TWO: &[Part] = &[
    Part::Placed(VIOL, 1.0, (0.0, 0.0)),
    Part::Line(
        "M 62 62 L 69.3 62 L 69.3 40 L 80.2 40 L 80.2 62 L 90 62 L 90 40 L 95 40",
        5.5,
    ),
];

pub(super) const SYNTH_CHOIR: &[Part] = &[
    Part::Placed(super::keys::CHOIR, 0.78, (11.0, -2.0)),
    Part::Line(
        "M 14 86 C 20.5 74 25.5 74 32 86 C 38.5 98 43.5 98 50 86 C 56.5 74 61.5 74 68 86 C 74.5 98 79.5 98 86 86",
        6.0,
    ),
];

pub(super) const ORCHESTRA_HIT: &[Part] = &[Part::Fill(&[
    "M 49 2 L 60 30 L 88 12 L 74 40 L 98 50 L 72 60 L 88 87 L 59 72 L 48 98 L 39 72 L 11 89 L 26 60 L 2 50 L 28 40 L 13 12 L 40 30 Z",
    "M 37 51 C 37 43.8 42.8 38 50 38 C 57.2 38 63 43.8 63 51 C 63 58.2 57.2 64 50 64 C 42.8 64 37 58.2 37 51 Z",
])];

pub(super) const MUTED_TRUMPET: &[Part] = &[
    Part::Placed(super::winds::TRUMPET, 0.8, (-2.0, 14.0)),
    Part::Fill(&["M 79 43 L 97 36 L 97 64 L 79 57 Z"]),
];

pub(super) const BRASS_ENSEMBLE: &[Part] = &[
    Part::Placed(super::winds::TRUMPET, 0.7, (0.0, -8.0)),
    Part::Placed(super::winds::TROMBONE, 0.7, (31.0, 43.0)),
];

pub(super) const SYNTH_BRASS: &[Part] = &[
    Part::Placed(super::winds::TRUMPET, 0.84, (8.0, -6.0)),
    Part::Line(
        "M 18 88 L 39.3 66 L 39.3 88 L 60.7 66 L 60.7 88 L 82 66",
        6.5,
    ),
];

pub(super) const SYNTH_BRASS_TWO: &[Part] = &[
    Part::Placed(super::winds::TRUMPET, 0.84, (8.0, -6.0)),
    Part::Line(
        "M 18 88 L 32.1 88 L 32.1 66 L 53.2 66 L 53.2 88 L 72.4 88 L 72.4 66 L 82 66",
        6.5,
    ),
];

pub(super) const ENGLISH_HORN: &[Part] = &[
    Part::Line("M 20 79 L 66 29", 11.0),
    Part::Line(
        "M 63 31 L 74 16 L 87 13 M 27 52 L 44 68 M 39 39 L 55 54 M 50 26 L 66 41",
        5.0,
    ),
    Part::Fill(&[
        "M 5 82 C 5 75.4 10.4 70 17 70 C 23.6 70 29 75.4 29 82 C 29 88.6 23.6 94 17 94 C 10.4 94 5 88.6 5 82 Z",
    ]),
];

pub(super) const PICCOLO: &[Part] = &[
    Part::Line("M 15 71 L 85 29", 9.0),
    Part::Line(
        "M 25 54 L 30 64 M 38 46 L 43 55 M 51 38 L 56 48 M 70 30 L 76 41",
        6.0,
    ),
];

pub(super) const RECORDER: &[Part] = &[
    Part::Fill(&[
        "M 8 76 L 63 21 L 78 36 L 24 91 Z M 65 19 L 83 6 L 94 17 L 80 34 Z",
        "M 66 17 L 73 24 L 68 29 L 61 22 Z",
        "M 26 70 C 26 68.3 27.3 67 29 67 C 30.7 67 32 68.3 32 70 C 32 71.7 30.7 73 29 73 C 27.3 73 26 71.7 26 70 Z M 36 60 C 36 58.3 37.3 57 39 57 C 40.7 57 42 58.3 42 60 C 42 61.7 40.7 63 39 63 C 37.3 63 36 61.7 36 60 Z M 46 50 C 46 48.3 47.3 47 49 47 C 50.7 47 52 48.3 52 50 C 52 51.7 50.7 53 49 53 C 47.3 53 46 51.7 46 50 Z M 56 40 C 56 38.3 57.3 37 59 37 C 60.7 37 62 38.3 62 40 C 62 41.7 60.7 43 59 43 C 57.3 43 56 41.7 56 40 Z",
    ]),
    Part::Line("M 7 76 L 24 93", 5.0),
];

pub(super) const PAN_FLUTE: &[Part] = &[
    Part::Fill(&[
        "M 7 14 L 17 14 L 17 90 L 7 90 Z M 22 14 L 32 14 L 32 81 L 22 81 Z M 37 14 L 47 14 L 47 72 L 37 72 Z M 52 14 L 62 14 L 62 63 L 52 63 Z M 67 14 L 77 14 L 77 54 L 67 54 Z M 82 14 L 92 14 L 92 45 L 82 45 Z",
    ]),
    Part::Line("M 6 30 L 93 30", 6.0),
];

pub(super) const BOTTLE: &[Part] = &[Part::Fill(&[
    "M 38 5 L 62 5 L 62 15 L 58 15 L 58 37 C 58 45 74 45 74 59 L 74 93 L 26 93 L 26 59 C 26 45 42 45 42 37 L 42 15 L 38 15 Z",
    "M 34 58 L 66 58 L 66 81 L 34 81 Z",
])];

pub(super) const SHAKUHACHI: &[Part] = &[
    Part::Fill(&[
        "M 6 78 L 76 8 L 91 15 L 23 94 Z",
        "M 27 68 C 27 66.3 28.3 65 30 65 C 31.7 65 33 66.3 33 68 C 33 69.7 31.7 71 30 71 C 28.3 71 27 69.7 27 68 Z M 39 56 C 39 54.3 40.3 53 42 53 C 43.7 53 45 54.3 45 56 C 45 57.7 43.7 59 42 59 C 40.3 59 39 57.7 39 56 Z M 51 44 C 51 42.3 52.3 41 54 41 C 55.7 41 57 42.3 57 44 C 57 45.7 55.7 47 54 47 C 52.3 47 51 45.7 51 44 Z M 63 32 C 63 30.3 64.3 29 66 29 C 67.7 29 69 30.3 69 32 C 69 33.7 67.7 35 66 35 C 64.3 35 63 33.7 63 32 Z",
    ]),
    Part::Line("M 13 69 L 32 87 M 61 20 L 79 37", 5.0),
];

pub(super) const WHISTLE: &[Part] = &[
    Part::Fill(&[
        "M 7 47 C 7 18 48 19 57 31 L 93 31 L 93 49 L 63 49 C 63 88 7 88 7 47 Z",
        "M 21 51 C 21 43.8 26.8 38 34 38 C 41.2 38 47 43.8 47 51 C 47 58.2 41.2 64 34 64 C 26.8 64 21 58.2 21 51 Z",
    ]),
    Part::Line("M 33 6 L 33 16 M 50 19 L 58 11 M 11 11 L 18 19", 5.0),
];

pub(super) const OCARINA: &[Part] = &[Part::Fill(&[
    "M 6 59 C 10 37 43 28 61 33 L 79 16 L 94 30 L 77 48 C 80 78 32 92 6 59 Z",
    "M 24 55 C 24 52.2 26.2 50 29 50 C 31.8 50 34 52.2 34 55 C 34 57.8 31.8 60 29 60 C 26.2 60 24 57.8 24 55 Z",
    "M 40 48 C 40 45.2 42.2 43 45 43 C 47.8 43 50 45.2 50 48 C 50 50.8 47.8 53 45 53 C 42.2 53 40 50.8 40 48 Z",
    "M 43 66 C 43 63.2 45.2 61 48 61 C 50.8 61 53 63.2 53 66 C 53 68.8 50.8 71 48 71 C 45.2 71 43 68.8 43 66 Z",
    "M 57 58 C 57 55.2 59.2 53 62 53 C 64.8 53 67 55.2 67 58 C 67 60.8 64.8 63 62 63 C 59.2 63 57 60.8 57 58 Z",
])];
