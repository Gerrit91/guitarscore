//! Pasting for a track with other strings: the notes keep their pitch instead of their frets.

use gscore_model::{CopiedBeat, OpenStrings, StaffIndex, TrackIndex, keep_pitch};

use super::Selection;
use super::clipboard::Clip;
use crate::PastedBeats;
use crate::editor::EditError;
use crate::tab_editor::{Outcome, TabEditor};

/// What a paste that keeps the pitch does with the copied notes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SamePitch {
    /// They get other frets. `below` of them fit on no string and get a negative one.
    Refretted {
        /// How many notes those are.
        below: usize,
    },
    /// The strings there sound the same, or nothing was copied: nothing is to be done.
    SameStrings,
    /// Drum sounds have no pitch to keep.
    Drums,
    /// Notes copied with several cursors go on the strings of the cursors.
    OnCursors,
    /// More notes sound together than there are strings.
    TooFewStrings,
}

/// The beats of one voice in consecutive bars, with their notes at the same pitch on `to`.
fn refret<'a>(
    bars: impl Iterator<Item = &'a mut PastedBeats>,
    from: &OpenStrings,
    to: &OpenStrings,
) -> Result<usize, EditError> {
    let mut bars: Vec<_> = bars.collect();
    let mut run: Vec<CopiedBeat> = Vec::new();
    for bar in &bars {
        run.extend(bar.beats.iter().cloned());
    }
    let below = keep_pitch(&mut run, from, to).map_err(EditError::Model)?;
    let mut rest = run.as_slice();
    for bar in &mut bars {
        let Some((own, after)) = rest.split_at_checked(bar.beats.len()) else {
            break;
        };
        rest = after;
        **bar = PastedBeats::new(own, true)?;
    }
    Ok(below)
}

impl TabEditor {
    /// [`TabEditor::paste_clipboard`], but on a track with other strings the notes keep their
    /// pitch, not their frets. What fits on no string gets a negative fret.
    pub fn paste_keeping_pitch(&mut self) -> Result<Outcome, EditError> {
        let (clip, _) = self.at_same_pitch(self.clipboard.clone())?;
        self.paste_clip(clip)
    }

    /// What keeping the pitch would do where they would be pasted now.
    pub fn same_pitch(&self) -> SamePitch {
        if matches!(self.clipboard, Clip::Pieces { whole: false, .. }) {
            return SamePitch::OnCursors;
        }
        let clip = &self.clipboard;
        let strings = self.clip_strings(clip);
        if strings.iter().all(|(from, to)| from.sound_alike(to)) {
            return SamePitch::SameStrings;
        }
        if strings
            .iter()
            .all(|(from, to)| from.sound_alike(to) || from.is_drums() || to.is_drums())
        {
            return SamePitch::Drums;
        }
        match self.at_same_pitch(clip.clone()) {
            Ok((_, below)) => SamePitch::Refretted { below },
            Err(_) => SamePitch::TooFewStrings,
        }
    }

    /// The staff copied beats go to.
    fn beats_target(&self) -> (TrackIndex, StaffIndex) {
        match self.selection {
            Some(Selection::Beats { track, staff, .. }) => (track, staff),
            _ => (self.cursor().track, self.cursor().staff),
        }
    }

    /// The staff a copied piece goes to.
    fn piece_target(&self) -> (TrackIndex, StaffIndex) {
        match self.selection {
            Some(Selection::Measures {
                track: Some(track), ..
            }) => (track, self.cursor().staff),
            _ => self.beats_target(),
        }
    }

    /// The strings of each copied staff, and of the one it goes to.
    fn clip_strings(&self, clip: &Clip) -> Vec<(OpenStrings, OpenStrings)> {
        let song = self.song();
        let pair = |from: &Option<OpenStrings>, (track, staff)| {
            Some((from.clone()?, song.open_strings(track, staff)?))
        };
        match clip {
            Clip::Empty => Vec::new(),
            Clip::Beats { strings, .. } => pair(strings, self.beats_target()).into_iter().collect(),
            Clip::Pieces { pieces, .. } => {
                let target = self.piece_target();
                let pieces = pieces.iter().filter(|piece| piece.is_there());
                pieces
                    .filter_map(|piece| pair(&piece.strings, target))
                    .collect()
            }
            Clip::Measures {
                staves, strings, ..
            } => {
                let (staves, _) = self.to_paste_track(staves.clone());
                let staves = staves.iter().zip(strings);
                staves
                    .filter_map(|((track, staff, _), from)| pair(from, (*track, *staff)))
                    .collect()
            }
        }
    }

    /// `clip` with its notes at the same pitch on the strings it would be pasted on, and how
    /// many of them got a negative fret.
    pub(super) fn at_same_pitch(&self, mut clip: Clip) -> Result<(Clip, usize), EditError> {
        let song = self.song();
        let mut below = 0_usize;
        match &mut clip {
            Clip::Empty => {}
            Clip::Pieces { whole: false, .. } => {
                return Err(EditError::Unsupported(
                    "notes copied with several cursors go on the strings of the cursors".to_owned(),
                ));
            }
            Clip::Beats {
                groups, strings, ..
            } => {
                let (track, staff) = self.beats_target();
                if let (Some(from), Some(to)) = (&*strings, song.open_strings(track, staff)) {
                    let bars = groups.iter_mut().filter_map(|group| group.music.as_mut());
                    below = refret(bars, from, &to)?;
                }
            }
            Clip::Pieces { pieces, .. } => {
                let (track, staff) = self.piece_target();
                let to = song.open_strings(track, staff);
                for piece in pieces {
                    if let (Some(from), Some(to)) = (&piece.strings, &to) {
                        let music = piece.music.as_mut().map(|(music, _)| music);
                        below = below.saturating_add(refret(music.into_iter(), from, to)?);
                    }
                }
            }
            Clip::Measures {
                staves, strings, ..
            } => {
                let (mut there, _) = self.to_paste_track(std::mem::take(staves));
                for ((track, staff, bars), from) in there.iter_mut().zip(&*strings) {
                    let (Some(from), Some(to)) = (from, song.open_strings(*track, *staff)) else {
                        continue;
                    };
                    let voices = bars.iter().map(|bar| bar.voices.len()).max();
                    for voice in 0..voices.unwrap_or(0) {
                        let own = bars.iter_mut();
                        let own = own.filter_map(|bar| bar.voices.get_mut(voice)?.as_mut());
                        below = below.saturating_add(refret(own, from, &to)?);
                    }
                }
                *staves = there;
            }
        }
        Ok((clip, below))
    }
}
