//! Synth leads, pads and sound textures.

use super::Part;

pub(super) const SQUARE_LEAD: &[Part] = &[Part::Line(
    "M 6 69 L 16 69 L 16 26 L 41 26 L 41 69 L 66 69 L 66 26 L 91 26 L 91 69",
    9.0,
)];

pub(super) const CALLIOPE: &[Part] = &[
    Part::Fill(&[
        "M 8 80 L 8 53 C 8 43 23 43 23 53 L 23 80 Z M 31 80 L 31 47 C 31 37 46 37 46 47 L 46 80 Z M 54 80 L 54 53 C 54 43 69 43 69 53 L 69 80 Z M 77 80 L 77 47 C 77 37 92 37 92 47 L 92 80 Z",
        "M 11.5 60 L 19.5 60 L 19.5 65 L 11.5 65 Z M 34.5 60 L 42.5 60 L 42.5 65 L 34.5 65 Z M 57.5 60 L 65.5 60 L 65.5 65 L 57.5 65 Z M 80.5 60 L 88.5 60 L 88.5 65 L 80.5 65 Z",
    ]),
    Part::Line("M 6 88 L 94 88", 8.0),
    Part::Line(
        "M 15.5 35 C 5 26 26 20 15.5 10 M 38.5 29 C 29 21 48 15 38.5 6 M 61.5 35 C 51 26 72 20 61.5 10 M 84.5 29 C 75 21 94 15 84.5 6",
        5.0,
    ),
];

pub(super) const CHIFF: &[Part] = &[Part::Line(
    "M 8 52 L 21 52 L 28 10 L 37 86 L 46 30 L 57 70 L 67 39 L 77 52 L 92 52",
    7.0,
)];

pub(super) const CHARANG: &[Part] = &[
    Part::Placed(super::fretted::DISTORTION_GUITAR, 1.0, (0.0, 0.0)),
    Part::Line(
        "M 60 86 L 71.3 64 L 71.3 86 L 82.7 64 L 82.7 86 L 94 64",
        5.5,
    ),
];

pub(super) const SYNTH_VOICE: &[Part] = &[
    Part::Placed(super::keys::VOICE, 0.9, (5.0, 5.0)),
    Part::Line("M 12 26 C 5 36 5 48 12 58 M 88 26 C 95 36 95 48 88 58", 6.0),
];

pub(super) const FIFTHS: &[Part] = &[
    Part::Fill(&[
        "M 9 82 C 9 75.9 15.7 71 24 71 C 32.3 71 39 75.9 39 82 C 39 88.1 32.3 93 24 93 C 15.7 93 9 88.1 9 82 Z",
    ]),
    Part::Fill(&[
        "M 9 50 C 9 43.9 15.7 39 24 39 C 32.3 39 39 43.9 39 50 C 39 56.1 32.3 61 24 61 C 15.7 61 9 56.1 9 50 Z",
    ]),
    Part::Line("M 36 81 L 36 9", 6.0),
    Part::Line(
        "M 54 66 L 67.3 38 L 67.3 66 L 80.7 38 L 80.7 66 L 94 38",
        6.5,
    ),
];

pub(super) const BRASS_LEAD: &[Part] = &[
    Part::Placed(super::winds::TRUMPET, 0.84, (8.0, 28.0)),
    Part::Line(
        "M 18 24 C 23.8 8 28.2 8 34 24 C 39.8 40 44.2 40 50 24 C 55.8 8 60.2 8 66 24 C 71.8 40 76.2 40 82 24",
        6.5,
    ),
];

pub(super) const FANTASIA: &[Part] = &[
    Part::Fill(&[
        "M 40 4 C 47 35 50 38 79 46 C 50 53 47 57 40 91 C 33 57 30 53 3 46 C 30 38 33 35 40 4 Z M 80 58 L 85 71 L 98 76 L 85 81 L 80 94 L 75 81 L 62 76 L 75 71 Z",
    ]),
    Part::Line("M 79 6 L 79 30 M 67 18 L 91 18", 6.0),
];

pub(super) const POLYSYNTH: &[Part] = &[
    Part::Placed(super::keys::SYNTH, 0.84, (8.0, 22.0)),
    Part::Line(
        "M 16 22 C 22.1 8 26.9 8 33 22 C 39.1 36 43.9 36 50 22 C 56.1 8 60.9 8 67 22 C 73.1 36 77.9 36 84 22",
        6.5,
    ),
];

pub(super) const SPACE_VOX: &[Part] = &[
    Part::Fill(&[
        "M 21 48 C 21 32 34 19 50 19 C 66 19 79 32 79 48 C 79 64 66 77 50 77 C 34 77 21 64 21 48 Z",
        "M 30 48 C 30 37 39 28 50 28 C 61 28 70 37 70 48 C 70 59 61 68 50 68 C 39 68 30 59 30 48 Z",
    ]),
    Part::Line("M 24 45 C -18 69 15 89 73 55 C 99 40 98 24 76 29", 6.0),
    Part::Fill(&[
        "M 72 10 C 72 6.7 74.7 4 78 4 C 81.3 4 84 6.7 84 10 C 84 13.3 81.3 16 78 16 C 74.7 16 72 13.3 72 10 Z",
    ]),
];

pub(super) const BOWED_GLASS: &[Part] = &[
    Part::Fill(&[
        "M 22 12 L 72 12 C 75 38 70 61 48 61 C 25 61 20 38 22 12 Z",
        "M 30 20 L 64 20 C 66 56 29 56 30 20 Z",
    ]),
    Part::Line("M 47 58 L 47 87 M 29 90 L 65 90 M 6 56 L 94 30", 6.0),
];

pub(super) const METAL_PAD: &[Part] = &[
    Part::Fill(&[
        "M 49 6 L 89 28 L 89 72 L 49 94 L 10 72 L 10 28 Z",
        "M 26 50 C 26 36.8 36.8 26 50 26 C 63.2 26 74 36.8 74 50 C 74 63.2 63.2 74 50 74 C 36.8 74 26 63.2 26 50 Z",
    ]),
    Part::Fill(&[
        "M 37 50 C 37 42.8 42.8 37 50 37 C 57.2 37 63 42.8 63 50 C 63 57.2 57.2 63 50 63 C 42.8 63 37 57.2 37 50 Z",
    ]),
];

pub(super) const HALO_PAD: &[Part] = &[
    Part::Line(
        "M 22 15 C 22 9.8 34.5 5.5 50 5.5 C 65.5 5.5 78 9.8 78 15 C 78 20.2 65.5 24.5 50 24.5 C 34.5 24.5 22 20.2 22 15",
        6.0,
    ),
    Part::Fill(&[
        "M 35 48 C 35 39.7 41.7 33 50 33 C 58.3 33 65 39.7 65 48 C 65 56.3 58.3 63 50 63 C 41.7 63 35 56.3 35 48 Z",
    ]),
    Part::Fill(&["M 16 94 C 16 62 84 62 84 94 Z"]),
];

pub(super) const SWEEP_PAD: &[Part] = &[Part::Line(
    "M 7 80 C 74 75 63 17 93 13 M 9 58 C 55 54 46 20 65 13 M 9 36 C 29 36 30 21 35 14",
    8.0,
)];

pub(super) const ICE_RAIN: &[Part] = &[Part::Line(
    "M 31 8 L 31 53 M 12 19 L 50 41 M 12 41 L 50 19 M 76 12 L 64 36 M 89 41 L 68 80 M 51 58 L 36 89 M 21 60 L 10 81",
    6.0,
)];

pub(super) const SOUNDTRACK: &[Part] = &[
    Part::Fill(&[
        "M 6 22 L 94 22 L 94 78 L 6 78 Z",
        "M 16 39 L 84 39 L 84 61 L 16 61 Z",
        "M 14 27 L 22 27 L 22 33 L 14 33 Z M 30 27 L 38 27 L 38 33 L 30 33 Z M 46 27 L 54 27 L 54 33 L 46 33 Z M 62 27 L 70 27 L 70 33 L 62 33 Z M 78 27 L 86 27 L 86 33 L 78 33 Z",
        "M 14 67 L 22 67 L 22 73 L 14 73 Z M 30 67 L 38 67 L 38 73 L 30 73 Z M 46 67 L 54 67 L 54 73 L 46 73 Z M 62 67 L 70 67 L 70 73 L 62 73 Z M 78 67 L 86 67 L 86 73 L 78 73 Z",
    ]),
    Part::Fill(&["M 42 39 L 63 50 L 42 61 Z"]),
];

pub(super) const CRYSTAL: &[Part] = &[Part::Fill(&[
    "M 51 4 L 82 32 L 67 81 L 39 96 L 15 65 L 25 18 Z",
    "M 50 13 L 59 33 L 41 77 L 35 30 Z M 68 32 L 73 35 L 60 74 L 49 82 Z",
])];

pub(super) const ATMOSPHERE: &[Part] = &[
    Part::Fill(&["M 28 60 C 2 60 4 31 26 32 C 28 5 63 4 69 26 C 97 23 99 60 74 60 Z"]),
    Part::Line("M 16 74 L 84 74 M 32 89 L 68 89", 7.0),
];

pub(super) const BRIGHTNESS: &[Part] = &[
    Part::Fill(&[
        "M 28 50 C 28 37.9 37.9 28 50 28 C 62.1 28 72 37.9 72 50 C 72 62.1 62.1 72 50 72 C 37.9 72 28 62.1 28 50 Z",
    ]),
    Part::Line(
        "M 50 6 L 50 17 M 50 83 L 50 94 M 6 50 L 17 50 M 83 50 L 94 50 M 17 17 L 26 26 M 74 74 L 83 83 M 17 83 L 26 74 M 74 26 L 83 17",
        7.0,
    ),
];

pub(super) const GOBLINS: &[Part] = &[Part::Fill(&[
    "M 4 17 L 30 28 C 42 21 58 21 70 28 L 96 17 L 82 53 C 78 94 22 94 18 53 Z",
    "M 25 40 L 46 49 C 42 62 29 59 25 40 Z M 75 40 L 54 49 C 58 62 71 59 75 40 Z M 37 69 L 50 62 L 63 69 Z",
])];

pub(super) const ECHO_DROPS: &[Part] = &[
    Part::Fill(&["M 50 5 C 42 18 32 30 32 42 C 32 65 68 65 68 42 C 68 30 58 18 50 5 Z"]),
    Part::Line("M 23 57 C 0 90 100 90 77 57 M 7 68 C 7 98 93 98 93 68", 6.0),
];

pub(super) const SCI_FI: &[Part] = &[
    Part::Fill(&[
        "M 25 43 C 29 10 71 10 75 43 L 94 51 L 77 69 L 23 69 L 6 51 Z",
        "M 35 41 C 41 21 59 21 65 41 Z",
        "M 26 55 C 26 52.8 27.8 51 30 51 C 32.2 51 34 52.8 34 55 C 34 57.2 32.2 59 30 59 C 27.8 59 26 57.2 26 55 Z M 46 55 C 46 52.8 47.8 51 50 51 C 52.2 51 54 52.8 54 55 C 54 57.2 52.2 59 50 59 C 47.8 59 46 57.2 46 55 Z M 66 55 C 66 52.8 67.8 51 70 51 C 72.2 51 74 52.8 74 55 C 74 57.2 72.2 59 70 59 C 67.8 59 66 57.2 66 55 Z",
    ]),
    Part::Line("M 33 77 L 28 86 M 50 77 L 50 91 M 67 77 L 72 86", 6.0),
];
