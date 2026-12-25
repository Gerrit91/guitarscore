//! Song-wide and bar-header differences, and the matched-track orchestrator.

use super::{beats, track};
use crate::Song;
use crate::diff::describe;
use crate::diff::{BarAlignment, BarPair, FieldChange, HeaderChange, TrackDiff};
use crate::duration::TimeSignature;
use crate::marks::{Direction, Feel};
use crate::playback::Repeat;
use crate::position::MeasureIndex;
use crate::style::KeySignature;
use crate::views::TrackView;
use crate::{MixPoint, MixTarget};

/// A readable instrument label for a track.
pub(crate) fn instrument_label(track: &TrackView<'_>) -> String {
    track
        .instrument_name()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{:?}", track.instrument_kind()))
}

/// Whether a note line belongs to GuitarScore's own stored state block.
fn is_state_line(line: &str) -> bool {
    let start = line.trim_start();
    start.starts_with("::GS")
        || (start.starts_with("[GuitarScore ") && line.trim_end().ends_with("[/GuitarScore]"))
}

/// The master volume's or pan's changes: `bar 60: 64, gradual; bar 65 at 33%: 39`.
fn master_points_text(song: &Song, target: MixTarget) -> String {
    let point = |(bar, point): (MeasureIndex, MixPoint)| {
        let at = match (point.position * 100.0).round() {
            0.0 => String::new(),
            percent => format!(" at {percent}%"),
        };
        let gradual = if point.gradual { ", gradual" } else { "" };
        format!(
            "bar {}{at}: {}{gradual}",
            bar.get().saturating_add(1),
            point.value
        )
    };
    let points: Vec<String> = song.master_points(target).into_iter().map(point).collect();
    describe::text_or_nothing(&points.join("; "))
}

/// The song's free-text notes without GuitarScore's stored-state lines and trailing blanks.
fn notes_text(song: &Song) -> String {
    let mut lines: Vec<&str> = song.notes().filter(|line| !is_state_line(line)).collect();
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

/// `track`'s lyric lines joined into a comparable text, with line breaks normalized.
pub(crate) fn lyrics_text(song: &Song, track: crate::TrackIndex) -> String {
    song.lyric_lines(track)
        .into_iter()
        .map(|line| {
            let text = if line.text.contains('\r') {
                line.text.replace("\r\n", "\n").replace('\r', "\n")
            } else {
                line.text
            };
            format!("line {}: {text}", line.line.saturating_add(1))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Song-wide information differences.
pub(crate) fn compare_song(before: &Song, after: &Song) -> Vec<FieldChange> {
    let mut out = Vec::new();
    let text_fields: [(&'static str, &str, &str); 9] = [
        ("title", before.title(), after.title()),
        ("subtitle", before.subtitle(), after.subtitle()),
        ("artist", before.artist(), after.artist()),
        ("album", before.album(), after.album()),
        ("lyricist", before.lyricist(), after.lyricist()),
        ("composer", before.composer(), after.composer()),
        ("copyright", before.copyright(), after.copyright()),
        ("tab author", before.tab_author(), after.tab_author()),
        ("instructions", before.instructions(), after.instructions()),
    ];
    for (what, old, new) in text_fields {
        describe::push(
            &mut out,
            what,
            describe::text_or_nothing(old),
            describe::text_or_nothing(new),
        );
    }
    describe::push(
        &mut out,
        "notes",
        describe::text_or_nothing(&notes_text(before)),
        describe::text_or_nothing(&notes_text(after)),
    );
    describe::push(
        &mut out,
        "tempo",
        tempo_text(before, MeasureIndex::new(0), before.tempo()),
        tempo_text(after, MeasureIndex::new(0), after.tempo()),
    );
    let old_mix = before.master_mix();
    let new_mix = after.master_mix();
    if old_mix != new_mix {
        describe::push(
            &mut out,
            "master mix",
            format!("volume {}, pan {}", old_mix.volume, old_mix.pan),
            format!("volume {}, pan {}", new_mix.volume, new_mix.pan),
        );
    }
    for (what, target) in [
        ("master volume changes", MixTarget::Volume),
        ("master pan changes", MixTarget::Pan),
    ] {
        describe::push(
            &mut out,
            what,
            master_points_text(before, target),
            master_points_text(after, target),
        );
    }
    out
}

/// The values of one bar's song-wide header fields, formatted readably.
#[derive(Debug, PartialEq, Eq)]
struct BarHeader {
    section: String,
    tempo: String,
    key: String,
    time: String,
    repeat: String,
    directions: String,
    feel: String,
    fermata: String,
    free_time: String,
    double_bar: String,
}

/// A key signature as "D major" or "B minor".
fn key_text(key: KeySignature) -> String {
    const MAJOR: [&str; 15] = [
        "Cb", "Gb", "Db", "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#",
    ];
    const MINOR: [&str; 15] = [
        "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#", "G#", "D#", "A#",
    ];
    let index = i32::from(key.key).saturating_add(7);
    let table = if key.minor { &MINOR } else { &MAJOR };
    let name = usize::try_from(index)
        .ok()
        .and_then(|index| table.get(index))
        .copied()
        .unwrap_or("unknown");
    format!("{name} {}", if key.minor { "minor" } else { "major" })
}

/// A repeat sign with its closes and alternate endings.
fn repeat_text(repeat: Repeat) -> String {
    let mut parts = Vec::new();
    if repeat.start {
        parts.push("start repeat".to_owned());
    }
    if let Some(count) = repeat.end_repeats {
        parts.push(format!("end repeat, {count} more time(s)"));
    }
    if repeat.endings != 0 {
        let mut endings = Vec::new();
        for bit in 0..8_u8 {
            let mask = 1_u8.checked_shl(u32::from(bit)).unwrap_or(0);
            if repeat.endings & mask != 0 {
                endings.push(bit.saturating_add(1).to_string());
            }
        }
        if !endings.is_empty() {
            parts.push(format!("ending {}", endings.join(", ")));
        }
    }
    if parts.is_empty() {
        "nothing".to_owned()
    } else {
        parts.join(", ")
    }
}

/// Navigation signs joined readably.
fn directions_text(directions: &[Direction]) -> String {
    if directions.is_empty() {
        return "nothing".to_owned();
    }
    directions
        .iter()
        .map(|direction| direction.label())
        .collect::<Vec<_>>()
        .join(", ")
}

impl BarHeader {
    /// Reads a bar's header fields; `None` compares against defaults (inserted/removed bars).
    fn of(song: &Song, measure: Option<usize>) -> Self {
        let Some(index) = measure else {
            return BarHeader {
                section: "nothing".to_owned(),
                tempo: "nothing".to_owned(),
                key: key_text(KeySignature {
                    key: 0,
                    minor: false,
                }),
                time: "4/4".to_owned(),
                repeat: "nothing".to_owned(),
                directions: "nothing".to_owned(),
                feel: Feel::None.label().to_owned(),
                fermata: "nothing".to_owned(),
                free_time: describe::yes_no(false),
                double_bar: describe::yes_no(false),
            };
        };
        let at = MeasureIndex::new(index);
        let section = song.section(at).map_or_else(
            || "nothing".to_owned(),
            |section| describe::text_or_nothing(&section.title),
        );
        let tempo = if index == 0 {
            "nothing".to_owned()
        } else {
            song.tempo_change(at)
                .map_or_else(|| "nothing".to_owned(), |tempo| tempo_text(song, at, tempo))
        };
        let key = song.key_signature(at).map_or_else(
            || {
                key_text(KeySignature {
                    key: 0,
                    minor: false,
                })
            },
            key_text,
        );
        let time = song
            .inner()
            .measure_headers
            .get(index)
            .and_then(|header| TimeSignature::from_gp(&header.time_signature).ok())
            .map_or_else(|| "invalid".to_owned(), |signature| signature.to_string());
        let repeat = song
            .repeat(at)
            .map_or_else(|| "nothing".to_owned(), repeat_text);
        let directions = directions_text(&song.directions(at));
        let feel = song.feel(at).unwrap_or(Feel::None).label().to_owned();
        let fermata = crate::marks::fermatas_text(&song.fermatas(at));
        let free_time = describe::yes_no(song.free_time(at).unwrap_or(false));
        let double_bar = describe::yes_no(song.double_bar(at).unwrap_or(false));
        BarHeader {
            section,
            tempo,
            key,
            time,
            repeat,
            directions,
            feel,
            fermata,
            free_time,
            double_bar,
        }
    }

    /// The fields of `self` that differ from `other`.
    fn differences(&self, other: &BarHeader) -> Vec<FieldChange> {
        let mut out = Vec::new();
        describe::push(
            &mut out,
            "section",
            self.section.clone(),
            other.section.clone(),
        );
        describe::push(
            &mut out,
            "tempo change",
            self.tempo.clone(),
            other.tempo.clone(),
        );
        describe::push(
            &mut out,
            "key signature",
            self.key.clone(),
            other.key.clone(),
        );
        describe::push(
            &mut out,
            "time signature",
            self.time.clone(),
            other.time.clone(),
        );
        describe::push(
            &mut out,
            "repeat",
            self.repeat.clone(),
            other.repeat.clone(),
        );
        describe::push(
            &mut out,
            "directions",
            self.directions.clone(),
            other.directions.clone(),
        );
        describe::push(&mut out, "feel", self.feel.clone(), other.feel.clone());
        describe::push(
            &mut out,
            "fermata",
            self.fermata.clone(),
            other.fermata.clone(),
        );
        describe::push(
            &mut out,
            "free time",
            self.free_time.clone(),
            other.free_time.clone(),
        );
        describe::push(
            &mut out,
            "double bar",
            self.double_bar.clone(),
            other.double_bar.clone(),
        );
        out
    }
}

/// Header differences per aligned bar.
pub(crate) fn compare_headers(
    before: &Song,
    after: &Song,
    bars: &BarAlignment,
) -> Vec<HeaderChange> {
    let mut out = Vec::new();
    for pair in bars.iter() {
        let (old, new) = match *pair {
            BarPair::Same { .. } => continue,
            BarPair::Changed { old, new } => (Some(old), Some(new)),
            BarPair::Inserted { new } => (None, Some(new)),
            BarPair::Removed { old } => (Some(old), None),
        };
        let old_header = BarHeader::of(before, old);
        let new_header = BarHeader::of(after, new);
        let fields = old_header.differences(&new_header);
        if !fields.is_empty() {
            out.push(HeaderChange { old, new, fields });
        }
    }
    out
}
pub(crate) fn matched_track(
    before: &Song,
    after: &Song,
    old: usize,
    new: usize,
    renamed: Option<(String, String)>,
    bars: &BarAlignment,
) -> TrackDiff {
    let fields = track::track_fields(before, after, old, new, &renamed);
    let sound_changes = track::compare_sound_points(before, after, old, new, bars);
    let bars = beats::compare_bars(before, after, old, new, bars);
    TrackDiff::Matched {
        old,
        new,
        renamed,
        fields,
        sound_changes,
        bars,
    }
}

/// The tempo starting at `at`: "120 BPM", or "120 BPM (dotted quarter = 80)".
fn tempo_text(song: &Song, at: MeasureIndex, tempo: u32) -> String {
    match song.tempo_mark(at) {
        Some(mark) => format!("{tempo} BPM ({mark})"),
        None => format!("{tempo} BPM"),
    }
}
