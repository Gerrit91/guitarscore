//! Rendering changed, added and removed beats and notes inside a bar.

use gscore_model::{
    BeatChange, BeatPos, FieldChange, MeasureIndex, NoteChange, Song, TimeSignature, TrackIndex,
};

use super::BarContext;
use crate::diff_text::beat::beat_position_words;
use crate::diff_text::style::Paint;
use crate::diff_text::tab::push_tab;
use crate::diff_text::{bar_label, field_line};

/// A field change inside a beat or note, with the old value red and the new green and
/// without the extra colon after the field name ("fret 0 → 7").
fn nested_field_line(change: &FieldChange, paint: &Paint) -> String {
    format!(
        "{} {} → {}",
        change.what,
        paint.red(&change.before),
        paint.green(&change.after)
    )
}

fn measure_signature(song: &Song, track: usize, bar: usize) -> Option<TimeSignature> {
    song.track(TrackIndex::new(track))?
        .measure(MeasureIndex::new(bar))?
        .time_signature()
        .ok()
}

fn push_beat_change(
    out: &mut String,
    change: &BeatChange,
    signature: Option<TimeSignature>,
    indent: &str,
    paint: &Paint,
) {
    let at = change.at();
    let name = beat_position_words(at.onset, signature, at.index);
    match change {
        BeatChange::Added {
            beat,
            notes,
            description,
            ..
        } => {
            let text = beat_description(beat, notes, description);
            out.push_str(&format!(
                "{indent}{}\n",
                paint.green(&format!("+ {name}: {text}"))
            ));
        }
        BeatChange::Removed {
            beat,
            notes,
            description,
            ..
        } => {
            let text = beat_description(beat, notes, description);
            out.push_str(&format!(
                "{indent}{}\n",
                paint.red(&format!("- {name}: {text}"))
            ));
        }
        BeatChange::Changed { at, beat, notes } => {
            push_changed_beat(out, at, beat, notes, signature, indent, paint);
        }
    }
}

pub(super) fn beat_description(
    beat: &[FieldChange],
    notes: &[NoteChange],
    description: &str,
) -> String {
    let description = description.trim();
    if !description.is_empty() {
        return description.to_owned();
    }
    let mut parts: Vec<String> = beat
        .iter()
        .map(|change| {
            let value = if !change.after.trim().is_empty() {
                change.after.trim()
            } else {
                change.before.trim()
            };
            if value.is_empty() {
                change.what.to_owned()
            } else {
                format!("{} {value}", change.what)
            }
        })
        .collect();
    for note in notes {
        parts.push(note_change_text(note));
    }
    if parts.is_empty() {
        "beat".to_owned()
    } else {
        parts.join(", ")
    }
}

fn note_change_text(note: &NoteChange) -> String {
    match note {
        NoteChange::Added {
            string,
            fret,
            description,
        } => {
            let text = description.trim();
            if !text.is_empty() {
                return text.to_owned();
            }
            match fret {
                Some(fret) => format!("string {string} fret {fret}"),
                None => format!("string {string}"),
            }
        }
        NoteChange::Removed {
            string,
            fret,
            description,
        } => {
            let text = description.trim();
            if !text.is_empty() {
                return text.to_owned();
            }
            match fret {
                Some(fret) => format!("string {string} fret {fret}"),
                None => format!("string {string}"),
            }
        }
        NoteChange::Changed { string, fields } => {
            let changes: Vec<String> = fields
                .iter()
                .map(|f| format!("{}: {} → {}", f.what, f.before, f.after))
                .collect();
            if changes.is_empty() {
                format!("string {string}")
            } else {
                format!("string {string}: {}", changes.join("; "))
            }
        }
    }
}

pub(super) fn push_changed_beat(
    out: &mut String,
    at: &BeatPos,
    beat: &[FieldChange],
    notes: &[NoteChange],
    signature: Option<TimeSignature>,
    indent: &str,
    paint: &Paint,
) {
    let name = beat_position_words(at.onset, signature, at.index);
    if beat.is_empty() && notes.is_empty() {
        out.push_str(&format!("{indent}~ {name}\n"));
        return;
    }
    if beat.is_empty()
        && notes.len() == 1
        && let Some(NoteChange::Changed { string, fields }) = notes.first()
    {
        let changes: Vec<String> = fields.iter().map(|f| nested_field_line(f, paint)).collect();
        out.push_str(&format!(
            "{indent}~ {name}, string {string}: {}\n",
            changes.join("; ")
        ));
        return;
    }
    out.push_str(&format!("{indent}~ {name}:\n"));
    let detail_indent = format!("{indent}  ");
    for change in beat {
        out.push_str(&format!("{detail_indent}{}\n", field_line(change, paint)));
    }
    for note in notes {
        match note {
            NoteChange::Added { .. } => {
                out.push_str(&format!(
                    "{detail_indent}{}\n",
                    paint.green(&format!("+ {}", note_change_text(note)))
                ));
            }
            NoteChange::Removed { .. } => {
                out.push_str(&format!(
                    "{detail_indent}{}\n",
                    paint.red(&format!("- {}", note_change_text(note)))
                ));
            }
            NoteChange::Changed { string, fields } => {
                let changes: Vec<String> =
                    fields.iter().map(|f| nested_field_line(f, paint)).collect();
                if changes.is_empty() {
                    out.push_str(&format!("{detail_indent}string {string}\n"));
                } else {
                    out.push_str(&format!(
                        "{detail_indent}string {string}: {}\n",
                        changes.join("; ")
                    ));
                }
            }
        }
    }
}

pub(super) fn push_bar_diff(
    out: &mut String,
    old_song: &Song,
    new_song: &Song,
    context: BarContext<'_>,
    paint: &Paint,
) {
    let bar = context.bar;
    let label = bar_label(bar.old, bar.new);
    let mut heading = format!("  {label}");
    if bar.rhythm_changed {
        heading.push_str(", rhythm changed");
    }
    let heading = match (bar.old, bar.new) {
        (None, Some(_)) => paint.green(&heading),
        (Some(_), None) => paint.red(&heading),
        _ => heading,
    };
    out.push_str(&format!("{heading}\n"));
    if let Some((old, new)) = bar.simile {
        let line = match (old, new) {
            (None, Some(mark)) => paint.green(&format!("the bar {}", mark.describe())),
            (Some(mark), None) => paint.red(&format!("the bar no longer {}", mark.describe())),
            (old, new) => format!(
                "bar repeat: {} (was {})",
                paint.green(new.map_or("none", gscore_model::SimileMark::describe)),
                paint.red(old.map_or("none", gscore_model::SimileMark::describe))
            ),
        };
        out.push_str(&format!("    {line}\n"));
    }
    if let Some((old, new)) = bar.clef {
        let (new, old) = (paint.green(new.label()), paint.red(old.label()));
        out.push_str(&format!("    clef: {new} (was {old})\n"));
    }

    let signature = bar
        .new
        .and_then(|index| measure_signature(new_song, context.new_track, index))
        .or_else(|| {
            bar.old
                .and_then(|index| measure_signature(old_song, context.old_track, index))
        });
    for voice in &bar.voices {
        let voice_heading = bar.voices.len() > 1 || voice.voice > 0;
        let beat_indent = if voice_heading {
            out.push_str(&format!("    voice {}:\n", voice.voice.saturating_add(1)));
            "      "
        } else {
            "    "
        };
        for change in &voice.beats {
            push_beat_change(out, change, signature, beat_indent, paint);
        }
    }

    let old_side = bar.old.map(|index| (old_song, context.old_track, index));
    let new_side = bar.new.map(|index| (new_song, context.new_track, index));
    push_tab(out, old_side, new_side, context.width, "    ", paint);
}
