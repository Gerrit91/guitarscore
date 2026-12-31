//! Keyboards and vocals.

use super::Part;

pub(super) const PIANO: &[Part] = &[
    Part::Fill(&[
        "M 5 37 L 81 9 L 92 15 L 6 44 Z M 5 49 L 95 49 C 95 65 86 70 66 70 L 27 70 L 27 64 L 5 64 Z",
        "M 10 54 L 25 54 L 25 59 L 10 59 Z",
    ]),
    Part::Line(
        "M 61 26 L 70 51 M 18 62 L 18 90 M 78 66 L 78 90 M 42 69 L 42 81 M 36 82 L 47 82",
        6.0,
    ),
];

pub(super) const ELECTRIC_PIANO: &[Part] = &[
    Part::Fill(&[
        "M 8 29 C 8 18 92 18 92 29 L 95 54 L 5 54 Z",
        "M 14 38 L 86 38 L 86 46 L 14 46 Z",
    ]),
    Part::Line(
        "M 21 51 L 13 84 M 79 51 L 87 84 M 31 51 L 36 73 M 69 51 L 64 73 M 26 35 L 26 41 M 41 35 L 41 41 M 60 35 L 60 41 M 74 35 L 74 41",
        6.0,
    ),
];

pub(super) const HARPSICHORD: &[Part] = &[
    Part::Fill(&[
        "M 19 84 L 19 9 L 39 9 C 39 47 81 33 81 68 L 81 84 Z",
        "M 27 60 L 73 60 L 73 76 L 27 76 Z M 27 24 L 34 45 L 34 51 L 27 51 Z",
    ]),
    Part::Line(
        "M 35 58 L 35 66 M 45 58 L 45 66 M 58 58 L 58 66 M 67 58 L 67 66 M 24 82 L 24 92 M 76 82 L 76 92",
        5.0,
    ),
];

pub(super) const ORGAN: &[Part] = &[
    Part::Fill(&[
        "M 5 31 L 95 31 L 95 84 L 5 84 Z",
        "M 13 40 L 87 40 L 87 49 L 13 49 Z M 13 58 L 87 58 L 87 75 L 13 75 Z",
    ]),
    Part::Line(
        "M 15 28 L 15 13 M 29 28 L 29 19 M 43 28 L 43 10 M 57 28 L 57 18 M 71 28 L 71 12 M 85 28 L 85 20 M 25 56 L 25 64 M 39 56 L 39 64 M 59 56 L 59 64 M 73 56 L 73 64",
        7.0,
    ),
];

pub(super) const ROCK_ORGAN: &[Part] = &[
    Part::Fill(&[
        "M 7 21 L 93 21 L 93 84 L 81 84 L 81 62 L 19 62 L 19 84 L 7 84 Z",
        "M 16 28 L 84 28 L 84 39 L 16 39 Z M 16 46 L 84 46 L 84 55 L 16 55 Z",
    ]),
    Part::Line(
        "M 25 25 L 25 31 M 37 25 L 37 31 M 51 25 L 51 31 M 63 25 L 63 31 M 75 25 L 75 31 M 24 74 L 76 74 M 34 75 L 34 84 M 49 75 L 49 84 M 64 75 L 64 84 M 15 14 L 30 14 M 40 14 L 55 14",
        5.0,
    ),
];

pub(super) const ACCORDION: &[Part] = &[
    Part::Fill(&[
        "M 5 20 L 29 15 L 29 85 L 5 80 Z M 71 15 L 95 20 L 95 80 L 71 85 Z",
        "M 5 31 L 19 31 L 19 38 L 5 38 Z M 5 46 L 19 46 L 19 53 L 5 53 Z M 5 61 L 19 61 L 19 68 L 5 68 Z M 79 31 L 87 31 L 87 39 L 79 39 Z M 79 46 L 87 46 L 87 54 L 79 54 Z M 79 61 L 87 61 L 87 69 L 79 69 Z",
    ]),
    Part::Line("M 37 24 L 37 76 M 50 27 L 50 73 M 63 24 L 63 76", 7.0),
];

pub(super) const SYNTH: &[Part] = &[
    Part::Fill(&[
        "M 4 19 L 96 19 L 96 81 L 4 81 Z",
        "M 13 48 L 87 48 L 87 72 L 13 72 Z",
        "M 14 29 L 24 29 L 24 38 L 14 38 Z M 32 29 L 42 29 L 42 38 L 32 38 Z M 58 29 L 86 29 L 86 38 L 58 38 Z",
    ]),
    Part::Line("M 31 46 L 31 60 M 49 46 L 49 60 M 69 46 L 69 60", 8.0),
];

pub(super) const SYNTH_PAD: &[Part] = &[
    Part::Fill(&[
        "M 6 22 L 94 22 L 94 79 L 6 79 Z",
        "M 15 31 L 85 31 L 85 70 L 15 70 Z",
    ]),
    Part::Line(
        "M 16 53 C 27 53 29 32 40 48 C 51 66 56 65 67 46 C 74 35 77 51 86 51 M 18 11 L 28 11 M 41 11 L 51 11 M 64 11 L 74 11",
        6.0,
    ),
];

pub(super) const VOICE: &[Part] = &[
    Part::Fill(&[
        "M 33 21 C 33 -1 67 -1 67 21 L 67 40 C 67 63 33 63 33 40 Z",
        "M 33 19 L 46 19 L 46 24 L 33 24 Z M 33 33 L 46 33 L 46 37 L 33 37 Z M 54 19 L 67 19 L 67 24 L 54 24 Z M 54 33 L 67 33 L 67 37 L 54 37 Z",
    ]),
    Part::Line(
        "M 22 36 L 22 42 C 22 79 78 79 78 42 L 78 36 M 50 71 L 50 90 M 33 91 L 67 91",
        7.0,
    ),
];

pub(super) const CHOIR: &[Part] = &[
    Part::Line("M 50 18 L 50 19 M 17 34 L 17 35 M 83 34 L 83 35", 23.0),
    Part::Fill(&[
        "M 27 51 C 32 29 68 29 73 51 L 50 60 Z M 5 74 L 5 62 C 5 51 15 49 20 50 L 20 80 Z M 95 74 L 95 62 C 95 51 85 49 80 50 L 80 80 Z M 27 59 L 47 67 L 47 94 L 27 86 Z M 73 59 L 53 67 L 53 94 L 73 86 Z",
    ]),
];
