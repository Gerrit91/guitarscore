//! Brass, reeds and flutes.

use super::Part;

pub(super) const TRUMPET: &[Part] = &[
    Part::Fill(&["M 4 40 L 60 40 C 76 40 86 31 94 23 L 94 65 C 86 57 76 48 60 48 L 4 48 Z"]),
    Part::Line(
        "M 94 22 L 94 66 M 6 37 L 6 51 M 21 44 C 8 44 8 66 21 66 L 56 66 C 72 66 72 44 56 44",
        6.0,
    ),
    Part::Line("M 26 28 L 26 53 M 40 28 L 40 53 M 54 28 L 54 53", 7.0),
    Part::Line("M 22 27 L 30 27 M 36 27 L 44 27 M 50 27 L 58 27", 4.0),
];

pub(super) const FRENCH_HORN: &[Part] = &[
    Part::Line(
        "M 9 21 L 19 21 C 28 37 67 15 67 57 C 67 98 9 98 9 58 C 9 31 47 27 52 53 C 56 72 26 79 25 59 C 24 50 34 48 36 57",
        7.0,
    ),
    Part::Fill(&["M 46 46 C 67 40 65 26 62 9 L 97 41 C 77 37 70 44 67 62 Z"]),
    Part::Line(
        "M 61 8 L 96 40 M 9 16 L 9 26 M 25 36 L 25 47 M 36 34 L 36 44 M 46 36 L 46 48",
        5.0,
    ),
];

pub(super) const TROMBONE: &[Part] = &[
    Part::Line(
        "M 6 59 L 81 36 C 95 32 99 48 85 52 L 27 70 L 18 42 M 31 51 C 11 57 7 39 26 33 L 53 25 M 48 46 L 53 62 M 4 54 L 8 64",
        6.0,
    ),
    Part::Fill(&["M 38 26 C 50 22 54 18 59 9 L 68 37 C 58 32 53 29 40 33 Z"]),
    Part::Line("M 59 9 L 68 37", 5.0),
];

pub(super) const TUBA: &[Part] = &[
    Part::Fill(&["M 38 9 L 91 9 C 77 24 74 28 77 60 L 61 60 C 64 31 56 22 38 9 Z"]),
    Part::Line("M 72 51 L 72 64 C 72 99 19 99 19 64 L 19 42 L 10 42", 10.0),
    Part::Line(
        "M 9 37 L 9 47 M 34 37 L 34 61 C 34 76 52 76 52 61 L 52 42 M 31 46 L 55 46 M 32 57 L 55 57 M 37 9 L 92 9",
        6.0,
    ),
];

pub(super) const FLUTE: &[Part] = &[
    Part::Line("M 6 77 L 94 22", 7.5),
    Part::Line(
        "M 22 58 L 26 65 M 33 51 L 37 58 M 44 44 L 48 51 M 55 37 L 59 44 M 77 25 L 83 35",
        4.0,
    ),
    Part::Line(
        "M 21 58 L 22 57 M 32 51 L 33 50 M 43 44 L 44 43 M 54 37 L 55 36 M 76 27 L 81 24",
        7.0,
    ),
];

pub(super) const OBOE: &[Part] = &[
    Part::Fill(&["M 12 79 L 69 23 L 76 30 L 21 88 L 20 94 L 6 80 Z"]),
    Part::Line(
        "M 72 27 L 90 9 M 36 46 L 51 61 M 46 37 L 60 51 M 56 27 L 70 41 M 20 63 L 35 78",
        4.0,
    ),
    Part::Line("M 8 80 L 20 92 M 65 23 L 76 34", 6.0),
];

pub(super) const CLARINET: &[Part] = &[
    Part::Fill(&[
        "M 5 75 C 16 76 25 69 36 58 L 73 19 L 81 27 L 42 66 C 33 75 24 85 25 95 Z M 73 19 L 93 7 L 81 27 Z",
    ]),
    Part::Line(
        "M 4 75 L 25 96 M 25 60 L 40 75 M 41 46 L 54 59 M 57 29 L 71 43 M 67 19 L 81 33",
        5.0,
    ),
];

pub(super) const BASSOON: &[Part] = &[
    Part::Fill(&[
        "M 58 7 L 74 7 L 70 20 L 61 85 C 60 97 31 94 32 81 L 37 43 L 47 44 L 43 81 L 51 82 L 59 19 Z",
    ]),
    Part::Line(
        "M 42 46 C 45 29 30 35 30 25 C 31 18 24 22 16 28 M 29 52 L 40 53 M 27 64 L 39 66 M 25 75 L 37 77 M 58 8 L 74 8",
        5.0,
    ),
];

pub(super) const SOPRANO_SAX: &[Part] = &[
    Part::Fill(&["M 56 18 L 64 21 L 50 76 C 49 82 51 86 55 91 L 22 83 C 30 80 32 77 34 71 Z"]),
    Part::Line(
        "M 60 21 L 62 9 L 73 5 M 45 26 L 56 29 M 41 37 L 53 40 M 37 48 L 50 51 M 48 59 L 59 62 M 44 69 L 56 72 M 21 83 L 56 92",
        5.5,
    ),
];

pub(super) const ALTO_SAX: &[Part] = &[
    Part::Line("M 10 24 L 29 13 C 35 10 39 13 40 20 L 47 65", 7.0),
    Part::Fill(&[
        "M 37 23 L 45 22 L 56 70 C 58 83 77 78 72 65 C 69 57 66 53 60 49 L 87 40 C 84 52 89 60 88 72 C 85 98 45 102 41 72 Z",
    ]),
    Part::Line(
        "M 30 34 L 42 32 M 32 46 L 44 44 M 33 58 L 46 56 M 59 49 L 88 40",
        6.0,
    ),
];

pub(super) const TENOR_SAX: &[Part] = &[
    Part::Line("M 8 17 C 28 9 30 41 42 22 C 49 10 56 14 54 26 L 48 70", 7.0),
    Part::Fill(&[
        "M 49 27 L 58 28 L 55 70 C 54 84 74 83 72 67 C 70 52 68 48 63 43 L 91 38 C 87 49 89 60 88 71 C 85 104 35 98 39 70 Z",
    ]),
    Part::Line(
        "M 39 35 L 52 36 M 36 47 L 49 48 M 33 59 L 46 60 M 62 43 L 93 38",
        6.0,
    ),
];

pub(super) const BARITONE_SAX: &[Part] = &[
    Part::Line(
        "M 7 20 L 13 15 C 20 5 31 10 31 22 L 31 27 C 31 36 17 36 17 27 L 17 19 C 17 1 48 0 48 18 L 49 66",
        7.0,
    ),
    Part::Fill(&[
        "M 44 21 L 53 21 L 55 70 C 55 84 74 83 72 68 C 70 51 71 43 65 32 L 94 28 C 88 42 90 55 89 69 C 89 103 38 101 39 73 Z",
    ]),
    Part::Line(
        "M 33 43 L 46 43 M 32 55 L 46 55 M 31 67 L 46 67 M 64 32 L 94 28",
        6.0,
    ),
];

pub(super) const SAXOPHONE: &[Part] = &[
    Part::Line(
        "M 9 22 L 26 11 C 35 6 46 12 46 23 L 46 69 C 46 91 77 91 77 69 L 77 56",
        11.0,
    ),
    Part::Fill(&[
        "M 60 51 L 95 40 L 84 73 C 79 100 39 100 38 70 L 41 24 L 51 24 L 53 69 C 54 80 70 80 70 69 Z",
    ]),
    Part::Line("M 32 35 L 44 35 M 32 50 L 44 50 M 32 65 L 44 65", 8.0),
];

pub(super) const OTHER: &[Part] = &[
    Part::Fill(&[
        "M 34.7 80.4 C 36.8 85.7 32.5 92.5 25 95.6 C 17.5 98.6 9.6 96.7 7.5 91.4 C 5.3 86 9.6 79.2 17.1 76.2 C 24.7 73.1 32.5 75 34.7 80.4 Z",
    ]),
    Part::Fill(&[
        "M 92 70.2 C 94.2 75.5 89.8 82.3 82.3 85.4 C 74.8 88.4 67 86.5 64.8 81.2 C 62.7 75.8 67 69 74.5 66 C 82 62.9 89.9 64.8 92 70.2 Z",
    ]),
    Part::Fill(&["M 30.6 24.7 L 35.7 23.4 L 35.7 84.6 L 30.6 85.9 Z"]),
    Part::Fill(&["M 88 14.5 L 93.1 13.2 L 93.1 74.4 L 88 75.7 Z"]),
    Part::Fill(&["M 30.6 14.5 L 93.1 3 L 93.1 20.8 L 30.6 32.3 Z"]),
];
