//! Each side's value of a conflict, readable in full: what a person needs to choose.
//! Plain values stay as they are; nested settings become indented `field: value` lines;
//! stored Guitar Pro XML becomes its elements' names and texts.

use std::fmt::Debug;

/// The readable text of any value: one or more lines, never empty.
pub(crate) fn readable_value<T: Debug>(value: &T) -> String {
    let text = humanize(&format!("{value:#?}"));
    if text.trim().is_empty() {
        "none".to_owned()
    } else {
        text
    }
}

/// A stored color as `#rrggbb`, the way the diff writes it.
pub(crate) fn color_value(color: i32) -> String {
    format!("#{:06x}", crate::TrackColor::from_gp(color).rgb())
}

/// A bar's section: its title, letter and color, and the line layout set on it.
pub(crate) fn section_value(marker: &Option<gscore_gp::Marker>) -> String {
    let Some(marker) = marker else {
        return "no section".to_owned();
    };
    let mut lines = vec![crate::diff::text_or_nothing(&marker.title)];
    if let Some(letter) = marker.letter.as_ref().filter(|letter| !letter.is_empty()) {
        lines.push(format!("letter: {letter}"));
    }
    lines.push(format!("color: {}", color_value(marker.color)));
    // Rules of its own are rare; they stay as stored.
    let plain = gscore_gp::Marker {
        title: marker.title.clone(),
        color: marker.color,
        letter: marker.letter.clone(),
        ..Default::default()
    };
    if *marker != plain {
        for (what, value) in [
            ("line rules", readable_value(&marker.line_rules)),
            (
                "line rules of single views",
                readable_value(&marker.view_line_rules),
            ),
            ("lines set by hand", readable_value(&marker.hand_lines)),
        ] {
            lines.push(format!("{what}: {}", value.replace('\n', ", ")));
        }
    }
    lines.join("\n")
}

/// Where lines start with every track shown (one entry per bar), as bar numbers.
pub(crate) fn line_starts(breaks: &[bool]) -> String {
    let bars: Vec<String> = breaks
        .iter()
        .enumerate()
        .filter(|&(_, &on)| on)
        .map(|(index, _)| index.saturating_add(1).to_string())
        .collect();
    match bars.as_slice() {
        [] => "no line breaks with every track shown".to_owned(),
        [bar] => format!("with every track shown, a new line starts at bar {bar}"),
        bars => format!(
            "with every track shown, new lines start at bars {}",
            bars.join(", ")
        ),
    }
}

/// Lyric lines (`(line, start bar from 1, text)`), one each with the bar it starts at.
pub(crate) fn lyric_lines(lines: &[(u8, u16, String)]) -> String {
    let lines: Vec<String> = lines
        .iter()
        .filter(|(_, _, text)| !text.trim().is_empty())
        .map(|(line, start, text)| {
            let text = text.replace("\r\n", " / ").replace(['\n', '\r'], " / ");
            format!(
                "Line {} (from bar {}): {text}",
                line.saturating_add(1),
                start.max(&1)
            )
        })
        .collect();
    if lines.is_empty() {
        "no lyrics".to_owned()
    } else {
        lines.join("\n")
    }
}

/// A whole track, for a conflict about having it: its name, strings and tuning, MIDI
/// program and how many bars hold notes; `None` says the side does not have it.
pub(crate) fn track_value(track: Option<&gscore_gp::Track>) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let Some(track) = track else {
        return "not in this version".to_owned();
    };
    let mut lines = vec![if track.name.trim().is_empty() {
        "(no name)".to_owned()
    } else {
        track.name.clone()
    }];
    if track.percussion_track {
        lines.push("drums".to_owned());
    } else {
        // Low string first, as a tuning is read.
        let mut strings = track.strings.clone();
        strings.sort_by_key(|&(number, _)| std::cmp::Reverse(number));
        let tuning: Vec<&str> = strings
            .iter()
            .map(|&(_, note)| {
                NAMES
                    .get(usize::try_from(note.rem_euclid(12)).unwrap_or(0))
                    .copied()
                    .unwrap_or("?")
            })
            .collect();
        lines.push(format!(
            "{} strings, tuned {}",
            strings.len(),
            tuning.join(" ")
        ));
    }
    lines.push(format!(
        "MIDI program {}",
        program_value_with(&track.midi_program_gpif, track.percussion_track)
    ));
    let with_notes = track
        .measures
        .iter()
        .filter(|measure| {
            measure
                .voices
                .iter()
                .any(|voice| voice.beats.iter().any(|beat| !beat.notes.is_empty()))
        })
        .count();
    lines.push(format!(
        "{with_notes} of {} bars with notes",
        track.measures.len()
    ));
    lines.join("\n")
}

/// A bar's tempo change, in words (`0` in the file means no change on this bar).
pub(crate) fn tempo_change_value(value: &i32) -> String {
    match u32::try_from(*value).ok().filter(|&tempo| tempo > 0) {
        Some(tempo) => format!("{tempo} BPM"),
        None => "no tempo change".to_owned(),
    }
}

/// Where in a bar, as a share of it, and nothing at its start.
fn place(position: f32) -> String {
    match (position * 100.0).round() {
        0.0 => String::new(),
        percent => format!("at {percent}%: "),
    }
}

/// The tempo changes within a bar (position, tempo, whether it is gradual), in words.
pub(crate) fn tempos_value(tempos: impl Iterator<Item = (f32, i16, bool)>) -> String {
    let tempos = tempos.map(|(position, tempo, gradual)| {
        let gradual = if gradual { ", gradual" } else { "" };
        format!("{}{tempo} BPM{gradual}", place(position))
    });
    let tempos: Vec<String> = tempos.collect();
    if tempos.is_empty() {
        "no tempo change".to_owned()
    } else {
        tempos.join("\n")
    }
}

/// Whether the tempo goes gradually from a bar's start on, in words.
pub(crate) fn gradual_value(gradual: &bool) -> String {
    match gradual {
        true => "the tempo moves gradually to the next change",
        false => "the tempo holds until the next change",
    }
    .to_owned()
}

/// Whether changes are heard, in words.
pub(crate) fn switch_value(on: &bool) -> String {
    if *on { "on" } else { "off" }.to_owned()
}

/// A mixer value that changes within the song, in a word.
pub(crate) fn mix_word(target: gscore_gp::MixTarget) -> &'static str {
    match target {
        gscore_gp::MixTarget::Volume => "volume",
        gscore_gp::MixTarget::Pan => "pan",
    }
}

/// The volume or pan changes in a bar, in words, with the mixer's values from 0 to 127.
pub(crate) fn mix_points_value(points: &[gscore_gp::MixPoint]) -> String {
    let points = points.iter().map(|point| {
        let gradual = if point.gradual { ", gradual" } else { "" };
        let value = (point.value * 127.0).round();
        format!("{}{value}{gradual}", place(point.position))
    });
    let points: Vec<String> = points.collect();
    if points.is_empty() {
        "no change".to_owned()
    } else {
        points.join("\n")
    }
}

/// The switches to other sounds in a bar, in words.
pub(crate) fn switches_value(switches: &[gscore_gp::SoundSwitch]) -> String {
    let switches = switches.iter().map(|switch| {
        // Stored as `path;name;role`.
        let name = switch.value.as_deref().and_then(|value| {
            let name = value.split(';').nth(1)?;
            (!name.is_empty()).then(|| name.to_owned())
        });
        let name = name.unwrap_or_else(|| format!("sound {}", switch.sound.saturating_add(1)));
        format!("{}{name}", place(switch.position))
    });
    let switches: Vec<String> = switches.collect();
    if switches.is_empty() {
        "no change".to_owned()
    } else {
        switches.join("\n")
    }
}

/// The messages for the MIDI device in a bar, in words.
pub(crate) fn midi_points_value(points: &[gscore_gp::MidiPoint]) -> String {
    if points.is_empty() {
        return "no messages".to_owned();
    }
    let points = points.iter().map(|point| {
        let messages = gscore_gp::MidiMessage::list_text(&point.messages);
        format!("{}{messages}", place(point.position))
    });
    points.collect::<Vec<_>>().join("\n")
}

/// The sustain pedal marks in a bar, in words.
pub(crate) fn pedals_value(marks: &[gscore_gp::PedalMark]) -> String {
    let marks = marks.iter().map(|mark| {
        let state = if mark.down { "down" } else { "up" };
        format!("{}pedal {state}", place(mark.position))
    });
    let marks: Vec<String> = marks.collect();
    if marks.is_empty() {
        "no pedal".to_owned()
    } else {
        marks.join("\n")
    }
}

/// A bar's fermatas as stored (`(type, offset, length)`), in words.
pub(crate) fn fermatas_value(value: &[(String, String, String)]) -> String {
    if value.is_empty() {
        return "no fermata".to_owned();
    }
    let fermatas: Vec<_> = value
        .iter()
        .map(|(kind, offset, _)| {
            (
                crate::marks::Fermata::from_gp(kind),
                crate::marks::fermata_offset(offset),
            )
        })
        .collect();
    crate::marks::fermatas_text(&fermatas)
}

/// A bar's break, in words.
pub(crate) fn line_break_value(value: &gscore_gp::LineBreak) -> String {
    match value {
        gscore_gp::LineBreak::None => "no break: the bar goes where it fits",
        gscore_gp::LineBreak::Break => "a new line starts at this bar",
        gscore_gp::LineBreak::Protect => "the bar stays on the line of the bar before",
        gscore_gp::LineBreak::Page => "a new page starts at this bar",
    }
    .to_owned()
}

/// GuitarScore's most bars on one line of a track.
pub(crate) fn bars_per_line_value(bars: &Option<u8>) -> String {
    match bars {
        Some(bars) => format!("at most {bars} bars per line"),
        None => "as many bars as fit the width".to_owned(),
    }
}

/// A MIDI program with its General MIDI instrument: `25 (Acoustic Guitar (steel))`, or a
/// drum kit for a drum track.
pub(crate) fn program_value_with(program: &Option<i32>, percussion: bool) -> String {
    match program.and_then(|program| u8::try_from(program).ok()) {
        Some(number) if percussion => {
            format!("{number} ({})", crate::drum_kit_name(number))
        }
        Some(number) => format!("{number} ({})", crate::program_name(number)),
        None => "none".to_owned(),
    }
}

/// Turns pretty `Debug` output into indented `field: value` lines.
fn humanize(debug: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for raw in collapse_wrappers(debug) {
        let raw = raw.as_str();
        let depth = raw.len().saturating_sub(raw.trim_start().len()) / 4;
        let mut line = raw.trim().trim_end_matches(',').to_owned();
        for suffix in [" {", "(", " [", "["] {
            if let Some(stripped) = line.strip_suffix(suffix) {
                line = stripped.to_owned();
            }
        }
        if line.is_empty() || matches!(line.as_str(), "}" | ")" | "]" | "Some") {
            continue;
        }
        let line = line.replace("Some(", "").replace(')', "");
        let indent = "  ".repeat(depth.saturating_sub(1));
        // A string value: unquote it; stored XML becomes lines of its own.
        let (field, value) = match line.split_once(": \"") {
            Some((field, rest)) => (Some(field.to_owned()), format!("\"{rest}")),
            None => (None, line.clone()),
        };
        if value.starts_with('"') && value.ends_with('"') && value.len() >= 2 {
            let text = unescape(&value[1..value.len().saturating_sub(1)]);
            if text.trim_start().starts_with('<') {
                if let Some(field) = field {
                    out.push(format!("{indent}{}:", plain(&field)));
                }
                for xml_line in xml_lines(&text) {
                    out.push(format!("{indent}  {xml_line}"));
                }
                continue;
            }
            out.push(match field {
                Some(field) => format!("{indent}{}: {text}", plain(&field)),
                None => format!("{indent}{text}"),
            });
            continue;
        }
        out.push(format!("{indent}{}", plain(&line)));
    }
    out.join("\n")
}

/// Pretty `Debug` writes `Some(4)` over three lines (`Some(`, `4,`, `)`): one line again,
/// with the wrapper dropped (`field: 4`).
fn collapse_wrappers(debug: &str) -> Vec<String> {
    let lines: Vec<&str> = debug.lines().collect();
    let mut out = Vec::with_capacity(lines.len());
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        let trimmed = line.trim_end();
        let inner = lines.get(index.saturating_add(1)).map(|inner| inner.trim());
        let close = lines.get(index.saturating_add(2)).map(|close| close.trim());
        if let (Some(head), Some(inner), Some(")" | "),")) =
            (trimmed.strip_suffix("Some("), inner, close)
            && !inner.ends_with('(')
            && !inner.ends_with('{')
            && !inner.ends_with('[')
        {
            let tail = if close == Some("),") { "," } else { "" };
            out.push(format!("{head}{}{tail}", inner.trim_end_matches(',')));
            index = index.saturating_add(3);
            continue;
        }
        out.push((*line).to_owned());
        index = index.saturating_add(1);
    }
    out
}

/// A Rust field name as words: `bars_per_system` → `bars per system`.
fn plain(text: &str) -> String {
    text.replace('_', " ")
}

/// A `Debug` string's text without its escapes.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => {}
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// The elements of an XML text that hold words or attributes, indented by depth:
/// `Name: Drum Kit`, `Sound (id=3)`.
fn xml_lines(xml: &str) -> Vec<String> {
    struct Open {
        name: String,
        attrs: String,
        text: String,
        shown: bool,
    }
    let mut out = Vec::new();
    let mut stack: Vec<Open> = Vec::new();
    let mut rest = xml;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<![CDATA[") {
            let (text, tail) = after.split_once("]]>").unwrap_or((after, ""));
            if let Some(top) = stack.last_mut() {
                top.text.push_str(text);
            }
            rest = tail;
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            rest = rest.split_once('>').map_or("", |(_, tail)| tail);
        } else if let Some(after) = rest.strip_prefix("</") {
            rest = after.split_once('>').map_or("", |(_, tail)| tail);
            if let Some(open) = stack.pop() {
                let indent = "  ".repeat(stack.len());
                let text = open.text.trim();
                let label = if open.attrs.is_empty() {
                    open.name.clone()
                } else {
                    format!("{} ({})", open.name, open.attrs)
                };
                if !text.is_empty() {
                    out.push(format!("{indent}{label}: {text}"));
                } else if !open.shown && !open.attrs.is_empty() {
                    out.push(format!("{indent}{label}"));
                }
            }
        } else if let Some(after) = rest.strip_prefix('<') {
            let (tag, tail) = after.split_once('>').unwrap_or((after, ""));
            rest = tail;
            let closed = tag.ends_with('/');
            let tag = tag.trim_end_matches('/').trim();
            let (name, attrs) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
            // The parent shows as a heading once it has children.
            let depth = stack.len();
            if let Some(parent) = stack.last_mut()
                && !parent.shown
            {
                parent.shown = true;
                let label = if parent.attrs.is_empty() {
                    parent.name.clone()
                } else {
                    format!("{} ({})", parent.name, parent.attrs)
                };
                out.push(format!("{}{label}", "  ".repeat(depth.saturating_sub(1))));
            }
            let attrs = attrs.replace('"', "");
            if closed {
                if !attrs.is_empty() {
                    out.push(format!("{}{name} ({attrs})", "  ".repeat(depth)));
                }
            } else {
                stack.push(Open {
                    name: name.to_owned(),
                    attrs,
                    text: String::new(),
                    shown: false,
                });
            }
        } else {
            let (text, tail) = match rest.find('<') {
                Some(at) => rest.split_at(at),
                None => (rest, ""),
            };
            if let Some(top) = stack.last_mut() {
                top.text.push_str(text);
            }
            rest = tail;
        }
    }
    out
}

/// The clef a bar names, or that it has its strings' usual one.
pub(super) fn clef_value(clef: &Option<gscore_gp::MeasureClef>) -> String {
    let label = |clef| crate::Clef::from_gp(clef).label();
    clef.as_ref().map_or("the usual one", label).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_xml_reads_as_its_names_and_texts() {
        let xml = Some(
            "<Sounds><Sound><Name><![CDATA[Drum Kit]]></Name><Label><![CDATA[Kit]]></Label>\
             <MIDI><Program>0</Program></MIDI></Sound></Sounds>"
                .to_owned(),
        );
        let text = readable_value(&xml);
        assert!(text.contains("Name: Drum Kit"), "{text}");
        assert!(text.contains("Program: 0"), "{text}");
        assert!(!text.contains('<'), "{text}");
    }

    #[test]
    fn nested_settings_read_as_field_lines() {
        #[derive(Debug)]
        #[allow(dead_code, reason = "read through Debug")]
        struct Setting {
            bars_per_system: Option<u8>,
            name: String,
        }
        let text = readable_value(&Setting {
            bars_per_system: Some(4),
            name: "Lead".to_owned(),
        });
        assert!(text.contains("bars per system: 4"), "{text}");
        assert!(text.contains("name: Lead"), "{text}");
        assert_eq!(readable_value(&None::<u8>), "None");
        assert_eq!(readable_value(&120_u32), "120");
    }

    #[test]
    fn lyrics_and_line_layout_read_in_words() {
        assert_eq!(
            lyric_lines(&[(0, 3, "Hel-lo world".to_owned())]),
            "Line 1 (from bar 3): Hel-lo world"
        );
        assert_eq!(
            line_break_value(&gscore_gp::LineBreak::Page),
            "a new page starts at this bar"
        );
        assert!(program_value_with(&Some(25), false).starts_with("25 ("));
        let track = gscore_gp::Track {
            name: "Lead".to_owned(),
            strings: vec![(1, 64), (2, 59), (3, 55), (4, 50), (5, 45), (6, 40)],
            ..gscore_gp::Track::default()
        };
        let text = track_value(Some(&track));
        assert!(
            text.starts_with("Lead\n6 strings, tuned E A D G B E"),
            "{text}"
        );
        assert_eq!(track_value(None), "not in this version");
    }
}
