//! Three-way merge of two edited songs against their common base (M29 step 3).
//!
//! The merge keeps mine's copy of the song and applies theirs' changes where mine did not
//! touch the same thing. Where both sides changed the same thing differently a conflict is
//! recorded and mine is kept unless the caller's [`Choice`] for that conflict says theirs.
//! Choices are indexed by the order conflicts are found; finding conflicts does not depend
//! on the choices, so a caller can merge again with new choices and resolve them.
//!
//! Bars and tracks are aligned to base with the same alignment as [`crate::diff`]; inserted
//! and removed bars/tracks are carried over. Within a bar, beats are merged beat by beat;
//! a bar whose rhythm changed on one side and anything changed on the other is one bar
//! conflict. Song-wide fields and bar headers are merged field by field.

mod bars;
mod readable;
#[cfg(test)]
mod tests;
mod tracks;

use std::fmt::Debug;

use gp::Song as GpSong;
use gscore_gp as gp;

use crate::Song;
use crate::error::ModelError;

/// Which side's version to take for a conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Choice {
    /// Keep mine's version (the default).
    #[default]
    Mine,
    /// Take theirs' version.
    Theirs,
}

/// What kind of thing conflicted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictKind {
    /// A song-wide field (title, tempo, ...).
    SongField,
    /// A bar header field (tempo change, section, time signature, ...).
    BarHeader,
    /// The whole bar's rhythm changed on both sides, or rhythm on one and other changes on
    /// the other.
    BarRhythm,
    /// One beat changed differently on both sides.
    Beat,
    /// Both sides inserted or removed/changed bars at the same place.
    BarStructure,
    /// One track was added/removed on one side and changed on the other, or both added
    /// different tracks at the same place.
    TrackStructure,
    /// A track field (name, tuning, color, ...).
    TrackField,
    /// GuitarScore sound settings of a track (resolved by the sound merge).
    SoundTrack,
    /// Mixer buses (reverb, compressor, chorus) as one unit.
    Buses,
    /// Master chain as one unit.
    Master,
    /// Other sound-block data (media, views, unreadable block).
    SoundBlock,
}

/// One conflict found by a merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConflict {
    /// What kind of thing conflicted.
    pub kind: ConflictKind,
    /// Where it is, readable ("bar 5, Track 1, beat 2").
    pub location: String,
    /// What each side had ("mine: ...; theirs: ...").
    pub detail: String,
    /// Zero-based bar in the merged song, when the conflict is in or around a bar.
    pub bar: Option<usize>,
    /// Zero-based track in the merged song, when it concerns a track.
    pub track: Option<usize>,
    /// Zero-based voice within the bar, for a beat conflict.
    pub voice: Option<usize>,
    /// Zero-based beat within the voice, for a beat conflict.
    pub beat: Option<usize>,
    /// For a conflict about a whole bar (removed or inserted on one side): that bar on
    /// each side, whatever is chosen. `bar` is where the result has it, or would have it
    /// while the side without it is taken.
    pub sides: Option<BarOrigin>,
    /// Each side's value in full, readable (several lines for nested settings, lyrics or
    /// stored Guitar Pro data): mine's, then theirs'. `None` where `detail` says it all.
    pub values: Option<(String, String)>,
}

/// Where one track of the merged song came from on each side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrackOrigin {
    /// Zero-based base track, when it existed.
    pub base: Option<usize>,
    /// Zero-based mine track, when it exists.
    pub mine: Option<usize>,
    /// Zero-based theirs track, when it exists.
    pub theirs: Option<usize>,
}

/// The result of a music/model merge.
#[derive(Debug, Clone)]
pub struct Merge {
    /// The merged song, built on mine's song and content.
    pub song: Song,
    /// Every conflict found, in a stable order (the index is what [`Choice`] refers to).
    pub conflicts: Vec<MergeConflict>,
    /// Each merged track's source track on base, mine and theirs (for the sound merge).
    pub track_origins: Vec<TrackOrigin>,
    /// Each merged bar's source bar on base, mine and theirs (to show a bar side by side).
    pub bar_origins: Vec<BarOrigin>,
}

/// Where one bar of the merged song came from on each side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BarOrigin {
    /// Zero-based base bar, when it existed.
    pub base: Option<usize>,
    /// Zero-based mine bar, when it is mine's.
    pub mine: Option<usize>,
    /// Zero-based theirs bar, when it is theirs'.
    pub theirs: Option<usize>,
}

/// The details of one conflict, filled in only when both sides really differ.
pub(super) struct ConflictInfo {
    pub kind: ConflictKind,
    pub location: String,
    pub detail: String,
    pub bar: Option<usize>,
    pub track: Option<usize>,
    pub voice: Option<usize>,
    pub beat: Option<usize>,
}

/// Conflict detection and choice resolution for one merge.
pub(super) struct Resolver<'a> {
    choices: &'a [Choice],
    pub conflicts: Vec<MergeConflict>,
    next: usize,
    /// A merge of two songs without their original: every difference is a conflict.
    pub two_way: bool,
}

impl<'a> Resolver<'a> {
    pub(super) fn new(choices: &'a [Choice]) -> Self {
        Resolver {
            choices,
            conflicts: Vec::new(),
            next: 0,
            two_way: false,
        }
    }

    /// The side to take without asking, or `None` when mine and theirs conflict. Three
    /// ways: the side that changed from base (mine when both agree). Two ways (base is
    /// mine): only when they are equal.
    pub(super) fn auto<T: PartialEq>(&self, base: &T, mine: &T, theirs: &T) -> Option<Choice> {
        if mine == theirs {
            Some(Choice::Mine)
        } else if self.two_way {
            None
        } else if mine == base {
            Some(Choice::Theirs)
        } else if theirs == base {
            Some(Choice::Mine)
        } else {
            None
        }
    }

    /// Records a conflict and returns which side to use.
    pub(super) fn decide(&mut self, info: ConflictInfo) -> Choice {
        let choice = self.choices.get(self.next).copied().unwrap_or_default();
        self.conflicts.push(MergeConflict {
            kind: info.kind,
            location: info.location,
            detail: info.detail,
            bar: info.bar,
            track: info.track,
            voice: info.voice,
            beat: info.beat,
            sides: None,
            values: None,
        });
        self.next = self.next.saturating_add(1);
        choice
    }

    /// [`decide`](Self::decide) with each side's value in full.
    pub(super) fn decide_values(&mut self, info: ConflictInfo, values: (String, String)) -> Choice {
        let choice = self.decide(info);
        if let Some(conflict) = self.conflicts.last_mut() {
            conflict.values = Some(values);
        }
        choice
    }

    /// [`decide`](Self::decide) for a conflict about a whole bar, which is `sides` on each
    /// side.
    pub(super) fn decide_bar(&mut self, info: ConflictInfo, sides: BarOrigin) -> Choice {
        let choice = self.decide(info);
        if let Some(conflict) = self.conflicts.last_mut() {
            conflict.sides = Some(sides);
        }
        choice
    }

    /// A three-way choice whose detail line is built from the values when they conflict;
    /// each side's value is kept readable in full.
    pub(super) fn pick_described<T: Clone + PartialEq + Debug>(
        &mut self,
        base: &T,
        mine: &T,
        theirs: &T,
        meta: impl FnOnce() -> ConflictInfo,
        detail: impl FnOnce(&T, &T) -> String,
    ) -> T {
        self.pick_rendered(base, mine, theirs, meta, detail, readable::readable_value)
    }

    /// [`pick_described`](Self::pick_described) with each side's value written by `render`.
    pub(super) fn pick_rendered<T: Clone + PartialEq>(
        &mut self,
        base: &T,
        mine: &T,
        theirs: &T,
        meta: impl FnOnce() -> ConflictInfo,
        detail: impl FnOnce(&T, &T) -> String,
        render: impl Fn(&T) -> String,
    ) -> T {
        if let Some(choice) = self.auto(base, mine, theirs) {
            match choice {
                Choice::Mine => mine.clone(),
                Choice::Theirs => theirs.clone(),
            }
        } else {
            let mut info = meta();
            info.detail = detail(mine, theirs);
            let choice = self.decide(info);
            if let Some(conflict) = self.conflicts.last_mut() {
                conflict.values = Some((render(mine), render(theirs)));
            }
            match choice {
                Choice::Mine => mine.clone(),
                Choice::Theirs => theirs.clone(),
            }
        }
    }
}

/// The readable name of a merged Guitar Pro field, as conflict places show it.
pub(crate) fn field_label(field: &str) -> String {
    let named = match field {
        "marker" => "section",
        "repeat_open" => "start repeat",
        "repeat_close" => "end repeat",
        "repeat_alternative" => "alternative ending",
        "double_bar" => "double barline",
        "tempo" => "tempo change",
        "gradual_tempo" => "gradual tempo change",
        "mid_tempos" | "mid_tempo_signs" => "tempo changes within the bar",
        "end_tempos" => "tempo at the bar's end",
        "tempo_name" => "tempo name",
        "hide_tempo" => "hidden tempo",
        "fermatas" => "fermata",
        "free_time" => "free time",
        "x_properties" => "Guitar Pro extra settings",
        "simile_mark" => "bar repeat sign",
        "line_break" => "line break",
        "has_clef" | "clef_ottava" => "clef",
        "sound_changes" => "mixer changes",
        "sound_switches" => "sound changes",
        "pedals" => "sustain pedal",
        "layout_second" => "layout",
        "percussion_track" => "drum track",
        "twelve_stringed_guitar_track" => "12-string guitar",
        "banjo_track" => "banjo",
        "port" => "MIDI port",
        "staff_kept" | "kept" => "staves shown",
        "gpif_diagram_ids" => "chord diagrams",
        "indicate_tuning" => "tuning shown",
        "use_rse" | "rse" => "Guitar Pro sound (RSE)",
        "settings" => "track settings",
        "midi_program_gpif" => "MIDI program",
        "transpose_chromatic" | "transpose_octave" | "transpose_set" => "written pitch",
        "transpose_sound" => "transpose",
        "has_tuning" => "tuning",
        "instrument_type" | "instrument_name" | "gpif_instrument_set" => "instrument",
        "tuning_label" => "tuning name",
        "bars_per_system" => "bars per line",
        "symbol" => "instrument symbol",
        "gpif_sounds" | "sound_entries" => "Guitar Pro sounds",
        "gpif_channel_strip" => "Guitar Pro channel strip",
        "gpif_audio_engine" => "Guitar Pro audio engine",
        "gpif_playback" => "Guitar Pro playback",
        "gpif_systems_layout" | "gpif_systems_default" => "line layout",
        "gpif_bypassed_automations" => "Guitar Pro automations",
        "gpif_lyrics" => "lyrics",
        "effect_channel" => "effect channel",
        "fret_count" => "frets",
        other => return other.replace('_', " "),
    };
    named.to_owned()
}

/// "mine: ...; theirs: ...".
pub(super) fn detail_pair<T: Debug>(mine: &T, theirs: &T) -> String {
    let (mine, theirs) = (readable(mine), readable(theirs));
    match (mine, theirs) {
        (Some(mine), Some(theirs)) => format!("mine: {mine}; theirs: {theirs}"),
        // Stored Guitar Pro data (XML, nested settings): its text says nothing to a person.
        _ => "mine and theirs set it differently".to_owned(),
    }
}

/// A value short and plain enough to show: numbers, words, a short list; `None` for stored
/// XML or nested settings. `Some("x")` reads as `x`, `None` as "none".
fn readable<T: Debug>(value: &T) -> Option<String> {
    let text = format!("{value:?}");
    let text = match text
        .strip_prefix("Some(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        Some(inner) => inner.to_owned(),
        None if text == "None" => "none".to_owned(),
        None => text,
    };
    let plain = text.trim_matches('"');
    let structured = plain.contains('<') || plain.contains('{') || plain.contains("\\n");
    (!structured && plain.chars().count() <= 60).then(|| plain.to_owned())
}

/// Whether a notes line is part of GuitarScore's own stored sound block (kept and merged
/// by the sound merge, not as plain song text).
fn is_state_line(line: &str) -> bool {
    let start = line.trim_start();
    start.starts_with("::GS")
        || (start.starts_with("[GuitarScore ") && line.trim_end().ends_with("[/GuitarScore]"))
}

/// The plain notes lines of a song (without GuitarScore's state block).
fn plain_notes(song: &GpSong) -> Vec<String> {
    song.notice
        .iter()
        .filter(|line| !is_state_line(line))
        .cloned()
        .collect()
}

/// Merges the music and layout/model of `mine` and `theirs` against `base`.
///
/// On conflict mine is kept unless `choices` says [`Choice::Theirs`] for that conflict's
/// index. A changed result keeps mine's unknown Guitar Pro data and layout.
pub fn merge(base: &Song, mine: &Song, theirs: &Song, choices: &[Choice]) -> Merge {
    merge_with(Resolver::new(choices), base, mine, theirs)
}

/// Merges two songs without their original version: every difference between `mine` and
/// `theirs` (a field, a beat, a bar or track only one of them has) is a conflict, mine
/// kept unless `choices` says [`Choice::Theirs`]. Bar and track origins name mine's
/// indices as the base.
pub fn merge_two(mine: &Song, theirs: &Song, choices: &[Choice]) -> Merge {
    let mut resolver = Resolver::new(choices);
    resolver.two_way = true;
    merge_with(resolver, mine, mine, theirs)
}

fn merge_with(mut resolver: Resolver<'_>, base: &Song, mine: &Song, theirs: &Song) -> Merge {
    let base_gp = base.inner();
    let mine_gp = mine.inner();
    let theirs_gp = theirs.inner();
    let mine_diff = crate::diff::diff(base, mine);
    let theirs_diff = crate::diff::diff(base, theirs);

    // 1. Song-wide fields.
    let mut out = mine_gp.clone();
    merge_song_fields(&mut resolver, base_gp, mine_gp, theirs_gp, &mut out);

    // 2. Tracks and bars (which maps which side bars/tracks survive).
    let merged_tracks =
        tracks::plan_tracks(&mut resolver, base, mine, theirs, &mine_diff, &theirs_diff);
    let merged_bars = bars::plan_bars(&mut resolver, base, mine, theirs, &mine_diff, &theirs_diff);
    let track_origins: Vec<TrackOrigin> = merged_tracks.iter().map(|item| item.origin).collect();
    let bar_origins: Vec<BarOrigin> = merged_bars
        .iter()
        .map(|&item| BarOrigin {
            base: item.base(),
            mine: item.mine(),
            theirs: item.theirs(),
        })
        .collect();
    out.score_systems_layout = merge_score_breaks(&mut resolver, base, mine, theirs, &bar_origins);
    // Each track's lyrics are one decision: their lines and the syllables on the track's
    // beats (the beats are compared without their syllables).
    let lyrics_from: Vec<Choice> = track_origins
        .iter()
        .enumerate()
        .map(|(track, origin)| {
            merge_lyrics(
                &mut resolver,
                track,
                origin,
                base,
                mine,
                theirs,
                &bar_origins,
            )
        })
        .collect();

    // 3. Bar headers and the merged track list with their measures.
    let headers = bars::merge_headers(&mut resolver, base, mine, theirs, &merged_bars, &mut out);
    let mut tracks_out = Vec::with_capacity(merged_tracks.len());
    let mut channels: Vec<gp::MidiChannel> = Vec::new();
    for (merged_track, item) in merged_tracks.iter().enumerate() {
        let merged = tracks::merge_track(
            &mut resolver,
            merged_track,
            item,
            &merged_bars,
            &headers,
            base,
            mine,
            theirs,
            &mine_diff,
            &theirs_diff,
            &mut channels,
        );
        tracks_out.push(merged);
    }
    out.measure_headers = headers;
    out.tracks = tracks_out;
    merge_master_points(
        &mut resolver,
        [base_gp, mine_gp, theirs_gp],
        &bar_origins,
        &mut out,
    );
    copy_lyrics(
        &mut out,
        (mine_gp, theirs_gp),
        &lyrics_from,
        &track_origins,
        &bar_origins,
    );
    out.channels = if channels.is_empty() {
        out.channels.clone()
    } else {
        channels
    };
    bars::renumber(&mut out);

    let mut song = match Song::from_inner(out) {
        Ok(song) => song,
        Err(error) => {
            resolver.decide(ConflictInfo {
                kind: ConflictKind::SongField,
                location: "merged song".to_owned(),
                detail: format!("the merged song is not valid: {error}"),
                bar: None,
                track: None,
                voice: None,
                beat: None,
            });
            // Fall back to mine unchanged, which is always a valid song.
            let mut fallback = mine.clone();
            fallback.media_state = mine.media_state.clone();
            fallback.score_views = mine.score_views.clone();
            return Merge {
                song: fallback,
                conflicts: resolver.conflicts,
                track_origins,
                bar_origins,
            };
        }
    };
    // Preserve mine's out-of-band app state (raw CLI songs have none; the sound merge
    // replaces the notes block separately).
    song.media_state = mine.media_state.clone();
    song.score_views = mine.score_views.clone();
    Merge {
        song,
        conflicts: resolver.conflicts,
        track_origins,
        bar_origins,
    }
}

/// The place of a conflict about the whole song.
fn song_field(what: &str) -> ConflictInfo {
    ConflictInfo {
        kind: ConflictKind::SongField,
        location: what.to_owned(),
        detail: String::new(),
        bar: None,
        track: None,
        voice: None,
        beat: None,
    }
}

/// Where the master volume and pan change, and whether that is heard. Guitar Pro keeps them
/// in one list for the song, by bar numbers that move as bars come and go: they are merged
/// bar by bar, the volume and the pan each on its own.
fn merge_master_points(
    resolver: &mut Resolver<'_>,
    [base, mine, theirs]: [&gp::Song; 3],
    bar_origins: &[BarOrigin],
    out: &mut gp::Song,
) {
    let words = |points: &Vec<gp::MixPoint>| readable::mix_points_value(points);
    let in_bar = |points: &[(usize, gp::MixPoint)], bar: Option<usize>| {
        let own = points.iter().filter(|(at, _)| Some(*at) == bar);
        bar.map(|_| own.map(|(_, point)| *point).collect::<Vec<_>>())
    };
    for target in [gp::MixTarget::Volume, gp::MixTarget::Pan] {
        let what = format!("master {} changes", readable::mix_word(target));
        let points = [base, mine, theirs].map(|song| song.written_master_points(target));
        let [base_points, mine_points, theirs_points] = &points;
        for (bar, origin) in bar_origins.iter().enumerate() {
            let merged = match (
                in_bar(mine_points, origin.mine),
                in_bar(theirs_points, origin.theirs),
            ) {
                (Some(mine), Some(theirs)) => resolver.pick_rendered(
                    &in_bar(base_points, origin.base).unwrap_or_default(),
                    &mine,
                    &theirs,
                    || ConflictInfo {
                        kind: ConflictKind::BarHeader,
                        bar: Some(bar),
                        ..song_field(&format!("bar {}: {what}", bar.saturating_add(1)))
                    },
                    |mine, theirs| format!("mine: {}; theirs: {}", words(mine), words(theirs)),
                    words,
                ),
                (Some(only), None) | (None, Some(only)) => only,
                (None, None) => Vec::new(),
            };
            for point in &merged {
                out.set_master_point(bar, point);
            }
        }
        let value = readable::switch_value;
        let on = resolver.pick_rendered(
            &base.plays_master_points(target),
            &mine.plays_master_points(target),
            &theirs.plays_master_points(target),
            || song_field(&format!("{what} on or off")),
            |mine, theirs| format!("mine: {}; theirs: {}", value(mine), value(theirs)),
            value,
        );
        if !on {
            out.switch_master_points(target, false);
        }
    }
    // A side's own list is kept when it says the same.
    let says = |song: &gp::Song| {
        let points = [gp::MixTarget::Volume, gp::MixTarget::Pan].map(|target| {
            (
                song.written_master_points(target),
                song.plays_master_points(target),
            )
        });
        (points, song.master_effects_without_points())
    };
    let merged = says(out);
    if let Some(side) = [mine, theirs].into_iter().find(|side| says(side) == merged) {
        out.gpif_master_effects
            .clone_from(&side.gpif_master_effects);
    }
}

/// The multitrack line breaks of the merged bars, as Guitar Pro's systems layout. They are
/// stored as one text of bar counts, which says nothing once the sides have different bars,
/// so they are merged bar by bar: with the original, a break is taken from the side that
/// changed it (both changing one means the same change), and a bar only one side has keeps
/// that side's. Without the original, bars both have that differ are one question.
fn merge_score_breaks(
    resolver: &mut Resolver<'_>,
    base: &Song,
    mine: &Song,
    theirs: &Song,
    bar_origins: &[BarOrigin],
) -> Option<String> {
    let [base_breaks, mine_breaks, theirs_breaks] =
        [base, mine, theirs].map(Song::score_line_breaks);
    let on = |breaks: &[bool], bar: Option<usize>| bar.and_then(|bar| breaks.get(bar)).copied();
    let sides: Vec<(Option<bool>, Option<bool>, Option<bool>)> = bar_origins
        .iter()
        .map(|origin| {
            (
                on(&base_breaks, origin.base),
                on(&mine_breaks, origin.mine),
                on(&theirs_breaks, origin.theirs),
            )
        })
        .collect();
    let differs = sides
        .iter()
        .any(|&(_, mine, theirs)| mine.is_some() && theirs.is_some() && mine != theirs);
    let asked = (resolver.two_way && differs).then(|| {
        let info = ConflictInfo {
            kind: ConflictKind::SongField,
            location: "systems layout".to_owned(),
            detail: String::new(),
            bar: None,
            track: None,
            voice: None,
            beat: None,
        };
        let values = (
            readable::line_starts(&mine_breaks),
            readable::line_starts(&theirs_breaks),
        );
        resolver.decide_values(info, values)
    });
    let merged: Vec<bool> = sides
        .into_iter()
        .map(|sides| match (sides, asked) {
            ((_, Some(mine), Some(theirs)), Some(choice)) => match choice {
                Choice::Mine => mine,
                Choice::Theirs => theirs,
            },
            ((Some(base), Some(mine), Some(theirs)), None) => {
                if mine == base {
                    theirs
                } else {
                    mine
                }
            }
            // Both added the same bar.
            ((None, Some(mine), Some(theirs)), None) => mine || theirs,
            ((_, Some(only), None) | (_, None, Some(only)), _) => only,
            ((base, None, None), _) => base.unwrap_or(false),
        })
        .collect();
    // A side's own text is kept when it says the same: files write it in several ways.
    [mine, theirs]
        .into_iter()
        .map(|side| side.inner().score_systems_layout.clone())
        .find(|text| crate::edit::line_starts(text.as_deref(), merged.len()) == merged)
        .unwrap_or_else(|| crate::edit::systems_layout(&merged))
}

/// The lyric lines of a song's `track` (as written in the file or rebuilt from the beats'
/// syllables), with the start bar counted from 1; none when the side has no such track.
fn lyrics_whole(song: &Song, track: Option<usize>) -> Vec<(u8, u16, String)> {
    let Some(track) = track.filter(|&track| track < song.track_count()) else {
        return Vec::new();
    };
    song.lyric_lines(crate::TrackIndex::new(track))
        .into_iter()
        .map(|line| {
            let start = u16::try_from(line.start.get().saturating_add(1)).unwrap_or(u16::MAX);
            (line.line, start, line.text)
        })
        .collect()
}

/// Decides one merged track's lyrics as a whole and returns the side they come from.
fn merge_lyrics(
    resolver: &mut Resolver<'_>,
    track: usize,
    origin: &TrackOrigin,
    base: &Song,
    mine: &Song,
    theirs: &Song,
    bar_origins: &[BarOrigin],
) -> Choice {
    let (base_whole, mine_whole, theirs_whole) = (
        lyrics_whole(base, origin.base),
        lyrics_whole(mine, origin.mine),
        lyrics_whole(theirs, origin.theirs),
    );
    let picked = resolver.pick_rendered(
        &base_whole,
        &mine_whole,
        &theirs_whole,
        || ConflictInfo {
            kind: ConflictKind::TrackField,
            location: format!("Track {}: lyrics", track.saturating_add(1)),
            detail: String::new(),
            bar: first_differing_lyric_bar(mine, origin, theirs, bar_origins),
            track: Some(track),
            voice: None,
            beat: None,
        },
        |_, _| "mine and theirs have different lyrics".to_owned(),
        |lines: &Vec<(u8, u16, String)>| readable::lyric_lines(lines),
    );
    if picked != mine_whole && picked == theirs_whole {
        Choice::Theirs
    } else {
        Choice::Mine
    }
}

/// The first merged bar where mine's and theirs' syllables of a track differ (or, when
/// they differ only in text that is not sung, the first bar with any syllable).
fn first_differing_lyric_bar(
    mine: &Song,
    origin: &TrackOrigin,
    theirs: &Song,
    bar_origins: &[BarOrigin],
) -> Option<usize> {
    let bar_syllables = |song: &Song, track: Option<usize>, bar: Option<usize>| {
        let (Some(track), Some(bar)) = (track, bar) else {
            return Vec::new();
        };
        if track >= song.track_count() || bar >= song.measure_count() {
            return Vec::new();
        }
        let mut syllables: Vec<(u8, usize, String)> = song
            .lyric_syllables(crate::TrackIndex::new(track))
            .into_iter()
            .filter(|syllable| syllable.measure.get() == bar)
            .map(|syllable| (syllable.line, syllable.beat.get(), syllable.text))
            .collect();
        syllables.sort();
        syllables
    };
    let mut first_with_lyrics = None;
    for (merged, bar_origin) in bar_origins.iter().enumerate() {
        let mine_syllables = bar_syllables(mine, origin.mine, bar_origin.mine);
        let theirs_syllables = bar_syllables(theirs, origin.theirs, bar_origin.theirs);
        if mine_syllables.is_empty() && theirs_syllables.is_empty() {
            continue;
        }
        first_with_lyrics.get_or_insert(merged);
        if mine_syllables != theirs_syllables {
            return Some(merged);
        }
    }
    first_with_lyrics
}

/// Gives each merged track the lyrics of the side its decision took (`from`, by merged
/// track): its typed lines and the syllables on the beats of every bar that side has (a
/// bar only the other side has keeps none). The lyric track (the one GP3-5 files carry)
/// stays mine's where the merged song has it.
fn copy_lyrics(
    out: &mut gp::Song,
    (mine, theirs): (&gp::Song, &gp::Song),
    from: &[Choice],
    track_origins: &[TrackOrigin],
    bar_origins: &[BarOrigin],
) {
    let pick =
        |choice: Choice, origin_mine: Option<usize>, origin_theirs: Option<usize>| match choice {
            Choice::Mine => (mine, origin_mine),
            Choice::Theirs => (theirs, origin_theirs),
        };
    // The lyric track by its place in the merged song: mine's, else theirs', else the first.
    let lyric_track = track_origins
        .iter()
        .position(|origin| origin.mine == Some(usize::from(mine.lyrics.track_choice)))
        .or_else(|| {
            track_origins
                .iter()
                .position(|origin| origin.theirs == Some(usize::from(theirs.lyrics.track_choice)))
        })
        .unwrap_or(0);
    out.lyrics.track_choice = u8::try_from(lyric_track).unwrap_or(0);
    out.lyrics.lines.clear();
    for (merged, ((track_out, origin), &choice)) in out
        .tracks
        .iter_mut()
        .zip(track_origins)
        .zip(from)
        .enumerate()
    {
        let (side, side_index) = pick(choice, origin.mine, origin.theirs);
        let typed = side_index
            .map(|track| crate::lyrics::typed_lines(side, track))
            .unwrap_or_default();
        if merged == lyric_track {
            out.lyrics.lines = typed;
            track_out.gpif_lyrics = Vec::new();
        } else {
            track_out.gpif_lyrics = typed;
        }
        let side_track = side_index.and_then(|t| side.tracks.get(t));
        for (measure_out, bar) in track_out.measures.iter_mut().zip(bar_origins) {
            let side_bar = match choice {
                Choice::Mine => bar.mine,
                Choice::Theirs => bar.theirs,
            };
            let side_measure = side_track
                .zip(side_bar)
                .and_then(|(t, b)| t.measures.get(b));
            for (voice_index, voice) in measure_out.voices.iter_mut().enumerate() {
                let side_voice = side_measure.and_then(|m| m.voices.get(voice_index));
                let same_beats = side_voice.is_some_and(|v| v.beats.len() == voice.beats.len());
                for (beat_index, beat) in voice.beats.iter_mut().enumerate() {
                    beat.lyrics = side_voice
                        .filter(|_| same_beats)
                        .and_then(|v| v.beats.get(beat_index))
                        .map(|b| b.lyrics.clone())
                        .unwrap_or_default();
                }
            }
        }
    }
}

macro_rules! merge_field {
    ($resolver:ident, $base:expr, $mine:expr, $theirs:expr, $out:expr, $field:ident, $label:expr) => {
        merge_field!(
            $resolver,
            $base,
            $mine,
            $theirs,
            $out,
            $field,
            $label,
            readable::readable_value
        )
    };
    ($resolver:ident, $base:expr, $mine:expr, $theirs:expr, $out:expr, $field:ident, $label:expr, $render:expr) => {{
        let value = $resolver.pick_rendered(
            &$base.$field,
            &$mine.$field,
            &$theirs.$field,
            || ConflictInfo {
                kind: ConflictKind::SongField,
                location: $label.to_owned(),
                detail: String::new(),
                bar: None,
                track: None,
                voice: None,
                beat: None,
            },
            detail_pair,
            $render,
        );
        $out.$field = value;
    }};
}

fn merge_song_fields(
    resolver: &mut Resolver<'_>,
    base: &GpSong,
    mine: &GpSong,
    theirs: &GpSong,
    out: &mut GpSong,
) {
    merge_field!(resolver, base, mine, theirs, out, name, "title");
    merge_field!(resolver, base, mine, theirs, out, subtitle, "subtitle");
    merge_field!(resolver, base, mine, theirs, out, artist, "artist");
    merge_field!(resolver, base, mine, theirs, out, album, "album");
    merge_field!(resolver, base, mine, theirs, out, words, "lyricist");
    merge_field!(resolver, base, mine, theirs, out, author, "composer");
    merge_field!(resolver, base, mine, theirs, out, date, "date");
    merge_field!(resolver, base, mine, theirs, out, copyright, "copyright");
    merge_field!(resolver, base, mine, theirs, out, writer, "tab author");
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        transcriber,
        "transcriber"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        instructions,
        "instructions"
    );
    merge_field!(resolver, base, mine, theirs, out, comments, "comments");
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        words_and_music,
        "words and music"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        page_header,
        "page header"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        page_footer,
        "page footer"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        first_page_header,
        "first page header"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        first_page_footer,
        "first page footer"
    );
    // Notes: merge the user's text without GuitarScore's stored sound block; the sound
    // merge writes the merged block back.
    let base_notes = plain_notes(base);
    let mine_notes = plain_notes(mine);
    let theirs_notes = plain_notes(theirs);
    out.notice = resolver.pick_described(
        &base_notes,
        &mine_notes,
        &theirs_notes,
        || ConflictInfo {
            kind: ConflictKind::SongField,
            location: "notes".to_owned(),
            detail: String::new(),
            bar: None,
            track: None,
            voice: None,
            beat: None,
        },
        detail_pair,
    );
    merge_field!(resolver, base, mine, theirs, out, tempo, "tempo");
    merge_field!(resolver, base, mine, theirs, out, hide_tempo, "hide tempo");
    merge_field!(resolver, base, mine, theirs, out, tempo_name, "tempo name");
    merge_field!(resolver, base, mine, theirs, out, key, "key");
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        triplet_feel,
        "triplet feel"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        sync_points,
        "sync points"
    );
    merge_field!(resolver, base, mine, theirs, out, anacrusis, "anacrusis");
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        orphan_tempos,
        "orphan tempos"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        backing_track_audio,
        "backing track audio"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        backing_track_audio_path,
        "backing track audio path"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        master_effect,
        "master effect"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        master_volume_pan,
        "master volume and pan"
    );
    // The master's points go with their bars: see `merge_master_points`.
    out.gpif_master_effects = resolver.pick_described(
        &base.master_effects_without_points(),
        &mine.master_effects_without_points(),
        &theirs.master_effects_without_points(),
        || song_field("master effect chain"),
        detail_pair,
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        gpif_audio_tracks,
        "audio tracks"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        gpif_score_views,
        "score views metadata"
    );
    merge_field!(resolver, base, mine, theirs, out, gpif_assets, "assets");
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        gpif_backing_track,
        "backing track"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        backing_track_enabled,
        "backing track enabled"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        backing_track_frame_padding,
        "backing track padding"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        gpif_tempo_text,
        "tempo text"
    );
    merge_field!(resolver, base, mine, theirs, out, page_setup, "page setup");
    // The multitrack line breaks (`score_systems_layout`) go with their bars: see
    // `merge_score_breaks`.
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        score_systems_default,
        "default systems layout"
    );
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        multi_voice,
        "multivoice mode"
    );
    merge_field!(resolver, base, mine, theirs, out, stylesheet, "stylesheet");
    merge_field!(
        resolver,
        base,
        mine,
        theirs,
        out,
        layout_configuration,
        "layout configuration"
    );
    // `version`, `clipboard` and the parser's cursors stay mine.
    let _: Result<(), ModelError> = Ok(());
}
