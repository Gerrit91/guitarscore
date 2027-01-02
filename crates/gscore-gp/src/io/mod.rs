//! Reading and writing: GP3/GP4/GP5 binary codec (the `Song*Ops` traits), GPIF XML
//! import/export, GPX (BCFZ/BCFS) and GP7 (zip) containers, byte primitives and errors.
//! The public entry points are methods on [`crate::Song`] (see `song.rs`).

mod archive;
mod backing_track;
pub use backing_track::NewBackingTrack;
pub(crate) mod error;
mod gp7_lacks;
pub(crate) mod gpif;
pub(crate) mod gpif_check;
pub(crate) mod gpif_export;
pub(crate) mod gpif_import;
pub(crate) mod gpif_share;
pub(crate) mod gpx;
pub(crate) mod primitive;

mod beams;
mod beat;
mod beat_places;
mod channel_table;
mod chord;
#[cfg(test)]
mod crash_tests;
mod effects;
mod enums;
mod headers;
mod held_ties;
mod key_signature;
mod lyric;
mod measure;
#[cfg(test)]
mod measure_tests;
mod midi;
mod mix_points;
#[cfg(test)]
mod mix_points_tests;
#[cfg(test)]
mod mix_sound_tests;
mod mix_table;
mod musicxml;
mod note;
#[cfg(test)]
mod old_files_tests;
mod page;
#[cfg(test)]
mod page_tests;
pub(crate) mod page_texts;
mod rse;
mod smf;
mod smf_choices;
mod smf_pitch;
mod song;
pub(crate) mod sound_places;
pub(crate) mod strip_points;
pub use strip_points::without_mixer;
mod tempo_edit;
mod tempo_points;
#[cfg(test)]
mod tempo_points_tests;
mod tg;
mod track;
mod tuning_guess;

pub use musicxml::{MusicXmlFile, is_musicxml};
pub use smf_choices::{
    MAX_MIDI_STRINGS, MidiChoices, MidiFile, MidiFit, MidiGrid, MidiInstrument, MidiTrack,
    MidiTrackChoice,
};
pub use tempo_edit::{TempoEdit, TempoPlace};
pub use tempo_points::{MovedTempos, TempoPoint};
pub use track::track_name_as_stored;

pub(crate) use crate::model::*;

pub(crate) use self::beat::*;
pub(crate) use self::beat_places::*;
pub(crate) use self::channel_table::*;
pub(crate) use self::chord::*;
pub(crate) use self::effects::*;
pub(crate) use self::enums::*;
pub(crate) use self::error::*;
pub(crate) use self::gpif_import::SongGpifOps;
pub(crate) use self::headers::*;
pub(crate) use self::key_signature::*;
pub(crate) use self::lyric::*;
pub(crate) use self::measure::*;
pub(crate) use self::midi::*;
pub(crate) use self::mix_table::*;
pub(crate) use self::note::*;
pub(crate) use self::page::*;
pub(crate) use self::primitive::*;
pub(crate) use self::rse::*;
pub(crate) use self::track::*;

/// The item at `index`, or [`GpError::NoSuch`] naming `what`.
pub(crate) fn item<'a, T>(items: &'a [T], index: usize, what: &'static str) -> GpResult<&'a T> {
    items.get(index).ok_or(GpError::NoSuch { what, index })
}

/// The item at `index` to change, or [`GpError::NoSuch`] naming `what`.
pub(crate) fn item_mut<'a, T>(
    items: &'a mut [T],
    index: usize,
    what: &'static str,
) -> GpResult<&'a mut T> {
    items.get_mut(index).ok_or(GpError::NoSuch { what, index })
}
