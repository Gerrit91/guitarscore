//! GuitarScore addition: setting and removing one tempo change of a song. The model keeps
//! them in three places (see `tempo_points`): here a change is found wherever it is, and a
//! new one goes where a file's would.

use fraction::ToPrimitive;

use crate::io::gpif_import::tempo::{
    MidTempo, bar_length, beat_starts, mid_bar_tempos, place_mid_bar_tempos,
};
use crate::io::mix_points::{bars, drop_empty};
use crate::model::{MeasureHeader, MixTableChange, Song, TempoMark};

/// Changes closer together than this (a share of the bar) are the same one: an edit names
/// its place in thousandths, a file has a third of a bar exactly.
const SAME_PLACE: f64 = 6e-4;
/// From here on a place is the next bar's start.
const BAR_END: f64 = 0.9985;

/// A tempo change at its place in a bar.
#[derive(Debug, Clone, PartialEq)]
pub struct TempoPlace {
    pub bar: usize,
    /// The share of the bar before it (1 only at the song's end).
    pub position: f64,
    /// Quarter notes per minute.
    pub tempo: i32,
    /// The tempo moves gradually from this one to the next.
    pub gradual: bool,
    /// Played and not shown.
    pub hidden: bool,
    /// What is written there, such as "rit.".
    pub name: String,
    /// The note it counts, if not in whole quarters.
    pub mark: TempoMark,
}

/// What an edit of a tempo change replaced ([`Song::edit_tempo_point`]).
#[derive(Debug, Clone)]
pub struct TempoEdit {
    tempo: i16,
    /// The song's own tempo: hidden, and its label.
    hidden: bool,
    names: (Option<String>, String),
    headers: Vec<(usize, MeasureHeader)>,
    /// `(track, bar, voice, beat)` and the mix table it had.
    tables: Vec<([usize; 4], Option<MixTableChange>)>,
}

impl TempoEdit {
    /// Puts the song's tempo, the bars and the beats back.
    pub fn restore(&self, song: &mut Song) {
        song.tempo = self.tempo;
        song.hide_tempo = self.hidden;
        (song.gpif_tempo_text, song.tempo_name) = self.names.clone();
        for (bar, before) in &self.headers {
            if let Some(header) = song.measure_headers.get_mut(*bar) {
                header.clone_from(before);
            }
        }
        for ([track, bar, voice, beat], before) in &self.tables {
            let measure = song.tracks.get_mut(*track);
            let measure = measure.and_then(|track| track.measures.get_mut(*bar));
            let voice = measure.and_then(|measure| measure.voices.get_mut(*voice));
            if let Some(beat) = voice.and_then(|voice| voice.beats.get_mut(*beat)) {
                beat.effect.mix_table_change.clone_from(before);
            }
        }
    }

    /// About how many bytes it keeps in memory.
    pub fn size(&self) -> usize {
        let headers = self.headers.len();
        let headers = headers.saturating_mul(size_of::<MeasureHeader>());
        let tables = self.tables.len();
        headers.saturating_add(tables.saturating_mul(size_of::<Option<MixTableChange>>()))
    }
}

impl Song {
    /// Every tempo change with its bar, in order ([`Song::tempo_points`]).
    pub fn tempo_places(&self) -> Vec<TempoPlace> {
        let bars = self.tracks.first().map(bars).unwrap_or_default();
        let place = |point: crate::io::TempoPoint| {
            let after = bars.partition_point(|&(start, _)| start <= point.tick);
            let bar = after.checked_sub(1)?;
            let &(start, length) = bars.get(bar)?;
            let within = point.tick.saturating_sub(start) as f64;
            Some(TempoPlace {
                bar,
                position: (within / length.max(1) as f64).clamp(0.0, 1.0),
                tempo: point.tempo,
                gradual: point.gradual,
                hidden: point.hidden,
                name: point.name,
                mark: point.mark,
            })
        };
        self.tempo_points().into_iter().filter_map(place).collect()
    }

    /// Makes the tempo at `position` (a share) of `bar` the one in `to` (the tempo, and
    /// whether it moves gradually from there), or removes the change there. The song's
    /// start always has a tempo: without `to` it only stops being gradual.
    ///
    /// Returns what was there, to undo it; `None` when the bar does not exist.
    pub fn edit_tempo_point(
        &mut self,
        bar: usize,
        position: f64,
        to: Option<(i16, bool)>,
    ) -> Option<TempoEdit> {
        self.measure_headers.get(bar)?;
        let (bar, position) = self.tempo_spot(bar, position);
        let before = self.tempo_state(bar);
        if position < SAME_PLACE {
            self.edit_bar_tempo(bar, to);
        } else if position >= BAR_END {
            let header = self.measure_headers.get_mut(bar)?;
            header.end_tempos = to.map(|(tempo, _)| (1.0, tempo)).into_iter().collect();
        } else {
            self.edit_mid_tempo(bar, position, to);
        }
        Some(before)
    }

    /// The bar and the share of it that `position` of `bar` means: the end of a bar is the
    /// next one's start.
    fn tempo_spot(&self, bar: usize, position: f64) -> (usize, f64) {
        let next = bar.saturating_add(1);
        if position >= BAR_END && next < self.measure_headers.len() {
            (next, 0.0)
        } else {
            (bar, position.clamp(0.0, 1.0))
        }
    }

    /// Whether a tempo starts at `position` (a share) of `bar` that can have a label: the
    /// song's own, or a change.
    pub fn has_tempo_at(&self, bar: usize, position: f64) -> bool {
        let (bar, position) = self.tempo_spot(bar, position);
        let Some(header) = self.measure_headers.get(bar) else {
            return false;
        };
        if position < SAME_PLACE {
            return bar == 0 || header.tempo > 0;
        }
        let is_here = |other: f64| (other - position).abs() < SAME_PLACE;
        let mut kept = header.mid_tempos.iter();
        let mut on_beats = mid_bar_tempos(self).into_iter();
        kept.any(|&(at, ..)| is_here(f64::from(at)))
            || on_beats.any(|change| change.bar == bar && is_here(change.position))
    }

    /// Says what is written at the tempo change at `position` (a share) of `bar`: its label
    /// (none when empty), and whether it is hidden. Returns what was there, to undo it;
    /// `None` when no tempo change is there.
    pub fn edit_tempo_sign(
        &mut self,
        bar: usize,
        position: f64,
        name: &str,
        hidden: bool,
    ) -> Option<TempoEdit> {
        if !self.has_tempo_at(bar, position) {
            return None;
        }
        let (bar, position) = self.tempo_spot(bar, position);
        let before = self.tempo_state(bar);
        if position < SAME_PLACE {
            if bar == 0 {
                self.hide_tempo = hidden;
                self.tempo_name = name.to_owned();
                self.gpif_tempo_text = Some(name.to_owned()).filter(|name| !name.is_empty());
                return Some(before);
            }
            let header = self.measure_headers.get_mut(bar)?;
            header.hide_tempo = hidden;
            header.tempo_name = name.to_owned();
            return Some(before);
        }
        let is_here = |other: f64| (other - position).abs() < SAME_PLACE;
        let header = self.measure_headers.get_mut(bar)?;
        let length = f64::from(bar_length(header));
        let kept = header.mid_tempos.iter().map(|&(at, ..)| at);
        let kept: Vec<f32> = kept.filter(|&at| is_here(f64::from(at))).collect();
        for at in kept {
            let (mark, ..) = header.mid_sign(at);
            header.set_mid_sign(at, (mark, hidden, name.to_owned()));
        }
        for track in &mut self.tracks {
            let measure = track.measures.get_mut(bar);
            for voice in measure.into_iter().flat_map(|measure| &mut measure.voices) {
                let starts = beat_starts(voice);
                for (beat, start) in voice.beats.iter_mut().zip(starts) {
                    let at = start.map(|start| f64::from(start) / length);
                    let table = beat.effect.mix_table_change.as_mut();
                    if let Some(table) = table.filter(|table| table.tempo.is_some())
                        && at.is_some_and(is_here)
                    {
                        table.hide_tempo = hidden;
                        table.tempo_name = name.to_owned();
                    }
                }
            }
        }
        Some(before)
    }

    /// What an edit in `bar` can change.
    fn tempo_state(&self, bar: usize) -> TempoEdit {
        let bars = bar.checked_sub(1).into_iter().chain([bar]);
        let headers = bars.filter_map(|bar| Some((bar, self.measure_headers.get(bar)?.clone())));
        let mut tables = Vec::new();
        for (track, measures) in self.tracks.iter().enumerate() {
            let measure = measures.measures.get(bar);
            let voices = measure.into_iter().flat_map(|measure| &measure.voices);
            for (voice, beats) in voices.enumerate() {
                for (beat, found) in beats.beats.iter().enumerate() {
                    let table = found.effect.mix_table_change.clone();
                    tables.push(([track, bar, voice, beat], table));
                }
            }
        }
        TempoEdit {
            tempo: self.tempo,
            hidden: self.hide_tempo,
            names: (self.gpif_tempo_text.clone(), self.tempo_name.clone()),
            headers: headers.collect(),
            tables,
        }
    }

    fn edit_bar_tempo(&mut self, bar: usize, to: Option<(i16, bool)>) {
        // A change at the very end of the bar before is at the same instant.
        if let Some(before) = bar
            .checked_sub(1)
            .and_then(|before| self.measure_headers.get_mut(before))
        {
            before.end_tempos.clear();
        }
        let Some(header) = self.measure_headers.get_mut(bar) else {
            return;
        };
        header.gradual_tempo = to.is_some_and(|(_, gradual)| gradual);
        match to {
            Some((tempo, _)) => {
                header.tempo = i32::from(tempo);
                if bar == 0 {
                    self.tempo = tempo;
                }
            }
            None if bar > 0 => {
                header.tempo = 0;
                header.tempo_mark = TempoMark::default();
                header.tempo_name.clear();
                header.hide_tempo = false;
            }
            None => {}
        }
    }

    fn edit_mid_tempo(&mut self, bar: usize, position: f64, to: Option<(i16, bool)>) {
        let is_here = |other: f64| (other - position).abs() < SAME_PLACE;
        // One on a beat keeps its name and whether it is shown.
        let known = mid_bar_tempos(self)
            .into_iter()
            .find(|change| change.bar == bar && is_here(change.position));
        let Some(header) = self.measure_headers.get_mut(bar) else {
            return;
        };
        // So does one between two beats.
        let mut signs = header.mid_tempo_signs.iter();
        let sign = signs.find(|sign| is_here(f64::from(sign.0))).cloned();
        let sign = sign.map(|(_, mark, hidden, name)| (mark, hidden, name));
        let length = f64::from(bar_length(header));
        let kept = header.mid_tempos.iter();
        let kept = kept.map(|&(at, ..)| f64::from(at)).find(|&at| is_here(at));
        header
            .mid_tempos
            .retain(|&(at, ..)| !is_here(f64::from(at)));
        header.drop_mid_signs();
        for track in &mut self.tracks {
            let measure = track.measures.get_mut(bar);
            for voice in measure.into_iter().flat_map(|measure| &mut measure.voices) {
                let starts = beat_starts(voice);
                for (beat, start) in voice.beats.iter_mut().zip(starts) {
                    let at = start.map(|start| f64::from(start) / length);
                    let Some(table) = beat.effect.mix_table_change.as_mut() else {
                        continue;
                    };
                    if table.tempo.is_none() || !at.is_some_and(is_here) {
                        continue;
                    }
                    table.tempo = None;
                    table.tempo_mark = TempoMark::default();
                    table.tempo_name.clear();
                    table.gradual_tempo = false;
                    table.hide_tempo = false;
                    drop_empty(beat);
                }
            }
        }
        let Some((tempo, gradual)) = to else {
            return;
        };
        // One replaced keeps its exact place.
        let exact = known.as_ref().map(|known| known.position).or(kept);
        let position = exact.unwrap_or_else(|| self.beat_place(bar, position, length));
        let known = known.map(|known| (known.mark, known.hidden, known.name));
        let (mark, hidden, name) = known.or(sign).unwrap_or_default();
        if let Some(header) = self.measure_headers.get_mut(bar) {
            let at = position.to_f32().unwrap_or(0.0);
            header.push_mid_tempo((at, tempo, gradual), (mark, hidden, name.clone()));
            header.mid_tempos.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        let change = MidTempo {
            bar,
            position,
            tempo: u16::try_from(tempo).unwrap_or(1),
            mark,
            gradual,
            hidden,
            name,
        };
        place_mid_bar_tempos(self, &[change]);
    }

    /// The exact place of a beat that starts at about `position` of `bar`, else `position`.
    fn beat_place(&self, bar: usize, position: f64, length: f64) -> f64 {
        let measures = self
            .tracks
            .iter()
            .filter_map(|track| track.measures.get(bar));
        let voices = measures.filter_map(|measure| measure.voices.first());
        voices
            .flat_map(beat_starts)
            .flatten()
            .map(|start| f64::from(start) / length)
            .find(|at| (at - position).abs() < SAME_PLACE)
            .unwrap_or(position)
    }
}
