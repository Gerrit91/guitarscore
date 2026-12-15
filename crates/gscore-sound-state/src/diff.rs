//! Differences in GuitarScore's own sound block (A0 stub, filled by task B).

use gscore_model::{FieldChange, Song, TrackPairing};

/// A block that was added, removed, replaced or had knobs changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockChange {
    /// One-based slot in the chain, when it belongs to a chain.
    pub slot: Option<usize>,
    /// Block label ("Delay", "Amp", ...), or the plugin name.
    pub label: String,
    /// What happened to the block.
    pub kind: BlockChangeKind,
    /// Knob changes, with the names the Sound chain window shows.
    pub changes: Vec<FieldChange>,
}

/// How a block changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockChangeKind {
    /// A block was added to an empty slot.
    Added,
    /// A block was removed from its slot.
    Removed,
    /// One kind of block replaced another.
    Replaced,
    /// The same block with changed knobs or settings.
    Changed,
}

/// One track's sound differences.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackSoundDiff {
    /// Zero-based old track, when it existed before.
    pub old: Option<usize>,
    /// Zero-based new track, when it exists now.
    pub new: Option<usize>,
    /// Track name (the new name when matched).
    pub name: String,
    /// The track's tone name, for an added or removed track.
    pub tone_name: Option<String>,
    /// True when the track was added.
    pub added: bool,
    /// True when the track was removed.
    pub removed: bool,
    /// True when one side's sound block did not decode.
    pub unreadable: bool,
    /// Non-chain fields (engine, MIDI route, plugin instrument, tone, string model,
    /// output level, compressor send, transpose, drum parts, sounds).
    pub fields: Vec<FieldChange>,
    /// Main chain block changes.
    pub blocks: Vec<BlockChange>,
}

/// All sound-block differences between two songs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundDiff {
    /// Per paired track.
    pub tracks: Vec<TrackSoundDiff>,
    /// Song-wide mixer buses (reverb, compressor, chorus).
    pub buses: Vec<FieldChange>,
    /// The master chain's block changes.
    pub master: Vec<BlockChange>,
}

/// Compares the decoded sound blocks of two songs (A0 stub: no changes).
pub fn sound_diff(_before: &Song, _after: &Song, _tracks: &[TrackPairing]) -> SoundDiff {
    SoundDiff::default()
}
