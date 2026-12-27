//! Plan the destination ranges, then insert each voice's copied beats intact.
//! Header changes, deletions and insertions run in the same batch.

use super::clipboard::{BeatGroup, MeasureClip};
use super::{BeatSpot, MAX_PASTE_COPIES, PasteOptions};
use crate::{Command, EditError, PastedBeats};
use gscore_model::{
    BeatIndex, BeatPosition, MeasureIndex, Song, StaffIndex, TrackIndex, VoiceIndex,
};

/// Commands that put copied beats into the voice of `voice` (its track, staff and voice):
/// first the beats from `remove`'s first spot to its last are taken out, then the copied
/// beats go in from `start`, the first group into `start`'s measure from `start`'s beat and
/// each further group into the next measure from its first beat (so the copy's bar lines
/// stay where they were). Nothing is overwritten: a bar can end up with more or less than
/// fits, as in Guitar Pro. Returns the commands and the spots of the first and last beat
/// put in.
pub(super) fn replace_beats(
    song: &Song,
    voice: BeatPosition,
    start: BeatSpot,
    remove: Option<(BeatSpot, BeatSpot)>,
    groups: &[BeatGroup],
) -> Result<(Vec<Command>, BeatSpot, BeatSpot), EditError> {
    let needed = start.measure.get().saturating_add(groups.len());
    if needed > song.measure_count() {
        return Err(EditError::Unsupported(format!(
            "the copied beats need {} measures from here; insert measures first",
            groups.len()
        )));
    }
    let at = |measure: MeasureIndex, beat: usize| BeatPosition {
        measure,
        beat: BeatIndex::new(beat),
        ..voice
    };
    let beats_in = |measure: MeasureIndex| {
        song.staff(voice.track, voice.staff)
            .and_then(|staff| staff.measure(measure))
            .and_then(|measure| measure.voice(voice.voice))
            .map_or(0, |voice| voice.beats().len())
    };
    let mut commands = Vec::new();
    // A copy of several bars brings their time signatures and tempo changes along, so a
    // 6/4 bar stays 6/4 where it lands (each set exactly there: it must not run on into
    // the bar after the paste).
    if groups.len() > 1 {
        let mut previous_tempo = song.tempo_at(start.measure);
        for (offset, group) in groups.iter().enumerate() {
            let measure = MeasureIndex::new(start.measure.get().saturating_add(offset));
            if let Some(signature) = group.time_signature {
                commands.push(Command::SetTimeSignatureHere {
                    measure,
                    numerator: signature.numerator(),
                    denominator: signature.denominator(),
                });
            }
            if group.tempo != previous_tempo {
                commands.push(Command::SetMeasureTempo {
                    measure,
                    tempo: group.tempo,
                });
                previous_tempo = group.tempo;
            }
        }
    }
    if let Some((first, last)) = remove {
        let end = last
            .measure
            .get()
            .min(song.measure_count().saturating_sub(1));
        for index in first.measure.get()..=end {
            let measure = MeasureIndex::new(index);
            let count = beats_in(measure);
            let from = if measure == first.measure {
                first.beat.get()
            } else {
                0
            };
            let to = if measure == last.measure {
                last.beat.get().min(count.saturating_sub(1))
            } else {
                count.saturating_sub(1)
            };
            if count == 0 || from > to {
                continue;
            }
            // The beats after the removed ones move up, so the same index goes each time.
            for _ in from..=to {
                commands.push(Command::DeleteBeat {
                    at: at(measure, from),
                });
            }
        }
    }
    let mut first = None;
    let mut last = start;
    for (offset, group) in groups.iter().enumerate() {
        let measure = MeasureIndex::new(start.measure.get().saturating_add(offset));
        let from = if offset == 0 { start.beat.get() } else { 0 };
        if let Some(music) = &group.music {
            commands.push(Command::PasteBeats {
                at: at(measure, from),
                music: music.clone(),
            });
            let spot = |index| BeatSpot {
                measure,
                beat: BeatIndex::new(from.saturating_add(index)),
            };
            let main = music
                .beats
                .iter()
                .position(|beat| !beat.is_grace())
                .unwrap_or(0);
            first.get_or_insert(spot(main));
            last = spot(music.beats.len().saturating_sub(1));
        }
    }
    let first = first.ok_or(EditError::NothingToPaste)?;
    Ok((commands, first, last))
}

/// The voice of the copied `measures` that has notes (the first when none has); an error
/// when several have, as they cannot all go into one.
fn only_voice(measures: &[MeasureClip]) -> Result<usize, EditError> {
    let has_notes = |voice: &usize| {
        measures.iter().any(|clip| {
            let music = clip.voices.get(*voice).and_then(Option::as_ref);
            music.is_some_and(|music| music.beats.iter().any(|beat| beat.has_notes()))
        })
    };
    let mut used = (0..MAX_VOICES).filter(has_notes);
    let first = used.next().unwrap_or(0);
    if used.next().is_some() {
        return Err(EditError::Unsupported(
            "the copied bars have notes in several voices, which cannot go into one; paste \
             all voices, or copy one voice in the score"
                .to_owned(),
        ));
    }
    Ok(first)
}

/// Most voices a measure can have edits in (as Guitar Pro 7: four).
const MAX_VOICES: usize = 4;

/// Commands that write the copied measures at `start`, inside the existing measures. The
/// target measures are replaced: tempo, time signature and section once per measure (they
/// are shared by all tracks), and in every track each voice's beats.
pub(super) fn paste_measures(
    song: &Song,
    start: MeasureIndex,
    staves: &[(TrackIndex, StaffIndex, Vec<MeasureClip>)],
    options: PasteOptions,
) -> Result<Vec<Command>, EditError> {
    let count = staves.first().map_or(0, |(_, _, measures)| measures.len());
    if count == 0 {
        return Err(EditError::NothingToPaste);
    }
    let copies = options.copies.clamp(1, MAX_PASTE_COPIES);
    let total = count.saturating_mul(copies);
    let end = start.get().saturating_add(total);
    if end > song.measure_count() {
        return Err(EditError::Unsupported(
            "paste measures inside the song; insert empty measures first".to_owned(),
        ));
    }
    // A copied staff with music on it that the target track does not have (a piano's
    // second staff pasted onto a guitar) would be dropped without a word: refused instead.
    for (track_at, staff_at, measures) in staves {
        let has_music = measures.iter().any(|clip| {
            clip.voices
                .iter()
                .flatten()
                .any(|music| music.beats.iter().any(|beat| beat.has_notes()))
        });
        if has_music && song.staff(*track_at, *staff_at).is_none() {
            return Err(EditError::Unsupported(format!(
                "the copied bars have music on staff {}, which this track does not have; \
                 give it that staff first, or copy one staff",
                staff_at.get().saturating_add(1)
            )));
        }
    }
    let sources = match options.into_voice {
        Some(_) => {
            let sources = staves.iter().map(|(_, _, measures)| only_voice(measures));
            sources.collect::<Result<Vec<_>, _>>()?
        }
        None => Vec::new(),
    };
    let mut commands = Vec::new();
    // The header data is the same in every track's and staff's copy: take the first's. The
    // copied bars repeat `copies` times.
    let mut tempo_points = Vec::new();
    let mut previous_tempo = song.tempo_at(start);
    if options.tempo {
        // The tempo changes of the bars written over go; the copied ones take their place.
        let mut cleared = song.clone();
        for change in song.tempo_changes() {
            if (start.get()..end).contains(&change.measure.get()) {
                let remove = Command::RemoveTempoPoint {
                    measure: change.measure,
                    position: change.place,
                };
                let _ = remove.apply(&mut cleared).map_err(EditError::Model)?;
                commands.push(remove);
            }
        }
        // Written again where the bar had a tempo of its own.
        if cleared.tempo_at(start) != previous_tempo {
            previous_tempo = 0;
        }
    }
    for (offset, clip) in staves
        .first()
        .into_iter()
        .flat_map(|(_, _, measures)| measures.iter().cycle().take(total))
        .enumerate()
    {
        let measure = MeasureIndex::new(start.get().saturating_add(offset));
        if options.time_signatures {
            // Exactly this bar: a pasted signature must not run on into the next one.
            commands.push(Command::SetTimeSignatureHere {
                measure,
                numerator: clip.time_signature.numerator(),
                denominator: clip.time_signature.denominator(),
            });
        }
        // Only where the copied tempo differs from the one the bar already sounds at (a
        // change carries on, so a run of equal tempos needs one command).
        if options.tempo && clip.tempo != previous_tempo {
            commands.push(Command::SetMeasureTempo {
                measure,
                tempo: clip.tempo,
            });
            previous_tempo = clip.tempo;
        }
        if options.tempo {
            for change in &clip.tempos {
                // One at the bar's start is set above, all but its gradual move.
                let signed = change.hidden || !change.label.is_empty();
                if change.place > 0 || change.gradual || signed {
                    tempo_points.push(Command::SetTempoPoint {
                        measure,
                        position: change.place,
                        tempo: change.tempo,
                        gradual: change.gradual,
                    });
                }
                if signed {
                    tempo_points.push(Command::SetTempoLabel {
                        measure,
                        position: change.place,
                        label: change.label.clone(),
                        hidden: change.hidden,
                    });
                }
                previous_tempo = change.tempo;
            }
        }
        if options.sections {
            match &clip.section {
                Some(section) => commands.push(Command::SetSection {
                    measure,
                    title: section.title.clone(),
                    color: section.color,
                }),
                None => commands.push(Command::ClearSection { measure }),
            }
        }
    }
    for (index, (track_at, staff_at, measures)) in staves.iter().enumerate() {
        let Some(staff) = song.staff(*track_at, *staff_at) else {
            continue;
        };
        for (offset, clip) in measures.iter().cycle().take(total).enumerate() {
            let measure = MeasureIndex::new(start.get().saturating_add(offset));
            let Some(target) = staff.measure(measure) else {
                continue;
            };
            let voice_count = clip.voices.len().max(target.voices().len());
            if voice_count > MAX_VOICES {
                return Err(EditError::Unsupported(
                    "Paste supports up to four voices per staff".into(),
                ));
            }
            // Each voice from its own, or the one asked for from the only one copied.
            let voices = match options.into_voice {
                Some(to) => to.get()..to.get().saturating_add(1),
                None => 0..voice_count,
            };
            for voice_index in voices {
                let source = sources.get(index).copied().unwrap_or(voice_index);
                let voice = VoiceIndex::new(voice_index);
                let position = |beat: usize| BeatPosition {
                    track: *track_at,
                    staff: *staff_at,
                    measure,
                    voice,
                    beat: BeatIndex::new(beat),
                };
                // Clear the voice (including placeholders), then write the copied beats.
                let existing = target.voice(voice).map_or(0, |voice| voice.beats().len());
                for _ in 0..existing {
                    commands.push(Command::DeleteBeat { at: position(0) });
                }
                let Some(Some(music)) = clip.voices.get(source) else {
                    continue;
                };
                commands.push(Command::PasteBeats {
                    at: position(0),
                    music: if options.texts {
                        music.clone()
                    } else {
                        PastedBeats::new(&music.beats, false)?
                    },
                });
            }
        }
    }
    // On the beats just written.
    commands.extend(tempo_points);
    Ok(commands)
}
