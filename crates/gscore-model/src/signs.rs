//! Signs written over beats and notes that Guitar Pro 7 has and older versions lack: barre
//! signs, golpe signs, slashed beats, and the ornaments of a note (mordents and turns).
//!
//! The accessors extend [`BeatView`] and [`NoteView`]; [`BeatEffect`](crate::BeatEffect)
//! and [`NoteEffect`](crate::NoteEffect) set them.

use gscore_gp::GpifBeatKept;

use crate::error::ModelError;
use crate::views::{BeatView, NoteView};

/// A barre written over a beat: the first finger lies across the strings at a fret. A sign
/// to read, it changes no note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Barre {
    /// The fret the finger lies on, 1 to [`Barre::MAX_FRET`].
    pub fret: u8,
    /// Whether it covers only some of the strings.
    pub half: bool,
}

impl Barre {
    /// The highest fret a barre may be written at.
    pub const MAX_FRET: u8 = 36;

    /// Checks that the fret is one a finger can lie on.
    pub fn validate(self) -> Result<(), ModelError> {
        if self.fret == 0 || self.fret > Self::MAX_FRET {
            return Err(ModelError::Invalid(format!(
                "a barre at fret {} (supported: 1 to {})",
                self.fret,
                Self::MAX_FRET
            )));
        }
        Ok(())
    }

    /// The fret as the Roman number written over the staff.
    pub fn roman(self) -> String {
        let mut left = self.fret;
        let mut text = String::new();
        for (value, sign) in [(10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
            while let Some(rest) = left.checked_sub(value) {
                text.push_str(sign);
                left = rest;
            }
        }
        text
    }

    /// The sign as written over the staff: `B V`, or `1/2B V` for a half barre.
    pub fn label(self) -> String {
        let start = if self.half { "1/2B" } else { "B" };
        format!("{start} {}", self.roman())
    }

    fn from_gp(kept: &GpifBeatKept) -> Option<Barre> {
        let barre = Barre {
            fret: u8::try_from(kept.barre_fret?).ok()?,
            // Guitar Pro writes 0 for a whole barre and 1 for a half one.
            half: kept.barre_string == Some(1),
        };
        barre.validate().ok()?;
        Some(barre)
    }

    pub(crate) fn to_gp(barre: Option<Barre>, kept: &mut GpifBeatKept) {
        kept.barre_fret = barre.map(|barre| i32::from(barre.fret));
        kept.barre_string = barre.map(|barre| i32::from(barre.half));
    }
}

/// A golpe: a tap on the guitar's body with the notes, as in flamenco. A sign to read, it is
/// not heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Golpe {
    /// Tapped with a finger, below the strings.
    Finger,
    /// Tapped with the thumb, above the strings.
    Thumb,
}

impl Golpe {
    /// The name Guitar Pro stores, and the one shown.
    pub fn name(self) -> &'static str {
        match self {
            Golpe::Finger => "Finger",
            Golpe::Thumb => "Thumb",
        }
    }

    /// The golpe called `name` (case-insensitive), if there is one.
    pub fn from_name(name: &str) -> Option<Golpe> {
        [Golpe::Finger, Golpe::Thumb]
            .into_iter()
            .find(|golpe| golpe.name().eq_ignore_ascii_case(name.trim()))
    }
}

/// An ornament of a note: a quick figure around it, on the notes of the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ornament {
    /// The note, the one above it, the note.
    UpperMordent,
    /// The note, the one below it, the note.
    LowerMordent,
    /// The note above, the note, the one below, the note.
    Turn,
    /// The note below, the note, the one above, the note.
    InvertedTurn,
}

impl Ornament {
    /// Every ornament, in the order they are offered.
    pub const ALL: [Ornament; 4] = [
        Ornament::UpperMordent,
        Ornament::LowerMordent,
        Ornament::Turn,
        Ornament::InvertedTurn,
    ];

    /// The name Guitar Pro stores.
    pub fn name(self) -> &'static str {
        match self {
            Ornament::UpperMordent => "UpperMordent",
            Ornament::LowerMordent => "LowerMordent",
            Ornament::Turn => "Turn",
            Ornament::InvertedTurn => "InvertedTurn",
        }
    }

    /// The name shown.
    pub fn label(self) -> &'static str {
        match self {
            Ornament::UpperMordent => "Upper mordent",
            Ornament::LowerMordent => "Lower mordent",
            Ornament::Turn => "Turn",
            Ornament::InvertedTurn => "Inverted turn",
        }
    }

    /// The word edit commands use for it.
    pub fn id(self) -> &'static str {
        match self {
            Ornament::UpperMordent => "upper_mordent",
            Ornament::LowerMordent => "lower_mordent",
            Ornament::Turn => "turn",
            Ornament::InvertedTurn => "inverted_turn",
        }
    }

    /// The ornament with this [`Self::id`] (case-insensitive), if there is one.
    pub fn from_id(id: &str) -> Option<Ornament> {
        Self::ALL
            .into_iter()
            .find(|ornament| ornament.id().eq_ignore_ascii_case(id.trim()))
    }

    fn from_name(name: &str) -> Option<Ornament> {
        Self::ALL
            .into_iter()
            .find(|ornament| ornament.name() == name.trim())
    }
}

/// Sets the stem direction the user chose (`None`: the notes decide it again).
pub(crate) fn set_user_stem(kept: &mut GpifBeatKept, up: Option<bool>) {
    let name = up.map(|up| if up { "Upward" } else { "Downward" }.to_owned());
    kept.stem_orientation_user_defined = name.is_some();
    // Guitar Pro 8's own copy wins over the other, so it must say the same or go.
    if kept.user_stem_orientation.is_some() {
        kept.user_stem_orientation.clone_from(&name);
    }
    kept.stem_orientation = name;
}

impl BeatView<'_> {
    /// The barre written over the beat, if any.
    pub fn barre(&self) -> Option<Barre> {
        Barre::from_gp(&self.inner.kept)
    }

    /// The color behind the whole beat, if any.
    pub fn highlight(&self) -> Option<crate::Highlight> {
        self.inner.highlight
    }

    /// The golpe written with the beat, if any.
    pub fn golpe(&self) -> Option<Golpe> {
        Golpe::from_name(self.inner.kept.golpe.as_deref()?)
    }

    /// Whether the time the beat is first played at is written over it.
    pub fn has_timer(&self) -> bool {
        self.inner.kept.timer.is_some()
    }

    /// Whether the beat is written as a slash in place of its notes, which still sound.
    pub fn is_slashed(&self) -> bool {
        self.inner.kept.slashed
    }
}

impl NoteView<'_> {
    /// The note's ornament (a mordent or a turn), if any.
    pub fn ornament(&self) -> Option<Ornament> {
        Ornament::from_name(self.inner.effect.ornament.as_deref()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_barre_is_written_with_a_roman_number() {
        let label = |fret, half| Barre { fret, half }.label();
        assert_eq!(label(1, false), "B I");
        assert_eq!(label(4, false), "B IV");
        assert_eq!(label(5, true), "1/2B V");
        assert_eq!(label(9, false), "B IX");
        assert_eq!(label(12, false), "B XII");
        assert_eq!(label(19, false), "B XIX");
        assert!(
            Barre {
                fret: 0,
                half: false
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn a_chosen_stem_replaces_what_the_file_said() {
        let mut kept = GpifBeatKept {
            user_stem_orientation: Some("Upward".to_owned()),
            ..GpifBeatKept::default()
        };
        set_user_stem(&mut kept, Some(false));
        assert_eq!(kept.user_stem_up(), Some(false));
        set_user_stem(&mut kept, None);
        assert_eq!(kept.user_stem_up(), None);
        set_user_stem(&mut kept, Some(true));
        assert_eq!(kept.user_stem_up(), Some(true));
    }
}
