//! Tempo changes inside a bar. GP7 writes every tempo change as a `Tempo` automation at a
//! position in its bar (a fraction from 0); the legacy model keeps a bar's tempo on its
//! header and a change later in the bar on the beat that starts there (a mix table change,
//! as GP3-5 store every tempo change). GuitarScore addition: such changes were folded into
//! the bar's tempo, so a written ritardando lost all but its last step.

use crate::io::Song;
use crate::model::{
    Beat, BeatStatus, MeasureHeader, MixTableChange, MixTableItem, TempoMark, Voice,
};

/// How close (a fraction of the bar) a beat must start to a change's position to take it.
const SLACK: f64 = 1e-3;

/// Where each beat of `voice` starts, in ticks from the start of its bar; `None` for a beat
/// that takes no time (a grace beat or a placeholder).
pub(crate) fn beat_starts(voice: &Voice) -> Vec<Option<u32>> {
    let mut at: u32 = 0;
    voice
        .beats
        .iter()
        .map(|beat| {
            if beat.grace || beat.status == BeatStatus::Empty {
                return None;
            }
            let start = at;
            at = at.saturating_add(beat.duration.time().unwrap_or(0));
            Some(start)
        })
        .collect()
}

/// A bar's length in ticks, from its time signature.
pub(crate) fn bar_length(header: &MeasureHeader) -> u32 {
    let signature = &header.time_signature;
    let beat = signature.denominator.time().unwrap_or(0);
    u32::try_from(signature.numerator)
        .unwrap_or(0)
        .saturating_mul(beat)
}

/// A tempo change inside a bar.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MidTempo {
    pub(crate) bar: usize,
    /// A fraction of the bar, from 0.
    pub(crate) position: f64,
    pub(crate) tempo: u16,
    pub(crate) mark: TempoMark,
    pub(crate) gradual: bool,
    pub(crate) hidden: bool,
    pub(crate) name: String,
}

/// The tempo a beat's mix table changes to, if it changes it.
pub(crate) fn beat_tempo(beat: &Beat) -> Option<u16> {
    beat.effect
        .mix_table_change
        .as_ref()
        .and_then(|mix| mix.tempo.as_ref())
        .map(|tempo| tempo.value)
        .filter(|&tempo| tempo > 0)
}

/// Puts each change on the first beat that starts there: in the
/// first voice of the first track that has one (an empty voice has none). A change no beat
/// starts at is left out.
pub(crate) fn place_mid_bar_tempos(song: &mut Song, changes: &[MidTempo]) {
    for (index, change) in changes.iter().enumerate() {
        // The end of a gradual change where the next one starts: a beat holds one, so it
        // stays in the bar's `mid_tempos`.
        // A file need not write the two one after the other.
        let mut later = changes.iter().skip(index.saturating_add(1));
        if later
            .any(|next| next.bar == change.bar && (next.position - change.position).abs() < SLACK)
        {
            continue;
        }
        let &MidTempo {
            bar,
            position,
            tempo,
            ..
        } = change;
        // At the very end of a bar (Guitar Pro writes 1.0): the next bar's tempo, unless it
        // has its own.
        if position >= 1.0 - SLACK {
            if let Some(next) = song.measure_headers.get_mut(bar.saturating_add(1))
                && next.tempo <= 0
            {
                next.tempo = i32::from(tempo);
                next.tempo_mark = change.mark;
                next.gradual_tempo = change.gradual;
                next.hide_tempo = change.hidden;
                next.tempo_name.clone_from(&change.name);
                forget_kept(song, bar, position, tempo);
            }
            continue;
        }
        let Some(header) = song.measure_headers.get(bar) else {
            continue;
        };
        let length = f64::from(bar_length(header));
        let target = position * length;
        let beat = song.tracks.iter_mut().find_map(|track| {
            let voice = track.measures.get_mut(bar)?.voices.first_mut()?;
            let starts = beat_starts(voice);
            let index = starts.iter().position(|start| {
                start.is_some_and(|start| (f64::from(start) - target).abs() < SLACK * length)
            })?;
            voice.beats.get_mut(index)
        });
        if let Some(beat) = beat {
            let mix = beat
                .effect
                .mix_table_change
                .get_or_insert_with(MixTableChange::default);
            mix.tempo = Some(MixTableItem {
                value: tempo,
                ..MixTableItem::default()
            });
            mix.tempo_mark = change.mark;
            mix.gradual_tempo = change.gradual;
            mix.hide_tempo = change.hidden;
            mix.tempo_name.clone_from(&change.name);
            forget_kept(song, bar, position, tempo);
        }
    }
}

/// A tempo change placed on a beat (or on the next bar) is the song's from now on: the
/// copy kept with its exact position in the bar's `mid_tempos` goes, or an edit of the
/// beat's tempo would be saved with the old one beside it (and the old one would win).
/// What stays there is only what no beat could take.
fn forget_kept(song: &mut Song, bar: usize, position: f64, tempo: u16) {
    if let Some(header) = song.measure_headers.get_mut(bar) {
        header.mid_tempos.retain(|&(kept, own, _)| {
            (f64::from(kept) - position).abs() >= SLACK || i32::from(own) != i32::from(tempo)
        });
        header.drop_mid_signs();
    }
}

/// The tempo changes on beats after the start of their bar: from every track and voice, one per bar and position.
pub(crate) fn mid_bar_tempos(song: &Song) -> Vec<MidTempo> {
    let mut changes: Vec<MidTempo> = Vec::new();
    for track in &song.tracks {
        for (bar, measure) in track.measures.iter().enumerate() {
            let Some(header) = song.measure_headers.get(bar) else {
                continue;
            };
            let length = f64::from(bar_length(header));
            if length <= 0.0 {
                continue;
            }
            for voice in &measure.voices {
                for (beat, start) in voice.beats.iter().zip(beat_starts(voice)) {
                    let (Some(tempo), Some(start)) = (beat_tempo(beat), start) else {
                        continue;
                    };
                    if start == 0 {
                        continue;
                    }
                    let position = f64::from(start) / length;
                    // GPIF positions are a fraction of the bar in `[0, 1)`; a beat past
                    // the end of an overfull bar would otherwise be written out of range
                    // and read back as the next bar's tempo.
                    if !(0.0..1.0).contains(&position) {
                        continue;
                    }
                    let known = changes
                        .iter()
                        .any(|other| other.bar == bar && (other.position - position).abs() < SLACK);
                    if !known {
                        let table = beat.effect.mix_table_change.as_ref();
                        changes.push(MidTempo {
                            bar,
                            position,
                            tempo,
                            mark: table.map_or_else(TempoMark::default, |t| t.tempo_mark),
                            gradual: table.is_some_and(|table| table.gradual_tempo),
                            hidden: table.is_some_and(|table| table.hide_tempo),
                            name: table.map_or_else(String::new, |t| t.tempo_name.clone()),
                        });
                    }
                }
            }
        }
    }
    changes.sort_by(|a, b| a.bar.cmp(&b.bar).then(a.position.total_cmp(&b.position)));
    changes
}
