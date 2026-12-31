//! Comparing two songs by their music and sound, with bars aligned.
//!
//! Unlike [`crate::differences`], which compares bar N with bar N for a save check, this
//! module aligns the bars first (inserted and deleted bars are matched up) and describes
//! the differences in structured form, free of text formatting. `gscore-cli` renders it as
//! text, and the app's diff view and merge use the same types.

mod align;
mod beats;
mod content;
mod describe;
mod fields;
mod fingerprint;
mod media;
mod summary;
#[cfg(test)]
mod tests;
mod track;
pub(crate) use describe::text_or_nothing;
pub(crate) use track::written_pitch_text;
mod values;

pub use content::master_points_text;
pub use media::{linked_media_changes, linked_media_lines};
pub use media::{split_tempo_switch, with_tempo_switch};
pub use summary::moved_marks_text;

use std::fmt;

/// A reduced fraction of a whole note (an onset within a bar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Fraction {
    /// Numerator.
    pub numerator: u64,
    /// Denominator (never zero).
    pub denominator: u64,
}

impl Fraction {
    /// `numerator / denominator`, reduced; a zero denominator reads as `0/1`.
    pub fn new(numerator: u64, denominator: u64) -> Self {
        if denominator == 0 {
            return Fraction {
                numerator: 0,
                denominator: 1,
            };
        }
        let divisor = gcd(numerator, denominator);
        Fraction {
            numerator: numerator.checked_div(divisor).unwrap_or(numerator),
            denominator: denominator.checked_div(divisor).unwrap_or(denominator),
        }
    }

    /// The fraction of a model duration.
    pub fn of(duration: crate::Duration) -> Self {
        Fraction::new(duration.numerator(), duration.denominator())
    }
}

impl fmt::Display for Fraction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.numerator, self.denominator)
    }
}

/// Greatest common divisor; `gcd(0, 0) == 0`.
fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let remainder = a.checked_rem(b).unwrap_or(0);
        a = b;
        b = remainder;
    }
    a.max(1)
}

/// One field that differs, with both values shown as a person reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    /// Short readable name ("palm mute", "tempo", "tuning").
    pub what: &'static str,
    /// The value before ("nothing" when absent).
    pub before: String,
    /// The value after.
    pub after: String,
}

/// One unnamed change, for layout, score views, media and file metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// What changed ("page setup", "score views", ...).
    pub what: &'static str,
    /// The value before.
    pub before: String,
    /// The value after.
    pub after: String,
}

impl Summary {
    /// The one-line rendering ("page setup: A4 → Letter").
    pub fn line(&self) -> String {
        format!("{}: {} → {}", self.what, self.before, self.after)
    }
}

/// How old bars map to new bars, in new-bar order with removed bars in place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BarAlignment(pub Vec<BarPair>);

impl BarAlignment {
    /// Iterate over every alignment entry.
    pub fn iter(&self) -> impl Iterator<Item = &BarPair> {
        self.0.iter()
    }

    /// True when every old bar maps to the same new bar.
    pub fn is_unchanged(&self) -> bool {
        self.0
            .iter()
            .all(|pair| matches!(pair, BarPair::Same { .. }))
    }
}

/// One barred pair of bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarPair {
    /// The old and new bars are identical and aligned.
    Same {
        /// Zero-based old bar.
        old: usize,
        /// Zero-based new bar.
        new: usize,
    },
    /// The old and new bars are aligned and differ.
    Changed {
        /// Zero-based old bar.
        old: usize,
        /// Zero-based new bar.
        new: usize,
    },
    /// A bar only in the new song.
    Inserted {
        /// Zero-based new bar.
        new: usize,
    },
    /// A bar only in the old song.
    Removed {
        /// Zero-based old bar.
        old: usize,
    },
}

/// A header field that differs at an aligned bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderChange {
    /// Zero-based old bar, when the bar existed before.
    pub old: Option<usize>,
    /// Zero-based new bar, when the bar exists now.
    pub new: Option<usize>,
    /// The changed header fields.
    pub fields: Vec<FieldChange>,
}

/// A point along a track where its sound, volume, pan or sustain pedal changes, that was
/// added, removed or changed.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundPointChange {
    /// What changes there: "sound", "volume", "pan" or "sustain pedal".
    pub what: &'static str,
    /// Zero-based old bar, unless the bar was inserted.
    pub old_bar: Option<usize>,
    /// Zero-based new bar, unless the bar was removed.
    pub new_bar: Option<usize>,
    /// Position in the bar (0 to 1).
    pub position: f32,
    /// The sound's name or the value before, when there was one.
    pub before: Option<String>,
    /// The sound's name or the value after, when there is one.
    pub after: Option<String>,
}

/// A pair of tracks for downstream sound diffing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackPairing {
    /// Zero-based old track, when the track existed before.
    pub old: Option<usize>,
    /// Zero-based new track, when the track exists now.
    pub new: Option<usize>,
}

/// What changed in one bar of one track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarDiff {
    /// Zero-based old bar, if the bar existed before.
    pub old: Option<usize>,
    /// Zero-based new bar, if the bar exists now.
    pub new: Option<usize>,
    /// Voices with changes.
    pub voices: Vec<VoiceDiff>,
    /// Whether the rhythm (beat count, onsets or durations) changed.
    pub rhythm_changed: bool,
    /// The bar-repetition (simile) mark, old and new, when it changed.
    pub simile: Option<(Option<crate::SimileMark>, Option<crate::SimileMark>)>,
    /// The clef the bar is drawn in, old and new, when it changed.
    pub clef: Option<(crate::Clef, crate::Clef)>,
}

/// What changed in one voice of a bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceDiff {
    /// Zero-based voice index.
    pub voice: usize,
    /// Beat changes in order.
    pub beats: Vec<BeatChange>,
}

/// Where a beat starts within a bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BeatPos {
    /// Zero-based beat index in the new voice (or old voice for a removed beat).
    pub index: usize,
    /// Onset within the bar, as a fraction of a whole note.
    pub onset: Fraction,
}

/// One beat change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BeatChange {
    /// A beat only in the new bar.
    Added {
        /// Its position.
        at: BeatPos,
        /// The beat's fields (a one-entry summary).
        beat: Vec<FieldChange>,
        /// Its notes.
        notes: Vec<NoteChange>,
        /// A readable description ("quarter note, string 2 fret 3").
        description: String,
    },
    /// A beat only in the old bar.
    Removed {
        /// Its position.
        at: BeatPos,
        /// The beat's fields (a one-entry summary).
        beat: Vec<FieldChange>,
        /// Its notes.
        notes: Vec<NoteChange>,
        /// A readable description.
        description: String,
    },
    /// A beat whose content or notes changed.
    Changed {
        /// Its position.
        at: BeatPos,
        /// Changed beat fields.
        beat: Vec<FieldChange>,
        /// Changed notes.
        notes: Vec<NoteChange>,
    },
}

impl BeatChange {
    /// The beat's position.
    pub fn at(&self) -> BeatPos {
        match self {
            BeatChange::Added { at, .. }
            | BeatChange::Removed { at, .. }
            | BeatChange::Changed { at, .. } => *at,
        }
    }
}

/// One note change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteChange {
    /// A note only in the new beat.
    Added {
        /// One-based string number (0 when the stored string is invalid).
        string: u8,
        /// Fret value, when known.
        fret: Option<i16>,
        /// Readable description.
        description: String,
    },
    /// A note only in the old beat.
    Removed {
        /// One-based string number.
        string: u8,
        /// Fret value, when known.
        fret: Option<i16>,
        /// Readable description.
        description: String,
    },
    /// A note that changed on the same string.
    Changed {
        /// One-based string number.
        string: u8,
        /// Changed note fields.
        fields: Vec<FieldChange>,
    },
}

/// What changed in one track, or that it was added or removed.
#[derive(Debug, Clone, PartialEq)]
pub enum TrackDiff {
    /// A track only in the new song.
    Added {
        /// Zero-based new track.
        new: usize,
        /// Track name.
        name: String,
        /// Instrument label.
        instrument: String,
    },
    /// A track only in the old song.
    Removed {
        /// Zero-based old track.
        old: usize,
        /// Track name.
        name: String,
        /// Instrument label.
        instrument: String,
    },
    /// A track in both songs, aligned.
    Matched {
        /// Zero-based old track.
        old: usize,
        /// Zero-based new track.
        new: usize,
        /// Old and new names when the track was renamed.
        renamed: Option<(String, String)>,
        /// Track property changes (instrument, tuning, capo, program, volume, pan, ...).
        fields: Vec<FieldChange>,
        /// Where the sound, volume and pan change along the song.
        sound_changes: Vec<SoundPointChange>,
        /// Changed, inserted or removed bars.
        bars: Vec<BarDiff>,
    },
}

/// The complete diff of two songs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SongDiff {
    /// Song-wide information changes (title, tempo, notes, lyrics, ...).
    pub song: Vec<FieldChange>,
    /// How old bars map to new bars.
    pub bars: BarAlignment,
    /// Per aligned bar header changes.
    pub headers: Vec<HeaderChange>,
    /// Track changes.
    pub tracks: Vec<TrackDiff>,
    /// One-line layout, score view, media and metadata summaries.
    pub summaries: Vec<Summary>,
}

impl SongDiff {
    /// True when nothing at all changed.
    pub fn is_empty(&self) -> bool {
        self.song.is_empty()
            && self.headers.is_empty()
            && self.summaries.is_empty()
            && self.tracks.iter().all(|track| match track {
                TrackDiff::Added { .. } | TrackDiff::Removed { .. } => false,
                TrackDiff::Matched {
                    renamed,
                    fields,
                    sound_changes,
                    bars,
                    ..
                } => {
                    renamed.is_none()
                        && fields.is_empty()
                        && sound_changes.is_empty()
                        && bars.is_empty()
                }
            })
            && self.bars.is_unchanged()
    }

    /// The aligned track pairings, for the sound-block diff.
    pub fn track_pairings(&self) -> Vec<TrackPairing> {
        let mut pairings = Vec::with_capacity(self.tracks.len());
        for track in &self.tracks {
            match track {
                TrackDiff::Added { new, .. } => pairings.push(TrackPairing {
                    old: None,
                    new: Some(*new),
                }),
                TrackDiff::Removed { old, .. } => pairings.push(TrackPairing {
                    old: Some(*old),
                    new: None,
                }),
                TrackDiff::Matched { old, new, .. } => pairings.push(TrackPairing {
                    old: Some(*old),
                    new: Some(*new),
                }),
            }
        }
        pairings
    }
}

/// Compares `before` and `after`, aligning bars and tracks.
pub fn diff(before: &crate::Song, after: &crate::Song) -> SongDiff {
    let matched = align::match_tracks(before, after);
    let bars = align::align_bars(before, after, &matched);
    let mut song = content::compare_song(before, after, &bars);
    if let Some((before, after)) = align::moved_tracks(after, &matched) {
        song.push(FieldChange {
            what: "order of the tracks",
            before,
            after,
        });
    }
    let headers = content::compare_headers(before, after, &bars);
    let tracks = matched
        .into_iter()
        .map(|matched| match matched {
            align::MatchedTrack::Added { new } => {
                let track = after.track(crate::TrackIndex::new(new));
                TrackDiff::Added {
                    new,
                    name: track
                        .as_ref()
                        .map_or_else(String::new, |t| t.name().to_owned()),
                    instrument: track
                        .as_ref()
                        .map_or_else(String::new, content::instrument_label),
                }
            }
            align::MatchedTrack::Removed { old } => {
                let track = before.track(crate::TrackIndex::new(old));
                TrackDiff::Removed {
                    old,
                    name: track
                        .as_ref()
                        .map_or_else(String::new, |t| t.name().to_owned()),
                    instrument: track
                        .as_ref()
                        .map_or_else(String::new, content::instrument_label),
                }
            }
            align::MatchedTrack::Pair { old, new, renamed } => {
                content::matched_track(before, after, old, new, renamed, &bars)
            }
        })
        .collect();
    let summaries = summary::summaries(before, after, &bars);
    SongDiff {
        song,
        bars,
        headers,
        tracks,
        summaries,
    }
}
