//! Track property fields, and the sound, volume and pan changes along a track.

use crate::Song;
use crate::compare;
use crate::diff::describe;
use crate::diff::{BarAlignment, BarPair, FieldChange, SoundPointChange};
use crate::error::ModelError;
use crate::instrument::program_name;
use crate::position::{MeasureIndex, TrackIndex};
use crate::sound::{MixTarget, SoundEntry};

/// How far an instrument sounds from its written notes, in words.
pub(crate) fn written_pitch_text((chromatic, octave): (i32, i32)) -> String {
    format!("sound {chromatic:+} semitones, {octave:+} octaves")
}

/// A value or `nothing`.
fn opt_text<T>(value: Option<T>, format: impl FnOnce(T) -> String) -> String {
    match value {
        Some(value) => format(value),
        None => "nothing".to_owned(),
    }
}

/// A number or `nothing`.
fn number_text(value: Option<u8>) -> String {
    opt_text(value, |value| value.to_string())
}

/// A note name for a MIDI pitch ("E4").
fn midi_name(pitch: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let value = i32::from(pitch);
    let octave = value.checked_div(12).unwrap_or(0).saturating_sub(1);
    let class = value.checked_rem(12).unwrap_or(0);
    let name = usize::try_from(class)
        .ok()
        .and_then(|index| NAMES.get(index))
        .copied()
        .unwrap_or("?");
    format!("{name}{octave}")
}

/// A track tuning as note names from the highest string down.
fn tuning_text(tuning: &Result<Option<Vec<crate::StringTuning>>, ModelError>) -> String {
    match tuning {
        Ok(Some(strings)) => {
            if strings.is_empty() {
                "no tuning".to_owned()
            } else {
                strings
                    .iter()
                    .map(|string| midi_name(string.pitch.get()))
                    .collect::<Vec<_>>()
                    .join(" ")
            }
        }
        Ok(None) => "no tuning".to_owned(),
        Err(error) => format!("invalid ({error})"),
    }
}

/// A tune name or `nothing`.
fn tuning_name_text(name: &Result<Option<String>, ModelError>) -> String {
    match name {
        Ok(Some(name)) => describe::text_or_nothing(name),
        Ok(None) => "nothing".to_owned(),
        Err(error) => format!("invalid ({error})"),
    }
}

/// A capo fret.
fn capo_text(capo: &Result<u8, ModelError>) -> String {
    match capo {
        Ok(0) => "no capo".to_owned(),
        Ok(capo) => format!("fret {capo}"),
        Err(error) => format!("invalid ({error})"),
    }
}

/// A General MIDI program with its name, or a drum kit with its kit name on a drum track.
fn program_text(program: u8, drums: bool) -> String {
    if drums {
        format!("{} ({program})", crate::drum_kit_name(program))
    } else {
        format!("{} ({program})", program_name(program))
    }
}

/// A track's sound entries as readable text.
fn sound_entries_text(song: &Song, track: usize) -> String {
    let entries = song.sound_entries(TrackIndex::new(track));
    if entries.is_empty() {
        return "none".to_owned();
    }
    entries
        .iter()
        .map(|entry| {
            let mut parts = vec![describe::text_or_nothing(&entry.name)];
            if let Some(program) = entry.program {
                parts.push(format!("program {program}"));
            }
            if !entry.path.is_empty() {
                parts.push(format!("path {}", compare::shorten(&entry.path)));
            }
            if let Some(role) = &entry.role {
                parts.push(format!("role {role}"));
            }
            parts.join(", ")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// A matched track's own property differences (not its bars or sound switches).
pub(crate) fn track_fields(
    before: &Song,
    after: &Song,
    old: usize,
    new: usize,
    renamed: &Option<(String, String)>,
) -> Vec<FieldChange> {
    let mut out = Vec::new();
    let Some(old_track) = before.track(TrackIndex::new(old)) else {
        return out;
    };
    let Some(new_track) = after.track(TrackIndex::new(new)) else {
        return out;
    };
    // Every track has its own lyrics, as in GP7.
    describe::push(
        &mut out,
        "lyrics",
        describe::text_or_nothing(&super::content::lyrics_text(before, TrackIndex::new(old))),
        describe::text_or_nothing(&super::content::lyrics_text(after, TrackIndex::new(new))),
    );
    if renamed.is_none() && old_track.name() != new_track.name() {
        describe::push(
            &mut out,
            "name",
            describe::text_or_nothing(old_track.name()),
            describe::text_or_nothing(new_track.name()),
        );
    }
    if old_track.instrument_kind() != new_track.instrument_kind() {
        describe::push(
            &mut out,
            "instrument",
            format!("{:?}", old_track.instrument_kind()),
            format!("{:?}", new_track.instrument_kind()),
        );
    }
    // GP3-5 have no display name; a name gained in GP7 is not a change.
    if old_track.instrument_name().is_some()
        && old_track.instrument_name() != new_track.instrument_name()
    {
        describe::push(
            &mut out,
            "instrument name",
            opt_text(old_track.instrument_name().map(str::to_owned), |value| {
                describe::text_or_nothing(&value)
            }),
            opt_text(new_track.instrument_name().map(str::to_owned), |value| {
                describe::text_or_nothing(&value)
            }),
        );
    }
    let old_sound = before.track_sound(TrackIndex::new(old));
    let new_sound = after.track_sound(TrackIndex::new(new));
    if old_sound.map(|sound| sound.program) != new_sound.map(|sound| sound.program) {
        let what = if old_track.is_percussion() || new_track.is_percussion() {
            "drum kit"
        } else {
            "program"
        };
        describe::push(
            &mut out,
            what,
            opt_text(old_sound.map(|sound| sound.program), |program| {
                program_text(program, old_track.is_percussion())
            }),
            opt_text(new_sound.map(|sound| sound.program), |program| {
                program_text(program, new_track.is_percussion())
            }),
        );
    }
    for (what, pick) in [
        (
            "volume",
            (|sound: crate::TrackSound| sound.volume) as fn(crate::TrackSound) -> u8,
        ),
        ("pan", |sound: crate::TrackSound| sound.pan),
        ("reverb", |sound: crate::TrackSound| sound.reverb),
        ("chorus", |sound: crate::TrackSound| sound.chorus),
    ] {
        let old_value = old_sound.map(pick);
        let new_value = new_sound.map(pick);
        if old_value != new_value {
            describe::push(
                &mut out,
                what,
                number_text(old_value),
                number_text(new_value),
            );
        }
    }
    let old_tuning = old_track.tuning();
    let new_tuning = new_track.tuning();
    if old_tuning != new_tuning {
        describe::push(
            &mut out,
            "tuning",
            tuning_text(&old_tuning),
            tuning_text(&new_tuning),
        );
    }
    let old_name = old_track.tuning_name();
    let new_name = new_track.tuning_name();
    if old_name != new_name {
        describe::push(
            &mut out,
            "tuning name",
            tuning_name_text(&old_name),
            tuning_name_text(&new_name),
        );
    }
    if old_track.string_count() != new_track.string_count() {
        describe::push(
            &mut out,
            "strings",
            old_track.string_count().to_string(),
            new_track.string_count().to_string(),
        );
    }
    let old_pitch = old_track.notation_transposition();
    let new_pitch = new_track.notation_transposition();
    if old_pitch != new_pitch {
        let text = written_pitch_text;
        describe::push(&mut out, "written notes", text(old_pitch), text(new_pitch));
    }
    let old_capo = old_track.capo();
    let new_capo = new_track.capo();
    if old_capo != new_capo {
        describe::push(&mut out, "capo", capo_text(&old_capo), capo_text(&new_capo));
    }
    if old_track.staves() != new_track.staves() {
        describe::push(
            &mut out,
            "staves",
            old_track.staves().label().to_owned(),
            new_track.staves().label().to_owned(),
        );
    }
    describe::push(
        &mut out,
        "short name",
        describe::text_or_nothing(old_track.short_name()),
        describe::text_or_nothing(new_track.short_name()),
    );
    describe::push(
        &mut out,
        "mute",
        describe::yes_no(old_track.is_muted()),
        describe::yes_no(new_track.is_muted()),
    );
    describe::push(
        &mut out,
        "solo",
        describe::yes_no(old_track.is_soloed()),
        describe::yes_no(new_track.is_soloed()),
    );
    describe::push(
        &mut out,
        "let ring throughout",
        describe::yes_no(old_track.lets_ring()),
        describe::yes_no(new_track.lets_ring()),
    );
    describe::push(
        &mut out,
        "shown in all tracks",
        describe::yes_no(old_track.is_visible()),
        describe::yes_no(new_track.is_visible()),
    );
    if old_track.color() != new_track.color() {
        describe::push(
            &mut out,
            "color",
            format!("#{:06x}", old_track.color().rgb()),
            format!("#{:06x}", new_track.color().rgb()),
        );
    }
    let symbol = |track: &crate::TrackView<'_>| {
        track
            .symbol()
            .map_or("default", |symbol| symbol.name())
            .to_owned()
    };
    describe::push(&mut out, "symbol", symbol(&old_track), symbol(&new_track));
    // Guitar Pro can switch a track's volume or pan changes off as a whole.
    for (what, target) in [
        ("volume changes", MixTarget::Volume),
        ("pan changes", MixTarget::Pan),
    ] {
        let text = |song: &Song, track: usize| match song
            .mix_points_play(TrackIndex::new(track), target)
        {
            true => "on".to_owned(),
            false => "off".to_owned(),
        };
        describe::push(&mut out, what, text(before, old), text(after, new));
    }
    describe::push(
        &mut out,
        "sounds",
        sound_entries_text(before, old),
        sound_entries_text(after, new),
    );
    out
}

/// A point in a bar: where it is, what changes there and to what, in words.
type SoundPoint = (f32, &'static str, String);

/// The points in one bar of a track where its sound, volume, pan or sustain pedal changes or a
/// MIDI device is sent something, by position.
fn sound_points(song: &Song, track: usize, bar: usize, entries: &[SoundEntry]) -> Vec<SoundPoint> {
    let (track, measure) = (TrackIndex::new(track), MeasureIndex::new(bar));
    let switches = song
        .sound_switches(track, measure)
        .into_iter()
        // Some formats write the initial sound as a switch at the song's very start; it
        // selects the sound the track already plays and is not a change.
        .filter(|switch| !(bar == 0 && switch.sound == 0 && switch.position.abs() < 1e-6))
        .map(|switch| {
            let name = entries
                .get(switch.sound)
                .map(|entry| entry.name.clone())
                .filter(|name| !name.is_empty())
                .or_else(|| switch.value.clone().filter(|value| !value.is_empty()))
                .unwrap_or_else(|| format!("sound {}", switch.sound.saturating_add(1)));
            (switch.position, "sound", name)
        });
    let mix = song.mix_points(track, measure).into_iter().map(|point| {
        let gradual = if point.gradual { ", gradual" } else { "" };
        let value = format!("{}{gradual}", point.value);
        (point.position, mix_word(point.target), value)
    });
    let pedal = song
        .pedal_marks(track, measure)
        .into_iter()
        .map(|(position, down)| {
            let state = if down { "down" } else { "up" };
            (position, "sustain pedal", state.to_owned())
        });
    let midi = song.midi_points(track, measure).iter().map(|point| {
        let messages = gscore_gp::MidiMessage::list_text(&point.messages);
        (point.position, "MIDI", messages)
    });
    let points = switches.chain(mix).chain(pedal).chain(midi);
    let mut points: Vec<SoundPoint> = points.collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points
}

/// A mixer value that changes along a track, in a word.
fn mix_word(target: MixTarget) -> &'static str {
    match target {
        MixTarget::Volume => "volume",
        MixTarget::Pan => "pan",
    }
}

/// Compares the points of one bar pair; a bar only one song has is compared with nothing.
fn compare_bar_points(
    (old_bar, new_bar): (Option<usize>, Option<usize>),
    old_points: Vec<SoundPoint>,
    mut new_points: Vec<SoundPoint>,
) -> Vec<SoundPointChange> {
    let change = |(position, what, _): &SoundPoint, before, after| SoundPointChange {
        what,
        old_bar,
        new_bar,
        position: *position,
        before,
        after,
    };
    let mut changes = Vec::new();
    for old in old_points {
        let same_place = |new: &SoundPoint| new.0.total_cmp(&old.0).is_eq() && new.1 == old.1;
        match new_points.iter().position(same_place) {
            Some(index) => {
                let new = new_points.remove(index);
                if new.2 != old.2 {
                    changes.push(change(&old, Some(old.2.clone()), Some(new.2)));
                }
            }
            None => changes.push(change(&old, Some(old.2.clone()), None)),
        }
    }
    let added = new_points.iter();
    changes.extend(added.map(|new| change(new, None, Some(new.2.clone()))));
    changes.sort_by(|a, b| a.position.total_cmp(&b.position));
    changes
}

/// Where the sound, volume and pan change along the aligned bars of a matched track.
pub(crate) fn compare_sound_points(
    before: &Song,
    after: &Song,
    old: usize,
    new: usize,
    bars: &BarAlignment,
) -> Vec<SoundPointChange> {
    let old_entries = before.sound_entries(TrackIndex::new(old));
    let new_entries = after.sound_entries(TrackIndex::new(new));
    bars.iter()
        .flat_map(|pair| {
            let (old_bar, new_bar) = match *pair {
                BarPair::Same { old, new } | BarPair::Changed { old, new } => {
                    (Some(old), Some(new))
                }
                BarPair::Inserted { new } => (None, Some(new)),
                BarPair::Removed { old } => (Some(old), None),
            };
            let old_points = old_bar.map(|bar| sound_points(before, old, bar, &old_entries));
            let new_points = new_bar.map(|bar| sound_points(after, new, bar, &new_entries));
            compare_bar_points(
                (old_bar, new_bar),
                old_points.unwrap_or_default(),
                new_points.unwrap_or_default(),
            )
        })
        .collect()
}
