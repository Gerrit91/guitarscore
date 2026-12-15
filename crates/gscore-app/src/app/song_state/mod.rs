//! GuitarScore's own sound block is shared with the CLI and the diff in `gscore-sound-state`
//! (task B2): this module re-exports it so the app's paths stay as they were.

pub(crate) use gscore_sound_state::state::{
    Buses, DrumPartSound, SongState, SoundEngine, SoundSettings, TrackIdentity, TrackSound,
    TrackState, ViewState, encode_checked, encode_for_link, split,
};
#[cfg(test)]
pub(crate) use gscore_sound_state::state::{ViewTrackState, encode};
