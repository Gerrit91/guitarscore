//! GuitarScore's own sound block (the mixer's per-track sounds, chains, buses and views)
//! and its diff, shared by the app and `gscore-cli`.
//!
//! The serialized types and codec were moved here from `gscore-app` (task B2); the app
//! re-exports them so its paths and files stay unchanged.

pub mod base64;
pub mod chain_settings;
mod codec;
mod describe;
pub mod diff;
pub mod drum_preset;
mod external_send;
pub mod highlights;
pub mod labels;
pub mod lines;
pub mod merge;
pub mod midi;
pub mod moved;
pub mod playback;
pub mod settings;
pub mod state;

pub use describe::string_sound_changes;
pub use diff::{
    BlockChange, BlockChangeKind, BusChange, MixerBus, SoundDiff, TrackSoundDiff, sound_diff,
};
pub use merge::{
    MergeChoices, MergedSong, SoundMerge, bus_of, chain_place, finish_song, is_strings, merge_all,
    merge_all_two, sound_merge,
};
pub use state::{SongState, UNREADABLE_MESSAGE, UnreadableSoundSettings, sound_text};
