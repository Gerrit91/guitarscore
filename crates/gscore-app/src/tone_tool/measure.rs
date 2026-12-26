//! Measuring a tone's loudness for `cargo xtask tones normalize`: a reference phrase of its
//! kind on the tone's own strings and chain, the same notes for every tone, rendered
//! offline through the engine.
//!
//! This runs only in the tool (the `tones` example), never in the application.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gscore_guitar::{BLOCKS, BlockKind, BlockSettings, ChainSpec, ImpulseResponse};

use crate::chain_settings::{BlockChoice, ChainSetting, Tone};

/// The rate everything is measured at.
pub(super) const RATE: u32 = 48_000;
/// Below this loudness a phrase counts as silent, LUFS.
pub(super) const SILENT_DB: f32 = -100.0;

/// The engine's chain for `setting`, with impulse responses loaded from disk (a missing or
/// damaged one leaves its place empty and is reported, as playback does).
fn chain_spec(
    setting: &ChainSetting,
    impulses: &mut HashMap<PathBuf, Option<Arc<ImpulseResponse>>>,
) -> (ChainSpec, [BlockSettings; BLOCKS], Vec<String>) {
    let mut spec = ChainSpec::default();
    let mut skipped = Vec::new();
    for (place, block) in spec.blocks.iter_mut().zip(&setting.blocks) {
        *place = match (block.choice, &block.file) {
            // The tone tool measures the built-in blocks only.
            (BlockChoice::Empty | BlockChoice::Plugin, _) => None,
            (BlockChoice::Reverb, _) => Some(BlockKind::Reverb),
            (BlockChoice::Amp, _) => Some(BlockKind::Amp),
            (BlockChoice::Drive, _) => Some(BlockKind::Drive),
            (BlockChoice::Compressor, _) => Some(BlockKind::Compressor),
            (BlockChoice::Eq, _) => Some(BlockKind::Eq),
            (BlockChoice::Chorus, _) => Some(BlockKind::Chorus),
            (BlockChoice::Delay, _) => Some(BlockKind::Delay),
            (BlockChoice::Gate, _) => Some(BlockKind::Gate),
            (BlockChoice::Tremolo, _) => Some(BlockKind::Tremolo),
            (BlockChoice::Phaser, _) => Some(BlockKind::Phaser),
            (BlockChoice::Flanger, _) => Some(BlockKind::Flanger),
            (BlockChoice::Wah, _) => Some(BlockKind::Wah),
            (BlockChoice::Pitch, _) => Some(BlockKind::Pitch),
            (BlockChoice::Spectrum, _) => Some(BlockKind::Spectrum),
            (BlockChoice::Sends, _) if block.is_external() => None,
            (BlockChoice::Sends, _) => Some(BlockKind::Sends),
            // A cabinet without a file of its own plays the built-in one.
            (BlockChoice::Cabinet, None) => block.built_in_cabinet().map(BlockKind::Impulse),
            // A room without a file plays the built-in one.
            (BlockChoice::Room, None) => block.built_in_room(),
            (choice, Some(file)) => match impulse(file, impulses) {
                Ok(response) if choice == BlockChoice::Room => {
                    Some(BlockKind::room(response, block.room_length()))
                }
                Ok(response) => Some(BlockKind::Impulse(response)),
                Err(error) => {
                    skipped.push(error);
                    None
                }
            },
        };
    }
    (spec, setting.knobs(), skipped)
}

fn impulse(
    path: &Path,
    cache: &mut HashMap<PathBuf, Option<Arc<ImpulseResponse>>>,
) -> Result<Arc<ImpulseResponse>, String> {
    if let Some(cached) = cache.get(path) {
        return cached
            .clone()
            .ok_or_else(|| format!("cannot load {} (it failed before)", path.display()));
    }
    let bytes =
        std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    match ImpulseResponse::from_wav(&bytes) {
        Ok(response) => {
            let response = Arc::new(response);
            cache.insert(path.to_path_buf(), Some(Arc::clone(&response)));
            Ok(response)
        }
        Err(error) => {
            cache.insert(path.to_path_buf(), None);
            Err(format!("{}: {error}", path.display()))
        }
    }
}

/// A tone's loudness over the reference phrase (see [`phrase`]).
pub(super) struct PhraseMeasurement {
    /// The integrated loudness of the chain's output, LUFS.
    pub(super) lufs: f32,
    /// The loudest sample, dBFS.
    pub(super) peak_db: f32,
    /// Impulse responses the chain could not load (left out, as playback does).
    pub(super) skipped: Vec<String>,
}

/// Single notes to play instead of the reference phrase (`tones render --notes`), to hear
/// one string and fret alone: each a whole note (two seconds), at `dynamic` (the default dynamic when
/// `None`).
#[derive(Debug, Clone, Default)]
pub(super) struct Notes {
    pub(super) notes: Vec<(u8, u8)>,
    pub(super) dynamic: Option<gscore_model::Dynamic>,
}

/// The reference phrase a tone of `kind` is levelled on: four bars of eighths at forte,
/// as a song plays its strings (the plucks recorded for them included). A guitar plays
/// power chords on the low strings, an open chord struck in quarters and a line of single
/// notes; a bass a line of roots. With `notes`, those single notes instead.
fn phrase(
    kind: gscore_play::StringKind,
    notes: Option<&Notes>,
) -> Result<gscore_model::Song, String> {
    use gscore_model::{
        BeatIndex, BeatPosition, Fret, MeasureIndex, NoteValue, Pitch, Song, StaffIndex,
        StringNumber, TrackIndex, VoiceIndex,
    };
    let error = |e: gscore_model::ModelError| e.to_string();
    let bass = kind == gscore_play::StringKind::Bass;
    // Each bar: its note value and its beats, each beat's notes as (string, fret).
    type Bar = (u16, Vec<Vec<(u8, u8)>>);
    let mut bars: Vec<Bar> = Vec::new();
    let custom = notes;
    if let Some(notes) = notes {
        // Each a whole bar, so it rings out.
        for &note in &notes.notes {
            bars.push((1, vec![vec![note]]));
        }
    } else if bass {
        for root in [(4, 0), (3, 0), (2, 0), (4, 3)] {
            bars.push((8, vec![vec![root]; 8]));
        }
    } else {
        for chord in [vec![(6, 0), (5, 2), (4, 2)], vec![(5, 0), (4, 2), (3, 2)]] {
            bars.push((8, vec![chord; 8]));
        }
        let open_g = vec![(6, 3), (5, 2), (4, 0), (3, 0), (2, 0), (1, 3)];
        bars.push((4, vec![open_g; 4]));
        let line = [
            (3, 2),
            (3, 4),
            (2, 2),
            (2, 3),
            (2, 5),
            (1, 2),
            (1, 3),
            (1, 5),
        ];
        bars.push((8, line.iter().map(|&note| vec![note]).collect()));
    }
    let mut song = Song::new_score().map_err(error)?;
    let at = TrackIndex::new(0);
    let program = match kind {
        gscore_play::StringKind::Nylon => 24,
        gscore_play::StringKind::Steel => 25,
        gscore_play::StringKind::Electric => 27,
        gscore_play::StringKind::Bass => 33,
    };
    let _ = song.set_track_program(at, program).map_err(error)?;
    let _ = song.set_track_volume(at, 127).map_err(error)?;
    if bass {
        let _ = song.set_track_strings(at, 4).map_err(error)?;
        // E1 A1 D2 G2, highest string first.
        for (string, pitch) in (1_u8..).zip([43_u8, 38, 33, 28]) {
            let string = StringNumber::new(string).map_err(error)?;
            let pitch = Pitch::new(pitch).map_err(error)?;
            let _ = song
                .set_track_string_pitch(at, string, pitch)
                .map_err(error)?;
        }
    }
    for (measure, (value, beats)) in bars.iter().enumerate() {
        let measure = MeasureIndex::new(measure);
        if measure.get() > 0 {
            let _ = song.insert_measure(measure).map_err(error)?;
        }
        let position = |beat: usize| BeatPosition {
            track: at,
            staff: StaffIndex::new(0),
            measure,
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        };
        let length = NoteValue::new(*value, 0, None).map_err(error)?;
        for (beat, notes) in beats.iter().enumerate() {
            let _ = song.insert_beat(position(beat), length).map_err(error)?;
            for &(string, fret) in notes {
                let string = StringNumber::new(string).map_err(error)?;
                let fret = Fret::new(fret).map_err(error)?;
                let _ = song.set_note(position(beat), string, fret).map_err(error)?;
            }
            if let Some(dynamic) = custom.and_then(|custom| custom.dynamic) {
                let _ = song.set_dynamic(position(beat), dynamic).map_err(error)?;
            }
        }
        // The rests the new bar came with now follow the phrase's beats.
        while song.delete_beat(position(beats.len())).is_ok() {}
    }
    Ok(song)
}

/// Renders `tone` playing the reference phrase of its kind through the engine (its
/// strings, the recorded plucks, the modelled strings' input trim and its chain at its
/// current output level): the WAV file, and the impulse responses left out.
pub(super) fn render_phrase(
    tone: &Tone,
    notes: Option<&Notes>,
    bank: &gscore_audio::SoundBank,
    impulses: &mut HashMap<PathBuf, Option<Arc<ImpulseResponse>>>,
) -> Result<(Vec<u8>, Vec<String>), String> {
    let song = phrase(tone.kind, notes)?;
    let sequence = gscore_play::Sequence::new(&song, None)
        .map_err(|e| e.to_string())?
        .with_modelled_guitars();
    let (spec, settings, skipped) = chain_spec(&tone.chain, impulses);
    let knobs = gscore_audio::ChainKnobs {
        settings,
        output_db: tone.chain.output_db,
    };
    let models: Vec<_> = crate::playback::STRING_KINDS
        .iter()
        .map(|&kind| (kind, gscore_audio::default_string_model(kind)))
        .collect();
    let mut wav = Vec::new();
    gscore_audio::write_wav_with(
        &mut wav,
        &sequence,
        bank,
        RATE,
        &gscore_audio::RenderChoices {
            models: &models,
            track_models: &[(0, tone.sound.model())],
            chains: &[(0, spec, knobs)],
            trims: &[(0, crate::chain_settings::MODELLED_TRIM_DB)],
            ..gscore_audio::RenderChoices::plain(&gscore_audio::BusChoices::default())
        },
    )
    .map_err(|e| e.to_string())?;
    Ok((wav, skipped))
}

/// Renders `tone` playing the reference phrase of its kind (see [`render_phrase`]) and
/// measures it.
pub(super) fn measure_phrase(
    tone: &Tone,
    bank: &gscore_audio::SoundBank,
    impulses: &mut HashMap<PathBuf, Option<Arc<ImpulseResponse>>>,
) -> Result<PhraseMeasurement, String> {
    let (wav, skipped) = render_phrase(tone, None, bank, impulses)?;
    let (left, right) = super::mix::decode_wav(&wav);
    let peak = left
        .iter()
        .chain(&right)
        .fold(0.0_f32, |peak, s| peak.max(s.abs()));
    let lufs = gscore_audio::integrated_loudness(&left, &right, RATE).unwrap_or(SILENT_DB);
    Ok(PhraseMeasurement {
        lufs,
        peak_db: 20.0 * peak.max(1e-9).log10(),
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reference_phrases_are_four_whole_bars() {
        use gscore_play::StringKind;
        for kind in [
            StringKind::Nylon,
            StringKind::Steel,
            StringKind::Electric,
            StringKind::Bass,
        ] {
            let song = phrase(kind, None).expect("the phrase builds");
            assert_eq!(song.measure_count(), 4, "{kind:?}");
            assert!(song.issues().is_empty(), "{kind:?}: {:?}", song.issues());
            let track = song
                .track(gscore_model::TrackIndex::new(0))
                .expect("the phrase's track");
            let strings = if kind == StringKind::Bass { 4 } else { 6 };
            assert_eq!(track.string_count(), strings, "{kind:?}");
        }
    }
}
