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

/// The reference phrase a tone of `kind` is levelled on: four bars of eighths at forte,
/// as a song plays its strings (the plucks recorded for them included). A guitar plays
/// power chords on the low strings, an open chord struck in quarters and a line of single
/// notes; a bass a line of roots.
fn phrase(kind: gscore_play::StringKind) -> Result<gscore_model::Song, String> {
    use gscore_model::TrackIndex;
    use gscore_model::testing::{TestNote, song_with_notes};
    let n = TestNote::new;
    let bass = kind == gscore_play::StringKind::Bass;
    let mut beats: Vec<(u16, Vec<TestNote<'static>>)> = Vec::new();
    if bass {
        for (string, fret) in [(4, 0), (3, 0), (2, 0), (4, 3)] {
            for _ in 0..8 {
                beats.push((8, vec![n(string, fret)]));
            }
        }
    } else {
        for chord in [
            vec![n(6, 0), n(5, 2), n(4, 2)],
            vec![n(5, 0), n(4, 2), n(3, 2)],
        ] {
            for _ in 0..8 {
                beats.push((8, chord.clone()));
            }
        }
        for _ in 0..4 {
            beats.push((
                4,
                vec![n(6, 3), n(5, 2), n(4, 0), n(3, 0), n(2, 0), n(1, 3)],
            ));
        }
        for (string, fret) in [
            (3, 2),
            (3, 4),
            (2, 2),
            (2, 3),
            (2, 5),
            (1, 2),
            (1, 3),
            (1, 5),
        ] {
            beats.push((8, vec![n(string, fret)]));
        }
    }
    let borrowed: Vec<(u16, &[TestNote<'_>])> = beats
        .iter()
        .map(|(value, notes)| (*value, notes.as_slice()))
        .collect();
    let mut song = song_with_notes(&borrowed).map_err(|e| e.to_string())?;
    let at = TrackIndex::new(0);
    let program = match kind {
        gscore_play::StringKind::Nylon => 24,
        gscore_play::StringKind::Steel => 25,
        gscore_play::StringKind::Electric => 27,
        gscore_play::StringKind::Bass => 33,
    };
    let _ = song
        .set_track_program(at, program)
        .map_err(|e| e.to_string())?;
    let _ = song.set_track_volume(at, 127).map_err(|e| e.to_string())?;
    if bass {
        let _ = song.set_track_strings(at, 4).map_err(|e| e.to_string())?;
        for (string, pitch) in (1_u8..).zip(gscore_model::testing::BASS_4) {
            let string = gscore_model::StringNumber::new(string).map_err(|e| e.to_string())?;
            let pitch =
                gscore_model::Pitch::new(pitch.unsigned_abs()).map_err(|e| e.to_string())?;
            let _ = song
                .set_track_string_pitch(at, string, pitch)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(song)
}

/// Renders `tone` playing the reference phrase of its kind through the engine (its
/// strings, the recorded plucks, the modelled strings' input trim and its chain at its
/// current output level) and measures it.
pub(super) fn measure_phrase(
    tone: &Tone,
    bank: &gscore_audio::SoundBank,
    impulses: &mut HashMap<PathBuf, Option<Arc<ImpulseResponse>>>,
) -> Result<PhraseMeasurement, String> {
    let song = phrase(tone.kind)?;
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
        &models,
        &[(0, tone.sound.model())],
        &[(0, spec, knobs)],
        &[(0, crate::chain_settings::MODELLED_TRIM_DB)],
        &[],
        &[],
        &gscore_audio::BusChoices::default(),
    )
    .map_err(|e| e.to_string())?;
    let (left, right) = super::mix::decode_wav(&wav);
    let peak = left
        .iter()
        .chain(&right)
        .fold(0.0_f32, |peak, s| peak.max(s.abs()));
    let lufs = super::mix::integrated_loudness(&left, &right, RATE as f32).unwrap_or(SILENT_DB);
    Ok(PhraseMeasurement {
        lufs,
        peak_db: 20.0 * peak.max(1e-9).log10(),
        skipped,
    })
}
