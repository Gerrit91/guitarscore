//! Rendering GuitarScore's own sound-block differences (`SoundDiff`) in words.

use gscore_model::FieldChange;
use gscore_sound_state::{BlockChange, BlockChangeKind, SoundDiff, TrackSoundDiff};

use super::style::Paint;

/// True when the sound diff has no changes at all.
pub(crate) fn is_empty(diff: &SoundDiff) -> bool {
    diff.buses.is_empty()
        && diff.master.is_empty()
        && diff.tracks.iter().all(|track| {
            !track.added
                && !track.removed
                && !track.unreadable
                && track.fields.is_empty()
                && track.blocks.is_empty()
        })
}

/// Appends the sound section, if there is anything to say. Returns true when it wrote.
pub(crate) fn push_sound(out: &mut String, diff: &SoundDiff, paint: &Paint) -> bool {
    if is_empty(diff) {
        return false;
    }
    out.push_str("Sound:\n");
    for track in &diff.tracks {
        if let Some(line) = track_line(track, paint) {
            out.push_str(&format!("  {line}\n"));
        }
    }
    for change in &diff.buses {
        let changes: Vec<String> = change.fields.iter().map(|f| field(f, paint)).collect();
        out.push_str(&format!(
            "  {}: {}\n",
            change.bus.label(),
            changes.join("; ")
        ));
    }
    if !diff.master.is_empty() {
        let changes: Vec<String> = diff
            .master
            .iter()
            .map(|change| block(change, paint))
            .collect();
        out.push_str(&format!("  Master: {}\n", changes.join("; ")));
    }
    true
}

fn track_name(track: &TrackSoundDiff) -> String {
    let name = track.name.trim();
    if !name.is_empty() {
        return name.to_owned();
    }
    match (track.new, track.old) {
        (Some(index), _) | (None, Some(index)) => format!("track {}", index.saturating_add(1)),
        (None, None) => "track".to_owned(),
    }
}

fn tone_suffix(track: &TrackSoundDiff) -> String {
    match track.tone_name.as_deref().map(str::trim) {
        Some(tone) if !tone.is_empty() => format!(" (tone {tone})"),
        _ => String::new(),
    }
}

fn track_line(track: &TrackSoundDiff, paint: &Paint) -> Option<String> {
    let name = track_name(track);
    if track.unreadable {
        return Some(format!("{name}: GuitarScore sound settings unreadable"));
    }
    if track.added {
        let suffix = tone_suffix(track);
        return Some(paint.green(&format!("{name}: added{suffix}")));
    }
    if track.removed {
        let suffix = tone_suffix(track);
        return Some(paint.red(&format!("{name}: removed{suffix}")));
    }
    let mut parts: Vec<String> = track.fields.iter().map(|f| field(f, paint)).collect();
    parts.extend(track.blocks.iter().map(|b| block(b, paint)));
    if parts.is_empty() {
        None
    } else {
        Some(format!("{name}: {}", parts.join("; ")))
    }
}

/// One changed field ("volume: 100 → 80").
pub(crate) fn field(change: &FieldChange, paint: &Paint) -> String {
    format!(
        "{}: {} → {}",
        change.what,
        paint.red(&change.before),
        paint.green(&change.after)
    )
}

/// One block change ("slot 3: Delay added (time 380 ms, mix 25 %)").
pub(crate) fn block(change: &BlockChange, paint: &Paint) -> String {
    let prefix = match change.slot {
        Some(slot) => format!("slot {slot}: "),
        None => String::new(),
    };
    let label = if change.label.trim().is_empty() {
        "block"
    } else {
        change.label.trim()
    };
    match change.kind {
        BlockChangeKind::Added => {
            let values = added_values(&change.changes);
            let text = format!("{prefix}{label} added");
            let text = if values.is_empty() {
                text
            } else {
                format!("{text} ({values})")
            };
            paint.green(&text)
        }
        BlockChangeKind::Removed => {
            let values = added_values(&change.changes);
            let text = format!("{prefix}{label} removed");
            let text = if values.is_empty() {
                text
            } else {
                format!("{text} ({values})")
            };
            paint.red(&text)
        }
        BlockChangeKind::Replaced => {
            let changes: Vec<String> = change
                .changes
                .iter()
                .map(|variable| {
                    format!(
                        "{} {} → {}",
                        variable.what,
                        paint.red(&variable.before),
                        paint.green(&variable.after)
                    )
                })
                .collect();
            let text = format!("{prefix}{label} replaced");
            if changes.is_empty() {
                paint.green(&text)
            } else {
                format!("{text} ({})", changes.join(", "))
            }
        }
        BlockChangeKind::Changed => {
            if change.changes.is_empty() {
                return format!("{prefix}{label} changed");
            }
            let changes: Vec<String> = change
                .changes
                .iter()
                .map(|variable| {
                    format!(
                        "{} {} → {}",
                        variable.what,
                        paint.red(&variable.before),
                        paint.green(&variable.after)
                    )
                })
                .collect();
            format!("{prefix}{label} {}", changes.join(", "))
        }
    }
}

/// For an added/removed block: "time 380 ms, mix 25 %" using the value present on that side.
fn added_values(changes: &[FieldChange]) -> String {
    changes
        .iter()
        .filter_map(|change| {
            let before = change.before.trim();
            let after = change.after.trim();
            let value = if !after.is_empty() && after != "nothing" {
                after
            } else if !before.is_empty() && before != "nothing" {
                before
            } else {
                return None;
            };
            Some(format!("{} {value}", change.what))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Appends one `TrackSoundDiff` line for tests of a single track; unused outside tests.
#[cfg(test)]
fn one_track(diff: &SoundDiff, paint: &Paint) -> Option<String> {
    diff.tracks
        .first()
        .and_then(|track| track_line(track, paint))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gscore_sound_state::{BusChange, MixerBus, TrackSoundDiff};

    fn off() -> Paint {
        Paint::new(false)
    }

    fn track(fields: Vec<FieldChange>, blocks: Vec<BlockChange>) -> TrackSoundDiff {
        TrackSoundDiff {
            old: Some(0),
            new: Some(0),
            name: "Lead Guitar".to_owned(),
            tone_name: None,
            added: false,
            removed: false,
            unreadable: false,
            fields,
            blocks,
        }
    }

    #[test]
    fn changed_knob_and_added_delay_are_written_in_words() {
        let diff = SoundDiff {
            tracks: vec![track(
                vec![FieldChange {
                    what: "output level",
                    before: "100 %".to_owned(),
                    after: "80 %".to_owned(),
                }],
                vec![
                    BlockChange {
                        slot: Some(1),
                        label: "Amp".to_owned(),
                        kind: BlockChangeKind::Changed,
                        changes: vec![FieldChange {
                            what: "gain",
                            before: "4.5".to_owned(),
                            after: "6.0".to_owned(),
                        }],
                    },
                    BlockChange {
                        slot: Some(3),
                        label: "Delay".to_owned(),
                        kind: BlockChangeKind::Added,
                        changes: vec![
                            FieldChange {
                                what: "time",
                                before: String::new(),
                                after: "380 ms".to_owned(),
                            },
                            FieldChange {
                                what: "mix",
                                before: String::new(),
                                after: "25 %".to_owned(),
                            },
                        ],
                    },
                ],
            )],
            buses: vec![],
            master: vec![],
        };
        let mut out = String::new();
        assert!(push_sound(&mut out, &diff, &off()));
        assert_eq!(
            out,
            "Sound:\n  Lead Guitar: output level: 100 % → 80 %; slot 1: Amp gain 4.5 → 6.0; \
             slot 3: Delay added (time 380 ms, mix 25 %)\n"
        );
    }

    #[test]
    fn added_track_has_one_line_with_its_tone() {
        let mut added = track(vec![], vec![]);
        added.old = None;
        added.new = Some(1);
        added.name = "Rhythm".to_owned();
        added.tone_name = Some("Clean".to_owned());
        added.added = true;
        let diff = SoundDiff {
            tracks: vec![added],
            buses: vec![],
            master: vec![],
        };
        assert_eq!(
            one_track(&diff, &off()).as_deref(),
            Some("Rhythm: added (tone Clean)")
        );
    }

    #[test]
    fn unreadable_sound_block_is_reported_not_failed() {
        let mut broken = track(vec![], vec![]);
        broken.unreadable = true;
        let diff = SoundDiff {
            tracks: vec![broken],
            buses: vec![],
            master: vec![],
        };
        assert_eq!(
            one_track(&diff, &off()).as_deref(),
            Some("Lead Guitar: GuitarScore sound settings unreadable")
        );
        assert!(!is_empty(&diff));
    }

    #[test]
    fn empty_sound_diff_writes_nothing() {
        let mut out = String::new();
        assert!(!push_sound(&mut out, &SoundDiff::default(), &off()));
        assert!(out.is_empty());
        assert!(is_empty(&SoundDiff::default()));
    }

    #[test]
    fn buses_and_master_are_listed() {
        let diff = SoundDiff {
            tracks: vec![],
            buses: vec![BusChange {
                bus: MixerBus::Reverb,
                fields: vec![FieldChange {
                    what: "Size",
                    before: "2.0".to_owned(),
                    after: "3.0".to_owned(),
                }],
            }],
            master: vec![BlockChange {
                slot: None,
                label: "Compressor".to_owned(),
                kind: BlockChangeKind::Changed,
                changes: vec![FieldChange {
                    what: "threshold",
                    before: "-18 dB".to_owned(),
                    after: "-20 dB".to_owned(),
                }],
            }],
        };
        let mut out = String::new();
        assert!(push_sound(&mut out, &diff, &off()));
        assert_eq!(
            out,
            "Sound:\n  Reverb bus: Size: 2.0 → 3.0\n  Master: Compressor threshold -18 dB → -20 dB\n"
        );
    }
}
