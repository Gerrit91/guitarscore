//! Drum sounds: where each General MIDI drum sits on a five-line percussion staff and which
//! notehead it gets, its name, and the General MIDI sound of Guitar Pro's own articulations.
//!
//! Drum tracks store the drum sound as the note's "fret" (its MIDI note number). The staff map
//! follows the common drum-set convention (as in Guitar Pro and most drum methods): bass
//! drums in the bottom space, snare in the third space, toms from the floor tom up to the
//! top of the staff, hi-hat and cymbals with cross heads above the staff, the pedal hi-hat
//! below it. Sounds without a place of their own share the middle line with a diamond head,
//! so they stay visible instead of disappearing.
//!
//! Guitar Pro 6 and 7 store a drum note as an articulation number. Most are the General
//! MIDI key they play; the rest (half-open hi-hat, ride edge, chokes, cowbell and conga
//! variants, ...) are numbers of Guitar Pro's own, which its drum kit maps to the nearest
//! General MIDI sound when it plays or exports MIDI. The table is that mapping, as written
//! in the `<Articulation>` elements of a Guitar Pro 7 drum kit (`testdata/basic/
//! multi_staff.gp`), so our playback and exports sound like Guitar Pro's.

/// The notehead a drum sound is written with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrumHead {
    /// An ordinary notehead (hollow for halves and wholes): drums and toms.
    Normal,
    /// A cross: hi-hat, cymbals.
    Cross,
    /// A circled cross: open hi-hat, side stick, effect cymbals.
    CircleCross,
    /// A diamond: ride bell, and sounds the map has no place for.
    Diamond,
    /// A triangle: cowbell and other small percussion.
    Triangle,
}

/// Where a drum sound is written: its staff position (0 bottom line, 4 middle line, 8 top
/// line) and notehead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrumNote {
    /// 0 on the bottom line, 4 on the middle line, 8 on the top line.
    pub position: i32,
    /// Its notehead.
    pub head: DrumHead,
}

/// Staff position of sounds the map does not know: the middle line.
const UNKNOWN_POSITION: i32 = 4;

/// The place of General MIDI drum sound `midi` on the percussion staff.
pub fn drum_note(midi: u8) -> DrumNote {
    use DrumHead::{CircleCross, Cross, Diamond, Normal, Triangle};
    let (position, head) = match midi {
        35 => (0, Normal),       // Acoustic bass drum
        36 => (1, Normal),       // Bass drum
        37 => (5, CircleCross),  // Side stick
        38 | 40 => (5, Normal),  // Snare (acoustic, electric)
        39 => (5, Cross),        // Hand clap
        41 => (2, Normal),       // Low floor tom
        42 => (9, Cross),        // Closed hi-hat
        43 => (3, Normal),       // High floor tom
        44 => (-1, Cross),       // Pedal hi-hat
        45 => (6, Normal),       // Low tom
        46 => (9, CircleCross),  // Open hi-hat
        47 => (7, Normal),       // Low-mid tom
        48 => (8, Normal),       // Hi-mid tom
        49 => (10, Cross),       // Crash cymbal 1
        50 => (9, Normal),       // High tom
        51 | 59 => (8, Cross),   // Ride cymbal 1 and 2
        52 => (10, CircleCross), // Chinese cymbal
        53 => (8, Diamond),      // Ride bell
        54 => (9, Triangle),     // Tambourine
        55 => (11, CircleCross), // Splash cymbal
        56 => (7, Triangle),     // Cowbell
        57 => (11, Cross),       // Crash cymbal 2
        _ => (UNKNOWN_POSITION, Diamond),
    };
    DrumNote { position, head }
}

/// `(articulation, General MIDI key)` for every articulation that is not its own key.
const ARTICULATIONS: [(u8, u8); 44] = [
    (29, 59),  // Ride (choke)
    (30, 49),  // Reverse cymbal
    (31, 40),  // Snare (side stick)
    (33, 37),  // Metronome
    (34, 38),  // Metronome (bell)
    (82, 54),  // Shaker (hit)
    (83, 53),  // Jingle bell, tinkle bell
    (84, 53),  // Bell tree (hit)
    (91, 38),  // Snare (rim shot)
    (92, 46),  // Hi-hat (half)
    (93, 51),  // Ride (edge)
    (94, 51),  // Ride (choke)
    (95, 55),  // Splash (choke)
    (96, 52),  // China (choke)
    (97, 49),  // Crash high (choke)
    (98, 57),  // Crash medium (choke)
    (99, 56),  // Cowbell low (hit)
    (100, 56), // Cowbell low (tip)
    (101, 56), // Cowbell medium (tip)
    (102, 56), // Cowbell high (hit)
    (103, 56), // Cowbell high (tip)
    (104, 60), // Bongo high (mute)
    (105, 60), // Bongo high (slap)
    (106, 61), // Bongo low (mute)
    (107, 61), // Bongo low (slap)
    (108, 64), // Conga low (slap)
    (109, 64), // Conga low (mute)
    (110, 63), // Conga high (slap)
    (111, 54), // Tambourine (return)
    (112, 54), // Tambourine (roll)
    (113, 54), // Tambourine (hand)
    (114, 43), // Grancassa
    (115, 49), // Piatti (hit)
    (116, 49), // Piatti (hand)
    (117, 69), // Cabasa (return)
    (118, 70), // Left maraca (return)
    (119, 70), // Right maraca (hit)
    (120, 70), // Right maraca (return)
    (122, 54), // Shaker (return)
    (123, 53), // Bell tree (return)
    (124, 62), // Golpe (thumb)
    (125, 62), // Golpe (finger)
    (126, 59), // Ride (middle), second ride
    (127, 59), // Ride (bell), second ride
];

/// The General MIDI key a drum note with `articulation` plays.
pub fn drum_key(articulation: u8) -> u8 {
    ARTICULATIONS
        .iter()
        .find(|(input, _)| *input == articulation)
        .map_or(articulation, |(_, key)| *key)
}

/// The General MIDI name of drum note `key`, or "Unnamed".
pub fn drum_name(key: u8) -> &'static str {
    /// Acoustic bass drum, the first with a name.
    const FIRST_NAMED: u8 = 35;
    const NAMES: [&str; 47] = [
        "Acoustic bass drum",
        "Bass drum 1",
        "Side stick",
        "Acoustic snare",
        "Hand clap",
        "Electric snare",
        "Low floor tom",
        "Closed hi-hat",
        "High floor tom",
        "Pedal hi-hat",
        "Low tom",
        "Open hi-hat",
        "Low-mid tom",
        "Hi-mid tom",
        "Crash cymbal 1",
        "High tom",
        "Ride cymbal 1",
        "Chinese cymbal",
        "Ride bell",
        "Tambourine",
        "Splash cymbal",
        "Cowbell",
        "Crash cymbal 2",
        "Vibraslap",
        "Ride cymbal 2",
        "Hi bongo",
        "Low bongo",
        "Mute hi conga",
        "Open hi conga",
        "Low conga",
        "High timbale",
        "Low timbale",
        "High agogo",
        "Low agogo",
        "Cabasa",
        "Maracas",
        "Short whistle",
        "Long whistle",
        "Short guiro",
        "Long guiro",
        "Claves",
        "Hi wood block",
        "Low wood block",
        "Mute cuica",
        "Open cuica",
        "Mute triangle",
        "Open triangle",
    ];
    key.checked_sub(FIRST_NAMED)
        .and_then(|index| NAMES.get(usize::from(index)))
        .copied()
        .unwrap_or("Unnamed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drum_set_sits_where_drummers_expect_it() {
        assert_eq!(
            drum_note(36),
            DrumNote {
                position: 1,
                head: DrumHead::Normal
            }
        );
        assert_eq!(drum_note(38).position, 5, "snare in the third space");
        assert_eq!(drum_note(42).head, DrumHead::Cross, "hi-hat with a cross");
        assert!(drum_note(42).position > 8, "hi-hat above the staff");
        assert!(drum_note(44).position < 0, "pedal hi-hat below the staff");
        assert_ne!(
            drum_note(42),
            drum_note(46),
            "open and closed hi-hat differ"
        );
        // Toms go up with their pitch.
        let toms = [41, 43, 45, 47, 48, 50].map(|m| drum_note(m).position);
        assert!(toms.windows(2).all(|w| w[0] < w[1]), "{toms:?}");
    }

    #[test]
    fn unknown_sounds_stay_visible() {
        for midi in [0, 34, 82, 127] {
            assert_eq!(
                drum_note(midi),
                DrumNote {
                    position: UNKNOWN_POSITION,
                    head: DrumHead::Diamond
                }
            );
        }
    }

    #[test]
    fn general_midi_keys_stay_and_guitar_pros_own_articulations_map() {
        assert_eq!(drum_key(36), 36, "bass drum");
        assert_eq!(drum_key(42), 42, "closed hi-hat");
        assert_eq!(drum_key(92), 46, "half-open hi-hat");
        assert_eq!(drum_key(93), 51, "ride edge");
        let mut inputs: Vec<u8> = ARTICULATIONS.iter().map(|(input, _)| *input).collect();
        inputs.dedup();
        assert_eq!(inputs.len(), ARTICULATIONS.len(), "sorted, each once");
        assert!(ARTICULATIONS.iter().all(|(_, key)| (35..=81).contains(key)));
    }
}
