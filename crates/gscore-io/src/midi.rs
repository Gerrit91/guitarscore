//! A file that does not say everything a song needs, between reading it and making it a song,
//! so that a caller can ask the user (the app's import window, `gscore-cli`): a Standard MIDI
//! File, or a MusicXML score with parts that have no tablature.

use gscore_gp::{
    MidiChoices, MidiFile, MidiFit, MidiGrid, MidiInstrument, MidiTrackChoice, MusicXmlFile,
};
use gscore_model::{InstrumentKind, InstrumentSymbol, TrackIndex, interop};

use crate::contain::contain;
use crate::error::IoError;
use crate::format::{FileFormat, detect_format};
use crate::import::{Imported, MAX_INPUT_BYTES};

/// A MIDI or MusicXML file that was read, with what was found in it. As every import, nothing
/// here panics on a malformed file.
#[derive(Debug, Clone)]
pub struct MidiImport(Source);

#[derive(Debug, Clone)]
enum Source {
    Midi(MidiFile),
    MusicXml(MusicXmlFile),
}

impl MidiImport {
    /// Reads `bytes`, a Standard MIDI File or MusicXML.
    pub fn read(bytes: &[u8]) -> Result<Self, IoError> {
        if bytes.len() > MAX_INPUT_BYTES {
            return Err(IoError::UnsupportedFormat(format!(
                "file is {} bytes; the limit is {MAX_INPUT_BYTES}",
                bytes.len()
            )));
        }
        let source = if detect_format(bytes).is_ok_and(|format| format == FileFormat::MusicXml) {
            let read = || MusicXmlFile::read(bytes);
            Source::MusicXml(contain(FileFormat::MusicXml, "parser", read)?)
        } else {
            Source::Midi(contain(FileFormat::Midi, "parser", || {
                MidiFile::read(bytes)
            })?)
        };
        Ok(MidiImport(source))
    }

    /// The format of the file.
    pub fn format(&self) -> FileFormat {
        match self.0 {
            Source::Midi(_) => FileFormat::Midi,
            Source::MusicXml(_) => FileFormat::MusicXml,
        }
    }

    /// Whether the file leaves something open that the user should say: always for a MIDI
    /// file with notes, for a score only when a part has no tablature.
    pub fn needs_choices(&self) -> bool {
        match &self.0 {
            Source::Midi(file) => !file.tracks().is_empty(),
            Source::MusicXml(file) => file.needs_choices(),
        }
    }

    /// Whether the file has its rhythm written, so that there is no grid to choose.
    pub fn has_rhythm(&self) -> bool {
        matches!(self.0, Source::MusicXml(_))
    }

    /// Whether `track` is written with its strings and frets: only whether it is imported can
    /// be chosen.
    pub fn is_fixed(&self, track: usize) -> bool {
        match &self.0 {
            Source::Midi(_) => false,
            Source::MusicXml(file) => file.is_fixed(track),
        }
    }

    /// The tracks found.
    pub fn tracks(&self) -> &[gscore_gp::MidiTrack] {
        match &self.0 {
            Source::Midi(file) => file.tracks(),
            Source::MusicXml(file) => file.tracks(),
        }
    }

    /// What the import chooses by itself.
    pub fn proposed(&self) -> &MidiChoices {
        match &self.0 {
            Source::Midi(file) => file.proposed(),
            Source::MusicXml(file) => file.proposed(),
        }
    }

    /// Whether `choices`, made for a file read earlier, are for one with as many tracks as
    /// this has.
    pub fn takes(&self, choices: &MidiChoices) -> bool {
        let mut tracks = choices.tracks.iter().enumerate();
        choices.tracks.len() == self.tracks().len()
            && tracks.all(|(track, choice)| choice.is_usable() || self.is_fixed(track))
    }

    /// The tuning proposed for `track` on `instrument`, from the lowest string up; empty for
    /// an instrument without strings.
    pub fn tuning_for(&self, track: usize, instrument: MidiInstrument) -> Vec<u8> {
        contain(self.format(), "tuning", || {
            Ok::<_, IoError>(match &self.0 {
                Source::Midi(file) => file.tuning_for(track, instrument),
                Source::MusicXml(file) => file.tuning_for(track, instrument),
            })
        })
        .unwrap_or_default()
    }

    /// How well `track` fits each of `choices` (empty if that cannot be told).
    pub fn fits(&self, track: usize, choices: &[MidiTrackChoice], grid: MidiGrid) -> Vec<MidiFit> {
        contain(self.format(), "fit", || {
            Ok::<_, IoError>(match &self.0 {
                Source::Midi(file) => file.fits(track, choices, grid),
                Source::MusicXml(file) => file.fits(track, choices),
            })
        })
        .unwrap_or_default()
    }

    /// The song, made as `choices` say.
    pub fn song(&self, choices: &MidiChoices) -> Result<Imported, IoError> {
        let (mut song, made) = contain(self.format(), "import", || match &self.0 {
            Source::Midi(file) => {
                let (song, made) = file.song_of(choices)?;
                Ok((song, made.into_iter().map(Some).collect::<Vec<_>>()))
            }
            Source::MusicXml(file) => file.song_of(choices),
        })?;
        name_instruments(&mut song);
        let mut song = interop::from_gp(song).map_err(IoError::InvalidSong)?;
        // Each note is on some string now; here all of a track are looked at together.
        for (track, choice) in made.into_iter().enumerate() {
            let strings = choice.filter(|choice| !choice.tuning.is_empty());
            if let Some(choice) = strings {
                song = contain(self.format(), "fingering", move || {
                    song.finger_track(TrackIndex::new(track), choice.frets)
                        .map(|()| song)
                })?;
            }
        }
        Ok(Imported {
            song,
            format: self.format(),
        })
    }
}

/// Gives the tracks without strings the instrument type Guitar Pro has for their sound: the
/// readers make each of them a voice.
fn name_instruments(song: &mut gscore_gp::Song) {
    let channels = &song.channels;
    for track in &mut song.tracks {
        if track.percussion_track || track.is_string_instrument() {
            continue;
        }
        let channel = channels.get(track.channel_index);
        let program = channel.and_then(|channel| u8::try_from(channel.instrument).ok());
        let symbol = program.and_then(InstrumentSymbol::for_program);
        // A guitar's sound on a track without strings stays one without.
        let symbol = symbol.filter(|symbol| symbol.kind() == InstrumentKind::Other);
        if let Some(kind) = symbol.and_then(InstrumentSymbol::guitar_pro_type) {
            track.instrument_type = Some(kind.to_owned());
        }
    }
}
