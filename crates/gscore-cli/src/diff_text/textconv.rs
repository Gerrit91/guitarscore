//! Stable text of one song for git's `textconv` driver (`gscore-cli diff-text`).
//!
//! One block per bar and track: a header line, the bar's beats in words, then its ASCII
//! tablature. Song information and track headers come first; GuitarScore's sound block and
//! one-line summaries come last. The text depends only on the music and sound, not on the
//! file format or path, so reading, saving and reading again gives the same text.

use gscore_layout::ascii_tab;
use gscore_model::{
    BarNumbers, BeatKind, Duration, Fraction, LyricPlace, MeasureIndex, MixTarget, Song, TabRhythm,
    TimeSignature, TrackIndex,
};

use super::beat::{beat_position_words, describe_beat};

/// Width passed to the ASCII tab renderer for a single bar (a single bar is never wrapped).
const TAB_WIDTH: usize = 10_000;

/// Renders a song as stable, line-oriented text for `git diff` on `.gp` files.
pub(crate) fn render_song_text(song: &Song) -> String {
    let mut out = String::new();
    push_song_info(&mut out, song);
    push_track_headers(&mut out, song);
    push_bars(&mut out, song);
    push_sound(&mut out, song);
    push_summaries(&mut out, song);
    out
}

fn one_line(text: &str) -> String {
    text.replace('\r', "").replace('\n', "\\n")
}

fn push_song_info(out: &mut String, song: &Song) {
    out.push_str("song\n");
    let fields = [
        ("title", song.title()),
        ("subtitle", song.subtitle()),
        ("artist", song.artist()),
        ("album", song.album()),
        ("lyricist", song.lyricist()),
        ("composer", song.composer()),
        ("copyright", song.copyright()),
        ("tab_author", song.tab_author()),
        ("instructions", song.instructions()),
    ];
    for (name, value) in fields {
        out.push_str(&format!("  {name} = {}\n", one_line(value)));
    }
    out.push_str(&format!("  tempo = {}\n", song.tempo()));
    for (what, target) in [("volume", MixTarget::Volume), ("pan", MixTarget::Pan)] {
        if !song.written_master_points(target).is_empty() {
            let points = gscore_model::diff::master_points_text(song, target);
            out.push_str(&format!("  master {what} changes = {points}\n"));
        }
    }
    // Notes carry GuitarScore's own sound block in `::GS` lines; the sound block is shown
    // decoded in its own section, so the raw lines are left out here.
    let mut notes: Vec<String> = song
        .notes()
        .map(|line| line.trim_end_matches('\r').to_owned())
        .filter(|line| !line.starts_with("::GS"))
        .collect();
    while notes.last().is_some_and(String::is_empty) {
        notes.pop();
    }
    for line in notes {
        out.push_str(&format!("  notes = {line}\n"));
    }
    out.push('\n');
}

fn push_track_headers(out: &mut String, song: &Song) {
    for track in song.tracks() {
        let index = track.index().get();
        out.push_str(&format!(
            "track {}: {}\n",
            index.saturating_add(1),
            daily_line(track.name())
        ));
        out.push_str(&format!(
            "  instrument = {} ({})\n",
            track.instrument_name().unwrap_or("?"),
            instrument_kind_name(track.instrument_kind())
        ));
        let tuning = match (track.tuning(), track.tuning_name()) {
            (Ok(Some(strings)), Ok(name)) => {
                let pitches: Vec<String> =
                    strings.iter().rev().map(|s| s.pitch.to_string()).collect();
                match name {
                    Some(name) => format!("{} ({name})", pitches.join(" ")),
                    None => pitches.join(" "),
                }
            }
            (Ok(None), _) => "none".to_owned(),
            (Err(error), _) | (Ok(Some(_)), Err(error)) => format!("<{error}>"),
        };
        out.push_str(&format!("  tuning = {tuning}\n"));
        out.push_str(&format!(
            "  capo = {}\n",
            track
                .capo()
                .map_or_else(|_| "?".to_owned(), |c| c.to_string())
        ));
        out.push_str(&format!("  transpose = {}\n", track.transposition()));
        let (chromatic, octave) = track.notation_transposition();
        out.push_str(&format!(
            "  written notes sound = {chromatic:+} semitones, {octave:+} octaves\n"
        ));
        if let Some(sound) = song.track_sound(TrackIndex::new(index)) {
            out.push_str(&format!(
                "  program = {}\n  volume = {}\n  pan = {}\n  reverb = {}\n  chorus = {}\n",
                sound.program, sound.volume, sound.pan, sound.reverb, sound.chorus
            ));
        }
        let entries = song.sound_entries(TrackIndex::new(index));
        out.push_str(&format!("  sounds = {}\n", entries.len()));
        for (sound_index, entry) in entries.iter().enumerate() {
            out.push_str(&format!(
                "  sound {} = {} | program {} | role {} | path {}\n",
                sound_index.saturating_add(1),
                one_line(&entry.name),
                entry
                    .program
                    .map_or_else(|| "?".to_owned(), |p| p.to_string()),
                one_line(entry.role.as_deref().unwrap_or("")),
                one_line(&entry.path),
            ));
        }
    }
    out.push('\n');
}

fn daily_line(text: &str) -> String {
    one_line(text.trim())
}

fn instrument_kind_name(kind: gscore_model::InstrumentKind) -> &'static str {
    match kind {
        gscore_model::InstrumentKind::Strings => "strings",
        gscore_model::InstrumentKind::Drums => "drums",
        gscore_model::InstrumentKind::Other => "other",
    }
}

fn push_bars(out: &mut String, song: &Song) {
    let tracks: Vec<_> = song.tracks().collect();
    let tempos = song.tempo_changes();
    for bar in 0..song.measure_count() {
        let measure_index = MeasureIndex::new(bar);
        let header = bar_header(song, &tempos, measure_index, bar);
        for track in &tracks {
            let track_index = track.index();
            let Some(measure) = track.measure(measure_index) else {
                continue;
            };
            out.push_str(&format!(
                "{} | track {}: {}\n",
                header,
                track_index.get().saturating_add(1),
                daily_line(track.name())
            ));
            let signature = measure.time_signature().ok();
            push_beats(out, &measure, signature);
            for switch in song.sound_switches(track_index, measure_index) {
                let sound_name = song
                    .sound_entries(track_index)
                    .get(switch.sound)
                    .map(|entry| one_line(&entry.name))
                    .unwrap_or_default();
                let position = if switch.position.is_finite() {
                    switch.position.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                out.push_str(&format!(
                    "  switch at {:.0}% = sound {} ({sound_name})\n",
                    position * 100.0,
                    switch.sound.saturating_add(1)
                ));
            }
            for point in song.mix_points(track_index, measure_index) {
                let what = match point.target {
                    MixTarget::Volume => "volume",
                    MixTarget::Pan => "pan",
                };
                let gradual = if point.gradual { ", gradual" } else { "" };
                out.push_str(&format!(
                    "  {what} at {:.0}% = {}{gradual}\n",
                    point.position * 100.0,
                    point.value
                ));
            }
            for (position, down) in song.pedal_marks(track_index, measure_index) {
                let state = if down { "down" } else { "up" };
                out.push_str(&format!(
                    "  sustain pedal at {:.0}% = {state}\n",
                    position * 100.0
                ));
            }
            push_tab_for_bar(out, song, track_index, bar);
            out.push('\n');
        }
    }
}

fn bar_header(
    song: &Song,
    tempos: &[gscore_model::TempoChange],
    measure: MeasureIndex,
    bar: usize,
) -> String {
    let mut parts: Vec<String> = vec![format!("bar {}", bar.saturating_add(1))];
    let signature = song
        .tracks()
        .next()
        .and_then(|track| track.measure(measure))
        .and_then(|measure| measure.time_signature().ok());
    if let Some(signature) = signature {
        parts.push(signature.to_string());
    }
    if let Some(tempo) = song.tempo_change(measure)
        && (bar > 0 || tempo != song.tempo())
    {
        parts.push(format!("tempo {tempo}"));
    }
    for change in tempos.iter().filter(|change| change.measure == measure) {
        let at = f32::from(change.place) / 10.0;
        match (change.place, change.gradual) {
            (0, true) => parts.push("tempo gradual".to_owned()),
            (0, false) => {}
            (_, true) => parts.push(format!("tempo at {at:.0}% {}, gradual", change.tempo)),
            (_, false) => parts.push(format!("tempo at {at:.0}% {}", change.tempo)),
        }
    }
    if let Some(section) = song.section(measure) {
        parts.push(format!("section {}", one_line(section.title.trim())));
    }
    if let Some(repeat) = song.repeat(measure) {
        if repeat.start {
            parts.push("repeat start".to_owned());
        }
        if let Some(times) = repeat.end_repeats {
            parts.push(format!("repeat end x{times}"));
        }
        if repeat.endings != 0 {
            parts.push(format!("endings {}", repeat.endings));
        }
    }
    if song.free_time(measure) == Some(true) {
        parts.push("free time".to_owned());
    }
    if song.double_bar(measure) == Some(true) {
        parts.push("double bar".to_owned());
    }
    if let Some(feel) = song.feel(measure)
        && feel != gscore_model::Feel::None
    {
        parts.push(format!("feel {}", feel.id()));
    }
    for (fermata, at) in song.fermatas(measure) {
        // At the bar's start as before; elsewhere with where (whole notes in).
        if at == Duration::ZERO {
            parts.push(format!("fermata {}", fermata.id()));
        } else {
            parts.push(format!(
                "fermata {} at {}/{}",
                fermata.id(),
                at.numerator(),
                at.denominator()
            ));
        }
    }
    let directions = song.directions(measure);
    if !directions.is_empty() {
        let ids: Vec<&str> = directions.iter().map(|d| d.id()).collect();
        parts.push(format!("directions {}", ids.join(",")));
    }
    parts.join(" | ")
}

fn push_beats(
    out: &mut String,
    measure: &gscore_model::MeasureView<'_>,
    signature: Option<TimeSignature>,
) {
    let voices: Vec<_> = measure.voices().filter(|v| !v.is_empty()).collect();
    let multiple = voices.len() > 1;
    for voice in voices {
        if multiple {
            out.push_str(&format!(
                "  voice {}:\n",
                voice.index().get().saturating_add(1)
            ));
        }
        let indent = if multiple { "    " } else { "  " };
        let mut onset = Duration::ZERO;
        for (index, beat) in voice.beats().enumerate() {
            if beat.kind() == BeatKind::Empty {
                continue;
            }
            let position = beat_position_words(Fraction::of(onset), signature, index);
            out.push_str(&format!("{indent}{position}: {}\n", describe_beat(&beat)));
            if !beat.is_grace()
                && let Ok(duration) = beat.duration()
                && let Ok(next) = onset.checked_add(duration)
            {
                onset = next;
            }
        }
    }
}

fn push_tab_for_bar(out: &mut String, song: &Song, track: TrackIndex, bar: usize) {
    let tab = match ascii_tab::render_range(song, track, bar, bar.saturating_add(1), TAB_WIDTH) {
        Ok(text) => text,
        Err(error) => format!("(cannot draw bar: {error})\n"),
    };
    for line in tab.lines() {
        out.push_str(&format!("  {line}\n"));
    }
}

fn push_sound(out: &mut String, song: &Song) {
    out.push_str("sound\n");
    let lines = gscore_sound_state::sound_text(song);
    if lines.is_empty() {
        out.push_str("  (none)\n");
    } else {
        for line in lines {
            out.push_str(&format!("  {line}\n"));
        }
    }
    out.push('\n');
}

fn push_summaries(out: &mut String, song: &Song) {
    out.push_str("summaries\n");
    out.push_str(&format!("  bars = {}\n", song.measure_count()));
    out.push_str(&format!("  tracks = {}\n", song.track_count()));
    let page = song.page_setup();
    out.push_str(&format!(
        "  page = {} x {} mm; margins {}/{}/{}/{} mm; scale {}%; page numbers {}; copyright {}; running header {}{}{}{}{}{}{}{}{}{}{}{}{}\n",
        page.width_mm,
        page.height_mm,
        page.margins.top,
        page.margins.right,
        page.margins.bottom,
        page.margins.left,
        page.scale_percent,
        on_off(page.page_numbers),
        on_off(page.copyright),
        on_off(page.running_header),
        if page.tab_rhythm {
            "; tab rhythm with notation on"
        } else {
            ""
        },
        if page.chord_list {
            "; chords listed at the top"
        } else {
            ""
        },
        if page.diagrams { "" } else { "; chords without diagrams" },
        match page.bar_numbers {
            BarNumbers::All => "",
            BarNumbers::EachLine => "; bar numbers on each line",
            BarNumbers::None => "; no bar numbers",
        },
        match page.lyrics {
            LyricPlace::Below => "",
            LyricPlace::Above => "; lyrics above the staff",
            LyricPlace::Hidden => "; no lyrics",
        },
        if page.dynamics { "" } else { "; no dynamics" },
        if page.slide_text { "" } else { "; slides without sl." },
        if page.concert_tone { "; concert tone" } else { "" },
        if page.standard_reading {
            "; other tunings read as standard"
        } else {
            ""
        },
        if page.tab_voices == TabRhythm::USUAL {
            String::new()
        } else {
            let places = page.tab_voices.map(TabRhythm::id).join("/");
            format!("; tab rhythm {places}")
        },
        match page.first_indent_mm {
            0 => String::new(),
            indent => format!("; first line indented {indent} mm"),
        },
        match page.line_space_percent {
            100 => String::new(),
            percent => format!("; space between lines {percent}%"),
        },
    ));
    if let Some(audio) = song.embedded_audio() {
        let sync = song.embedded_sync_points().count();
        out.push_str(&format!(
            "  media = embedded audio, {} bytes, {sync} sync points, enabled {}\n",
            audio.bytes.len(),
            on_off(audio.enabled)
        ));
    } else if song.media_state().is_some() {
        out.push_str("  media = linked media\n");
    } else {
        out.push_str("  media = none\n");
    }
    for (name, value) in gscore_model::linked_media_lines(song) {
        out.push_str(&format!("  {name} = {value}\n"));
    }
    let views = song.score_views();
    out.push_str(&format!("  score views = {}", views.len()));
    if !views.is_empty() {
        let names: Vec<String> = views.iter().map(|view| one_line(&view.name)).collect();
        out.push_str(&format!(" ({})", names.join(", ")));
    }
    out.push('\n');
}

fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}
