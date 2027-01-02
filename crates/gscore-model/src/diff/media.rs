//! The linked recording or video and its sync markers, in words. The app's media state is
//! JSON; here it is read only as far as a diff shows it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::{BarAlignment, BarPair};
use crate::Song;
use crate::compare::shorten;

/// The setting that switches the song's tempo changes off. It is kept with the linked media,
/// as Guitar Pro has no place for it, and says nothing about the media.
const TEMPO_OFF: &str = "tempo_off";

/// The state `json` without the tempo's switch, `None` when it says nothing else, and whether
/// the tempo changes are switched off. One that does not read stays as it is.
pub fn split_tempo_switch(json: Option<&str>) -> (Option<String>, bool) {
    let whole = || json.map(str::to_owned);
    let Some(Value::Object(mut state)) = json.and_then(|json| serde_json::from_str(json).ok())
    else {
        return (whole(), false);
    };
    let Some(off) = state.remove(TEMPO_OFF) else {
        return (whole(), false);
    };
    let rest = (!says_nothing(&state)).then(|| Value::Object(state).to_string());
    (rest, off == Value::Bool(true))
}

/// The state `json` with the tempo changes switched off.
pub fn with_tempo_switch(json: Option<&str>, off: bool) -> Option<String> {
    let state = json.map(serde_json::from_str);
    match state.unwrap_or_else(|| Ok(Value::Object(Map::new()))) {
        Ok(Value::Object(mut state)) if off => {
            let _ = state.insert(TEMPO_OFF.to_owned(), Value::Bool(true));
            Some(Value::Object(state).to_string())
        }
        _ => json.map(str::to_owned),
    }
}

/// Whether `state` has only what is written in every one.
fn says_nothing(state: &Map<String, Value>) -> bool {
    state.iter().all(|(key, value)| match key.as_str() {
        "rows" | "enabled" => *value == Value::Bool(true),
        "volume" => value.as_f64() == Some(1.0),
        "points" => value.as_array().is_some_and(Vec::is_empty),
        _ => false,
    })
}

/// The settings a diff names in the app's words; others go by their key.
const NAMES: [(&str, &str); 14] = [
    ("source", "recording"),
    ("source_base", "recording's path starts at"),
    ("source_absolute", "recording's full path"),
    ("in_file", "recording saved in the file"),
    ("videos", "videos"),
    ("active_video", "video shown"),
    ("song_muted", "score muted"),
    ("song_soloed", "score soloed"),
    ("hear", "heard"),
    ("enabled", "playback follows the media"),
    ("recording", "recording's level"),
    ("video_level", "video's level"),
    ("steady", "steady tempo"),
    (TEMPO_OFF, "tempo changes switched off"),
];

/// Where a marker sits: its bar (of the new song, or of the old one if that bar is gone),
/// whether the bar is gone, the beat and the played pass, all zero-based.
type Place = (usize, bool, usize, usize);

/// A marker's time in the recording, and whether the automatic sync placed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Marker {
    micros: i64,
    auto: bool,
}

impl Marker {
    fn text(self) -> String {
        let how = if self.auto { "automatic" } else { "by hand" };
        format!("{} {how}", time(self.micros))
    }
}

/// What the linked media of `song` says, a name and a value each: its settings, then every
/// sync marker. Empty without linked media.
pub fn linked_media_lines(song: &Song) -> Vec<(String, String)> {
    let Some(state) = state(song) else {
        return song
            .media_state()
            .map(|text| ("linked media".to_owned(), shorten(text)))
            .into_iter()
            .collect();
    };
    let settings = state
        .iter()
        .filter(|(key, _)| *key != "points")
        .map(|(key, value)| (setting_name(key), text(value)));
    let markers = markers(&state, |bar| (bar, false));
    settings
        .chain(
            markers
                .into_iter()
                .map(|(place, marker)| (place_name(place), marker.text())),
        )
        .collect()
}

/// What differs between the linked media of two songs, each side in lines (`name: value`):
/// the recording or video, its settings and its sync markers.
pub fn linked_media_changes(before: &Song, after: &Song) -> (String, String) {
    let tracks = super::align::match_tracks(before, after);
    let bars = super::align::align_bars(before, after, &tracks);
    let mut sides = (Vec::new(), Vec::new());
    for (name, old, new) in changes(before, after, &bars) {
        sides.0.push(format!("{name}: {old}"));
        sides.1.push(format!("{name}: {new}"));
    }
    (sides.0.join("\n"), sides.1.join("\n"))
}

/// What differs between the linked media of two songs: `(name, before, after)`. A marker
/// that went with its bar as others came or went is not a change. Markers placed by hand are
/// listed one by one, those of the automatic sync together.
pub(super) fn changes(
    before: &Song,
    after: &Song,
    bars: &BarAlignment,
) -> Vec<(String, String, String)> {
    if before.media_state() == after.media_state() {
        return Vec::new();
    }
    let whole = |song: &Song| song.media_state().map_or("none".to_owned(), shorten);
    let (Some(old), Some(new)) = (readable(before), readable(after)) else {
        return vec![("linked media".to_owned(), whole(before), whole(after))];
    };
    // A state only there for the tempo's switch differs from none in nothing else.
    let bare = |mut state: Map<String, Value>| {
        let switch = state.remove(TEMPO_OFF);
        if switch.is_some() && says_nothing(&state) {
            state.clear();
        }
        state.extend(switch.map(|switch| (TEMPO_OFF.to_owned(), switch)));
        state
    };
    let (old, new) = (bare(old), bare(new));
    let mut out = setting_changes(&old, &new);
    let moved: BTreeMap<usize, usize> = bars
        .iter()
        .filter_map(|pair| match *pair {
            BarPair::Same { old, new } | BarPair::Changed { old, new } => Some((old, new)),
            BarPair::Inserted { .. } | BarPair::Removed { .. } => None,
        })
        .collect();
    let old_markers = markers(&old, |bar| match moved.get(&bar) {
        Some(new) => (*new, false),
        None => (bar, true),
    });
    out.extend(marker_changes(
        &old_markers,
        &markers(&new, |bar| (bar, false)),
    ));
    if out.is_empty() && old != new && bars.is_unchanged() {
        out.push(("linked media".to_owned(), whole(before), whole(after)));
    }
    out
}

fn state(song: &Song) -> Option<Map<String, Value>> {
    match serde_json::from_str(song.media_state()?).ok()? {
        Value::Object(state) => Some(state),
        _ => None,
    }
}

/// The state of `song`, empty without linked media; `None` if it does not read.
fn readable(song: &Song) -> Option<Map<String, Value>> {
    match song.media_state() {
        Some(_) => state(song),
        None => Some(Map::new()),
    }
}

/// `state` with the color of each of its rows as a setting of its own, as `#rrggbb`.
fn with_own_colors(state: &Map<String, Value>) -> Map<String, Value> {
    let mut state = state.clone();
    if let Some(Value::Object(colors)) = state.remove("colors") {
        for (row, color) in colors {
            let color = match color.as_u64().and_then(|color| u32::try_from(color).ok()) {
                Some(rgb) => Value::String(format!("#{:06x}", crate::TrackColor::new(rgb).rgb())),
                None => color,
            };
            let _ = state.insert(format!("{row} color"), color);
        }
    }
    state
}

fn setting_changes(
    old: &Map<String, Value>,
    new: &Map<String, Value>,
) -> Vec<(String, String, String)> {
    let (old, new) = (&with_own_colors(old), &with_own_colors(new));
    let keys: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    let shown = |value: Option<&Value>, other: Option<&Value>| match (value, other) {
        (Some(value), _) => text(value),
        // A switch that is off is not written.
        (None, Some(Value::Bool(_))) => text(&Value::Bool(false)),
        (None, _) => "none".to_owned(),
    };
    keys.into_iter()
        .filter(|key| *key != "points")
        .filter_map(|key| {
            let (old, new) = (old.get(key), new.get(key));
            let (before, after) = (shown(old, new), shown(new, old));
            (before != after).then(|| (setting_name(key), before, after))
        })
        .collect()
}

fn marker_changes(
    old: &BTreeMap<Place, Marker>,
    new: &BTreeMap<Place, Marker>,
) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let (mut moved, mut added, mut removed) = (0_usize, 0_usize, 0_usize);
    let mut furthest = 0;
    let places: BTreeSet<Place> = old.keys().chain(new.keys()).copied().collect();
    for place in places {
        let (before, after) = (old.get(&place), new.get(&place));
        if before == after {
            continue;
        }
        if before.into_iter().chain(after).any(|marker| !marker.auto) {
            let text =
                |marker: Option<&Marker>| marker.map_or("none".to_owned(), |marker| marker.text());
            out.push((place_name(place), text(before), text(after)));
            continue;
        }
        match (before, after) {
            (Some(before), Some(after)) => {
                moved = moved.saturating_add(1);
                furthest = after.micros.abs_diff(before.micros).max(furthest);
            }
            (None, _) => added = added.saturating_add(1),
            (_, None) => removed = removed.saturating_add(1),
        }
    }
    if moved.max(added).max(removed) > 0 {
        let count = |markers: &BTreeMap<Place, Marker>| {
            markers.values().filter(|marker| marker.auto).count()
        };
        let mut what = Vec::new();
        if moved > 0 {
            let seconds = furthest as f64 / 1e6;
            what.push(format!("{moved} moved by up to {seconds:.3} s"));
        }
        if added > 0 {
            what.push(format!("{added} added"));
        }
        if removed > 0 {
            what.push(format!("{removed} removed"));
        }
        out.push((
            "automatic sync markers".to_owned(),
            count(old).to_string(),
            format!("{} ({})", count(new), what.join(", ")),
        ));
    }
    out
}

/// The markers of `state` by their place, `bar_of` giving the bar's. Of two at one place, the
/// one placed by hand counts.
fn markers(
    state: &Map<String, Value>,
    bar_of: impl Fn(usize) -> (usize, bool),
) -> BTreeMap<Place, Marker> {
    let mut markers: BTreeMap<Place, Marker> = BTreeMap::new();
    for point in state
        .get("points")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let number = |key: &str| {
            let number = point.get(key).and_then(Value::as_u64).unwrap_or(0);
            usize::try_from(number).unwrap_or(usize::MAX)
        };
        let Some(micros) = point.get("media_micros").and_then(Value::as_i64) else {
            continue;
        };
        let auto = point.get("auto").and_then(Value::as_bool).unwrap_or(false);
        let (bar, gone) = bar_of(number("measure"));
        let place = (bar, gone, number("beat"), number("occurrence"));
        if auto && markers.contains_key(&place) {
            continue;
        }
        let _ = markers.insert(place, Marker { micros, auto });
    }
    markers
}

fn place_name((bar, gone, beat, pass): Place) -> String {
    let mut name = format!("sync marker bar {}", bar.saturating_add(1));
    if gone {
        name.push_str(" (removed)");
    }
    if beat > 0 {
        name.push_str(&format!(", beat {}", beat.saturating_add(1)));
    }
    if pass > 0 {
        name.push_str(&format!(", pass {}", pass.saturating_add(1)));
    }
    name
}

fn setting_name(key: &str) -> String {
    NAMES
        .iter()
        .find(|(known, _)| *known == key)
        .map_or_else(|| key.replace('_', " "), |(_, name)| (*name).to_owned())
}

/// A setting's value on one line, without the "; " that separates a summary's parts.
fn text(value: &Value) -> String {
    fn plain(value: &Value) -> String {
        match value {
            Value::Null => "none".to_owned(),
            Value::Bool(on) => super::describe::yes_no(*on).to_owned(),
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            Value::Array(list) if list.is_empty() => "none".to_owned(),
            Value::Array(list) => list.iter().map(plain).collect::<Vec<_>>().join(" / "),
            Value::Object(fields) => fields
                .iter()
                .map(|(key, value)| format!("{} {}", key.replace('_', " "), plain(value)))
                .collect::<Vec<_>>()
                .join(", "),
        }
    }
    shorten(&plain(value).replace("; ", ", "))
}

/// A time in the recording as `M:SS.mmm`.
fn time(micros: i64) -> String {
    let millis = micros.unsigned_abs().saturating_add(500) / 1000;
    let sign = if micros < 0 && millis > 0 { "-" } else { "" };
    let (seconds, millis) = (millis / 1000, millis % 1000);
    format!("{sign}{}:{:02}.{millis:03}", seconds / 60, seconds % 60)
}
