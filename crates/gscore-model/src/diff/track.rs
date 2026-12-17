//! Track property fields and Guitar Pro sound switches.

use crate::Song;
use crate::compare;
use crate::diff::describe;
use crate::diff::{BarAlignment, BarPair, FieldChange, SoundSwitchChange};
use crate::error::ModelError;
use crate::instrument::program_name;
use crate::position::{MeasureIndex, TrackIndex};
use crate::sound::SoundEntry;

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
    describe::push(
        &mut out,
        "sounds",
        sound_entries_text(before, old),
        sound_entries_text(after, new),
    );
    out
}

/// The sound switches of one bar of a track, with their resolved names sorted by position.
fn bar_switches(
    song: &Song,
    track: usize,
    bar: usize,
    entries: &[SoundEntry],
) -> Vec<(f32, String)> {
    let mut switches: Vec<(f32, String)> = song
        .sound_switches(TrackIndex::new(track), MeasureIndex::new(bar))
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
            (switch.position, name)
        })
        .collect();
    switches.sort_by(|a, b| a.0.total_cmp(&b.0));
    switches
}

/// Compares the switches of one aligned bar pair.
fn compare_bar_switches(
    old_bar: usize,
    new_bar: usize,
    old_switches: &[(f32, String)],
    new_switches: &[(f32, String)],
    out: &mut Vec<SoundSwitchChange>,
) {
    let mut new_used = vec![false; new_switches.len()];
    let mut local = Vec::new();
    for (old_position, old_name) in old_switches {
        let found = new_switches
            .iter()
            .enumerate()
            .position(|(index, (new_position, _))| {
                !new_used.get(index).copied().unwrap_or(false)
                    && new_position.total_cmp(old_position) == std::cmp::Ordering::Equal
            });
        match found {
            Some(index) => {
                if let Some(slot) = new_used.get_mut(index) {
                    *slot = true;
                }
                if let Some((new_position, new_name)) = new_switches.get(index)
                    && old_name != new_name
                {
                    local.push(SoundSwitchChange {
                        old_bar: Some(old_bar),
                        new_bar: Some(new_bar),
                        position: *new_position,
                        before: Some(old_name.clone()),
                        after: Some(new_name.clone()),
                    });
                }
            }
            None => local.push(SoundSwitchChange {
                old_bar: Some(old_bar),
                new_bar: None,
                position: *old_position,
                before: Some(old_name.clone()),
                after: None,
            }),
        }
    }
    for (index, (new_position, new_name)) in new_switches.iter().enumerate() {
        if new_used.get(index).copied().unwrap_or(false) {
            continue;
        }
        local.push(SoundSwitchChange {
            old_bar: None,
            new_bar: Some(new_bar),
            position: *new_position,
            before: None,
            after: Some(new_name.clone()),
        });
    }
    local.sort_by(|a, b| a.position.total_cmp(&b.position));
    out.extend(local);
}

/// The Guitar Pro sound switches along the aligned bars of a matched track.
pub(crate) fn compare_sound_switches(
    before: &Song,
    after: &Song,
    old: usize,
    new: usize,
    bars: &BarAlignment,
) -> Vec<SoundSwitchChange> {
    let old_entries = before.sound_entries(TrackIndex::new(old));
    let new_entries = after.sound_entries(TrackIndex::new(new));
    let mut out = Vec::new();
    for pair in bars.iter() {
        match *pair {
            BarPair::Same {
                old: old_bar,
                new: new_bar,
            }
            | BarPair::Changed {
                old: old_bar,
                new: new_bar,
            } => {
                let old_switches = bar_switches(before, old, old_bar, &old_entries);
                let new_switches = bar_switches(after, new, new_bar, &new_entries);
                compare_bar_switches(old_bar, new_bar, &old_switches, &new_switches, &mut out);
            }
            BarPair::Inserted { new: new_bar } => {
                for (position, name) in bar_switches(after, new, new_bar, &new_entries) {
                    out.push(SoundSwitchChange {
                        old_bar: None,
                        new_bar: Some(new_bar),
                        position,
                        before: None,
                        after: Some(name),
                    });
                }
            }
            BarPair::Removed { old: old_bar } => {
                for (position, name) in bar_switches(before, old, old_bar, &old_entries) {
                    out.push(SoundSwitchChange {
                        old_bar: Some(old_bar),
                        new_bar: None,
                        position,
                        before: Some(name),
                        after: None,
                    });
                }
            }
        }
    }
    out
}
