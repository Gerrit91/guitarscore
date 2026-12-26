//! A Standard MIDI File between reading it and making it a song, so that a caller can ask
//! the user how (the app's import window, `gscore-cli`).

use gscore_gp::{MidiChoices, MidiFile, MidiFit, MidiGrid, MidiInstrument, MidiTrackChoice};
use gscore_model::interop;

use crate::contain::contain;
use crate::error::IoError;
use crate::format::FileFormat;
use crate::import::{Imported, MAX_INPUT_BYTES};

/// A MIDI file that was read, with what was found in it. As every import, nothing here
/// panics on a malformed file.
#[derive(Debug, Clone)]
pub struct MidiImport(MidiFile);

impl MidiImport {
    /// Reads `bytes`, a Standard MIDI File.
    pub fn read(bytes: &[u8]) -> Result<Self, IoError> {
        if bytes.len() > MAX_INPUT_BYTES {
            return Err(IoError::UnsupportedFormat(format!(
                "file is {} bytes; the limit is {MAX_INPUT_BYTES}",
                bytes.len()
            )));
        }
        contain(FileFormat::Midi, "parser", || MidiFile::read(bytes)).map(MidiImport)
    }

    /// The tracks found.
    pub fn tracks(&self) -> &[gscore_gp::MidiTrack] {
        self.0.tracks()
    }

    /// What the import chooses by itself.
    pub fn proposed(&self) -> &MidiChoices {
        self.0.proposed()
    }

    /// Whether `choices`, made for a file read earlier, are for one with as many tracks as
    /// this has.
    pub fn takes(&self, choices: &MidiChoices) -> bool {
        choices.tracks.len() == self.tracks().len()
            && choices.tracks.iter().all(MidiTrackChoice::is_usable)
    }

    /// The tuning proposed for `track` on `instrument`, from the lowest string up; empty for
    /// an instrument without strings.
    pub fn tuning_for(&self, track: usize, instrument: MidiInstrument) -> Vec<u8> {
        contain(FileFormat::Midi, "tuning", || {
            Ok::<_, IoError>(self.0.tuning_for(track, instrument))
        })
        .unwrap_or_default()
    }

    /// How well `track` fits each of `choices` (empty if that cannot be told).
    pub fn fits(&self, track: usize, choices: &[MidiTrackChoice], grid: MidiGrid) -> Vec<MidiFit> {
        contain(FileFormat::Midi, "fit", || {
            Ok::<_, IoError>(self.0.fits(track, choices, grid))
        })
        .unwrap_or_default()
    }

    /// The song, made as `choices` say.
    pub fn song(&self, choices: &MidiChoices) -> Result<Imported, IoError> {
        let song = contain(FileFormat::Midi, "import", || self.0.song(choices))?;
        Ok(Imported {
            song: interop::from_gp(song).map_err(IoError::InvalidSong)?,
            format: FileFormat::Midi,
        })
    }
}
