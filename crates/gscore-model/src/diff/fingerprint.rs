//! Content fingerprints for bars and measures, used to align bars and match tracks.

use std::fmt;

use crate::compare::beat_content;
use crate::position::{MeasureIndex, TrackIndex};
use crate::views::{BeatKind, BeatView, VoiceView};
use crate::{Song, TempoChange};

/// A small deterministic FNV-1a 64-bit hasher.
struct Fingerprint {
    hash: u64,
}

impl Fingerprint {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    fn new() -> Self {
        Fingerprint { hash: Self::OFFSET }
    }

    fn byte(&mut self, byte: u8) {
        self.hash ^= u64::from(byte);
        self.hash = self.hash.wrapping_mul(Self::PRIME);
    }

    fn bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.byte(byte);
        }
    }

    fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    fn usize(&mut self, value: usize) {
        self.u64(u64::try_from(value).unwrap_or(u64::MAX));
    }

    fn u16(&mut self, value: u16) {
        self.bytes(&value.to_le_bytes());
    }

    fn u8(&mut self, value: u8) {
        self.byte(value);
    }

    fn i32(&mut self, value: i32) {
        self.bytes(&value.to_le_bytes());
    }

    fn bool(&mut self, value: bool) {
        self.byte(u8::from(value));
    }

    fn string(&mut self, text: &str) {
        self.usize(text.len());
        self.bytes(text.as_bytes());
    }

    fn debug<T: fmt::Debug>(&mut self, value: &T) {
        self.string(&format!("{value:?}"));
    }

    fn finish(self) -> u64 {
        self.hash
    }
}

/// Hashes a bar's song-wide header fields.
fn hash_header(hasher: &mut Fingerprint, song: &Song, measure: usize) {
    let Some(header) = song.inner().measure_headers.get(measure) else {
        hasher.u8(0);
        return;
    };
    hasher.u8(1);
    hasher.i32(i32::from(header.time_signature.numerator));
    hasher.u16(header.time_signature.denominator.value);
    // Measure 1's tempo is the song's initial tempo, compared as a song-wide field; a
    // redundant header value there is not a bar change (as in `compare.rs`).
    hasher.i32(if measure == 0 { 0 } else { header.tempo });
    match &header.marker {
        Some(marker) => {
            hasher.u8(1);
            hasher.string(&marker.title);
            hasher.i32(marker.color);
            hasher.debug(&marker.letter);
        }
        None => hasher.u8(0),
    }
    hasher.bool(header.repeat_open);
    hasher.i32(i32::from(header.repeat_close));
    hasher.u8(header.repeat_alternative);
    hasher.debug(&header.triplet_feel);
    hasher.debug(&header.directions);
    hasher.i32(i32::from(header.key_signature.key));
    hasher.bool(header.key_signature.is_minor);
    hasher.bool(header.double_bar);
    hasher.debug(&header.fermatas);
    hasher.bool(header.free_time);
    hasher.string(if measure == 0 { "" } else { &header.tempo_name });
    hasher.bool(measure > 0 && header.hide_tempo);
    let mark = header.tempo_mark.saying(header.tempo);
    hasher.debug(&mark.filter(|_| measure > 0));
    hasher.bool(header.gradual_tempo);
    hasher.debug(&header.end_tempos);
}

/// The fingerprint of one bar: its header and every matched track's measure content, in
/// the matched order.
pub(crate) fn bar_fingerprints(song: &Song, tracks: &[usize]) -> Vec<u64> {
    let count = song.measure_count();
    let mut out = Vec::with_capacity(count);
    // Where a tempo change within a bar is stored (a beat of some track, or the bar) can
    // differ between two files that say the same.
    let mut tempos: Vec<Vec<TempoChange>> = vec![Vec::new(); count];
    for change in song.tempo_changes() {
        if change.place > 0
            && let Some(bar) = tempos.get_mut(change.measure.get())
        {
            // The bar's number is no part of what is in it.
            let measure = MeasureIndex::new(0);
            bar.push(TempoChange { measure, ..change });
        }
    }
    for (index, tempos) in tempos.iter().enumerate() {
        out.push(bar_fingerprint(song, index, tracks, tempos));
    }
    out
}

/// The fingerprint of one bar's notes alone, in the matched order: what stays when a bar
/// inserted before the first one takes its tempo and signatures.
pub(crate) fn music_fingerprints(song: &Song, tracks: &[usize]) -> Vec<u64> {
    (0..song.measure_count())
        .map(|measure| {
            let mut hasher = Fingerprint::new();
            for &track in tracks {
                hasher.u64(track_measure_content_hash(song, track, measure));
            }
            hasher.finish()
        })
        .collect()
}

/// One bar's fingerprint.
fn bar_fingerprint(song: &Song, measure: usize, tracks: &[usize], tempos: &[TempoChange]) -> u64 {
    let mut hasher = Fingerprint::new();
    hash_header(&mut hasher, song, measure);
    hasher.debug(&tempos);
    hasher.usize(tracks.len());
    for &track in tracks {
        hasher.u64(track_measure_content_hash(song, track, measure));
    }
    hasher.finish()
}

/// The content hash of one measure of one track (all staves, voices, beats and notes).
pub(crate) fn track_measure_content_hash(song: &Song, track: usize, measure: usize) -> u64 {
    let mut hasher = Fingerprint::new();
    let Some(view) = song.track(TrackIndex::new(track)) else {
        hasher.u8(0);
        return hasher.finish();
    };
    let index = MeasureIndex::new(measure);
    for staff in view.all_staves() {
        let Some(bar) = staff.measure(index) else {
            hasher.u8(0);
            continue;
        };
        hasher.u8(1);
        hasher.debug(&bar.simile_mark());
        hasher.debug(&crate::compare::shown_clef(&view, &bar));
        hasher.usize(bar.voices().len());
        for voice in bar.voices() {
            hash_voice(&mut hasher, voice);
        }
    }
    hasher.finish()
}

/// Hashes a voice's non-placeholder beats.
fn hash_voice(hasher: &mut Fingerprint, voice: VoiceView<'_>) {
    let mut count = 0_usize;
    for beat in voice.beats() {
        if beat.kind() == BeatKind::Empty {
            continue;
        }
        count = count.saturating_add(1);
        hash_beat(hasher, &beat);
    }
    hasher.usize(count);
}

/// Hashes one beat's semantic content, its notes and the extra beat fields.
fn hash_beat(hasher: &mut Fingerprint, beat: &BeatView<'_>) {
    let content = beat_content(beat);
    hasher.debug(&content);
    let duration = &beat.inner.duration;
    hasher.u16(duration.value);
    hasher.bool(duration.dotted);
    hasher.bool(duration.double_dotted);
    hasher.u8(duration.tuplet_enters);
    hasher.u8(duration.tuplet_times);
    hasher.debug(&beat.chord_diagram());
    hasher.debug(&beat.octave());
    hasher.debug(&beat.inner.effect.chord);
    let mix = beat.inner.effect.mix_table_change.clone().map(|mut mix| {
        mix.tempo = None;
        mix.tempo_name.clear();
        mix.tempo_mark = gscore_gp::TempoMark::default();
        mix.hide_tempo = false;
        mix.gradual_tempo = false;
        mix
    });
    hasher.debug(&mix.filter(|mix| *mix != gscore_gp::MixTableChange::default()));
}
