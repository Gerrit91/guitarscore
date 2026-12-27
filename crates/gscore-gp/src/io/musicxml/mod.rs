//! MusicXML, which other notation programs write, read as a song.
//!
//! The rhythm, voices, bars and signs are the file's. A part with tablature is made as it is
//! written: its strings, frets, tuning and capo. One without has no strings, so they are
//! proposed as for a MIDI file and can be chosen otherwise ([`MusicXmlFile`]).

mod build;
mod file;
mod harmony;
mod marks;
mod note;
mod score;
mod time;
mod tree;

pub use file::is_musicxml;

use crate::io::error::GpResult;
use crate::io::smf::{self, DEFAULT_PROGRAM, Placement};
use crate::io::smf_choices::{
    MAX_MIDI_STRINGS, MidiChoices, MidiFit, MidiGrid, MidiInstrument, MidiTrack, MidiTrackChoice,
};
use crate::io::tuning_guess::{Played, guess};
use crate::model::{CHANNEL_DEFAULT_NAMES, Song};
use build::Plan;
use score::{Part, Score};
use tree::Element;

/// A MusicXML file that was read, before it becomes a song.
#[derive(Debug, Clone)]
pub struct MusicXmlFile {
    score: Score,
    tracks: Vec<MidiTrack>,
    proposed: MidiChoices,
}

impl MusicXmlFile {
    /// Reads `bytes`: a score, or a compressed one (`.mxl`).
    pub fn read(bytes: &[u8]) -> GpResult<Self> {
        let score = Score::read(&Element::parse(&file::text(bytes)?)?)?;
        let parts = score.parts.iter();
        let mut choices: Vec<MidiTrackChoice> = parts.map(Part::proposed).collect();
        let played: Vec<Played> = score
            .parts
            .iter()
            .zip(&choices)
            .map(|(part, choice)| part.played(choice.instrument))
            .collect();
        for (track, (part, choice)) in score.parts.iter().zip(&mut choices).enumerate() {
            if !part.has_tab() {
                choice.tuning = guess(&played, track);
            }
        }
        let tracks = score.parts.iter().zip(&choices).map(|(part, choice)| {
            let pitches = part.pitches();
            MidiTrack {
                name: part.title(choice.program),
                notes: pitches.len(),
                lowest: pitches.iter().min().copied().unwrap_or(0),
                highest: pitches.iter().max().copied().unwrap_or(0),
            }
        });
        Ok(MusicXmlFile {
            tracks: tracks.collect(),
            proposed: MidiChoices {
                grid: MidiGrid::Automatic,
                tracks: choices,
            },
            score,
        })
    }

    fn part(&self, track: usize) -> Option<&Part> {
        self.score.parts.get(track)
    }

    /// The tracks found.
    pub fn tracks(&self) -> &[MidiTrack] {
        &self.tracks
    }

    /// What the import chooses by itself.
    pub fn proposed(&self) -> &MidiChoices {
        &self.proposed
    }

    /// Whether `track` is written with strings and frets: only whether it is imported can be
    /// chosen.
    pub fn is_fixed(&self, track: usize) -> bool {
        self.part(track).is_some_and(Part::has_tab)
    }

    /// Whether a track has notes whose strings the file does not say.
    pub fn needs_choices(&self) -> bool {
        let mut parts = self.score.parts.iter();
        parts.any(|part| !part.percussion && !part.has_tab() && part.notes().next().is_some())
    }

    /// The tuning proposed for `track` on `instrument`; empty for one without strings.
    pub fn tuning_for(&self, track: usize, instrument: MidiInstrument) -> Vec<u8> {
        let parts = self.score.parts.iter().zip(&self.proposed.tracks);
        let played = parts.enumerate().map(|(index, (part, choice))| {
            part.played(if index == track {
                instrument
            } else {
                choice.instrument
            })
        });
        guess(&played.collect::<Vec<_>>(), track)
    }

    /// How well `track` fits each of `choices`.
    pub fn fits(&self, track: usize, choices: &[MidiTrackChoice]) -> Vec<MidiFit> {
        let part = self.part(track);
        let fit = |choice| {
            part.map_or_else(MidiFit::default, |part| {
                let plan = Plan {
                    choice,
                    fixed: part.has_tab(),
                };
                build::fit(part, &plan, &self.score.bars)
            })
        };
        choices.iter().map(fit).collect()
    }

    /// The song, made as `choices` say. A track they do not name, or name strings for that
    /// cannot be, is made as proposed; so is one with tablature, if it is imported.
    pub fn song(&self, choices: &MidiChoices) -> GpResult<Song> {
        self.song_of(choices).map(|(song, _)| song)
    }

    /// [`Self::song`], with the choice each of its tracks was made by; `None` for one with
    /// its own tablature.
    #[allow(clippy::type_complexity)]
    pub fn song_of(&self, choices: &MidiChoices) -> GpResult<(Song, Vec<Option<MidiTrackChoice>>)> {
        let tracks: Vec<MidiTrackChoice> = self
            .proposed
            .tracks
            .iter()
            .enumerate()
            .map(|(index, proposed)| {
                let chosen = choices.tracks.get(index);
                let import = chosen.is_none_or(|choice| choice.import);
                let chosen = chosen.filter(|own| own.is_usable() && !self.is_fixed(index));
                MidiTrackChoice {
                    import,
                    ..chosen.unwrap_or(proposed).clone()
                }
            })
            .collect();
        let parts = self.score.parts.iter().zip(&tracks);
        let plans = parts.map(|(part, choice)| {
            choice.import.then(|| Plan {
                choice,
                fixed: part.has_tab(),
            })
        });
        let plans: Vec<Option<Plan>> = plans.collect();
        if plans.iter().all(Option::is_none) {
            return Err("no track of the MusicXML file is chosen".into());
        }
        let made = plans.iter().flatten();
        let made = made.map(|plan| (!plan.fixed).then(|| plan.choice.clone()));
        Ok((build::song(&self.score, &plans), made.collect()))
    }
}

impl Song {
    /// Reads `bytes` as MusicXML, replacing this song; tracks without tablature are placed as
    /// [`MusicXmlFile`] proposes.
    pub fn read_musicxml(&mut self, bytes: &[u8]) -> GpResult<()> {
        let file = MusicXmlFile::read(bytes)?;
        *self = file.song(file.proposed())?;
        Ok(())
    }
}

/// Programs by the words that instruments are called by, the more telling ones first.
const SOUNDS: [(&str, u8); 48] = [
    ("bass clarinet", 71),
    ("contrabass", 43),
    ("double bass", 43),
    ("pluck.bass", 33),
    ("fretless", 35),
    ("nylon", 24),
    ("classical guitar", 24),
    ("distort", 30),
    ("overdriv", 29),
    ("electric guitar", 27),
    ("guitar", 25),
    ("ukulele", 24),
    ("mandolin", 25),
    ("banjo", 105),
    ("violin", 40),
    ("viola", 41),
    ("cello", 42),
    ("harpsichord", 6),
    ("harp", 46),
    ("timpani", 47),
    ("trumpet", 56),
    ("trombone", 57),
    ("tuba", 58),
    ("english horn", 69),
    ("horn", 60),
    ("sax", 65),
    ("oboe", 68),
    ("bassoon", 70),
    ("clarinet", 71),
    ("piccolo", 72),
    ("flute", 73),
    ("recorder", 74),
    ("accordion", 21),
    ("harmonica", 22),
    ("organ", 16),
    ("vibraphone", 11),
    ("marimba", 12),
    ("xylophone", 13),
    ("glockenspiel", 9),
    ("synth", 80),
    ("strings", 48),
    ("voice", 53),
    ("vocal", 53),
    ("choir", 52),
    ("soprano", 52),
    ("alto", 52),
    ("tenor", 52),
    ("bass", 33),
];

impl Part {
    pub(super) fn notes(&self) -> impl Iterator<Item = &note::ReadNote> {
        let bars = self.staves.iter().flat_map(|staff| &staff.bars);
        bars.flat_map(score::StaffBar::events)
            .flat_map(|event| &event.notes)
    }

    /// The pitches it sounds at.
    pub(super) fn pitches(&self) -> Vec<u8> {
        self.notes().map(|note| self.pitch(note)).collect()
    }

    fn pitch(&self, note: &note::ReadNote) -> u8 {
        let shift = if self.percussion { 0 } else { self.transpose };
        let pitch = note.pitch.saturating_add(shift).clamp(0, 127);
        u8::try_from(pitch).unwrap_or(0)
    }

    /// Whether it says on which strings its notes are.
    pub(super) fn has_tab(&self) -> bool {
        !self.percussion
            && (self
                .notes()
                .any(|note| note.string.is_some() && note.fret.is_some())
                || (self.notes().next().is_none() && self.staves.iter().any(|staff| staff.tab)))
    }

    /// The program it plays: the one the file names, or one for its name.
    fn program(&self) -> i32 {
        if let Some(program) = self.program {
            return i32::from(program);
        }
        let name = format!("{} {}", self.name, self.sound).to_lowercase();
        let known = SOUNDS.iter().find(|(word, _)| name.contains(word));
        match known {
            Some((_, program)) => i32::from(*program),
            None if self.has_tab() => DEFAULT_PROGRAM,
            None => 0,
        }
    }

    /// Its name, or that of its sound.
    pub(super) fn title(&self, program: u8) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        if self.percussion {
            return "Drums".to_owned();
        }
        let sound = CHANNEL_DEFAULT_NAMES.get(usize::from(program));
        sound.copied().unwrap_or("").to_owned()
    }

    fn proposed(&self) -> MidiTrackChoice {
        let program = self.program();
        let pitches = self.pitches();
        let bass = smf::is_bass(program, &pitches);
        let instrument = if self.percussion {
            MidiInstrument::Drums
        } else if bass {
            MidiInstrument::Bass
        } else if self.has_tab() || smf::is_stringed(program) {
            MidiInstrument::Guitar
        } else {
            MidiInstrument::Notation
        };
        MidiTrackChoice {
            import: true,
            instrument,
            program: u8::try_from(program).unwrap_or(0),
            tuning: if self.has_tab() {
                self.written_tuning(bass)
            } else {
                Vec::new()
            },
            frets: None,
        }
    }

    /// What it plays on `instrument`.
    fn played(&self, instrument: MidiInstrument) -> Played {
        let bars = self.staves.iter().flat_map(|staff| &staff.bars);
        let events = bars.flat_map(score::StaffBar::events);
        let chords = events.map(|event| {
            let notes = event.notes.iter().map(|note| self.pitch(note));
            let mut chord: Vec<u8> = notes.collect();
            chord.sort_unstable();
            chord.dedup();
            chord
        });
        Played {
            instrument,
            chords: chords.filter(|chord| !chord.is_empty()).collect(),
        }
    }

    /// The tuning its tablature has, from the lowest string up: as the file says, or as its
    /// frets and pitches do.
    fn written_tuning(&self, bass: bool) -> Vec<u8> {
        let mut staves = self.staves.iter().filter(|staff| !staff.tuning.is_empty());
        if let Some(staff) = staves.next() {
            let pitches = staff.tuning.iter();
            return pitches
                .map(|(_, pitch)| u8::try_from(*pitch).unwrap_or(0))
                .collect();
        }
        let usual = smf::tuning_for(bass, Placement::Strings, &[]);
        let highest = self.notes().filter_map(|note| note.string).max();
        let least = if bass { 4 } else { 6 };
        let count = highest.unwrap_or(least).clamp(least, 12);
        let mut open = Vec::new();
        let mut above = 64_i16;
        for string in 1..=count {
            let own = self.notes().filter(|note| note.string == Some(string));
            let own = own.filter_map(|note| {
                let pitch = note.pitch.saturating_add(self.transpose);
                (note.note.effect.harmonic.is_none()).then_some(pitch.saturating_sub(note.fret?))
            });
            let mut votes = std::collections::BTreeMap::<i16, usize>::new();
            for pitch in own.filter(|pitch| (0..=127).contains(pitch)) {
                let votes = votes.entry(pitch).or_default();
                *votes = votes.saturating_add(1);
            }
            let most = votes.iter().max_by_key(|(_, votes)| **votes);
            let known = usual.iter().find(|(own, _)| *own == string);
            let known = known.map(|(_, pitch)| i16::from(*pitch));
            let pitch = most.map(|(pitch, _)| *pitch).or(known);
            above = pitch.unwrap_or(above.saturating_sub(5)).max(0);
            open.push(u8::try_from(above).unwrap_or(0));
        }
        open.reverse();
        open
    }
}

/// A tab part may have more strings than can be chosen for one without.
const _: () = assert!(MAX_MIDI_STRINGS < smf::STRINGS);
