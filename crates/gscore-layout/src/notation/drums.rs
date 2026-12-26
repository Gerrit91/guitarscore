//! The glyphs of drum noteheads (`gscore_model::drum_note` says which drum gets which).

use gscore_model::DrumHead;

use crate::glyph::Glyph;

/// The glyph that replaces the note value's own head, or `None` for a normal head.
pub(crate) fn head_glyph(head: DrumHead) -> Option<Glyph> {
    match head {
        DrumHead::Normal => None,
        DrumHead::Cross => Some(Glyph::NoteheadX),
        DrumHead::CircleCross => Some(Glyph::NoteheadCircleX),
        DrumHead::Diamond => Some(Glyph::NoteheadDiamond),
        DrumHead::Triangle => Some(Glyph::NoteheadTriangle),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ordinary_drum_has_the_note_values_own_head() {
        assert_eq!(head_glyph(DrumHead::Normal), None);
        assert_eq!(head_glyph(DrumHead::Cross), Some(Glyph::NoteheadX));
    }
}
