//! Reading GuitarScore's sound block from a song (A0 stub, filled by task B).

use gscore_model::Song;

/// The decoded sound block as sorted `key = value` lines per track (A0 stub).
pub fn sound_text(_song: &Song) -> Vec<String> {
    Vec::new()
}
