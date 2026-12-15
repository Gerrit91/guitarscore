//! GuitarScore's own sound block (the mixer's per-track sounds, chains, buses and views)
//! and its diff, shared by the app and `gscore-cli`.
//!
//! The serialized types and codec are moved here from `gscore-app` (task B2); this is the
//! A0 contract stub the CLI and renderer build against.

pub mod diff;
pub mod state;

pub use diff::{BlockChange, BlockChangeKind, SoundDiff, TrackSoundDiff, sound_diff};
pub use state::sound_text;
