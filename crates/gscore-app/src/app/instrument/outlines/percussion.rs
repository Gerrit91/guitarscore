//! Acoustic and electronic kits, from the player’s side.

use super::Part;

pub(super) const DRUMS: &[Part] = &[
    // Cymbals, stands and two tilted toms above the bass drum.
    Part::Line(
        "M 16 15 L 16 68 L 6 84 M 16 68 L 23 82 M 84 9 L 84 68 L 94 84 M 84 68 L 77 82",
        5.5,
    ),
    Part::Line("M 6 20 L 30 26 M 70 20 L 94 14", 9.0),
    Part::Fill(&["M 25 33 L 46 28 L 49 42 L 28 47 Z M 54 28 L 75 33 L 72 47 L 51 42 Z"]),
    Part::Line("M 50 53 C 27 53 27 89 50 89 C 73 89 73 53 50 53", 11.0),
];

pub(super) const ROOM_KIT: &[Part] = &[
    Part::Line(
        "M 7 39 L 7 12 L 30 12 M 70 12 L 93 12 L 93 39 M 7 69 L 7 88 L 22 88 M 78 88 L 93 88 L 93 69",
        6.0,
    ),
    Part::Line("M 50 42 C 20 42 20 87 50 87 C 80 87 80 42 50 42", 10.0),
    Part::Fill(&["M 25 26 L 45 21 L 48 34 L 28 39 Z M 55 21 L 75 26 L 72 39 L 52 34 Z"]),
];

pub(super) const POWER_KIT: &[Part] = &[
    Part::Line(
        "M 27 47 C 1 47 1 87 27 87 C 53 87 53 47 27 47 M 73 47 C 47 47 47 87 73 87 C 99 87 99 47 73 47",
        9.0,
    ),
    Part::Fill(&["M 24 24 L 45 20 L 48 37 L 27 41 Z M 55 20 L 76 24 L 73 41 L 52 37 Z"]),
    Part::Line(
        "M 11 12 L 11 43 M 4 14 L 22 19 M 89 12 L 89 43 M 78 19 L 96 14",
        6.0,
    ),
];

pub(super) const ELECTRONIC_KIT: &[Part] = &[
    Part::Line(
        "M 10 41 L 20 47 L 20 84 M 90 41 L 80 47 L 80 84 M 20 57 L 80 57 M 50 36 L 50 75 M 10 86 L 28 86 M 72 86 L 90 86",
        6.0,
    ),
    Part::Fill(&[
        "M 4 30 L 23 37 L 19 47 L 1 40 Z M 96 30 L 77 37 L 81 47 L 99 40 Z M 26 15 L 45 20 L 45 36 L 26 31 Z M 55 20 L 74 15 L 74 31 L 55 36 Z M 38 68 L 62 68 L 62 89 L 38 89 Z",
    ]),
    Part::Line("M 34 47 L 66 47", 7.0),
];

pub(super) const DRUM_MACHINE: &[Part] = &[Part::Fill(&[
    "M 4 19 L 96 19 L 96 81 L 4 81 Z",
    "M 13 29 L 39 29 L 39 46 L 13 46 Z M 48 30 L 57 30 L 57 42 L 48 42 Z M 64 30 L 73 30 L 73 42 L 64 42 Z M 80 30 L 89 30 L 89 42 L 80 42 Z",
    "M 12 56 L 22 56 L 22 72 L 12 72 Z M 29 56 L 39 56 L 39 72 L 29 72 Z M 45 56 L 55 56 L 55 72 L 45 72 Z M 61 56 L 71 56 L 71 72 L 61 72 Z M 78 56 L 88 56 L 88 72 L 78 72 Z",
])];

pub(super) const JAZZ_KIT: &[Part] = &[
    Part::Line(
        "M 24 14 L 24 74 L 10 91 M 24 74 L 37 91 M 7 31 L 41 31 M 74 59 L 74 77 L 64 90 M 74 77 L 86 90",
        6.0,
    ),
    Part::Fill(&[
        "M 4 24 C 11 13 37 13 44 24 Z M 43 48 L 95 48 L 95 67 L 43 67 Z M 44 41 L 86 19 L 90 25 L 57 41 Z",
    ]),
    Part::Line("M 48 20 L 83 40", 5.0),
];

pub(super) const BRUSH_KIT: &[Part] = &[
    Part::Line(
        "M 30 35 L 66 66 M 70 35 L 34 66 M 19 67 L 81 67 M 19 89 L 81 89 M 23 67 L 23 89 M 77 67 L 77 89 M 50 68 L 50 88",
        6.0,
    ),
    Part::Line(
        "M 31 36 L 7 19 M 31 36 L 14 12 M 31 36 L 23 7 M 31 36 L 32 6 M 69 36 L 93 19 M 69 36 L 86 12 M 69 36 L 77 7 M 69 36 L 68 6",
        4.0,
    ),
];
