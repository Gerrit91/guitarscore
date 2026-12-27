//! What the user can choose about a MIDI file before it becomes a song: which tracks, the
//! instrument, sound and tuning of each, and the rhythm grid. [`MidiFile`] proposes a choice
//! for everything, says how well another one fits, and makes the song.

use craft_midi::{Smf, read_smf};
use serde::{Deserialize, Serialize};

use super::smf::{self, Placement, Rhythm};
use crate::io::error::GpResult;
use crate::model::Song;

/// The most strings a MIDI track can be put on.
pub const MAX_MIDI_STRINGS: usize = 8;

/// The rhythm grid of a file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MidiGrid {
    /// Each quarter note has the grid its notes fit: sixteenths, triplets, or finer where
    /// they lie exactly on it.
    #[default]
    Automatic,
    /// Sixteenths everywhere.
    Sixteenths,
    /// Sixteenths, or triplets where the notes are nearer to them; nothing finer.
    Triplets,
}

/// What a MIDI track is played on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MidiInstrument {
    /// Tablature on a guitar's strings.
    #[default]
    Guitar,
    /// Tablature on a bass's strings.
    Bass,
    /// The drum kit; its notes are General MIDI's drums.
    Drums,
    /// Standard notation only, every note at its own pitch.
    Notation,
}

/// What is chosen for one track.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MidiTrackChoice {
    /// Whether the song gets this track.
    pub import: bool,
    /// What it is played on.
    pub instrument: MidiInstrument,
    /// The General MIDI program, or the kit of [`MidiInstrument::Drums`].
    pub program: u8,
    /// The open strings from the lowest up, as MIDI pitches; empty without strings
    /// ([`MidiInstrument::Drums`], [`MidiInstrument::Notation`]).
    pub tuning: Vec<u8>,
    /// The lowest and the highest fret to play it in; `None` wherever it is played best.
    /// Whoever turns the song into a model fingers it (`gscore-io`).
    pub frets: Option<(u8, u8)>,
}

/// What is chosen for a file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MidiChoices {
    /// The rhythm grid.
    pub grid: MidiGrid,
    /// By track, in [`MidiFile::tracks`]' order.
    pub tracks: Vec<MidiTrackChoice>,
}

/// A track found in a file: the notes of one instrument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiTrack {
    /// Its name; the sound's where the file has none.
    pub name: String,
    /// How many notes it has.
    pub notes: usize,
    /// Its lowest note, as a MIDI pitch.
    pub lowest: u8,
    /// Its highest note, as a MIDI pitch.
    pub highest: u8,
}

/// What of a track does not fit a choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct MidiFit {
    /// Notes no string is left for: they are left out.
    pub dropped: usize,
    /// Notes beyond the strings' reach: they are moved by an octave.
    pub moved: usize,
}

impl MidiFit {
    /// Whether every note is kept as it is.
    pub fn is_whole(self) -> bool {
        self == MidiFit::default()
    }
}

/// A Standard MIDI File that was read, before it becomes a song.
#[derive(Debug, Clone)]
pub struct MidiFile {
    pub(super) smf: Smf,
    pub(super) title: String,
    tracks: Vec<MidiTrack>,
    proposed: MidiChoices,
}

impl MidiFile {
    /// Reads `bytes`.
    pub fn read(bytes: &[u8]) -> GpResult<Self> {
        let smf = read_smf(bytes).map_err(|error| format!("MIDI: {error}"))?;
        let (tracks, choices) = smf::found(&smf).into_iter().unzip();
        Ok(MidiFile {
            title: smf::title(bytes).unwrap_or_default(),
            smf,
            tracks,
            proposed: MidiChoices {
                grid: MidiGrid::Automatic,
                tracks: choices,
            },
        })
    }

    /// The tracks found.
    pub fn tracks(&self) -> &[MidiTrack] {
        &self.tracks
    }

    /// What the import chooses by itself.
    pub fn proposed(&self) -> &MidiChoices {
        &self.proposed
    }

    /// The tuning proposed for `track` on `instrument`: the one the song's guitars were
    /// most likely played in. Empty for an instrument without strings.
    pub fn tuning_for(&self, track: usize, instrument: MidiInstrument) -> Vec<u8> {
        smf::proposed_tuning(&self.smf, &self.proposed, track, instrument)
    }

    /// How well `track` fits each of `choices`.
    pub fn fits(&self, track: usize, choices: &[MidiTrackChoice], grid: MidiGrid) -> Vec<MidiFit> {
        smf::fits(&self.smf, track, choices, grid)
    }

    /// The song, made as `choices` say. A track they do not name, or name strings for that
    /// cannot be, is made as proposed.
    pub fn song(&self, choices: &MidiChoices) -> GpResult<Song> {
        self.song_of(choices).map(|(song, _)| song)
    }

    /// [`Self::song`], with the choice each of its tracks was made by.
    pub fn song_of(&self, choices: &MidiChoices) -> GpResult<(Song, Vec<MidiTrackChoice>)> {
        let usable = |(index, proposed): (usize, &MidiTrackChoice)| {
            let chosen = choices.tracks.get(index);
            chosen
                .filter(|choice| choice.is_usable())
                .unwrap_or(proposed)
                .clone()
        };
        let choices = MidiChoices {
            grid: choices.grid,
            tracks: self
                .proposed
                .tracks
                .iter()
                .enumerate()
                .map(usable)
                .collect(),
        };
        let (mut song, made) = smf::from_smf(&self.smf, &choices)?;
        song.name.clone_from(&self.title);
        Ok((song, made))
    }
}

impl MidiTrackChoice {
    /// The sound of this track, as it was found in the file, once it is on `instrument`: its
    /// own where it is one of that instrument, else the instrument's plain one.
    pub fn program_on(&self, instrument: MidiInstrument) -> u8 {
        let drums = self.instrument == MidiInstrument::Drums;
        let own = (!drums).then_some(self.program);
        match instrument {
            MidiInstrument::Guitar => own.filter(|own| (24..=31).contains(own)).unwrap_or(25),
            MidiInstrument::Bass => own.filter(|own| (32..=39).contains(own)).unwrap_or(33),
            MidiInstrument::Drums => 0,
            MidiInstrument::Notation => own.unwrap_or(0),
        }
    }

    /// Whether a track can be made of it: one with strings has some, not too many, and
    /// pitches MIDI knows.
    pub fn is_usable(&self) -> bool {
        let strings = matches!(
            self.instrument,
            MidiInstrument::Guitar | MidiInstrument::Bass
        );
        self.program <= 127
            && self.frets.is_none_or(|(low, high)| low <= high)
            && (!strings
                || ((1..=MAX_MIDI_STRINGS).contains(&self.tuning.len())
                    && self.tuning.iter().all(|pitch| *pitch <= 127)))
    }

    /// The strings as the model keeps them: `(string, pitch)`, highest first.
    pub(super) fn strings(&self) -> Vec<(i8, i8)> {
        let strings = (1_i8..).zip(self.tuning.iter().rev());
        strings
            .map(|(string, pitch)| (string, i8::try_from(*pitch).unwrap_or(i8::MAX)))
            .collect()
    }
}

impl MidiInstrument {
    pub(super) fn placement(self) -> Placement {
        match self {
            MidiInstrument::Guitar | MidiInstrument::Bass => Placement::Strings,
            MidiInstrument::Drums => Placement::Drums,
            MidiInstrument::Notation => Placement::Pitched,
        }
    }
}

impl MidiGrid {
    pub(super) fn rhythm(self) -> Rhythm {
        match self {
            MidiGrid::Automatic => Rhythm::Finest,
            MidiGrid::Sixteenths => Rhythm::Sixteenths,
            MidiGrid::Triplets => Rhythm::Triplets,
        }
    }
}
