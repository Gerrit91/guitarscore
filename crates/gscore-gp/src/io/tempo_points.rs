//! GuitarScore addition: the tempo changes within a song. GP3-5 keep one in the mix table of
//! a beat of any track (a new tempo, reached at once or over some beats), Guitar Pro 6 and
//! later on the master track. The model has one at a bar's start on the bar's header, one
//! where a beat starts in that beat's mix table (of the first track that has such a beat)
//! and any other in the header's `mid_tempos`; a gradual one moves to the next. Here the
//! changes of a GP3-5 file are put there, and back when one is written.

use fraction::ToPrimitive;

use crate::io::beat_places::{placed_beats, placed_beats_mut};
use crate::io::gpif_import::tempo::{MidTempo, beat_tempo, mid_bar_tempos, place_mid_bar_tempos};
use crate::io::mix_points::{
    Change, Place, bars, drop_empty, places_of, table_changes, tables, value_at,
};
use crate::model::{MeasureHeader, MixTableChange, MixTableItem, Song, TempoMark, Track};

/// A tempo change at its place in the written song.
#[derive(Debug, Clone, PartialEq)]
pub struct TempoPoint {
    /// Ticks from the song's start, 960 to a quarter note.
    pub tick: i64,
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

impl From<&TempoPoint> for Place {
    fn from(point: &TempoPoint) -> Place {
        Place {
            tick: point.tick,
            value: point.tempo as f32,
            gradual: point.gradual,
        }
    }
}

/// What taking a track out of a song changed on the other tracks and the bars, where its
/// tempo changes went ([`Song::take_track`]).
#[derive(Debug, Clone, Default)]
pub struct MovedTempos {
    /// The bars' headers as they were.
    headers: Vec<(usize, MeasureHeader)>,
    /// The mix tables as they were: `(track, bar, beat of the first voice, table)`.
    tables: Vec<(usize, usize, usize, Option<MixTableChange>)>,
}

impl MovedTempos {
    /// Puts the bars and beats of `song` back; the track is not in it again yet.
    pub fn restore(&self, song: &mut Song) {
        for (bar, before) in &self.headers {
            if let Some(header) = song.measure_headers.get_mut(*bar) {
                header.clone_from(before);
            }
        }
        for (track, bar, beat, before) in &self.tables {
            let measure = song.tracks.get_mut(*track);
            let measure = measure.and_then(|track| track.measures.get_mut(*bar));
            let voice = measure.and_then(|measure| measure.voices.first_mut());
            if let Some(beat) = voice.and_then(|voice| voice.beats.get_mut(*beat)) {
                beat.effect.mix_table_change.clone_from(before);
            }
        }
    }

    /// About how many bytes these keep in memory.
    pub fn size(&self) -> usize {
        let headers = self
            .headers
            .len()
            .saturating_mul(size_of::<MeasureHeader>());
        let tables = self
            .tables
            .len()
            .saturating_mul(size_of::<MixTableChange>());
        headers.saturating_add(tables)
    }
}

/// The mix tables on the first voice's beats in `bars`, by track, bar and beat.
fn first_voice_tables(
    song: &Song,
    bars: &[usize],
) -> Vec<(usize, usize, usize, Option<MixTableChange>)> {
    let mut found = Vec::new();
    for (index, track) in song.tracks.iter().enumerate() {
        for &bar in bars {
            let voice = track.measures.get(bar).and_then(|m| m.voices.first());
            let beats = voice.into_iter().flat_map(|voice| &voice.beats);
            for (at, beat) in beats.enumerate() {
                found.push((index, bar, at, beat.effect.mix_table_change.clone()));
            }
        }
    }
    found
}

fn tempo_of(value: f32) -> i32 {
    value.round().to_i32().unwrap_or(0).max(1)
}

impl Song {
    /// The tempo the song starts with: its first bar's own, which a moved bar brings along,
    /// or the song's.
    pub fn start_tempo(&self) -> i16 {
        self.measure_headers
            .first()
            .and_then(|header| i16::try_from(header.tempo).ok())
            .filter(|&tempo| tempo > 0)
            .unwrap_or(self.tempo)
    }

    /// Every tempo change of the song once, in order. The song's own tempo is one of them only
    /// when it is written on the first bar.
    pub fn tempo_points(&self) -> Vec<TempoPoint> {
        let Some(bars) = self.tracks.first().map(bars) else {
            return Vec::new();
        };
        let mut points = Vec::new();
        let at = |bar: usize, position: f64| {
            let &(start, length) = bars.get(bar)?;
            let offset = (position.clamp(0.0, 1.0) * length as f64).round();
            Some(start.saturating_add(offset.to_i64()?))
        };
        for (bar, header) in self.measure_headers.iter().enumerate() {
            let own = (header.tempo > 0).then_some(header.tempo);
            let first = (bar == 0 && header.gradual_tempo).then_some(i32::from(self.tempo));
            if let (Some(tempo), Some(tick)) = (own.or(first), at(bar, 0.0)) {
                let song = self.gpif_tempo_text.as_ref().filter(|_| bar == 0);
                points.push(TempoPoint {
                    tick,
                    tempo,
                    gradual: header.gradual_tempo,
                    hidden: header.hide_tempo || (bar == 0 && self.hide_tempo),
                    name: song.unwrap_or(&header.tempo_name).clone(),
                    mark: header.tempo_mark,
                });
            }
            let ends = header
                .end_tempos
                .iter()
                .map(|&(at, tempo)| (at, tempo, false));
            for (position, tempo, gradual) in header.mid_tempos.iter().copied().chain(ends) {
                if let Some(tick) = at(bar, f64::from(position)) {
                    let (mark, hidden, name) = header.mid_sign(position);
                    points.push(TempoPoint {
                        tick,
                        tempo: i32::from(tempo),
                        gradual,
                        hidden,
                        name: name.to_owned(),
                        mark,
                    });
                }
            }
        }
        for change in mid_bar_tempos(self) {
            if let Some(tick) = at(change.bar, change.position) {
                points.push(TempoPoint {
                    tick,
                    tempo: i32::from(change.tempo),
                    gradual: change.gradual,
                    hidden: change.hidden,
                    name: change.name,
                    mark: change.mark,
                });
            }
        }
        points.sort_by_key(|point| point.tick);
        // Some files write one twice.
        points.dedup();
        points
    }

    /// Takes the track at `index` out of the song. The tempo changes on its beats are the
    /// song's: they go to a beat of another track that starts there, or to the bar.
    pub fn take_track(&mut self, index: usize) -> Option<(Track, MovedTempos)> {
        self.tracks.get(index)?;
        let before = mid_bar_tempos(self);
        let track = self.tracks.remove(index);
        let left = mid_bar_tempos(self);
        let lost: Vec<MidTempo> = before
            .into_iter()
            .filter(|change| {
                let same = |other: &MidTempo| {
                    other.bar == change.bar && other.position.total_cmp(&change.position).is_eq()
                };
                !left.iter().any(same)
            })
            .collect();
        let mut bars: Vec<usize> = lost.iter().map(|change| change.bar).collect();
        bars.dedup();
        let headers = bars.iter();
        let headers =
            headers.filter_map(|&bar| Some((bar, self.measure_headers.get(bar)?.clone())));
        let headers = headers.collect();
        let tables = first_voice_tables(self, &bars);
        for change in &lost {
            if let Some(header) = self.measure_headers.get_mut(change.bar) {
                let tempo = i16::try_from(change.tempo).unwrap_or(i16::MAX);
                let position = change.position.to_f32().unwrap_or(0.0);
                header.push_mid_tempo(
                    (position, tempo, change.gradual),
                    (change.mark, change.hidden, change.name.clone()),
                );
            }
        }
        place_mid_bar_tempos(self, &lost);
        let now = first_voice_tables(self, &bars);
        let changed = tables.into_iter().zip(now).filter(|(old, new)| old != new);
        let tables = changed.map(|(old, _)| old).collect();
        Some((track, MovedTempos { headers, tables }))
    }

    /// The tempo in force at the start of every bar.
    pub fn bar_tempos(&self) -> Vec<i32> {
        let places: Vec<Place> = self.tempo_points().iter().map(Place::from).collect();
        let bars = self.tracks.first().map(bars).unwrap_or_default();
        bars.iter()
            .map(|&(start, _)| tempo_of(value_at(&places, f32::from(self.tempo), start)))
            .collect()
    }

    /// Moves tempo, volume and pan changes and beam flags still on the beats as a GP3-5 file
    /// has them (a link made before 2026-12-25) to where the model keeps them.
    pub fn import_mix_tables(&mut self) {
        self.import_beams();
        let mut tempo = false;
        for (_, beat) in self.tracks.iter_mut().flat_map(tables) {
            let table = beat.effect.mix_table_change.as_ref();
            tempo |= table
                .and_then(|table| table.tempo.as_ref())
                .is_some_and(|tempo| tempo.duration > 0);
        }
        for measure in self.tracks.iter().flat_map(|track| &track.measures) {
            let mut beats = measure.voices.iter().flat_map(placed_beats);
            tempo |= beats.any(|(start, beat)| start == 0 && beat_tempo(beat).is_some());
        }
        if tempo {
            self.import_tempo_points();
        }
        let mut measures = self.tracks.iter().flat_map(|track| &track.measures);
        if measures.all(|measure| measure.mix_points.is_empty()) {
            self.import_mix_points();
        }
    }

    /// Puts the tempo changes in the beats' mix tables (GP3-5) where the model has them.
    pub(crate) fn import_tempo_points(&mut self) {
        let mut found: Vec<(Change, bool, String)> = Vec::new();
        for track in &mut self.tracks {
            for (tick, beat) in tables(track) {
                let Some(table) = &mut beat.effect.mix_table_change else {
                    continue;
                };
                let hidden = std::mem::take(&mut table.hide_tempo);
                let name = std::mem::take(&mut table.tempo_name).trim().to_owned();
                if let Some(item) = table.tempo.take().filter(|item| item.value > 0) {
                    let change = Change::new(tick, f32::from(item.value), item.duration);
                    found.push((change, hidden, name));
                }
                drop_empty(beat);
            }
        }
        found.sort_by_key(|(change, ..)| change.tick);
        let bars = self.tracks.first().map(bars).unwrap_or_default();
        let end = bars
            .last()
            .map_or(0, |&(start, length)| start.saturating_add(length));
        let changes: Vec<&Change> = found.iter().map(|(change, ..)| change).collect();
        let mut inside = Vec::new();
        let places = places_of(&changes, f32::from(self.tempo), end);
        for (index, place) in places.iter().enumerate() {
            let next = places.get(index.saturating_add(1));
            let ends_here = next.is_some_and(|next| next.tick == place.tick);
            // A gradual change that ends where the next one starts, at its tempo: one mark
            // says both.
            if ends_here && next.is_some_and(|next| tempo_of(next.value) == tempo_of(place.value)) {
                continue;
            }
            let written = found
                .iter()
                .rev()
                .find(|(change, ..)| change.tick == place.tick);
            let (hidden, name) = written
                .filter(|_| !ends_here)
                .map_or((false, String::new()), |(_, hidden, name)| {
                    (*hidden, name.clone())
                });
            // Guitar Pro 7 puts the end of a gradual change at its bar's very end when the
            // next bar has a tempo of its own.
            let bar = bars
                .partition_point(|&(start, _)| {
                    start < place.tick || (start == place.tick && !ends_here)
                })
                .saturating_sub(1);
            let (Some(&(start, length)), Some(header)) =
                (bars.get(bar), self.measure_headers.get_mut(bar))
            else {
                continue;
            };
            let tempo = tempo_of(place.value);
            let short = i16::try_from(tempo).unwrap_or(i16::MAX);
            let offset = place.tick.saturating_sub(start);
            if offset == 0 {
                header.gradual_tempo = place.gradual;
                if bar > 0 {
                    header.tempo = tempo;
                    header.hide_tempo = hidden;
                    header.tempo_name = name;
                } else {
                    self.tempo = short;
                    self.hide_tempo |= hidden;
                    if !name.is_empty() {
                        self.tempo_name = name;
                    }
                }
            } else if offset >= length {
                header.end_tempos.push((1.0, short));
            } else {
                let position = offset as f32 / length.max(1) as f32;
                header.push_mid_tempo(
                    (position, short, place.gradual),
                    (TempoMark::default(), hidden, name.clone()),
                );
                inside.push(MidTempo {
                    bar,
                    position: f64::from(position),
                    tempo: short.unsigned_abs(),
                    mark: TempoMark::default(),
                    gradual: place.gradual,
                    hidden,
                    name,
                });
            }
        }
        place_mid_bar_tempos(self, &inside);
        self.gpif_tempo_text = Some(self.tempo_name.clone()).filter(|name| !name.is_empty());
    }

    /// Puts the tempo changes into the beats' mix tables, as GP3-5 have them: each on the
    /// beat of any track nearest its place (the first track may rest there), a gradual one
    /// with the beats it takes. Only the first `voices` voices of a bar are written.
    pub(crate) fn apply_tempo_points_to_tables(&mut self, voices: usize) {
        let mut points = self.tempo_points();
        points.retain(|point| point.tick > 0 || point.gradual);
        for track in &mut self.tracks {
            for (_, beat) in tables(track) {
                if let Some(table) = &mut beat.effect.mix_table_change {
                    table.tempo = None;
                    table.hide_tempo = false;
                    table.gradual_tempo = false;
                    table.tempo_name.clear();
                }
                drop_empty(beat);
            }
        }
        let places: Vec<Place> = points.iter().map(Place::from).collect();
        let bars = self.tracks.first().map(bars).unwrap_or_default();
        let mut changes = Vec::new();
        for (index, value, duration) in table_changes(&places) {
            // A gradual change starts from the tempo in force: another one comes first.
            let before = index.checked_sub(1).and_then(|before| places.get(before));
            let before = before.map_or(f32::from(self.start_tempo()), |place| place.value);
            let own = places.get(index).map_or(before, |place| place.value);
            if duration > 0 && tempo_of(own) != tempo_of(before) {
                changes.push((index, own, 0));
            }
            changes.push((index, value, duration));
        }
        for (index, value, duration) in changes {
            let Some(point) = points.get(index) else {
                continue;
            };
            let bar = bars
                .partition_point(|&(start, _)| start <= point.tick)
                .saturating_sub(1);
            let Some(&(start, length)) = bars.get(bar) else {
                continue;
            };
            let offset = point.tick.saturating_sub(start);
            if offset >= length {
                continue;
            }
            // Of two changes at one place the second goes to another beat there.
            let beat = self
                .tracks
                .iter_mut()
                .filter_map(|track| track.measures.get_mut(bar))
                .flat_map(|measure| measure.voices.iter_mut().take(voices))
                .flat_map(placed_beats_mut)
                .filter(|(_, beat)| !beat.grace)
                .min_by_key(|(start, beat)| (start.abs_diff(offset), beat_tempo(beat).is_some()));
            if let Some((_, beat)) = beat {
                let table = beat.effect.mix_table_change.get_or_insert_default();
                table.tempo = Some(MixTableItem {
                    value: u16::try_from(tempo_of(value)).unwrap_or(u16::MAX),
                    duration,
                    all_tracks: false,
                });
                table.hide_tempo = point.hidden;
                table.tempo_name.clone_from(&point.name);
            }
        }
    }
}
