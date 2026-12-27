//! How a MIDI file, or a MusicXML score with parts that have no tablature, becomes a song:
//! the choices of the app's import window as options, and `midi-tracks`, which lists them.

use std::path::Path;

use gscore_io::{Imported, MidiChoices, MidiFit, MidiGrid, MidiImport, MidiInstrument};
use gscore_model::Pitch;

use crate::CliError;

/// The choices for a MIDI or MusicXML file.
#[derive(Debug, Default, clap::Args)]
pub(crate) struct MidiArgs {
    /// How a MIDI file's track is imported (repeatable), as "track=2 instrument=bass"
    ///
    /// Tracks count from 1. The keys: import=yes|no, instrument=guitar|bass|drums|notation,
    /// program=0..127 (the General MIDI sound, or the drum kit), tuning=E1,A1,D2,G2 (the
    /// open strings from the lowest up), frets=auto|5-9 (where on the neck). What is not named stays as guessed. Of a MusicXML
    /// file's part with tablature only import can be chosen.
    #[arg(long = "midi-track", value_name = "CHOICE")]
    tracks: Vec<String>,
    /// The rhythm grid of a MIDI file
    #[arg(long = "midi-grid", value_enum)]
    grid: Option<GridArg>,
}

/// A rhythm grid by name.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum GridArg {
    /// Sixteenths, triplets or finer, whatever the notes of each beat fit
    Automatic,
    /// Sixteenths only
    Sixteenths,
    /// Sixteenths and triplets
    Triplets,
}

impl MidiArgs {
    /// Whether nothing was chosen.
    pub(crate) fn is_empty(&self) -> bool {
        self.tracks.is_empty() && self.grid.is_none()
    }

    /// The song of the MIDI or MusicXML file at `path`, made as chosen.
    pub(crate) fn read_song(&self, path: &Path) -> Result<Imported, CliError> {
        let import = read(path)?;
        let choices = self.choices(&import)?;
        import.song(&choices).map_err(|error| failed(path, &error))
    }

    /// What is chosen for `import`.
    fn choices(&self, import: &MidiImport) -> Result<MidiChoices, CliError> {
        let mut choices = import.proposed().clone();
        if self.grid.is_some() && import.has_rhythm() {
            let why = "--midi-grid: this file has its rhythm written\n";
            return Err(CliError::Usage(why.to_owned()));
        }
        choices.grid = match self.grid {
            None | Some(GridArg::Automatic) => MidiGrid::Automatic,
            Some(GridArg::Sixteenths) => MidiGrid::Sixteenths,
            Some(GridArg::Triplets) => MidiGrid::Triplets,
        };
        for text in &self.tracks {
            choose(import, &mut choices, text)
                .map_err(|why| CliError::Usage(format!("--midi-track \"{text}\": {why}\n")))?;
        }
        Ok(choices)
    }
}

/// Changes `choices` as `text` says.
fn choose(import: &MidiImport, choices: &mut MidiChoices, text: &str) -> Result<(), String> {
    let mut pairs = Vec::new();
    for word in text.split_whitespace() {
        pairs.push(
            word.split_once('=')
                .ok_or("write each choice as key=value")?,
        );
    }
    let value = |key: &str| {
        let mut pairs = pairs.iter();
        pairs.find(|(own, _)| *own == key).map(|(_, value)| *value)
    };
    let count = choices.tracks.len();
    let number = value("track").ok_or("say which track, as track=1")?;
    let index = number.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
    let (index, choice) = index
        .and_then(|index| Some((index, choices.tracks.get_mut(index)?)))
        .ok_or_else(|| format!("there is no track {number}; the file has {count}"))?;
    let mut keys = pairs.iter().map(|(key, _)| *key);
    if import.is_fixed(index) && keys.any(|key| !matches!(key, "track" | "import")) {
        return Err("this track has its tablature written: choose only import".to_owned());
    }
    // Before the tuning, which it brings along.
    if let Some(name) = value("instrument") {
        choice.instrument = match name {
            "guitar" => MidiInstrument::Guitar,
            "bass" => MidiInstrument::Bass,
            "drums" => MidiInstrument::Drums,
            "notation" => MidiInstrument::Notation,
            _ => return Err("the instruments are guitar, bass, drums and notation".to_owned()),
        };
        choice.tuning = import.tuning_for(index, choice.instrument);
        let found = import.proposed().tracks.get(index);
        choice.program = found.map_or(0, |found| found.program_on(choice.instrument));
    }
    for (key, value) in &pairs {
        match *key {
            "track" | "instrument" => {}
            "import" => {
                choice.import = match *value {
                    "yes" => true,
                    "no" => false,
                    _ => return Err("import is yes or no".to_owned()),
                };
            }
            "program" => {
                choice.program = value.parse().map_err(|_| "a program is 0 to 127")?;
            }
            "tuning" => {
                if choice.tuning.is_empty() {
                    return Err("this instrument has no strings".to_owned());
                }
                let pitches: Result<Vec<u8>, _> = value
                    .split(',')
                    .map(|note| Pitch::parse(note).map(Pitch::get))
                    .collect();
                choice.tuning = pitches.map_err(|error| error.to_string())?;
            }
            "frets" => {
                if choice.tuning.is_empty() {
                    return Err("this instrument has no strings".to_owned());
                }
                choice.frets = match value.split_once('-') {
                    None if *value == "auto" => None,
                    ends => {
                        let fret = |text: &str| text.parse::<u8>().ok().filter(|own| *own <= 24);
                        let ends = ends.and_then(|(low, high)| fret(low).zip(fret(high)));
                        let ends = ends.filter(|(low, high)| low <= high);
                        Some(ends.ok_or("frets are auto, or two from 0 to 24 as 5-9")?)
                    }
                };
            }
            _ => return Err(format!("there is no choice \"{key}\"")),
        }
    }
    if choice.is_usable() {
        Ok(())
    } else {
        Err(format!(
            "a track has 1 to {} strings and a program from 0 to 127",
            gscore_io::MAX_MIDI_STRINGS
        ))
    }
}

/// Lists the tracks of the MIDI or MusicXML file at `path` and how they are imported.
pub(crate) fn list(path: &Path, args: &MidiArgs) -> Result<String, CliError> {
    let import = read(path)?;
    let choices = args.choices(&import)?;
    let mut out = String::new();
    for (index, (track, choice)) in import.tracks().iter().zip(&choices.tracks).enumerate() {
        let number = index.saturating_add(1);
        let notes = track.notes;
        out.push_str(&format!("{number}. {}: {notes} note(s)", track.name));
        if !choice.import {
            out.push_str(", not imported\n");
            continue;
        }
        let drums = choice.instrument == MidiInstrument::Drums;
        if !drums {
            let (low, high) = (name(track.lowest), name(track.highest));
            out.push_str(&format!(", {low} to {high}"));
        }
        let (instrument, sound) = match choice.instrument {
            MidiInstrument::Guitar => ("guitar", gscore_model::program_name(choice.program)),
            MidiInstrument::Bass => ("bass", gscore_model::program_name(choice.program)),
            MidiInstrument::Drums => ("drums", gscore_model::drum_kit_name(choice.program)),
            MidiInstrument::Notation => {
                let sound = gscore_model::program_name(choice.program);
                ("notation only", sound)
            }
        };
        out.push_str(&format!("\n   {instrument}, {} ({sound})", choice.program));
        if !choice.tuning.is_empty() {
            let strings: Vec<String> = choice.tuning.iter().map(|pitch| name(*pitch)).collect();
            out.push_str(&format!(", tuning {}", strings.join(",")));
            if let Some((low, high)) = choice.frets {
                out.push_str(&format!(", frets {low}-{high}"));
            }
        }
        if import.is_fixed(index) {
            out.push_str("\n   as written\n");
            continue;
        }
        let fits = import.fits(index, std::slice::from_ref(choice), choices.grid);
        out.push_str(&format!(
            "\n   {}\n",
            fits.first().map_or_else(String::new, fit)
        ));
    }
    if out.is_empty() {
        out.push_str("The file has no notes.\n");
    }
    Ok(out)
}

fn fit(fit: &MidiFit) -> String {
    if fit.is_whole() {
        return "all notes fit".to_owned();
    }
    let MidiFit { dropped, moved } = fit;
    format!("{moved} note(s) moved by an octave, {dropped} left out")
}

fn name(pitch: u8) -> String {
    Pitch::new(pitch).map_or_else(|_| pitch.to_string(), |pitch| pitch.to_string())
}

fn read(path: &Path) -> Result<MidiImport, CliError> {
    let bytes = gscore_session::read_with_progress(path, |_, _| {}, || false)
        .map_err(|error| CliError::Failed(error.to_string()))?;
    MidiImport::read(&bytes).map_err(|error| failed(path, &error))
}

fn failed(path: &Path, error: &gscore_io::IoError) -> CliError {
    CliError::Failed(format!("cannot import {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn file() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/steel_guitar_dadgad.mid")
    }

    fn args(track: &str) -> MidiArgs {
        MidiArgs {
            tracks: vec![track.to_owned()],
            grid: None,
        }
    }

    #[test]
    fn a_tuning_is_chosen_and_the_song_has_it() {
        let song = args("track=1 tuning=D2,A2,D3,G3,A3,D4").read_song(&file());
        let song = song.unwrap().song;
        let track = song.track(gscore_model::TrackIndex::new(0)).unwrap();
        assert_eq!(track.tuning_name().unwrap().as_deref(), Some("DADGAD"));
        let listed = list(&file(), &args("track=1 instrument=bass")).unwrap();
        assert!(listed.contains("bass, 33"), "{listed}");
    }

    #[test]
    fn a_track_is_played_in_the_frets_chosen() {
        let inside = |choice: &str| {
            let song = args(choice).read_song(&file()).unwrap().song;
            let track = song.track(gscore_model::TrackIndex::new(0)).unwrap();
            let beats = track.measures().flat_map(|bar| bar.voices());
            let notes = beats
                .flat_map(|voice| voice.beats())
                .flat_map(|b| b.notes());
            let frets: Vec<u8> = notes.map(|note| note.fret().unwrap().get()).collect();
            let inside = frets.iter().filter(|fret| (7..=11).contains(*fret));
            (inside.count(), frets.len())
        };
        let (automatic, all) = inside("track=1 frets=auto");
        let (chosen, same) = inside("track=1 frets=7-11");
        assert_eq!(all, same, "no note is lost");
        assert!(chosen > automatic, "{chosen} and {automatic} of {all}");
        let listed = list(&file(), &args("track=1 frets=7-11")).unwrap();
        assert!(listed.contains("frets 7-11"), "{listed}");
        for wrong in [
            "frets=9-5",
            "frets=x",
            "frets=5",
            "instrument=drums frets=0-4",
        ] {
            assert!(
                list(&file(), &args(&format!("track=1 {wrong}"))).is_err(),
                "{wrong}"
            );
        }
    }

    #[test]
    fn a_scores_tablature_stays_as_it_is_written() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/musicxml/ornaments_musescore4.mxl");
        let listed = list(&file, &MidiArgs::default()).unwrap();
        assert!(listed.contains("as written"), "{listed}");
        let error = list(&file, &args("track=1 tuning=D2,A2,D3,G3,A3,D4"));
        assert!(
            error
                .unwrap_err()
                .to_string()
                .contains("choose only import")
        );
        let grid = MidiArgs {
            tracks: Vec::new(),
            grid: Some(GridArg::Triplets),
        };
        assert!(list(&file, &grid).is_err());
    }

    #[test]
    fn a_wrong_choice_says_what_is_wrong() {
        for (text, why) in [
            ("instrument=bass", "say which track"),
            ("track=9", "no track 9"),
            ("track=1 instrument=flute", "the instruments are"),
            ("track=1 tuning=X", "note name"),
            ("track=1 strings=6", "no choice \"strings\""),
            ("track=1 program=200", "0 to 127"),
            ("track=1 instrument=drums tuning=E2", "no strings"),
            ("track=1 bass", "key=value"),
        ] {
            let error = list(&file(), &args(text)).unwrap_err().to_string();
            assert!(error.contains(why), "{text}: {error}");
        }
    }
}
