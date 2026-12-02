//! The channel's requests that move around a song: open a file, move the cursor, play a
//! range. Each is handled on the UI thread; `song.open` parks the request until the tab
//! appears (the app opens files in the background).

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use gscore_automation::Reply;
use gscore_model::{BeatIndex, MeasureIndex, StaffIndex, TrackIndex, VoiceIndex};
use gscore_play::PlayState;
use serde_json::Value;

use crate::state::MeasureSelection;

use super::super::GuitarScoreApp;
use super::{OPEN_TIMEOUT, Pending, PendingKind, boolean, number, text};

impl GuitarScoreApp {
    /// Opens `song.open`'s file, or shows the tab that already has it.
    pub(super) fn start_control_open(
        &mut self,
        id: u64,
        reply: Sender<Reply>,
        params: &Value,
        ctx: &egui::Context,
    ) {
        let path = match text(params, "path") {
            Ok(Some(path)) if !path.is_empty() => PathBuf::from(path),
            Ok(_) => {
                let _ = reply.send(Reply::failed(
                    id,
                    "bad-params",
                    "\"path\" must be the file to open",
                ));
                return;
            }
            Err(message) => {
                let _ = reply.send(Reply::failed(id, "bad-params", message));
                return;
            }
        };
        if !path.is_file() {
            let _ = reply.send(Reply::failed(
                id,
                "bad-params",
                format!("{} is not a file that can be opened", path.display()),
            ));
            return;
        }
        if let Some(index) = self.find_open_tab(&path) {
            self.switch_tab(index);
            let state = self.control_state();
            let _ = reply.send(Reply::ok(id, state));
            return;
        }
        if let Some(control) = self.control.as_mut() {
            control.pending.push(Pending {
                id,
                reply,
                deadline: crate::Instant::now()
                    .checked_add(OPEN_TIMEOUT)
                    .unwrap_or_else(crate::Instant::now),
                kind: PendingKind::Open(path.clone()),
            });
        }
        self.open(path, ctx);
    }

    /// Moves the cursor. Measures, tracks and strings are 1-based; the beat is 0-based.
    pub(super) fn control_set_cursor(&mut self, params: &Value) -> Result<(), (String, String)> {
        let bad = |message: String| ("bad-params".to_owned(), message);
        let tab = self
            .tabs
            .get_mut(self.active)
            .ok_or_else(|| ("no-song".to_owned(), "no song is open".to_owned()))?;
        let song_measures = tab.document.song().measure_count();
        let song_tracks = tab.document.song().track_count();
        let current = tab.document.editor().cursor();

        let measure = number(params, "measure")
            .map_err(bad)?
            .unwrap_or(current.measure.get().saturating_add(1));
        let track = number(params, "track")
            .map_err(bad)?
            .unwrap_or(current.track.get().saturating_add(1));
        let beat = number(params, "beat").map_err(bad)?.unwrap_or(0_usize);
        let string = number(params, "string")
            .map_err(bad)?
            .unwrap_or(usize::from(current.string));
        if measure == 0 || measure > song_measures {
            return Err(bad(format!(
                "measure {measure} does not exist (the song has {song_measures})"
            )));
        }
        if track == 0 || track > song_tracks {
            return Err(bad(format!(
                "track {track} does not exist (the song has {song_tracks})"
            )));
        }
        let cursor = gscore_edit::Cursor {
            track: TrackIndex::new(track.saturating_sub(1)),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(measure.saturating_sub(1)),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
            string: u8::try_from(string).unwrap_or(u8::MAX),
        };
        tab.document.editor_mut().set_cursor(cursor);
        tab.track = track.saturating_sub(1);
        Ok(())
    }

    /// Plays from `from_measure`, looping the range when `to_measure` is given.
    pub(super) fn control_play(&mut self, params: &Value) -> Result<(), (String, String)> {
        let bad = |message: String| ("bad-params".to_owned(), message);
        let from = number(params, "from_measure")
            .map_err(bad)?
            .ok_or_else(|| bad("\"from_measure\" is required".to_owned()))?;
        let to = number(params, "to_measure").map_err(bad)?;
        let track = number(params, "track").map_err(bad)?;
        let tab = self
            .tabs
            .get(self.active)
            .ok_or_else(|| ("no-song".to_owned(), "no song is open".to_owned()))?;
        let measures = tab.document.song().measure_count();
        let tracks = tab.document.song().track_count();
        if from == 0 || from > measures {
            return Err(bad(format!(
                "measure {from} does not exist (the song has {measures})"
            )));
        }
        let last = to.unwrap_or(from);
        if last == 0 || last > measures || last < from {
            return Err(bad(format!(
                "the range {from}-{last} is not inside the song's {measures} bars"
            )));
        }
        let track =
            track.unwrap_or_else(|| tab.document.editor().cursor().track.get().saturating_add(1));
        if track == 0 || track > tracks {
            return Err(bad(format!(
                "track {track} does not exist (the song has {tracks})"
            )));
        }
        let looping = to.is_some() && boolean(params, "loop").map_err(bad)?.unwrap_or(true);

        // A fresh start: stop whatever plays, so the range and cursor apply.
        if self.playback.state() != PlayState::Stopped {
            self.stop_playback();
        }
        let selection = MeasureSelection::on(track.saturating_sub(1), from.saturating_sub(1))
            .to(last.saturating_sub(1));
        self.set_selection(Some(selection));
        self.playback.set_loop_selection(looping);
        if let Some(tab) = self.tabs.get_mut(self.active) {
            // The selection was just applied on purpose: `auto_loop` must not turn
            // looping on again when `loop` was false.
            tab.had_loop_selection = true;
            let cursor = gscore_edit::Cursor {
                track: TrackIndex::new(track.saturating_sub(1)),
                staff: StaffIndex::new(0),
                measure: MeasureIndex::new(from.saturating_sub(1)),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(0),
                string: 1,
            };
            tab.document.editor_mut().set_cursor(cursor);
            // The editor holds the same bars: the page drops a grid selection the editor
            // does not have (and the loop with it) on the next frame.
            tab.document
                .editor_mut()
                .set_selection(Some(gscore_edit::Selection::Measures {
                    anchor: MeasureIndex::new(selection.start()),
                    focus: MeasureIndex::new(selection.end()),
                    track: selection.track.map(TrackIndex::new),
                }));
            tab.track = track.saturating_sub(1);
        }
        self.play_pause();
        Ok(())
    }
}
