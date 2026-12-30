//! Bars, voices, beats and notes differences.

use super::fields;
use crate::Song;
use crate::compare::{self, BeatContent, NoteContent};
use crate::diff::describe::{self, BeatExtra};
use crate::diff::{
    BarAlignment, BarDiff, BarPair, BeatChange, BeatPos, FieldChange, Fraction, NoteChange,
    VoiceDiff,
};
use crate::duration::Duration;
use crate::position::{MeasureIndex, StaffIndex, TrackIndex, VoiceIndex};
use crate::views::{BeatKind, MeasureView, TrackView, VoiceView};

/// How many voice slots one staff reserves before the next staff's voices start.
const VOICES_PER_STAFF: usize = 8;
/// Most beats per voice for the full beat LCS; beyond this beats pair by position.
const MAX_LCS_BEATS: usize = 2000;

/// One beat with its position and content, owned for comparison.
#[derive(Clone)]
struct BeatData {
    index: usize,
    onset: Fraction,
    content: BeatContent,
    extra: BeatExtra,
    description: String,
}

impl PartialEq for BeatData {
    fn eq(&self, other: &Self) -> bool {
        self.content == other.content && self.extra == other.extra
    }
}

/// Reads the non-placeholder beats of a voice with their onsets and content.
fn beat_data_list(voice: Option<VoiceView<'_>>) -> Vec<BeatData> {
    let Some(voice) = voice else {
        return Vec::new();
    };
    let mut onset = Duration::ZERO;
    let mut out = Vec::new();
    for beat in voice.beats() {
        if beat.kind() == BeatKind::Empty {
            continue;
        }
        let content = compare::beat_content(&beat);
        let extra = BeatExtra::of(&beat);
        let description = describe::beat_description(&content, &extra);
        let duration = beat.duration().unwrap_or(Duration::ZERO);
        let beat_index = beat.index().get();
        out.push(BeatData {
            index: beat_index,
            onset: Fraction::of(onset),
            content,
            extra,
            description,
        });
        if !beat.is_grace() {
            onset = onset.checked_add(duration).unwrap_or(onset);
        }
    }
    out
}

/// Whether two beats have the same rhythm (count, onsets, lengths and grace flags).
fn same_rhythm(old: &[BeatData], new: &[BeatData]) -> bool {
    if old.len() != new.len() {
        return false;
    }
    old.iter().zip(new.iter()).all(|(old, new)| {
        old.onset == new.onset
            && old.content.duration == new.content.duration
            && old.content.grace == new.content.grace
    })
}

/// The string number a note change names.
fn note_change_string(change: &NoteChange) -> u8 {
    match change {
        NoteChange::Added { string, .. }
        | NoteChange::Removed { string, .. }
        | NoteChange::Changed { string, .. } => *string,
    }
}

/// Changed notes of a beat, matched by string.
fn compare_notes(old: &[NoteContent], new: &[NoteContent]) -> Vec<NoteChange> {
    let mut new_used = vec![false; new.len()];
    let mut changes = Vec::new();
    for old_note in old {
        let found = new.iter().enumerate().position(|(index, new_note)| {
            !new_used.get(index).copied().unwrap_or(false) && new_note.string == old_note.string
        });
        match found {
            Some(index) => {
                if let Some(slot) = new_used.get_mut(index) {
                    *slot = true;
                }
                if let Some(new_note) = new.get(index) {
                    let fields = fields::note_fields(old_note, new_note);
                    if !fields.is_empty() {
                        changes.push(NoteChange::Changed {
                            string: new_note.string.unwrap_or(0),
                            fields,
                        });
                    }
                }
            }
            None => changes.push(NoteChange::Removed {
                string: old_note.string.unwrap_or(0),
                fret: old_note.fret,
                description: describe::note_description(old_note),
            }),
        }
    }
    for (index, new_note) in new.iter().enumerate() {
        if new_used.get(index).copied().unwrap_or(false) {
            continue;
        }
        changes.push(NoteChange::Added {
            string: new_note.string.unwrap_or(0),
            fret: new_note.fret,
            description: describe::note_description(new_note),
        });
    }
    changes.sort_by_key(note_change_string);
    changes
}

/// A changed beat with its field and note changes, if anything differs.
fn changed_beat(old: &BeatData, new: &BeatData) -> Option<BeatChange> {
    let beat = fields::beat_fields(&old.content, &new.content, &old.extra, &new.extra);
    let notes = compare_notes(&old.content.notes, &new.content.notes);
    if beat.is_empty() && notes.is_empty() {
        return None;
    }
    Some(BeatChange::Changed {
        at: BeatPos {
            index: new.index,
            onset: new.onset,
        },
        beat,
        notes,
    })
}

/// A beat added to a bar.
fn added_beat(beat: BeatData) -> BeatChange {
    let notes = beat
        .content
        .notes
        .iter()
        .map(|note| NoteChange::Added {
            string: note.string.unwrap_or(0),
            fret: note.fret,
            description: describe::note_description(note),
        })
        .collect();
    BeatChange::Added {
        at: BeatPos {
            index: beat.index,
            onset: beat.onset,
        },
        beat: vec![FieldChange {
            what: "beat",
            before: "nothing".to_owned(),
            after: beat.description.clone(),
        }],
        notes,
        description: beat.description,
    }
}

/// A beat removed from a bar.
fn removed_beat(beat: BeatData) -> BeatChange {
    let notes = beat
        .content
        .notes
        .iter()
        .map(|note| NoteChange::Removed {
            string: note.string.unwrap_or(0),
            fret: note.fret,
            description: describe::note_description(note),
        })
        .collect();
    BeatChange::Removed {
        at: BeatPos {
            index: beat.index,
            onset: beat.onset,
        },
        beat: vec![FieldChange {
            what: "beat",
            before: beat.description.clone(),
            after: "nothing".to_owned(),
        }],
        notes,
        description: beat.description,
    }
}

/// Pairs unmatched beat runs as changed while both sides have beats, the rest added/removed.
fn emit_unmatched_beats(old: &[BeatData], new: &[BeatData], changes: &mut Vec<BeatChange>) {
    let count = old.len().max(new.len());
    for offset in 0..count {
        match (old.get(offset), new.get(offset)) {
            (Some(old), Some(new)) => {
                if old != new
                    && let Some(change) = changed_beat(old, new)
                {
                    changes.push(change);
                }
            }
            (Some(old), None) => changes.push(removed_beat(old.clone())),
            (None, Some(new)) => changes.push(added_beat(new.clone())),
            (None, None) => {}
        }
    }
}

/// Compares the beats of one voice, using an LCS when the rhythm changed.
fn diff_voice(old: Vec<BeatData>, new: Vec<BeatData>) -> (Vec<BeatChange>, bool) {
    let rhythm_changed = !same_rhythm(&old, &new);
    let mut changes = Vec::new();
    if !rhythm_changed {
        for (old_beat, new_beat) in old.iter().zip(new.iter()) {
            if old_beat != new_beat
                && let Some(change) = changed_beat(old_beat, new_beat)
            {
                changes.push(change);
            }
        }
        return (changes, rhythm_changed);
    }
    if old.len() > MAX_LCS_BEATS || new.len() > MAX_LCS_BEATS {
        emit_unmatched_beats(&old, &new, &mut changes);
        return (changes, rhythm_changed);
    }
    let matches = super::align::lcs_matches(&old, &new);
    let mut old_at = 0_usize;
    let mut new_at = 0_usize;
    for (old_match, new_match) in matches {
        let old_run = old.get(old_at..old_match).unwrap_or_default();
        let new_run = new.get(new_at..new_match).unwrap_or_default();
        emit_unmatched_beats(old_run, new_run, &mut changes);
        old_at = old_match.saturating_add(1);
        new_at = new_match.saturating_add(1);
    }
    let old_run = old.get(old_at..).unwrap_or_default();
    let new_run = new.get(new_at..).unwrap_or_default();
    emit_unmatched_beats(old_run, new_run, &mut changes);
    (changes, rhythm_changed)
}

/// Gets a measure of one staff of a track.
fn measure_of<'a>(
    song: &'a Song,
    track: usize,
    staff: usize,
    bar: usize,
) -> Option<MeasureView<'a>> {
    song.staff(TrackIndex::new(track), StaffIndex::new(staff))?
        .measure(MeasureIndex::new(bar))
}

/// The differences in one aligned (or inserted/removed) bar of one track.
fn bar_diff(
    before: &Song,
    after: &Song,
    old_track: usize,
    old_bar: Option<usize>,
    new_track: usize,
    new_bar: Option<usize>,
) -> BarDiff {
    let old_view = before.track(TrackIndex::new(old_track));
    let new_view = after.track(TrackIndex::new(new_track));
    let old_staffs = old_view.as_ref().map_or(0, TrackView::staff_count);
    let new_staffs = new_view.as_ref().map_or(0, TrackView::staff_count);
    let staff_count = old_staffs.max(new_staffs);
    let mut voices = Vec::new();
    let mut rhythm_changed = false;
    for staff in 0..staff_count {
        let old_measure = old_bar.and_then(|bar| measure_of(before, old_track, staff, bar));
        let new_measure = new_bar.and_then(|bar| measure_of(after, new_track, staff, bar));
        let old_voices = old_measure
            .as_ref()
            .map_or(0, |measure| measure.voices().len());
        let new_voices = new_measure
            .as_ref()
            .map_or(0, |measure| measure.voices().len());
        let voice_count = old_voices.max(new_voices);
        for local in 0..voice_count {
            let old_voice = old_measure.and_then(|measure| measure.voice(VoiceIndex::new(local)));
            let new_voice = new_measure.and_then(|measure| measure.voice(VoiceIndex::new(local)));
            let (beat_changes, voice_rhythm) =
                diff_voice(beat_data_list(old_voice), beat_data_list(new_voice));
            if beat_changes.is_empty() && !voice_rhythm {
                continue;
            }
            rhythm_changed |= voice_rhythm;
            if !beat_changes.is_empty() {
                voices.push(VoiceDiff {
                    voice: staff.saturating_mul(VOICES_PER_STAFF).saturating_add(local),
                    beats: beat_changes,
                });
            }
        }
    }
    // The simile mark of the first staff: Guitar Pro keeps it per bar of a track.
    let simile_of = |song: &Song, track, bar: Option<usize>| {
        bar.and_then(|bar| measure_of(song, track, 0, bar))
            .and_then(|measure| measure.simile_mark())
    };
    let (old_simile, new_simile) = (
        simile_of(before, old_track, old_bar),
        simile_of(after, new_track, new_bar),
    );
    // A bar only one side has brings its clef along, and drums have none.
    let clef_of = |song: &Song, track, bar: Option<usize>| {
        let view = song.track(TrackIndex::new(track))?;
        compare::shown_clef(&view, &measure_of(song, track, 0, bar?)?)
    };
    let clefs = clef_of(before, old_track, old_bar).zip(clef_of(after, new_track, new_bar));
    BarDiff {
        old: old_bar,
        new: new_bar,
        voices,
        rhythm_changed,
        simile: (old_simile != new_simile).then_some((old_simile, new_simile)),
        clef: clefs.filter(|(old, new)| old != new),
    }
}

/// The changed, inserted and removed bars of a matched track.
pub(crate) fn compare_bars(
    before: &Song,
    after: &Song,
    old_track: usize,
    new_track: usize,
    bars: &BarAlignment,
) -> Vec<BarDiff> {
    let mut out = Vec::new();
    for pair in bars.iter() {
        match *pair {
            BarPair::Same { .. } => {}
            BarPair::Changed { old, new } => {
                let diff = bar_diff(before, after, old_track, Some(old), new_track, Some(new));
                let signs = diff.simile.is_some() || diff.clef.is_some();
                if !diff.voices.is_empty() || diff.rhythm_changed || signs {
                    out.push(diff);
                }
            }
            BarPair::Inserted { new } => out.push(bar_diff(
                before,
                after,
                old_track,
                None,
                new_track,
                Some(new),
            )),
            BarPair::Removed { old } => out.push(bar_diff(
                before,
                after,
                old_track,
                Some(old),
                new_track,
                None,
            )),
        }
    }
    out
}
