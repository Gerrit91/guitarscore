//! Comparing two songs: what a save-and-reload cycle (or a conversion) changed.
//!
//! Compares what the model exposes: song information, tracks (name, instrument, strings,
//! tuning), measure time signatures, and every beat (kind, length, beat effects) and note
//! (string, fret, kind, effects). Placeholder beats and empty voices are ignored, because
//! formats differ in how many voice slots they store. Not compared: data the model has no
//! accessors for (mix tables, grace notes, ...), and GuitarScore's own per-track sound
//! payload, which no Guitar Pro file stores (the app keeps it in the notes).

use std::fmt;

use crate::duration::Duration;
use crate::dynamics::Dynamic;
use crate::effects::{
    AccentKind, Bend, Harmonic, Legato, SlapKind, SlideKind, Stroke, StrokeDirection, StrokeKind,
    Vibrato, Whammy,
};
use crate::error::ModelError;
use crate::grace::Grace;
use crate::position::{MeasureIndex, VoiceIndex};
use crate::song::Song;
use crate::techniques::{Fade, Finger, Hand, TremoloSpeed, Trill};
use crate::views::{BeatKind, BeatView, MeasureView, NoteKind, NoteView, TrackView, VoiceView};

/// One difference between two songs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// Where: "song", "track 2", "track 1, measure 3, voice 1, beat 2", ...
    pub location: String,
    /// What differs, with both values.
    pub detail: String,
    /// The field that differs, in the code's own short words ("pan", "line break").
    pub what: String,
    /// The value before, without Rust's wrapper ("64" for `Some(64)`; "nothing" for
    /// `None`).
    pub before: String,
    /// The value after, like [`Difference::before`].
    pub after: String,
}

impl Difference {
    /// What differs in plain language ("stereo position" for `pan`), for a dialog.
    pub fn field(&self) -> &str {
        match self.what.as_str() {
            "pan" => "stereo position",
            "reverb" => "reverb send",
            "chorus" => "chorus send",
            "instrument program" => "instrument",
            "master mix" => "master volume and pan",
            "page setup" => "page setup",
            "line breaks of the multitrack view" => "line breaks of the multitrack view",
            other => other,
        }
    }

    /// The difference as one readable line: "Track 3 — stereo position: 64 became 105".
    pub fn readable(&self) -> String {
        format!(
            "{} — {}: {} became {}",
            capitalized(&self.location),
            self.field(),
            self.before,
            self.after
        )
    }

    /// What would be lost, in plain language: "Track 3 — stereo position".
    pub fn loss(&self) -> String {
        format!("{} — {}", capitalized(&self.location), self.field())
    }
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.detail)
    }
}

/// `text` with its first character uppercase, for a sentence ("track 3" -> "Track 3").
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A value as a person reads it: `Some(64)` is "64", `None` "nothing", a quoted string
/// without its quotes, `Ok(4/4)` as "4/4".
pub(crate) fn plain_value(debug: &str) -> String {
    let text = debug.trim();
    if let Some(inner) = text
        .strip_prefix("Some(")
        .and_then(|text| text.strip_suffix(')'))
    {
        return plain_value(inner);
    }
    if let Some(inner) = text
        .strip_prefix("Ok(")
        .and_then(|text| text.strip_suffix(')'))
    {
        return plain_value(inner);
    }
    if text == "None" {
        return "nothing".to_owned();
    }
    if let Some(inner) = text
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
    {
        return shorten(inner);
    }
    shorten(text)
}

/// `text` at most 120 characters, so one long value cannot fill a dialog.
pub(crate) fn shorten(text: &str) -> String {
    const MAX: usize = 120;
    if text.chars().count() <= MAX {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(MAX.saturating_sub(1)).collect();
    short.push('…');
    short
}

/// Everything that differs between `before` and `after`, in song order. Empty if the
/// compared content is equal.
pub fn differences(before: &Song, after: &Song) -> Vec<Difference> {
    let mut diff = Diffs(Vec::new());
    let song = "song";
    diff.check(song, "title", before.title(), after.title());
    diff.check(song, "subtitle", before.subtitle(), after.subtitle());
    diff.check(song, "artist", before.artist(), after.artist());
    diff.check(song, "album", before.album(), after.album());
    diff.check(song, "lyricist", before.lyricist(), after.lyricist());
    diff.check(song, "composer", before.composer(), after.composer());
    diff.check(song, "copyright", before.copyright(), after.copyright());
    diff.check(song, "tab author", before.tab_author(), after.tab_author());
    diff.check(
        song,
        "instructions",
        before.instructions(),
        after.instructions(),
    );
    // Empty lines at the very end of the notes say nothing (and one empty line alone is
    // stored as no notes at all in Guitar Pro 7): they are not compared.
    fn notes(song: &Song) -> Vec<&str> {
        let mut lines: Vec<&str> = song.notes().collect();
        while lines.last().is_some_and(|line| line.is_empty()) {
            lines.pop();
        }
        lines
    }
    diff.check(song, "notes", notes(before), notes(after));
    diff.check(song, "tempo", before.tempo(), after.tempo());
    diff.check(
        song,
        "measures",
        before.measure_count(),
        after.measure_count(),
    );
    diff.check(song, "tracks", before.track_count(), after.track_count());
    // A line break is a syllable break, whichever way it is written: GP3-5 files store
    // Windows' "\r\n", and an XML reader hands a GP6/GP7 file's "\r\n" back as "\n"
    // (Guitar Pro's own GP7 saves included), so the kind of line break is not compared.
    fn lyrics(song: &Song) -> Vec<(usize, crate::lyrics::LyricLine)> {
        let mut lines: Vec<(usize, crate::lyrics::LyricLine)> = (0..song.track_count())
            .flat_map(|track| {
                song.lyric_lines(crate::TrackIndex::new(track))
                    .into_iter()
                    .map(move |line| (track, line))
            })
            .collect();
        for (_, line) in &mut lines {
            if line.text.contains('\r') {
                line.text = line.text.replace("\r\n", "\n").replace('\r', "\n");
            }
            // Spaces and line breaks around a line say nothing, and no reader keeps them.
            line.text = line.text.trim_matches([' ', '\n']).to_owned();
        }
        lines.retain(|(_, line)| !line.text.is_empty());
        lines
    }
    diff.check(song, "lyrics", lyrics(before), lyrics(after));
    for (a, b) in before.tracks().zip(after.tracks()) {
        compare_track(&mut diff, &a, &b);
    }
    diff.check(
        "song",
        "tempo changes",
        TempoLine::of(before),
        TempoLine::of(after),
    );
    // Song-wide measure headers: tempo changes, signatures, markers and repeats.
    let measures = before.measure_count().max(after.measure_count());
    for index in 0..measures {
        let measure = MeasureIndex::new(index);
        let at = format!("measure {}", index.saturating_add(1));
        diff.check(
            &at,
            "section",
            before.section(measure),
            after.section(measure),
        );
        diff.check(
            &at,
            "tempo's note",
            before.tempo_mark(measure),
            after.tempo_mark(measure),
        );
        // Measure 1's tempo is the song's initial tempo, compared above; a redundant
        // header value there is not a difference.
        if index > 0 {
            diff.check(
                &at,
                "tempo change",
                before.tempo_change(measure),
                after.tempo_change(measure),
            );
        }
        diff.check(
            &at,
            "key signature",
            before.key_signature(measure),
            after.key_signature(measure),
        );
        diff.check(&at, "repeat", before.repeat(measure), after.repeat(measure));
        diff.check(&at, "feel", before.feel(measure), after.feel(measure));
        diff.check(
            &at,
            "fermata",
            before.fermatas(measure),
            after.fermatas(measure),
        );
    }
    diff.0
}

/// Collects differences; `check` records one if the two values differ.
struct Diffs(Vec<Difference>);

impl Diffs {
    fn check<T: PartialEq + fmt::Debug>(&mut self, location: &str, what: &str, a: T, b: T) {
        if a != b {
            let before = format!("{a:?}");
            let after = format!("{b:?}");
            self.0.push(Difference {
                location: location.to_owned(),
                detail: format!("{what} {before} became {after}"),
                what: what.to_owned(),
                before: plain_value(&before),
                after: plain_value(&after),
            });
        }
    }
}

fn compare_track(diff: &mut Diffs, a: &TrackView<'_>, b: &TrackView<'_>) {
    let at = a.index().to_string();
    diff.check(&at, "name", a.name(), b.name());
    diff.check(&at, "instrument", a.instrument_kind(), b.instrument_kind());
    // A track without an instrument name (GP3-5 have none) gets one in Guitar Pro 7
    // ("Drums" for a kit), which it must write: a name gained is nothing lost.
    if a.instrument_name().is_some() {
        diff.check(
            &at,
            "instrument name",
            a.instrument_name(),
            b.instrument_name(),
        );
    }
    diff.check(&at, "strings", a.string_count(), b.string_count());
    diff.check(&at, "tuning", a.tuning().ok(), b.tuning().ok());
    diff.check(&at, "capo", a.capo().ok(), b.capo().ok());
    diff.check(
        &at,
        "written pitch",
        a.notation_transposition(),
        b.notation_transposition(),
    );
    // GuitarScore's own playback transposition is not in the Guitar Pro format; the app
    // keeps it in the song's notes (like the mixer's settings), so it is not compared
    // here.
    diff.check(
        &at,
        "tuning name",
        a.tuning_name().ok(),
        b.tuning_name().ok(),
    );
    diff.check(&at, "measures", a.measures().len(), b.measures().len());
    for (ma, mb) in a.measures().zip(b.measures()) {
        compare_measure(diff, &at, &ma, &mb);
    }
    // The staves after the first (a piano's bass), which older formats cannot hold.
    diff.check(&at, "staves", a.staff_count(), b.staff_count());
    for (sa, sb) in a.all_staves().zip(b.all_staves()).skip(1) {
        let at = format!("{at}, {}", sa.index());
        diff.check(&at, "tuning", sa.note_tuning().ok(), sb.note_tuning().ok());
        diff.check(&at, "capo", sa.capo_fret(), sb.capo_fret());
        diff.check(&at, "measures", sa.measures().len(), sb.measures().len());
        for (ma, mb) in sa.measures().zip(sb.measures()) {
            compare_measure(diff, &at, &ma, &mb);
        }
    }
}

fn compare_measure(diff: &mut Diffs, track: &str, a: &MeasureView<'_>, b: &MeasureView<'_>) {
    let at = format!("{track}, {}", a.index());
    diff.check(
        &at,
        "time signature",
        a.time_signature().ok(),
        b.time_signature().ok(),
    );
    let count = a.voices().len().max(b.voices().len());
    for index in (0..count).map(VoiceIndex::new) {
        let beats_a = beats(a.voice(index));
        let beats_b = beats(b.voice(index));
        let at = format!("{at}, {index}");
        diff.check(&at, "beats", beats_a.len(), beats_b.len());
        for (number, (ba, bb)) in (1_usize..).zip(beats_a.iter().zip(&beats_b)) {
            compare_beat(diff, &format!("{at}, beat {number}"), ba, bb);
        }
    }
}

/// What is compared of a beat: kind, length, beat effects and its notes (by string).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BeatContent {
    pub(crate) kind: BeatKind,
    pub(crate) grace: bool,
    pub(crate) grace_on_beat: bool,
    pub(crate) duration: Result<Duration, ModelError>,
    pub(crate) pick_stroke: Option<StrokeDirection>,
    pub(crate) brush_stroke: Option<Stroke>,
    pub(crate) slap: Option<SlapKind>,
    pub(crate) fade: Option<Fade>,
    pub(crate) hairpin: Option<crate::Hairpin>,
    pub(crate) wah: Option<crate::Wah>,
    pub(crate) barre: Option<crate::Barre>,
    pub(crate) golpe: Option<crate::Golpe>,
    pub(crate) highlight: Option<crate::Highlight>,
    pub(crate) slashed: bool,
    pub(crate) timer: bool,
    pub(crate) octave: Option<crate::OctaveSign>,
    pub(crate) whammy_bar: Option<Whammy>,
    pub(crate) whammy_shape: Option<crate::WhammyShape>,
    pub(crate) legato: Option<Legato>,
    pub(crate) vibrato: Option<Vibrato>,
    pub(crate) arpeggio: Option<Stroke>,
    pub(crate) dead_slapped: bool,
    pub(crate) rasgueado: Option<crate::Rasgueado>,
    pub(crate) text: String,
    /// Guitar Pro's design mode: how far the beat's column is moved, in staff spaces.
    pub(crate) spacing: Option<f32>,
    pub(crate) beam: crate::BeamJoin,
    pub(crate) stem_up: Option<bool>,
    pub(crate) notes: Vec<NoteContent>,
}

/// What is compared of a note: position, kind and every effect the model exposes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NoteContent {
    pub(crate) string: Option<u8>,
    pub(crate) fret: Option<i16>,
    pub(crate) kind: NoteKind,
    pub(crate) hammer: bool,
    pub(crate) bend: Option<Bend>,
    pub(crate) slides: Vec<SlideKind>,
    pub(crate) harmonic: Option<Harmonic>,
    pub(crate) ghost: bool,
    pub(crate) accent: Option<AccentKind>,
    pub(crate) palm_mute: bool,
    pub(crate) let_ring: bool,
    pub(crate) staccato: bool,
    pub(crate) trill: Option<Trill>,
    pub(crate) ornament: Option<crate::Ornament>,
    pub(crate) spelling: Option<&'static str>,
    pub(crate) tremolo_picking: Option<TremoloSpeed>,
    pub(crate) vibrato: Option<Vibrato>,
    pub(crate) grace: Option<Grace>,
    pub(crate) dynamic: Dynamic,
    pub(crate) fingers: (Option<Finger>, Option<Finger>),
    pub(crate) left_hand_tap: bool,
    pub(crate) string_number: bool,
    pub(crate) highlight: Option<crate::Highlight>,
}

impl NoteContent {
    pub(crate) fn of(note: &NoteView<'_>) -> Self {
        NoteContent {
            string: note.string().ok().map(|s| s.get()),
            fret: note.steps_from_open(),
            kind: note.kind(),
            hammer: note.is_hammer(),
            bend: note.bend(),
            slides: note.slides().collect(),
            harmonic: note.harmonic(),
            ghost: note.is_ghost(),
            accent: note.accent(),
            palm_mute: note.is_palm_muted(),
            let_ring: note.is_let_ring(),
            staccato: note.is_staccato(),
            trill: note.trill(),
            ornament: note.ornament(),
            spelling: note.own_spelling(),
            tremolo_picking: note.tremolo_speed(),
            vibrato: note.vibrato(),
            grace: note.grace(),
            dynamic: note.dynamic(),
            fingers: (note.finger(Hand::Left), note.finger(Hand::Right)),
            left_hand_tap: note.is_left_hand_tapped(),
            string_number: note.shows_string_number(),
            highlight: note.highlight(),
        }
    }
}

/// The content of one beat (its kind, length, beat effects and notes, notes sorted by
/// string).
pub(crate) fn beat_content(beat: &BeatView<'_>) -> BeatContent {
    let mut notes: Vec<NoteContent> = beat.notes().map(|n| NoteContent::of(&n)).collect();
    notes.sort_by_key(|note| note.string);
    // The notes of a grace beat read from a file repeat what the beat says; only when it
    // is played is told there alone.
    let grace = beat.is_grace().then(|| {
        let on_beat = notes.first().and_then(|note| note.grace);
        for note in &mut notes {
            note.grace = None;
        }
        on_beat.is_some_and(|grace| grace.on_beat)
    });
    BeatContent {
        kind: beat.kind(),
        grace: grace.is_some(),
        grace_on_beat: grace == Some(true),
        duration: beat.duration(),
        pick_stroke: beat.pick_stroke(),
        brush_stroke: beat.stroke(StrokeKind::Brush),
        slap: beat.slap(),
        fade: beat.fade(),
        hairpin: beat.hairpin(),
        wah: beat.wah(),
        barre: beat.barre(),
        golpe: beat.golpe(),
        highlight: beat.highlight(),
        slashed: beat.is_slashed(),
        timer: beat.has_timer(),
        octave: beat.octave(),
        whammy_bar: beat.whammy_bar(),
        whammy_shape: beat.whammy_shape(),
        legato: beat.legato(),
        vibrato: beat.vibrato(),
        arpeggio: beat.stroke(StrokeKind::Arpeggio),
        dead_slapped: beat.is_dead_slapped(),
        rasgueado: beat.rasgueado(),
        text: beat.text().to_owned(),
        spacing: beat.spacing(),
        beam: beat.beam_join(),
        stem_up: beat.user_stem_up(),
        notes,
    }
}

/// The non-placeholder beats of a voice; a missing voice has none.
pub(crate) fn beats(voice: Option<VoiceView<'_>>) -> Vec<BeatContent> {
    let Some(voice) = voice else {
        return Vec::new();
    };
    voice
        .beats()
        .filter(|b| b.kind() != BeatKind::Empty)
        .map(|beat| beat_content(&beat))
        .collect()
}

/// Records each field of two beats that differs, then each note's.
fn compare_beat(diff: &mut Diffs, at: &str, a: &BeatContent, b: &BeatContent) {
    diff.check(at, "kind", a.kind, b.kind);
    diff.check(at, "grace beat", a.grace, b.grace);
    diff.check(at, "grace on the beat", a.grace_on_beat, b.grace_on_beat);
    diff.check(at, "length", &a.duration, &b.duration);
    diff.check(at, "pick stroke", a.pick_stroke, b.pick_stroke);
    diff.check(at, "brush stroke", a.brush_stroke, b.brush_stroke);
    diff.check(at, "slap", a.slap, b.slap);
    diff.check(at, "fade", a.fade, b.fade);
    diff.check(at, "hairpin", a.hairpin, b.hairpin);
    diff.check(at, "wah", a.wah, b.wah);
    diff.check(at, "barre", a.barre, b.barre);
    diff.check(at, "golpe", a.golpe, b.golpe);
    diff.check(at, "highlight", a.highlight, b.highlight);
    diff.check(at, "slashed", a.slashed, b.slashed);
    diff.check(at, "timer", a.timer, b.timer);
    diff.check(at, "octave sign", a.octave, b.octave);
    diff.check(at, "arpeggio", a.arpeggio, b.arpeggio);
    diff.check(at, "dead slapped", a.dead_slapped, b.dead_slapped);
    diff.check(at, "rasgueado", a.rasgueado, b.rasgueado);
    diff.check(at, "text", &a.text, &b.text);
    diff.check(at, "beat offset", a.spacing, b.spacing);
    diff.check(at, "beam", a.beam, b.beam);
    diff.check(at, "stem direction", a.stem_up, b.stem_up);
    diff.check(at, "whammy bar", a.whammy_bar, b.whammy_bar);
    if a.whammy_bar == b.whammy_bar {
        diff.check(at, "whammy shape", &a.whammy_shape, &b.whammy_shape);
    }
    diff.check(at, "legato", a.legato, b.legato);
    diff.check(at, "vibrato", a.vibrato, b.vibrato);
    diff.check(at, "notes", a.notes.len(), b.notes.len());
    for (na, nb) in a.notes.iter().zip(&b.notes) {
        let at = match na.string {
            Some(string) => format!("{at}, string {string}"),
            None => format!("{at}, note"),
        };
        diff.check(&at, "string", na.string, nb.string);
        diff.check(&at, "fret", na.fret, nb.fret);
        diff.check(&at, "kind", na.kind, nb.kind);
        diff.check(&at, "hammer-on/pull-off", na.hammer, nb.hammer);
        diff.check(&at, "bend", na.bend, nb.bend);
        diff.check(&at, "slides", &na.slides, &nb.slides);
        diff.check(&at, "harmonic", na.harmonic, nb.harmonic);
        diff.check(&at, "ghost note", na.ghost, nb.ghost);
        diff.check(&at, "highlight", na.highlight, nb.highlight);
        diff.check(&at, "accent", na.accent, nb.accent);
        diff.check(&at, "palm mute", na.palm_mute, nb.palm_mute);
        diff.check(&at, "let ring", na.let_ring, nb.let_ring);
        diff.check(&at, "staccato", na.staccato, nb.staccato);
        diff.check(&at, "trill", na.trill, nb.trill);
        diff.check(&at, "ornament", na.ornament, nb.ornament);
        diff.check(&at, "accidental", na.spelling, nb.spelling);
        diff.check(
            &at,
            "tremolo picking",
            na.tremolo_picking,
            nb.tremolo_picking,
        );
        diff.check(&at, "vibrato", na.vibrato, nb.vibrato);
        diff.check(&at, "grace note", na.grace, nb.grace);
        diff.check(&at, "fingering", na.fingers, nb.fingers);
        diff.check(&at, "left-hand tap", na.left_hand_tap, nb.left_hand_tap);
        diff.check(&at, "string number", na.string_number, nb.string_number);
        diff.check(&at, "dynamic", na.dynamic, nb.dynamic);
    }
}

/// The tempo changes after the song's start, as a report shows them.
#[derive(PartialEq)]
struct TempoLine(Vec<gscore_gp::TempoPoint>);

impl TempoLine {
    fn of(song: &Song) -> Self {
        let mut points = song.tempo_points();
        // The first measure's tempo is the song's, compared on its own.
        points.retain(|point| point.tick > 0 || point.gradual);
        // The notes they count are compared with the bars and beats.
        for point in &mut points {
            point.mark = gscore_gp::TempoMark::default();
        }
        TempoLine(points)
    }
}

impl fmt::Debug for TempoLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let show = |point: &gscore_gp::TempoPoint| {
            let gradual = if point.gradual { " gradual" } else { "" };
            let hidden = if point.hidden { " hidden" } else { "" };
            let quarters = point.tick as f64 / 960.0;
            format!(
                "{} at {quarters}{gradual}{hidden} {}",
                point.tempo, point.name
            )
        };
        f.debug_list().entries(self.0.iter().map(show)).finish()
    }
}

/// The clef `measure` of `track` is drawn in; a bar that names none has its strings' own.
pub(crate) fn shown_clef(track: &TrackView<'_>, measure: &MeasureView<'_>) -> Option<crate::Clef> {
    if track.is_percussion() {
        return None;
    }
    let strings = track.note_tuning().ok().flatten()?;
    let lowest = strings.iter().map(|string| string.pitch.get()).min()?;
    let usual = crate::Clef::for_lowest_string(i8::try_from(lowest).unwrap_or(i8::MAX));
    Some(measure.clef().unwrap_or(usual))
}

/// Settings that a save-and-reload may lose even when the musical content is kept: track
/// color, mute, solo, volume, pan, shown staves and whether the track is shown in all
/// tracks, and the master mix. The Guitar Pro 7 writer does not store all of them,
/// so the save path reports these before it writes (`docs/gaps.md`).
pub fn settings_differences(before: &Song, after: &Song) -> Vec<Difference> {
    let mut diff = Diffs(Vec::new());
    diff.check(
        "song",
        "master mix",
        before.master_mix(),
        after.master_mix(),
    );
    let master = |song: &Song| {
        [crate::MixTarget::Volume, crate::MixTarget::Pan].map(|target| song.master_points(target))
    };
    diff.check(
        "song",
        "master volume and pan changes",
        master(before),
        master(after),
    );
    diff.check(
        "song",
        "page setup",
        before.page_setup(),
        after.page_setup(),
    );
    diff.check(
        "song",
        "header and footer texts",
        before.page_texts(),
        after.page_texts(),
    );
    diff.check(
        "song",
        "line breaks of the multitrack view",
        before.score_line_breaks(),
        after.score_line_breaks(),
    );
    for index in 0..before.measure_count().max(after.measure_count()) {
        let measure = MeasureIndex::new(index);
        diff.check(
            &format!("song, {measure}"),
            "bar width",
            before.song_measure_scale(measure),
            after.song_measure_scale(measure),
        );
    }
    for (a, b) in before.tracks().zip(after.tracks()) {
        let at = a.index().to_string();
        diff.check(
            &at,
            "bars per line",
            a.bars_per_system(),
            b.bars_per_system(),
        );
        for (old, new) in a.measures().zip(b.measures()) {
            diff.check(
                &format!("{at}, {}", old.index()),
                "line break",
                old.system_break(),
                new.system_break(),
            );
            diff.check(
                &format!("{at}, {}", old.index()),
                "clef",
                shown_clef(&a, &old),
                shown_clef(&b, &new),
            );
            diff.check(
                &format!("{at}, {}", old.index()),
                "volume and pan changes",
                before.mix_points(a.index(), old.index()),
                after.mix_points(b.index(), new.index()),
            );
            diff.check(
                &format!("{at}, {}", old.index()),
                "sustain pedal",
                before.pedal_marks(a.index(), old.index()),
                after.pedal_marks(b.index(), new.index()),
            );
            diff.check(
                &format!("{at}, {}", old.index()),
                "bar width",
                old.display_scale(),
                new.display_scale(),
            );
        }
        let sounds = |song: &Song, track| {
            let entries = song.sound_entries(track);
            let sounds = entries.into_iter().skip(1);
            sounds
                .map(|entry| (entry.name, entry.program))
                .collect::<Vec<_>>()
        };
        diff.check(
            &at,
            "sounds",
            sounds(before, a.index()),
            sounds(after, b.index()),
        );
        diff.check(&at, "color", a.color(), b.color());
        diff.check(&at, "symbol", a.symbol(), b.symbol());
        diff.check(&at, "staves", a.staves(), b.staves());
        diff.check(&at, "short name", a.short_name(), b.short_name());
        diff.check(&at, "shown in all tracks", a.is_visible(), b.is_visible());
        diff.check(&at, "let ring throughout", a.lets_ring(), b.lets_ring());
        diff.check(&at, "mute", a.is_muted(), b.is_muted());
        diff.check(&at, "solo", a.is_soloed(), b.is_soloed());
        let sound = |song: &Song, track| song.track_sound(track);
        let old = sound(before, a.index());
        let new = sound(after, b.index());
        diff.check(
            &at,
            "instrument program",
            old.map(|sound| sound.program),
            new.map(|sound| sound.program),
        );
        diff.check(
            &at,
            "volume",
            old.map(|sound| sound.volume),
            new.map(|sound| sound.volume),
        );
        diff.check(
            &at,
            "pan",
            old.map(|sound| sound.pan),
            new.map(|sound| sound.pan),
        );
        diff.check(
            &at,
            "reverb",
            old.map(|sound| sound.reverb),
            new.map(|sound| sound.reverb),
        );
        diff.check(
            &at,
            "chorus",
            old.map(|sound| sound.chorus),
            new.map(|sound| sound.chorus),
        );
    }
    diff.0
}

impl Song {
    /// What a song read from an older format has that a `.gp` file has no place for, in a
    /// few words each ("equalizers"); only what differs from Guitar Pro's defaults.
    pub fn lost_in_gp7(&self) -> Vec<&'static str> {
        self.inner().lost_in_gp7()
    }
}

/// What Guitar Pro 7 (`.gp`) has no place for in `song`, as the differences its save would
/// read back with: a limit of the format, not of the writer. Empty for most songs.
///
/// Tremolo picking is a note's effect in GP3-5 but a beat's in GP6/GP7: a chord with it
/// on some of its notes (or at different speeds) comes back with the first such note's
/// speed on every note, as in Guitar Pro 7's own conversion.
pub fn gp7_format_losses(song: &Song) -> Vec<Difference> {
    fn beat_tremolo(beat: &gscore_gp::Beat) -> Option<gscore_gp::TremoloPickingEffect> {
        let value = beat
            .notes
            .iter()
            .find_map(|note| note.effect.tremolo_picking.as_ref())?
            .duration
            .value;
        Some(gscore_gp::TremoloPickingEffect {
            duration: gscore_gp::Duration {
                value,
                ..gscore_gp::Duration::default()
            },
        })
    }
    fn mixed(beat: &gscore_gp::Beat) -> bool {
        let speed = |note: &gscore_gp::Note| {
            note.effect
                .tremolo_picking
                .as_ref()
                .map(|tremolo| tremolo.duration.value)
        };
        beat.notes
            .first()
            .is_some_and(|first| beat.notes.iter().any(|note| speed(note) != speed(first)))
    }
    /// Whether the chord's grace notes before the beat, or on it, have different speeds: in
    /// GP7 they are one beat with one length, the first one's.
    fn mixed_graces(beat: &gscore_gp::Beat) -> bool {
        [false, true].into_iter().any(|on_beat| {
            let graces = beat
                .notes
                .iter()
                .filter_map(|note| note.effect.grace.as_ref());
            let mut speeds = graces
                .filter(|grace| grace.is_on_beat == on_beat)
                .map(|grace| gscore_gp::grace_value(grace.duration));
            speeds
                .next()
                .is_some_and(|first| speeds.any(|speed| speed != first))
        })
    }
    fn even_graces(beat: &mut gscore_gp::Beat) {
        for on_beat in [false, true] {
            let graces = beat.notes.iter_mut();
            let mut graces = graces
                .filter_map(|note| note.effect.grace.as_mut())
                .filter(|grace| grace.is_on_beat == on_beat);
            if let Some(first) = graces.next().map(|grace| grace.duration) {
                graces.for_each(|grace| grace.duration = first);
            }
        }
    }
    let beats = |song: &Song| -> bool {
        song.inner().tracks.iter().any(|track| {
            track.measures.iter().any(|measure| {
                measure
                    .voices
                    .iter()
                    .any(|voice| voice.beats.iter().any(|b| mixed(b) || mixed_graces(b)))
            })
        })
    };
    if !beats(song) {
        return Vec::new();
    }
    let mut limited = song.clone();
    for track in &mut limited.inner_mut().tracks {
        for measure in &mut track.measures {
            for voice in &mut measure.voices {
                for beat in &mut voice.beats {
                    even_graces(beat);
                    if !mixed(beat) {
                        continue;
                    }
                    let tremolo = beat_tremolo(beat);
                    for note in &mut beat.notes {
                        note.effect.tremolo_picking = tremolo.clone();
                    }
                }
            }
        }
    }
    differences(song, &limited)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::position::TrackIndex;

    #[test]
    fn a_difference_reads_in_plain_language_without_rust_wrappers() {
        let mut before = Song::new_score().unwrap();
        let mut after = before.clone();
        let _ = before.set_track_pan(TrackIndex::new(0), 64).unwrap();
        let _ = before.set_track_reverb(TrackIndex::new(0), 43).unwrap();
        let _ = after.set_track_pan(TrackIndex::new(0), 105).unwrap();
        let _ = after.set_track_reverb(TrackIndex::new(0), 11).unwrap();

        let differences = settings_differences(&before, &after);
        let pan = differences
            .iter()
            .find(|difference| difference.what == "pan")
            .expect("the pan differs");
        assert_eq!(pan.field(), "stereo position");
        assert_eq!(pan.before, "64");
        assert_eq!(pan.after, "105");
        assert_eq!(pan.readable(), "Track 1 — stereo position: 64 became 105");
        assert!(!pan.readable().contains("Some"), "{}", pan.readable());
        assert_eq!(pan.loss(), "Track 1 — stereo position");
    }

    #[test]
    fn lyrics_differing_only_in_their_line_breaks_are_equal() {
        let mut before = Song::new_score().unwrap();
        let mut after = before.clone();
        let start = MeasureIndex::new(0);
        let _ = before
            .set_lyric_line(before.lyric_track(), 0, start, "Last night\r\nI dreamt\rof")
            .unwrap();
        let _ = after
            .set_lyric_line(after.lyric_track(), 0, start, "Last night\nI dreamt\nof")
            .unwrap();
        assert!(differences(&before, &after).is_empty());
        // Other text still counts.
        let _ = after
            .set_lyric_line(after.lyric_track(), 0, start, "Last night\nI dreamed\nof")
            .unwrap();
        assert_eq!(differences(&before, &after).len(), 1);
    }
}
