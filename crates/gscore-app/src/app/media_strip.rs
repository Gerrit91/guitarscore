//! The sync strip (M27 step 3): a band above the song grid while the open song links a
//! recording. A row of controls (play along, what is heard, volume, automatic sync, zoom)
//! above the recording's waveform, on which the score's bars are drawn where they play now,
//! the sync points as markers, and the playhead. A linked video is shown and pinned from
//! here, but it never provides sync points of its own.
//!
//! - Dragging a marker moves its time in the recording (one undo step per drag; it stays
//!   between its neighbours and a few points away from them on screen, so the points keep
//!   their order and none hides another). The marker nearest the pointer is taken.
//! - Ctrl + mouse wheel (or a pinch) zooms around the pointer; only the flags that have
//!   room are labelled, the others are small handles.
//! - Clicking the waveform moves playback there (stopped: the cursor).
//! - Right-click: pin the cursor's bar at that place, or remove a marker.
//! - Double-click a bar's marker, or choose it with the keyboard and press Enter: it
//!   becomes a sync point, or no longer one; Alt + ← / → move it (`media_marks`).
//! - T while the song plays along (the strip has the keyboard): the bar starting nearest to
//!   now is pinned at the time heard, so tapping on downbeats corrects the sync.
//! - Sync Automatically: the score is matched with the recording (`align_recording`) and
//!   every bar pinned where it is played; done by itself when a recording is linked.
//!
//! Every change is a `SetSongMedia` command, so it can be undone and is saved with the
//! song; playback is retimed from the song's state (`sync_song_media`).

use egui::{Align, Align2, Color32, FontId, Layout, Rect, Sense, Stroke, UiBuilder, pos2, vec2};
use gscore_edit::Command;
use gscore_model::{BeatIndex, MeasureIndex, Song, TrackColor};
use gscore_play::{MAX_MEDIA_MICROS, PlayState, Sequence, SyncPoint, resolve_point};

use std::sync::Arc;

use super::GuitarScoreApp;
use super::grid::mixer;
use super::icons::{self, Icon};
use super::media::{
    ColorRow, Heard, MAX_LEAD_MICROS, MediaPoint, MediaSource, MediaState, Pitch, SourceToggle,
};
use super::media_marks::{self, Mark, MarkKey};
use super::media_recording::SyncOrigin;
use super::style;
use super::swatches::color32;
use super::tab::TabId;

/// The strip's height at first (and its least): its controls and the waveform.
pub(super) const STRIP_HEIGHT: f32 = 104.0;
/// The shortest the strip is dragged.
pub(super) const STRIP_MIN_HEIGHT: f32 = 88.0;
/// The tallest the strip is dragged.
pub(super) const STRIP_MAX_HEIGHT: f32 = 420.0;
/// The waveform's least height (the strip can be dragged shorter; the waveform shrinks).
const WAVE_HEIGHT: f32 = 24.0;
/// Room under the waveform for its scroll bar.
const SCROLL_BAR_ROOM: f32 = 10.0;
/// How close (in points) the pointer must be to a marker line to take it.
const MARKER_GRAB: f32 = 6.0;
/// How far right of a marker line a press may land on its flag (the label), not only on
/// the thin line; a flag is up to a few characters wide.
const FLAG_GRAB: f32 = 44.0;
/// The top band of the waveform where the flags are drawn.
const FLAG_BAND_HEIGHT: f32 = 20.0;
/// The closest zoom, in points per second of the recording.
const MAX_ZOOM: f32 = 400.0;
/// One zoom step.
const ZOOM_STEP: f32 = 1.6;
/// A dragged marker keeps this far from its neighbours, and at least this far on screen.
pub(super) const NEIGHBOUR_GAP_MICROS: i64 = 10_000;
const MIN_GAP_POINTS: f32 = 8.0;
/// The strip shows this much before the recording's start (more when a bar starts earlier),
/// so the first bar can go where a pickup's rests, not recorded, put it.
const PRE_ROLL_MICROS: i64 = 2_000_000;
/// A song that fills less than this share of its recording or video (one song of a live
/// concert's video) is shown alone: from this far before its first bar to as far after
/// its end ("Show the whole video" shows all of it).
const SONG_SPAN_SHARE: f64 = 0.6;
const SONG_MARGIN_MICROS: i64 = 10_000_000;
/// Within this many points of the view's edge, a dragged marker scrolls the waveform.
const EDGE_SCROLL: f32 = 24.0;

/// What the strip remembers between frames (not part of the song).
#[derive(Debug, Default)]
pub(super) struct StripView {
    /// Points per second of the recording; 0 fits the whole recording into the strip.
    zoom: f32,
    /// The marker being dragged.
    drag: Option<Drag>,
    /// A rejected move was logged for the current drag (the debug log).
    drag_rejected: bool,
    /// The volume while its knob is dragged (written to the song on release).
    pub(super) volume: Option<f32>,
    /// The strip's height when its top border drag started.
    resize_from: Option<f32>,
    /// The little volume/mute panel is shown (the speaker in the icon row toggles it).
    pub(super) show_volume: bool,
    /// The speaker button's rect from this frame, so the panel opens under it.
    pub(super) volume_button: Option<Rect>,
    /// Where the context menu was opened, in recording microseconds, and the marker there.
    menu: Option<(i64, Option<usize>)>,
    /// How far the waveform is scrolled, and where to scroll it next frame (zooming keeps
    /// the place under the pointer).
    scrolled: f32,
    scroll_to: Option<f32>,
    /// A zoom button was pressed: the next frame zooms around the playhead, so zooming
    /// goes to where the audio is (not to the start).
    zoom_to_playhead: bool,
    /// The scale (points per second) the waveform was drawn at in the last frame.
    drawn_scale: f32,
    /// The song's sequence, synchronized to its points, for the song and revision it was
    /// built for (playback has none before the song is first played).
    sequence: Option<(SongRevision, Option<Arc<Sequence>>)>,
    /// The exact place last clicked on the waveform (a played tick), with the tab and the
    /// cursor the click put on the nearest beat: while the cursor stays there, the position
    /// line shows that place and playing starts from it.
    clicked: Option<(TabId, gscore_edit::Cursor, u64)>,
    /// The strip has the keyboard (a click on the waveform gave it; a press elsewhere
    /// takes it away), for the song in this tab, and where the strip is on screen.
    pub(super) keys: bool,
    /// A hand-set point was changed or created since the last automatic sync: Sync
    /// Automatically can now use it to realign the automatic points.
    pub(super) sync_stale: Option<TabId>,
    /// The Sync mode is on for this tab: the audio has its own cursor and
    /// playback, and the score does not follow it.
    pub(super) sync_mode: Option<TabId>,
    /// Where the audio cursor is while sync mode is stopped (microseconds into the
    /// recording).
    pub(super) sync_audio_micros: i64,
    /// Where the audio playback started (microseconds into the recording). Return on Stop
    /// puts the audio cursor back here; a click or arrow while playing moves it.
    pub(super) sync_start_micros: Option<i64>,
    pub(super) keys_tab: Option<TabId>,
    pub(super) rect: Option<Rect>,
    /// The chosen marker, and the keys taken for the markers, not yet carried out.
    pub(super) chosen: Option<Mark>,
    pub(super) keys_taken: Vec<MarkKey>,
    /// The marker the last Alt + arrow moved: moving it on is the same undo step.
    pub(super) last_nudge: Option<Mark>,
    /// Scroll the chosen marker into view (the keys moved it).
    pub(super) reveal: bool,
    /// The playhead was on screen at the last frame while playing: the view follows it
    /// only then (scrolled away by hand, it stays where it was put).
    line_seen: bool,
    /// Playback was playing at the last frame (a fresh start shows the playhead once).
    was_playing: bool,
    /// The song is a short part of its recording or video (at the last frame): only that
    /// part is shown unless `whole` is on.
    croppable: bool,
    whole: bool,
}

/// A song as it was at one edit: its tab and its editor's revision.
type SongRevision = (TabId, u64);

#[derive(Debug, Clone, Copy)]
struct Drag {
    /// Which point (in the song's list).
    index: usize,
    /// Where it is now, and how far it may go.
    micros: i64,
    low: i64,
    high: i64,
    /// How far right of the marker's line the pointer grabbed it (its flag's label): the
    /// line follows the same offset, so grabbing the number does not jump the marker.
    grab: i64,
}

/// A change the strip asks for, carried out after drawing.
pub(super) enum Action {
    Write(MediaState),
    /// The same undo step as the write before it.
    WriteOn(MediaState),
    Gain(f32),
    Seek(u64),
    Relink,
    /// Has Save put the recording into the song's file, or not.
    SaveInFile(bool),
    /// Unlinks the recording, keeping its sync points and a linked video.
    UnlinkRecording,
    AutoSync,
    /// Turns the Sync mode on or off.
    ToggleSyncMode,
    /// Seeks the audio cursor (sync mode only), without moving the score cursor.
    SeekAudio(i64),
    /// Opens the add-sync-marker dialogue, at a time in the recording (`None`: the
    /// playhead now).
    OpenSyncMarker(Option<i64>),
    /// Pins the video's current frame at a time in the recording the waveform was clicked
    /// at (one offset, one undo step).
    PinVideoHere(i64),
}

/// The "Add Sync Marker" dialogue: pins a bar (and beat) at a time, in either mode.
#[derive(Debug)]
pub(super) struct SyncMarkerDialog {
    /// The tab it was opened for (switching tabs closes it).
    tab: TabId,
    /// The bar typed, one-based.
    bar: String,
    /// The beat typed, one-based.
    beat: String,
    /// The time typed: `M:SS.mmm`, or seconds.
    time: String,
    /// Where the window sits.
    pos: Option<egui::Pos2>,
    /// The bar field takes the keyboard on the first frame.
    focused: bool,
    /// Why the last Pin did nothing.
    error: Option<String>,
}

/// What the song grid's master row shows of the linked recording: each bar's first pass
/// of it in the bar's column.
pub(super) struct MasterWave {
    pub(super) recording: Arc<gscore_audio::Recording>,
    /// Each measure's first pass in the recording, (start, end) in microseconds, by the
    /// measure's index (`None` for a measure never played).
    pub(super) bars: Vec<Option<(i64, i64)>>,
    /// Where playback is (stopped: the cursor), as a measure and where in it.
    pub(super) position: Option<(usize, f32)>,
}

impl GuitarScoreApp {
    /// The open song's sequence on the recording's time, built once per revision.
    pub(super) fn strip_sequence(&mut self) -> Option<Arc<Sequence>> {
        let tab = self.tabs.get(self.active)?;
        let key = (tab.id, tab.document.editor().revision());
        match &self.recording.view.sequence {
            Some((built, sequence)) if *built == key => sequence.clone(),
            _ => {
                let song = tab.document.song();
                let sequence =
                    MediaState::of_song(song).and_then(|state| synchronized(song, &state));
                self.recording.view.sequence = Some((key, sequence.clone()));
                sequence
            }
        }
    }

    /// Where the position line goes, as a played tick: playback's place, or stopped, the
    /// cursor (in the pass playback last was in, if it was in the cursor's bar, else its
    /// first).
    pub(super) fn position_tick(&self, sequence: &Sequence) -> Option<u64> {
        let at = self.playback.display_position();
        if self.playback.state() != PlayState::Stopped {
            return Some(at);
        }
        if let Some(tick) = self.clicked_tick() {
            return Some(tick);
        }
        let tab = self.tabs.get(self.active)?;
        let cursor = tab.document.editor().cursor();
        let first = sequence.tick_of(tab.document.song(), cursor.position())?;
        let offset = sequence
            .measures
            .iter()
            .find(|span| span.measure == cursor.measure)
            .map_or(0, |span| first.saturating_sub(span.start));
        Some(
            sequence
                .measures
                .iter()
                .find(|span| span.measure == cursor.measure && (span.start..span.end).contains(&at))
                .map_or(first, |span| span.start + offset),
        )
    }

    /// Whether the Sync mode is on for the open tab.
    pub(super) fn sync_mode_active(&self) -> bool {
        self.tabs
            .get(self.active)
            .is_some_and(|tab| self.recording.view.sync_mode == Some(tab.id))
    }

    /// The audio's time in sync mode: the playback position while it runs, else the audio
    /// cursor stored when it was last stopped or sought.
    fn sync_audio_now(&self, sequence: &Sequence, state: &MediaState) -> i64 {
        let lead = state.lead() as i64;
        if self.playback.state() == PlayState::Stopped {
            self.recording.view.sync_audio_micros
        } else {
            sequence.tempo.micros_at(self.playback.position()) as i64 - lead
        }
    }

    /// The exact tick Play starts from, when it does not resume or start from a loop or
    /// selection (`from_cursor`): a place clicked on the recording's waveform (the cursor
    /// is only the nearest beat to it), or the audio cursor in sync mode.
    pub(super) fn exact_play_start(&mut self, from_cursor: bool) -> Option<u64> {
        if self.sync_mode_active() && from_cursor {
            let sequence = self.strip_sequence()?;
            let state = MediaState::of_song(self.document()?.song())?;
            let micros = self.sync_audio_now(&sequence, &state);
            let lead = state.lead() as i64;
            return Some(
                sequence
                    .tempo
                    .tick_at(u64::try_from(micros.saturating_add(lead)).unwrap_or(0)),
            );
        }
        if !from_cursor || self.playback.state() == PlayState::Playing {
            return None;
        }
        self.clicked_tick()
    }

    /// The exact place last clicked on the waveform, while the cursor is still on the beat
    /// the click put it on.
    pub(super) fn clicked_tick(&self) -> Option<u64> {
        let (id, cursor, tick) = self.recording.view.clicked?;
        let tab = self.tabs.get(self.active)?;
        (tab.id == id && tab.document.editor().cursor() == cursor).then_some(tick)
    }

    /// The strip when the song has no recording yet: the waveform's place says so and a
    /// click (or the button) opens the same recording picker as File › Sync Audio › Link Audio.
    fn no_audio_strip(&mut self, ui: &mut egui::Ui) {
        let tokens = style::tokens(ui);
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, Sense::click());
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_role(egui::Role::Button);
            node.set_label("No audio linked");
        });
        ui.painter().rect_filled(rect, 2.0, tokens.grid_line);
        ui.painter().text(
            rect.center() - vec2(0.0, 18.0),
            Align2::CENTER_CENTER,
            "No audio linked",
            FontId::proportional(14.0),
            tokens.text_weak,
        );
        let button = Rect::from_center_size(rect.center() + vec2(0.0, 14.0), vec2(210.0, 26.0));
        if ui
            .put(button, egui::Button::new("Link a Recording…"))
            .on_hover_text("Link audio…")
            .clicked()
            || response.clicked()
        {
            self.link_recording(ui.ctx());
        }
    }

    /// Turns the Sync mode on or off. Entering it keeps the audio where it is,
    /// makes the recording the heard source and leaves the score cursor alone; leaving it
    /// restores the normal play-along sound.
    fn toggle_sync_mode(&mut self, tab_id: TabId, now: Option<i64>, ctx: &egui::Context) {
        self.recording.view.sync_start_micros = None;
        if self.sync_mode_active() {
            self.recording.view.sync_mode = None;
            self.recording.synced = None;
            self.sync_recording(ctx);
        } else {
            self.recording.view.sync_audio_micros = now.unwrap_or(0);
            self.recording.view.sync_mode = Some(tab_id);
            self.playback.set_heard(Heard::recording());
        }
    }

    /// Seeks the audio cursor to the recording's start (Sync mode's Top of score).
    pub(super) fn seek_audio_start(&mut self) {
        self.seek_audio(0);
    }

    /// Seeks the audio cursor to the recording's end (Sync mode's End of the score).
    pub(super) fn seek_audio_end(&mut self) {
        let Some(recording) = self.loaded_recording() else {
            return;
        };
        let end = i64::try_from(recording.duration_micros()).unwrap_or(i64::MAX);
        self.seek_audio(end);
    }

    /// Moves the audio cursor one played bar of the score back (`step < 0`) or on, as the
    /// sync points place the bars in the recording (Sync mode's Previous and Next bar).
    /// Before the first bar it goes to the recording's start; past the last, to its end.
    pub(super) fn seek_audio_bars(&mut self, step: i32) {
        let Some(sequence) = self.strip_sequence() else {
            return;
        };
        let Some(state) = self
            .tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()))
        else {
            return;
        };
        let Some(first) = sequence.measures.first() else {
            return;
        };
        let lead = state.lead() as i64;
        let now = self.sync_audio_now(&sequence, &state);
        // The recording's time expressed on the piece's clock (the score's bars where the
        // sync points put them).
        let piece = now.saturating_add(lead);
        let to_media = |tick: u64| (sequence.tempo.micros_at(tick) as i64).saturating_sub(lead);
        let first_start = sequence.tempo.micros_at(first.start) as i64;
        // The bar playing at `piece`; `measures.len()` when it lies past the last bar.
        let here = sequence
            .measures
            .iter()
            .position(|span| (sequence.tempo.micros_at(span.end) as i64) > piece)
            .unwrap_or(sequence.measures.len());
        let target = if step < 0 {
            if here == 0 {
                // Before the first bar (a lead-in) the start is the recording's; inside
                // it, the bar's own start.
                Some(if piece < first_start {
                    0
                } else {
                    to_media(first.start)
                })
            } else {
                sequence
                    .measures
                    .get(here.saturating_sub(1))
                    .map(|span| to_media(span.start))
            }
        } else if here == 0 && piece < first_start {
            Some(to_media(first.start))
        } else {
            sequence
                .measures
                .get(here.saturating_add(1))
                .map(|span| to_media(span.start))
                .or_else(|| {
                    self.loaded_recording().map(|recording| {
                        i64::try_from(recording.duration_micros()).unwrap_or(i64::MAX)
                    })
                })
        };
        if let Some(target) = target {
            self.seek_audio(target);
        }
    }

    /// Seeks the audio cursor (sync mode), without moving the score cursor.
    fn seek_audio(&mut self, micros: i64) {
        let Some(sequence) = self.strip_sequence() else {
            return;
        };
        let Some(state) = self
            .tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()))
        else {
            return;
        };
        let length = self
            .loaded_recording()
            .map_or(i64::MAX, |recording| recording.duration_micros() as i64);
        let micros = micros.clamp(0, length.max(0));
        self.recording.view.sync_audio_micros = micros;
        if self.playback.state() != PlayState::Stopped {
            // A click or arrow while playing makes the new place the start Return on Stop
            // comes back to.
            self.recording.view.sync_start_micros = Some(micros);
            let lead = state.lead() as i64;
            let piece = u64::try_from(micros.saturating_add(lead)).unwrap_or(0);
            if let Err(error) = self.playback.seek_tick(sequence.tempo.tick_at(piece)) {
                self.notice = Some(error);
            }
        }
    }

    /// Opens the add-sync-marker dialogue: at `at` in the recording, or at the playhead
    /// (`now`: the audio cursor in Sync mode, the score's mapped time otherwise).
    pub(super) fn open_sync_marker(
        &mut self,
        at: Option<i64>,
        now: Option<i64>,
        ctx: &egui::Context,
    ) {
        let Some(sequence) = self.strip_sequence() else {
            return;
        };
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let Some(state) = MediaState::of_song(song) else {
            return;
        };
        if state.source.is_none() {
            return;
        }
        let playhead = at.or(now).unwrap_or(0);
        let lead = state.lead() as i64;
        let cursor = tab.document.editor().cursor();
        // The bar under the cursor (the best guess); without one, the bar playing nearest
        // the playhead.
        let nearest = |measure: usize| {
            sequence
                .measures
                .iter()
                .filter(|span| span.measure.get() == measure)
                .min_by_key(|span| {
                    (sequence.tempo.micros_at(span.start) as i64)
                        .abs_diff(playhead.saturating_add(lead))
                })
                .map(|span| span.measure.get())
        };
        let measure = nearest(cursor.measure.get())
            .or_else(|| {
                sequence
                    .measures
                    .iter()
                    .min_by_key(|span| {
                        (sequence.tempo.micros_at(span.start) as i64)
                            .abs_diff(playhead.saturating_add(lead))
                    })
                    .map(|span| span.measure.get())
            })
            .unwrap_or(0)
            .min(song.measure_count().saturating_sub(1));
        self.sync_marker_dialog = Some(SyncMarkerDialog {
            tab: tab.id,
            bar: (measure.saturating_add(1)).to_string(),
            beat: "1".to_owned(),
            time: dialog_time(playhead),
            pos: None,
            focused: false,
            error: None,
        });
        ctx.request_repaint();
    }

    /// The add-sync-marker dialogue, while it is open: the bar, beat and time, the preview
    /// of what Pin would do, and Pin/Cancel. One SetSongMedia undo step; a pin that would
    /// cross a hand-set marker is refused here and the dialogue stays open.
    pub(super) fn show_sync_marker_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.sync_marker_dialog.take() else {
            return;
        };
        let Some(sequence) = self.strip_sequence() else {
            self.sync_marker_dialog = Some(dialog);
            return;
        };
        let Some(tab) = self
            .tabs
            .get(self.active)
            .filter(|tab| tab.id == dialog.tab)
        else {
            // Another tab is shown: the dialogue closes with its song.
            return;
        };
        let song = tab.document.song();
        let Some(state) = MediaState::of_song(song) else {
            return;
        };
        let audio_cursor = self
            .sync_mode_active()
            .then_some(self.recording.view.sync_audio_micros);
        let mut write = None;
        let mut close = false;
        let title = "Add Sync Marker";
        let size = vec2(400.0, 232.0);
        let pos = *dialog
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut dialog.pos) {
                    close = true;
                }
                style::dialog_body(ui, egui::Margin::symmetric(16, 12), |ui| {
                    ui.set_width(380.0);
                    let tokens = style::tokens(ui);
                    ui.label(
                        egui::RichText::new(
                            "Pin a bar (or a beat) where it plays in the recording.",
                        )
                        .color(tokens.text_weak)
                        .size(12.0),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Bar");
                        let bar =
                            ui.add(egui::TextEdit::singleline(&mut dialog.bar).desired_width(52.0));
                        if !dialog.focused {
                            bar.request_focus();
                            dialog.focused = true;
                        }
                        ui.ctx().accesskit_node_builder(bar.id, |node| {
                            node.set_label("Bar to pin");
                        });
                        ui.add_space(6.0);
                        ui.label("Beat");
                        let beat = ui
                            .add(egui::TextEdit::singleline(&mut dialog.beat).desired_width(40.0));
                        ui.ctx().accesskit_node_builder(beat.id, |node| {
                            node.set_label("Beat in the bar (1 is its first)");
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Time");
                        let time = ui
                            .add(egui::TextEdit::singleline(&mut dialog.time).desired_width(110.0));
                        ui.ctx().accesskit_node_builder(time.id, |node| {
                            node.set_label("Time in the recording: M:SS.mmm, or seconds");
                        });
                        if let Some(audio) = audio_cursor
                            && ui
                                .button("Use the audio cursor")
                                .on_hover_text("The de-coupled audio cursor's place now")
                                .clicked()
                        {
                            dialog.time = dialog_time(audio);
                        }
                    });
                    ui.add_space(6.0);
                    let plan = pin_preview(song, &sequence, &state, &dialog);
                    if let Ok(plan) = &plan {
                        let summary =
                            format!("{} will play at {}.", plan.where_, dialog_time(plan.micros));
                        ui.label(summary);
                        if let Some(moves) = move_summary(&plan.moved) {
                            ui.label(
                                egui::RichText::new(moves)
                                    .color(tokens.text_weak)
                                    .size(11.0),
                            );
                        }
                    }
                    if let Some(error) = &dialog.error {
                        ui.add_space(4.0);
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    ui.add_space(8.0);
                    let mut pin = false;
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 30.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            let button =
                                |text: &str| egui::Button::new(text).min_size(vec2(88.0, 28.0));
                            if ui.add(button("Cancel")).clicked() {
                                close = true;
                            }
                            let tokens = style::tokens(ui);
                            let pin_button = egui::Button::new(
                                egui::RichText::new("Pin").color(tokens.on_accent),
                            )
                            .fill(tokens.accent)
                            .min_size(vec2(88.0, 28.0));
                            let response = ui.add(pin_button);
                            ui.ctx().accesskit_node_builder(response.id, |node| {
                                node.set_label("Pin the bar here");
                            });
                            if response.clicked() {
                                pin = true;
                            }
                        },
                    );
                    if ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    }) {
                        close = true;
                    }
                    let enter = ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                    });
                    if pin || enter {
                        match plan {
                            Ok(plan) => {
                                write = Some((plan.state, dialog.tab));
                                close = true;
                            }
                            Err(message) => dialog.error = Some(message),
                        }
                    }
                });
            });
        // The tab borrow (through `song`) ends here; the state is written by the app.
        if let Some((state, tab)) = write {
            self.write_strip_state(state, false, tab);
        }
        if !close {
            self.sync_marker_dialog = Some(dialog);
        }
    }

    /// What the grid's master row shows, while a recording is linked and read.
    pub(super) fn master_wave(&mut self) -> Option<MasterWave> {
        let recording = self.loaded_recording()?.clone();
        let sequence = self.strip_sequence()?;
        let tab = self.tabs.get(self.active)?;
        let song = tab.document.song();
        let state = MediaState::of_song(song).filter(|state| state.source.is_some())?;
        let lead = state.lead() as i64;
        let first_pass = |measure: MeasureIndex| {
            sequence
                .measures
                .iter()
                .find(|span| span.measure == measure)
        };
        let bars = (0..song.measure_count())
            .map(|index| {
                first_pass(MeasureIndex::new(index)).map(|span| {
                    (
                        sequence.tempo.micros_at(span.start) as i64 - lead,
                        sequence.tempo.micros_at(span.end) as i64 - lead,
                    )
                })
            })
            .collect();
        // The position's measure and place in it.
        let position = self.position_tick(&sequence).and_then(|tick| {
            let span = sequence
                .measures
                .iter()
                .find(|span| (span.start..span.end).contains(&tick))?;
            let share = (tick - span.start) as f32 / (span.end - span.start).max(1) as f32;
            Some((span.measure.get(), share))
        });
        Some(MasterWave {
            recording,
            bars,
            position,
        })
    }

    /// Whether the strip shows: it is on (View › Sync Strip or the grid's waveform icon) and
    /// a song is open, and the mixer is not in the bottom panel (it comes back with the
    /// grid). A song without a recording shows "no audio linked" and offers the recording
    /// picker there.
    pub fn shows_media_strip(&self) -> bool {
        self.view.show_sync_strip && self.document().is_some() && !self.mixer_on_screen()
    }

    /// The strip's top border: a drag sets its height, with the resize cursor and the
    /// grid's separator line. Returns whether the border is being dragged, so the panel's
    /// clamped height is not written back over it on the frame it changes.
    pub(super) fn sync_strip_border(&mut self, ui: &mut egui::Ui) -> bool {
        let height = self.panel_sizes.strip.unwrap_or(STRIP_HEIGHT);
        let grip = ui.allocate_response(vec2(ui.available_width(), 4.0), Sense::click_and_drag());
        grip.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Splitter, true, "Resize the sync strip")
        });
        // A double-click puts the strip back to its first height.
        if grip.double_clicked() {
            self.panel_sizes.strip = None;
            self.save_settings();
        }
        // The grid's panel draws its separator just outside the frame; draw the same line
        // at the top of the grip, bright while it is dragged or hovered.
        let stroke = if grip.dragged() {
            ui.style().visuals.widgets.active.fg_stroke
        } else if grip.hovered() {
            ui.style().visuals.widgets.hovered.fg_stroke
        } else {
            ui.style().visuals.widgets.noninteractive.bg_stroke
        };
        ui.painter()
            .hline(ui.max_rect().x_range(), ui.max_rect().top() + 0.5, stroke);
        if grip.hovered() || grip.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if grip.drag_started() {
            self.recording.view.resize_from = Some(height);
        }
        if grip.dragged()
            && let Some(start) = self.recording.view.resize_from
            && let Some((origin, now)) = ui.input(|input| {
                input
                    .pointer
                    .press_origin()
                    .zip(input.pointer.interact_pos())
            })
        {
            let drag_y = now.y - origin.y;
            self.panel_sizes.strip = Some(resized_height(start, drag_y));
            ui.ctx().request_repaint();
        }
        if grip.drag_stopped() {
            self.recording.view.resize_from = None;
            self.save_settings();
        }
        grip.dragged() || grip.drag_stopped()
    }

    /// The strip's content rectangle (its controls and waveform), once drawn; for tests
    /// and the automation channel.
    pub fn sync_strip_rect(&self) -> Option<Rect> {
        self.recording.view.rect
    }

    /// The strip's contents.
    pub(super) fn media_strip(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let Some(state) = MediaState::of_song(song) else {
            self.no_audio_strip(ui);
            return;
        };
        // A song with only a video keeps the whole strip (the speaker, what is heard, the
        // video's buttons); the waveform's place then offers to link a recording.
        if state.source.is_none() && !state.has_video() {
            self.no_audio_strip(ui);
            return;
        }
        let wave = self.row_colors().get(ColorRow::Audio);
        let sequence = self.strip_sequence();
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let playing = self.playback.state();
        // The piece's clock runs `lead` ahead of the recording's (bars before it).
        let lead = state.lead() as i64;
        let tab_id = tab.id;
        let sync_mode = self.sync_mode_active();
        let audio_now = if sync_mode {
            sequence
                .as_deref()
                .map(|sequence| self.sync_audio_now(sequence, &state))
        } else {
            None
        };
        if sync_mode
            && playing != PlayState::Stopped
            && let Some(audio) = audio_now
        {
            self.recording.view.sync_audio_micros = audio;
        }
        let now = audio_now.or_else(|| {
            sequence.as_deref().and_then(|sequence| {
                let tick = self.position_tick(sequence)?;
                Some(sequence.tempo.micros_at(tick) as i64 - lead)
            })
        });
        let cursor = tab.document.editor().cursor();
        let cursor_measure = cursor.measure.get();
        let ticks = sequence
            .as_deref()
            .map(|sequence| point_ticks(song, sequence, &state.points))
            .unwrap_or_default();
        let mut actions = Vec::new();
        let tokens = style::tokens(ui);
        self.recording.view.rect = Some(ui.max_rect());
        let marks = sequence
            .as_deref()
            .map(|sequence| media_marks::marks(sequence, &state.points, &ticks))
            .unwrap_or_default();
        if let Some(sequence) = sequence.as_deref() {
            let now_tick = self.position_tick(sequence).unwrap_or(0);
            let length = self
                .loaded_recording()
                .map(|recording| recording.duration_micros() as i64)
                .unwrap_or(0);
            if let Some(action) =
                self.mark_keys(&state, &marks, &ticks, sequence, (now_tick, lead, length))
            {
                actions.push(action);
            }
        }

        // The controls: the link at the left, the sync tools in the middle, the time and the
        // waveform's zoom at the right. Every button is always drawn (greyed out while its
        // media is missing or its state makes it useless), so the row does not change shape
        // when a video or a recording is linked. What is heard is set by the Audio and Video
        // rows and the song's own tracks, not here.
        let shown = if sync_mode {
            Heard::recording()
        } else {
            state.heard()
        };
        let recording_loaded = self.loaded_recording().is_some();
        let (in_file, no_file) = self.recording_in_file();
        let video_linked = state.has_video();
        let media_linked = state.source.is_some() || video_linked;
        let can_choose = state.enabled && !sync_mode;
        let video_available = self.video.available();
        let row_height = icons::BUTTON.y + 2.0;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), row_height),
            Layout::top_down(Align::Min),
            |ui| {
                let row = ui.max_rect();

                // Left: the link itself, the volume, what is heard, and the video.
                let left =
                    ui.scope_builder(
                        UiBuilder::new()
                            .max_rect(row)
                            .layout(Layout::left_to_right(Align::Center)),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if icons::toggle_button(
                                ui,
                                Icon::Power,
                                "Enable",
                                "Enable audio",
                                state.enabled,
                            )
                            .clicked()
                            {
                                actions.push(Action::Write(MediaState {
                                    enabled: !state.enabled,
                                    ..state.clone()
                                }));
                            }
                            // The trash removes the recording and its sync points, after asking.
                            let unlink = ui
                                .add_enabled_ui(state.source.is_some(), |ui| {
                                    icons::toolbar_button(
                                        ui,
                                        Icon::Delete,
                                        "Unlink audio",
                                        "Unlink audio",
                                    )
                                })
                                .inner;
                            if unlink.clicked() {
                                actions.push(Action::UnlinkRecording);
                            }
                            unlink.on_disabled_hover_text("Unlink audio\nNo recording is linked");
                            let in_file_tip =
                                format!("Save the audio in the file\n{}", self.in_file_tip());
                            let save = ui
                                .add_enabled_ui(no_file.is_none(), |ui| {
                                    icons::toggle_button(
                                        ui,
                                        Icon::AudioInFile,
                                        "Save the audio in the file",
                                        &in_file_tip,
                                        in_file,
                                    )
                                })
                                .inner;
                            if save.clicked() {
                                actions.push(Action::SaveInFile(!in_file));
                            }
                            if no_file.is_none() && save.contains_pointer() {
                                self.size_recording(ui.ctx());
                            }
                            save.on_disabled_hover_text(format!(
                                "Save the audio in the file\n{}",
                                self.not_in_file_tip(no_file.unwrap_or_default())
                            ));
                            // The speaker shows or hides the volume and mute underneath the row.
                            let volume = ui
                                .add_enabled_ui(media_linked, |ui| {
                                    icons::toggle_button(
                                        ui,
                                        Icon::Volume,
                                        "Volume",
                                        "Volume",
                                        self.recording.view.show_volume,
                                    )
                                })
                                .inner;
                            self.recording.view.volume_button = Some(volume.rect);
                            if volume.clicked() {
                                self.recording.view.show_volume = !self.recording.view.show_volume;
                            }
                            volume.on_disabled_hover_text(
                                "Volume\nLink a recording or a video first",
                            );
                            // The three source toggles mirror the rows and the score's mute; a
                            // click adds or removes that source. They are disabled while the
                            // audio is off or decoupled (Sync mode).
                            egui::Frame::new()
                                .fill(tokens.control)
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::symmetric(4, 1))
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    ui.horizontal(|ui| {
                                        let mut button =
                                        |ui: &mut egui::Ui,
                                         toggle: SourceToggle,
                                         icon: Icon,
                                         label: &str,
                                         tip: &str,
                                         on: bool,
                                         enabled: bool| {
                                            let response = ui
                                                .add_enabled_ui(enabled, |ui| {
                                                    icons::toggle_button(ui, icon, label, tip, on)
                                                })
                                                .inner;
                                            if response.clicked() {
                                                actions.push(Action::Write(
                                                    state.source_toggle(toggle),
                                                ));
                                            }
                                            response
                                        };
                                        button(
                                            ui,
                                            SourceToggle::Recording,
                                            Icon::Disc,
                                            "Recording",
                                            "Hear the audio",
                                            shown.recording,
                                            can_choose && state.source.is_some(),
                                        )
                                        .on_disabled_hover_text(if state.source.is_none() {
                                            "Hear the audio\nNo recording is linked"
                                        } else {
                                            "Hear the audio\nAudio is off, or Decoupled (Sync mode)"
                                        });
                                        button(
                                            ui,
                                            SourceToggle::Video,
                                            Icon::Camera,
                                            "Video source",
                                            "Hear the video",
                                            shown.video,
                                            can_choose && video_linked,
                                        )
                                        .on_disabled_hover_text(if video_linked {
                                            "Hear the video\nAudio is off, or Decoupled (Sync mode)"
                                        } else {
                                            "Hear the video\nNo video is linked"
                                        });
                                        button(
                                        ui,
                                        SourceToggle::Song,
                                        Icon::Notes,
                                        "Score",
                                        "Hear the score",
                                        shown.song,
                                        can_choose,
                                    )
                                    .on_disabled_hover_text(
                                        "Hear the score\nAudio is off, or Decoupled (Sync mode)",
                                    );
                                    });
                                });

                            // The video's link (its show/hide toggle lives in the grid header).
                            let link_video = ui
                                .add_enabled_ui(video_available, |ui| {
                                    ui.add(egui::Button::new("Link a video…"))
                                })
                                .inner;
                            if link_video.clicked() {
                                self.ask_for_video();
                            }
                            link_video.on_disabled_hover_text(
                                "Link a YouTube video\nThis build has no video player (GTK 4 + \
                             WebKitGTK 6.0 on Linux)",
                            );
                            if video_linked {
                                let sync = ui
                                    .add_enabled_ui(video_available, |ui| {
                                        ui.add(egui::Button::new("Sync Video…"))
                                    })
                                    .inner
                                    .on_hover_text(
                                        "The video large, searched frame by frame, its frame put \
                                         at a bar and beat you name",
                                    );
                                if sync.clicked() {
                                    self.open_video_sync();
                                }
                            }
                        },
                    );
                let left_end = left.response.rect.right();

                // Right: the recording's time and the waveform's zoom.
                let right = ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(row)
                        .layout(Layout::right_to_left(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let zoom = &mut self.recording.view.zoom;
                        // Right-to-left: build the plus first so it lands on the
                        // right; minus stays on the left, with Fit between them.
                        let zoom_in = ui
                            .add_enabled_ui(recording_loaded && *zoom < MAX_ZOOM, |ui| {
                                icons::toolbar_button(
                                    ui,
                                    Icon::ZoomIn,
                                    "Zoom the waveform in",
                                    "Zoom in",
                                )
                            })
                            .inner;
                        if zoom_in.clicked() {
                            self.recording.view.zoom_to_playhead = true;
                            *zoom = if *zoom == 0.0 {
                                -1.0
                            } else {
                                (*zoom * ZOOM_STEP).min(MAX_ZOOM)
                            };
                        }
                        zoom_in.on_disabled_hover_text(if recording_loaded {
                            "Zoom in\nThe waveform is as far in as it goes"
                        } else {
                            "Zoom in\nNo recording is linked"
                        });
                        let fit = ui
                            .add_enabled_ui(recording_loaded && *zoom != 0.0, |ui| {
                                icons::toolbar_button(ui, Icon::FitWidth, "Fit the waveform", "Fit")
                            })
                            .inner;
                        if fit.clicked() {
                            *zoom = 0.0;
                        }
                        fit.on_disabled_hover_text(if recording_loaded {
                            "Fit\nThe waveform already fits"
                        } else {
                            "Fit\nNo recording is linked"
                        });
                        let zoom_out = ui
                            .add_enabled_ui(recording_loaded && *zoom != 0.0, |ui| {
                                icons::toolbar_button(
                                    ui,
                                    Icon::ZoomOut,
                                    "Zoom the waveform out",
                                    "Zoom out",
                                )
                            })
                            .inner;
                        if zoom_out.clicked() {
                            self.recording.view.zoom_to_playhead = true;
                            *zoom = -(*zoom / ZOOM_STEP);
                        }
                        zoom_out.on_disabled_hover_text(if recording_loaded {
                            "Zoom out\nThe waveform already shows the whole stretch"
                        } else {
                            "Zoom out\nNo recording is linked"
                        });
                        let whole_tip = "Show the whole recording: when the song is only a \
                                          short part of a long take, on shows all of it and \
                                          off shows just the song's part";
                        let whole = ui
                            .add_enabled_ui(
                                recording_loaded && self.recording.view.croppable,
                                |ui| {
                                    icons::toggle_button(
                                        ui,
                                        Icon::WholeTimeline,
                                        "Show the whole recording",
                                        whole_tip,
                                        self.recording.view.whole,
                                    )
                                },
                            )
                            .inner;
                        if whole.clicked() {
                            self.recording.view.whole = !self.recording.view.whole;
                            self.recording.view.zoom = 0.0;
                        }
                        whole.on_disabled_hover_text(if recording_loaded {
                            format!(
                                "{whole_tip}\nThis song already fills the recording: there is \
                                 nothing beyond its part to show"
                            )
                        } else {
                            format!("{whole_tip}\nNo recording is linked")
                        });
                        let length = self.loaded_recording().map(|r| r.duration_micros() as i64);
                        if let (Some(now), Some(length)) = (now, length) {
                            let elapsed = strip_time(now.min(length));
                            let total = strip_time(length);
                            let text = format!("{elapsed} / {total}");
                            let label = format!("Audio cursor {elapsed} of {total}");
                            super::toolbar::time_text_readout(ui, &text, &label)
                                .on_hover_text("Audio cursor");
                        } else {
                            super::toolbar::time_text_readout(
                                ui,
                                "--:-- / --:--",
                                "No recording is linked",
                            )
                            .on_hover_text("No recording is linked");
                        }
                        if let Some((pitch, merge)) = pitch_controls(ui, &state) {
                            let next = MediaState {
                                pitch,
                                ..state.clone()
                            };
                            actions.push(if merge {
                                Action::WriteOn(next)
                            } else {
                                Action::Write(next)
                            });
                        }
                    },
                );
                let right_start = right.response.rect.left();

                // Middle: sync mode and the tools that place the markers, centered
                // between the two groups. The width comes from the last frame (egui lays
                // out in one pass).
                let center_id = ui.scope_id().with("media_sync_width");
                let stored = ui
                    .data(|data| data.get_temp::<f32>(center_id))
                    .unwrap_or(0.0);
                let room_left = left_end + 6.0;
                let room_right = right_start - 6.0;
                let span = (room_right - room_left).max(0.0);
                let width = stored.min(span).max(0.0);
                let x = (row.center().x - width / 2.0)
                    .clamp(room_left, (room_right - width).max(room_left));
                let center_rect =
                    Rect::from_min_size(pos2(x, row.top()), vec2(width.max(1.0), row.height()));
                let syncing = self.syncing();
                let can_sync = recording_loaded && !syncing;
                let stale = self.recording.view.sync_stale == Some(tab_id);
                let center = ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(center_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let decouple_tip = "Audio-only playback: Decouple audio from score \
                                            playback to search the audio on its own and add \
                                            sync points; the score waits in the meanwhile";
                        let decouple = ui
                            .add_enabled_ui(recording_loaded && state.enabled, |ui| {
                                icons::toggle_button(
                                    ui,
                                    Icon::Link,
                                    "Coupled",
                                    decouple_tip,
                                    !sync_mode,
                                )
                            })
                            .inner;
                        if decouple.clicked() {
                            actions.push(Action::ToggleSyncMode);
                        }
                        decouple.on_disabled_hover_text(if state.enabled {
                            format!("{decouple_tip}\nWaiting for the recording to be read")
                        } else {
                            format!("{decouple_tip}\nAudio is off")
                        });
                        let add_tip = "Add a sync point: pin a bar (or a beat) where it plays \
                                       in the recording";
                        let add_point = ui
                            .add_enabled_ui(recording_loaded && state.source.is_some(), |ui| {
                                icons::toolbar_button(
                                    ui,
                                    Icon::SyncMarker,
                                    "Add sync point",
                                    add_tip,
                                )
                            })
                            .inner;
                        if add_point.clicked() {
                            actions.push(Action::OpenSyncMarker(None));
                        }
                        add_point.on_disabled_hover_text(if !recording_loaded {
                            format!("{add_tip}\nWaiting for the recording to be read")
                        } else {
                            format!("{add_tip}\nNo recording is linked")
                        });
                        let sync_tip = if stale {
                            "Sync automatically (markers changed: sync again)"
                        } else {
                            "Sync automatically"
                        };
                        let sync = ui
                            .add_enabled_ui(can_sync, |ui| {
                                if stale {
                                    icons::toolbar_button_tinted(
                                        ui,
                                        Icon::AutoSync,
                                        "Sync Automatically",
                                        sync_tip,
                                        ui.visuals().warn_fg_color,
                                    )
                                } else {
                                    icons::toolbar_button(
                                        ui,
                                        Icon::AutoSync,
                                        "Sync Automatically",
                                        sync_tip,
                                    )
                                }
                            })
                            .inner
                            .on_disabled_hover_text(if syncing {
                                format!("{sync_tip}\nListening to the recording…")
                            } else {
                                format!("{sync_tip}\nWaiting for the recording to be read")
                            });
                        if sync.clicked() {
                            self.recording.view.sync_stale = None;
                            actions.push(Action::AutoSync);
                        }
                        if syncing {
                            ui.add(egui::Spinner::new().size(14.0))
                                .on_hover_text("Listening…");
                        }
                        if icons::toggle_button(
                            ui,
                            Icon::Metronome,
                            "Steady tempo",
                            "Steady tempo: the band played to a click. Place two bars by hand, \
                             best the first and the last (double-click a bar's marker, or \
                             press T on its downbeat), then Sync Automatically: every bar is \
                             spaced by the written tempo along the line through them, before \
                             and after them too. Off: the bars go where the music puts them \
                             (a band without a click speeds up and slows down)",
                            state.steady,
                        )
                        .clicked()
                        {
                            actions.push(Action::Write(MediaState {
                                steady: !state.steady,
                                ..state.clone()
                            }));
                        }
                        let clear = ui
                            .add_enabled(
                                !state.points.is_empty(),
                                egui::Button::new("Clear Sync Points")
                                    .min_size(vec2(0.0, icons::BUTTON.y)),
                            )
                            .on_hover_text({
                                let hand = state.points.iter().filter(|point| !point.auto).count();
                                format!(
                                    "Clear sync points: {hand} placed by hand, {} placed by \
                                     Sync Automatically",
                                    state.points.len().saturating_sub(hand)
                                )
                            })
                            .on_disabled_hover_text(
                                "Clear sync points\nNo sync points yet. Press T on a downbeat \
                                 while the song plays along, double-click a bar's marker, or \
                                 right-click the timeline to pin the cursor's bar there.",
                            );
                        if clear.clicked() {
                            actions.push(Action::Write(MediaState {
                                points: Vec::new(),
                                ..state.clone()
                            }));
                        }
                    },
                );
                let measured = center.response.rect.width();
                if (measured - stored).abs() > 0.5 {
                    ui.data_mut(|data| data.insert_temp(center_id, measured));
                    ui.ctx().request_repaint();
                }
            },
        );

        // The recording's path at the waveform's bottom-left. It reserves the left part of
        // the bar-number row; when the strip is too narrow for both, the name is left out.
        let name = source_label(&state);
        let area = ui.max_rect();
        let name_row = Rect::from_min_size(
            pos2(area.left() + 4.0, area.bottom() - SCROLL_BAR_ROOM - 18.0),
            vec2(area.width() - 8.0, 16.0),
        );
        let name_rect = Rect::from_min_max(
            pos2(name_row.left() + 4.0, name_row.top()),
            pos2(name_row.right(), name_row.bottom()),
        );
        let name_font = FontId::proportional(10.5);
        let name_galley = ui
            .painter()
            .layout_no_wrap(name.clone(), name_font, tokens.text_weak);
        let name_width = (name_galley.rect.width() + 10.0).min(name_rect.width() + 10.0);
        let name_background = Rect::from_min_size(
            pos2(name_rect.left() - 5.0, name_rect.top() - 1.0),
            vec2(name_width, name_rect.height() + 2.0),
        );
        // Keep room for a couple of bar numbers beside the name; below that the waveform
        // is the more useful of the two.
        let name_fits = !name.is_empty() && name_width + 80.0 < name_row.width();
        // The pointer is over the waveform (the path hides to leave the waveform free):
        // decided from each waveform's own response below. Over the path itself it stays,
        // so its tooltip can show the whole path.
        let mut name_hidden = false;
        let path_under_pointer =
            |at: Option<egui::Pos2>| name_fits && at.is_some_and(|at| name_background.contains(at));

        // The waveform, as tall as the strip was dragged.
        let wave_height = (ui.available_height() - SCROLL_BAR_ROOM).max(WAVE_HEIGHT);
        // The recording's waveform (a video has no waveform to sync against).
        let recording = self.loaded_recording().cloned();
        let length = recording
            .as_ref()
            .map(|recording| recording.duration_micros() as i64);
        match length {
            None => {
                // A linked file that is not there is named with its path (the song came
                // from another machine, or the file was moved), and the whole band opens
                // the picker, as the strip without a recording does. A file that is there
                // but cannot be decoded keeps the same offer; the error says why.
                let path = match &state.source {
                    Some(MediaSource::Local { path, .. }) if !path.is_empty() => {
                        Some(path.as_str())
                    }
                    _ => None,
                };
                let missing = self.recording.missing && path.is_some();
                let error = self.recording.error.as_deref();
                let no_audio = state.source.is_none();
                let (title, detail) = if no_audio {
                    ("No audio linked".to_owned(), String::new())
                } else if missing {
                    (
                        "File not found".to_owned(),
                        path.unwrap_or_default().to_owned(),
                    )
                } else if let Some(error) = error {
                    ("The recording cannot be read".to_owned(), error.to_owned())
                } else if state.enabled {
                    ("Reading the recording…".to_owned(), String::new())
                } else {
                    ("Audio is off.".to_owned(), String::new())
                };
                let relink = no_audio || missing || error.is_some();
                let (rect, response) = ui.allocate_exact_size(
                    vec2(ui.available_width(), wave_height),
                    if relink {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                name_hidden = response.hovered() && !path_under_pointer(response.hover_pos());
                if relink {
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    // The text is painted, not a widget: name the clickable band for
                    // screen readers and tests.
                    ui.ctx().accesskit_node_builder(response.id, |node| {
                        node.set_role(egui::Role::Button);
                        node.set_label(if detail.is_empty() {
                            title.clone()
                        } else {
                            format!("{title}: {detail}")
                        });
                    });
                }
                ui.painter().rect_filled(rect, 2.0, tokens.grid_line);
                let left = rect.left() + 10.0;
                let middle = if detail.is_empty() {
                    rect.center().y
                } else {
                    rect.center().y - 9.0
                };
                let room = rect.right() - if relink { 154.0 } else { 10.0 };
                let painter = ui.painter().with_clip_rect(Rect::from_min_max(
                    pos2(left, rect.top()),
                    pos2(room, rect.bottom()),
                ));
                painter.text(
                    pos2(left, middle),
                    Align2::LEFT_CENTER,
                    title,
                    FontId::proportional(13.0),
                    tokens.text_weak,
                );
                if !detail.is_empty() {
                    painter.text(
                        pos2(left, rect.center().y + 9.0),
                        Align2::LEFT_CENTER,
                        detail,
                        FontId::monospace(11.0),
                        tokens.text_weak,
                    );
                }
                let mut clicked = response.clicked();
                if relink {
                    let button = Rect::from_min_size(
                        pos2(rect.right() - 142.0, rect.center().y - 11.0),
                        vec2(132.0, 22.0),
                    );
                    if ui
                        .put(
                            button,
                            egui::Button::new(if no_audio {
                                "Link a Recording…"
                            } else {
                                "Find the File…"
                            }),
                        )
                        .on_hover_text(if no_audio {
                            "Link audio…"
                        } else {
                            "Choose the recording again; the sync points stay with the song"
                        })
                        .clicked()
                    {
                        clicked = true;
                    }
                }
                if clicked {
                    actions.push(Action::Relink);
                }
            }
            Some(length) => {
                let length = length.max(1);
                // Turning the audio off keeps the waveform (dimmed) but makes it inert.
                let enabled = state.enabled;
                let dim = if enabled { 1.0 } else { 0.45 };
                let pre = PRE_ROLL_MICROS.max(lead + PRE_ROLL_MICROS / 2);
                // The shown stretch: the whole recording, or only the song's part of it.
                let song = sequence.as_deref().and_then(|sequence| {
                    song_span(
                        sequence.tempo.micros_at(0) as i64 - lead,
                        sequence.tempo.micros_at(sequence.end) as i64 - lead,
                        (-pre, length),
                    )
                });
                self.recording.view.croppable = song.is_some();
                let (from, to) = match song {
                    Some(span) if !self.recording.view.whole => span,
                    _ => (-pre, length),
                };
                let seconds = (to - from) as f32 / 1e6;
                let fit = (ui.available_width() / seconds).max(0.001);
                let zoom = &mut self.recording.view.zoom;
                // A negative zoom is relative to fitting (set by the buttons above).
                if *zoom < 0.0 {
                    *zoom = if *zoom == -1.0 {
                        (fit * ZOOM_STEP).min(MAX_ZOOM)
                    } else if -*zoom <= fit * 1.01 {
                        0.0
                    } else {
                        -*zoom
                    };
                }
                let scale = if *zoom == 0.0 { fit } else { zoom.max(fit) };
                let width = (seconds * scale).max(ui.available_width());
                let view = &mut self.recording.view;
                // After a zoom button: zoomed around the playhead, which stays where it was
                // on screen (out of sight, it comes to the middle). Set in the same frame as
                // the new scale, so the view never shows the zoom anywhere else first.
                let viewport = ui.available_width();
                if std::mem::take(&mut view.zoom_to_playhead)
                    && view.drawn_scale > 0.0
                    && let Some(now) = now
                {
                    let seconds_in = (now - from) as f32 / 1e6;
                    let on_screen = seconds_in * view.drawn_scale - view.scrolled;
                    let keep = if (0.0..=viewport).contains(&on_screen) {
                        on_screen
                    } else {
                        viewport / 2.0
                    };
                    view.scroll_to = Some((seconds_in * scale - keep).max(0.0));
                }
                view.drawn_scale = scale;
                let mut area = egui::ScrollArea::horizontal()
                    .id_salt("media_strip")
                    .auto_shrink([false, true]);
                if let Some(offset) = view.scroll_to.take() {
                    area = area.horizontal_scroll_offset(offset.max(0.0));
                }
                let scrolled = view.scrolled;
                // No rubber band at the ends: it measures against the last frame's width,
                // so right after zooming in it would pull a correct offset back.
                let rubber_band = ui.spacing().scroll.kinetic.rubber_band;
                ui.spacing_mut().scroll.kinetic.rubber_band = false;
                let shown = area.show(ui, |ui| {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(width, wave_height), Sense::click_and_drag());
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Group, true, "Sync waveform")
                    });
                    name_hidden = response.hovered() && !path_under_pointer(response.hover_pos());
                    // While the path hides under the pointer its room goes back to the bar
                    // numbers.
                    let label_from = if name_fits && !name_hidden {
                        name_background.right() + 8.0
                    } else {
                        name_row.left()
                    };
                    // Recording time (negative before its start) and back.
                    let x_of = |micros: i64| rect.left() + (micros - from) as f32 / 1e6 * scale;
                    let micros_of = |x: f32| {
                        ((((x - rect.left()) / scale).max(0.0) as f64 * 1e6) as i64 + from)
                            .min(length)
                    };
                    // Ctrl + wheel (or a pinch) zooms around the pointer.
                    let zoom_by = ui.input(|input| input.zoom_delta());
                    if enabled
                        && response.hovered()
                        && (zoom_by - 1.0).abs() > 1e-3
                        && let Some(at) = response.hover_pos()
                    {
                        let into = at.x - rect.left();
                        // A short take can fit wider than the closest zoom: then it stays
                        // fitted (clamp panics when its lower end is above the upper).
                        let wanted = (scale * zoom_by).clamp(fit, MAX_ZOOM.max(fit));
                        view.zoom = if wanted <= fit * 1.01 { 0.0 } else { wanted };
                        view.scroll_to = Some(scrolled + into * (wanted / scale - 1.0));
                    }
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, 2.0, tokens.grid_line);
                    // Before the recording: a darker band.
                    let start = x_of(0);
                    painter.rect_filled(
                        Rect::from_min_max(rect.min, pos2(start, rect.bottom())),
                        2.0,
                        tokens.chrome,
                    );
                    if let Some(recording) = &recording {
                        let color = wave_color(wave, STRIP_WAVE).gamma_multiply(dim);
                        draw_peaks(
                            &painter,
                            rect,
                            start,
                            ui.clip_rect(),
                            recording,
                            scale,
                            color,
                        );
                    }
                    if let Some(sequence) = sequence.as_deref() {
                        draw_bars(
                            &painter,
                            rect,
                            sequence,
                            &|piece| x_of(piece - lead),
                            label_from,
                            tokens,
                            dim,
                        );
                    }
                    // The markers (the dragged one where it is being dragged, and the
                    // automatic points it pushes along).
                    let preview = view
                        .drag
                        .and_then(|drag| move_point(&state.points, drag.index, drag.micros));
                    let mut markers: Vec<(usize, f32)> = state
                        .points
                        .iter()
                        .enumerate()
                        .map(|(index, point)| {
                            let micros = preview
                                .as_ref()
                                .and_then(|points| points.get(index))
                                .map_or(point.media_micros, |point| point.media_micros);
                            (index, x_of(micros))
                        })
                        .collect();
                    // Draw the flags in recording order: a repeated section's second pass is
                    // later in time but earlier in score order than the bars before the
                    // repeat, and the label room below walks left to right.
                    markers.sort_by(|a, b| a.1.total_cmp(&b.1));
                    // A press on a flag's label counts as a press on its line: the flag
                    // stretches right of the line, and clicking the visible number is what
                    // a person does. A hand-set point is preferred over an automatic one
                    // drawn at the same place, so a marker placed by hand always takes the
                    // drag (it may push the automatic points; they never move it).
                    let near = |at: egui::Pos2, chosen: Option<usize>| {
                        let flag_band = at.y <= rect.top() + FLAG_BAND_HEIGHT;
                        let candidates: Vec<(usize, f32, bool)> = markers
                            .iter()
                            .filter(|(_, x)| {
                                if flag_band {
                                    at.x >= *x - MARKER_GRAB && at.x <= *x + FLAG_GRAB
                                } else {
                                    (at.x - *x).abs() <= MARKER_GRAB
                                }
                            })
                            .map(|(index, x)| {
                                (
                                    *index,
                                    *x,
                                    state.points.get(*index).is_some_and(|point| point.auto),
                                )
                            })
                            .collect();
                        pick_marker(&candidates, at.x, chosen)
                    };
                    // Every marker's x (each played bar's start, and the sync points).
                    let mark_xs: Vec<(Mark, f32)> = sequence
                        .as_deref()
                        .map(|sequence| {
                            marks
                                .iter()
                                .map(|placed| {
                                    let micros = sequence.tempo.micros_at(placed.tick) as i64;
                                    (placed.mark, x_of(micros - lead))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let chosen = view
                        .chosen
                        .filter(|mark| mark_xs.iter().any(|(other, _)| other == mark));
                    let chosen_point = chosen.and_then(|mark| {
                        state.points.iter().position(|point| mark.pinned_by(point))
                    });
                    // The marker at `x`: a sync point's first, else a bar's.
                    let mark_at = |at: egui::Pos2| {
                        near(at, chosen_point)
                            .and_then(|index| state.points.get(index))
                            .map(Mark::of_point)
                            .or_else(|| {
                                mark_xs
                                    .iter()
                                    .filter(|(_, x)| (x - at.x).abs() <= MARKER_GRAB)
                                    .min_by(|a, b| {
                                        (a.1 - at.x).abs().total_cmp(&(b.1 - at.x).abs())
                                    })
                                    .map(|(mark, _)| *mark)
                            })
                    };
                    // The one under the pointer (or being dragged) is drawn in full; of
                    // the others a flag with its bar where there is room, else a handle.
                    let hovered = view.drag.map(|drag| drag.index).or_else(|| {
                        enabled
                            .then(|| response.hover_pos().and_then(|at| near(at, None)))
                            .flatten()
                    });
                    let on_top =
                        |index: usize| hovered == Some(index) || chosen_point == Some(index);
                    // A chosen bar that is no sync point: a line and a flag of its own.
                    if let Some(mark) = chosen.filter(|_| chosen_point.is_none())
                        && let Some((_, x)) = mark_xs.iter().find(|(other, _)| *other == mark)
                    {
                        painter.line_segment(
                            [pos2(*x, rect.top()), pos2(*x, rect.bottom())],
                            Stroke::new(1.5, tokens.text),
                        );
                        let galley = painter.layout_no_wrap(
                            media_marks::label(mark),
                            FontId::proportional(11.0),
                            tokens.text,
                        );
                        let flag = Rect::from_min_size(
                            pos2(*x, rect.top()),
                            galley.size() + vec2(6.0, 2.0),
                        );
                        painter.rect_stroke(
                            flag,
                            2.0,
                            Stroke::new(1.0, tokens.text),
                            egui::StrokeKind::Inside,
                        );
                        painter.galley(flag.min + vec2(3.0, 1.0), galley, tokens.text);
                    }
                    if view.keys
                        && std::mem::take(&mut view.reveal)
                        && let Some(mark) = chosen
                        && let Some((_, x)) = mark_xs.iter().find(|(other, _)| *other == mark)
                    {
                        let visible = ui.clip_rect();
                        if *x < visible.left() + EDGE_SCROLL || *x > visible.right() - EDGE_SCROLL {
                            ui.scroll_to_rect(
                                Rect::from_center_size(pos2(*x, rect.center().y), vec2(1.0, 1.0)),
                                Some(Align::Center),
                            );
                        }
                    }
                    let tempos = tempo_labels(preview.as_ref().unwrap_or(&state.points), &ticks);
                    let mut free_from = f32::NEG_INFINITY;
                    let mut flags = Vec::new();
                    // Beside a flag, the tempo the recording goes on at from there, where
                    // it fits before the next marker.
                    let next_x = markers.iter().skip(1).map(|(_, x)| *x);
                    let next_x = next_x.chain([rect.right()]);
                    for ((index, x), next_x) in markers.iter().zip(next_x) {
                        let Some(&point) = state.points.get(*index) else {
                            continue;
                        };
                        let resolved = ticks.get(*index).copied().flatten().is_some();
                        // With steady tempo an automatic point is only worked out from the
                        // ones placed by hand: drawn pale and thin, it reads as such.
                        let worked_out = state.steady && point.auto;
                        let color = marker_color(point.auto).gamma_multiply(dim);
                        let color = if resolved {
                            color
                        } else {
                            color.gamma_multiply(0.5)
                        };
                        let hollow = worked_out && !on_top(*index);
                        if on_top(*index) {
                            painter.line_segment(
                                [pos2(*x, rect.top()), pos2(*x, rect.bottom())],
                                Stroke::new(2.0, tokens.text),
                            );
                        } else if hollow {
                            painter.extend(egui::Shape::dashed_line(
                                &[pos2(*x, rect.top()), pos2(*x, rect.bottom())],
                                Stroke::new(1.0, color),
                                3.0,
                                3.0,
                            ));
                        } else {
                            painter.line_segment(
                                [pos2(*x, rect.top()), pos2(*x, rect.bottom())],
                                Stroke::new(1.5, color),
                            );
                        }
                        let galley = painter.layout_no_wrap(
                            marker_label(point),
                            FontId::proportional(11.0),
                            if hollow { color } else { tokens.on_accent },
                        );
                        let size = galley.size() + vec2(6.0, 2.0);
                        if on_top(*index) || *x >= free_from {
                            if !on_top(*index) {
                                free_from = *x + size.x + 2.0;
                            }
                            if let Some(tempo) = tempos.get(*index).cloned().flatten() {
                                let galley = painter.layout_no_wrap(
                                    tempo,
                                    FontId::proportional(10.0),
                                    tokens.text.gamma_multiply(dim),
                                );
                                let at = pos2(*x + size.x + 2.0, rect.top());
                                let plate = Rect::from_min_size(at, galley.size() + vec2(6.0, 2.0));
                                if plate.right() + 2.0 <= next_x {
                                    let ground = Color32::from_black_alpha(190);
                                    painter.rect_filled(plate, 2.0, ground.gamma_multiply(dim));
                                    let text = plate.min + vec2(3.0, 1.0);
                                    painter.galley(text, galley, tokens.text);
                                }
                            }
                            flags.push((
                                Rect::from_min_size(pos2(*x, rect.top()), size),
                                galley,
                                color,
                                on_top(*index),
                                hollow,
                            ));
                        } else if hollow {
                            painter.rect_stroke(
                                Rect::from_center_size(pos2(*x, rect.top() + 3.0), vec2(5.0, 6.0)),
                                1.0,
                                Stroke::new(1.0, color),
                                egui::StrokeKind::Inside,
                            );
                        } else {
                            painter.rect_filled(
                                Rect::from_center_size(pos2(*x, rect.top() + 3.0), vec2(5.0, 6.0)),
                                1.0,
                                color,
                            );
                        }
                    }
                    // The hovered flag last, on top of the others.
                    flags.sort_by_key(|flag| flag.3);
                    for (flag, galley, color, on_top, hollow) in flags {
                        if hollow {
                            // Worked out, not placed: an outline on the strip's ground.
                            painter.rect_filled(flag, 2.0, tokens.chrome.gamma_multiply(dim));
                            painter.rect_stroke(
                                flag,
                                2.0,
                                Stroke::new(1.0, color),
                                egui::StrokeKind::Inside,
                            );
                            painter.galley(flag.min + vec2(3.0, 1.0), galley, color);
                            continue;
                        }
                        let fill = if on_top {
                            tokens.text.gamma_multiply(dim)
                        } else {
                            color
                        };
                        let text = if on_top {
                            tokens.chrome
                        } else {
                            tokens.on_accent
                        };
                        painter.rect_filled(flag, 2.0, fill);
                        painter.galley(flag.min + vec2(3.0, 1.0), galley, text);
                    }
                    // The playhead.
                    if let Some(now) = now {
                        let x = x_of(now);
                        painter.line_segment(
                            [pos2(x, rect.top()), pos2(x, rect.bottom())],
                            Stroke::new(2.0, tokens.text.gamma_multiply(dim)),
                        );
                        let visible = ui.clip_rect();
                        let inside = (visible.left()..=visible.right()).contains(&x);
                        let playing_now = playing == PlayState::Playing;
                        let mut sent = false;
                        if playing_now && width > visible.width() {
                            let seen = (view.line_seen, view.was_playing);
                            if follows_playhead(seen, x, (visible.left(), visible.right())) {
                                sent = true;
                                ui.scroll_to_rect(
                                    Rect::from_center_size(
                                        pos2(x + visible.width() * 0.4, rect.center().y),
                                        vec2(1.0, 1.0),
                                    ),
                                    None,
                                );
                            }
                        }
                        // Sent after it: it is on screen from the next frame.
                        view.line_seen = inside || sent;
                        view.was_playing = playing_now;
                    }

                    let pointer = response.interact_pointer_pos();
                    if enabled
                        && let Some(at) = response.hover_pos()
                        && (near(at, None).is_some() || view.drag.is_some())
                    {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                    if !enabled && response.hovered() {
                        response
                            .clone()
                            .on_hover_text("Audio is off — turn Enable on");
                    }
                    // Where the button went down: a drag starts only once the pointer has
                    // moved a little, by then often off the thin marker.
                    let pressed = ui.input(|input| input.pointer.press_origin()).or(pointer);
                    if enabled
                        && response.drag_started()
                        && std::env::var_os("GSCORE_DEBUG_DRAG").is_some()
                    {
                        log::info!(
                            "strip drag started at {pressed:?}; marker {:?}",
                            pressed.and_then(|at| near(at, chosen_point))
                        );
                    }
                    if enabled
                        && response.drag_started()
                        && let Some(at) = pressed
                        && let Some(index) = near(at, chosen_point)
                        && let Some(point) = state.points.get(index)
                    {
                        view.chosen = Some(Mark::of_point(point));
                        view.keys = true;
                        view.keys_tab = Some(tab_id);
                        view.last_nudge = None;
                        // Never onto a neighbour: at least a few points apart on screen.
                        let gap = ((MIN_GAP_POINTS / scale) as f64 * 1e6) as i64;
                        let (low, high) = drag_bounds(
                            &state.points,
                            index,
                            (-MAX_LEAD_MICROS, length),
                            gap.max(NEIGHBOUR_GAP_MICROS),
                        );
                        view.drag = Some(Drag {
                            index,
                            micros: point.media_micros,
                            low,
                            high,
                            grab: micros_of(at.x).saturating_sub(point.media_micros),
                        });
                        view.drag_rejected = false;
                        if std::env::var_os("GSCORE_DEBUG_DRAG").is_some() {
                            log::info!(
                                "strip drag bounds: index={index} old={} low={low} high={high} \
                                 auto={}",
                                point.media_micros,
                                point.auto
                            );
                        }
                    }
                    if enabled && let (Some(drag), Some(at)) = (view.drag.as_mut(), pointer) {
                        let wanted = micros_of(at.x)
                            .saturating_sub(drag.grab)
                            .clamp(drag.low, drag.high);
                        // A hand-set point may push automatic points; stop where that
                        // would put the points out of order.
                        let accepted = move_point(&state.points, drag.index, wanted).is_some();
                        if accepted {
                            drag.micros = wanted;
                        } else if !view.drag_rejected
                            && std::env::var_os("GSCORE_DEBUG_DRAG").is_some()
                        {
                            view.drag_rejected = true;
                            log::info!(
                                "strip drag rejected: index={} old={} wanted={wanted} low={} \
                                 high={} auto={}",
                                drag.index,
                                drag.micros,
                                drag.low,
                                drag.high,
                                state.points.get(drag.index).is_some_and(|point| point.auto)
                            );
                        }
                        // Held near an edge of the view, the waveform scrolls on, so a
                        // marker can go anywhere when zoomed in.
                        let visible = ui.clip_rect();
                        let step = if at.x < visible.left() + EDGE_SCROLL {
                            -(visible.left() + EDGE_SCROLL - at.x).min(EDGE_SCROLL)
                        } else if at.x > visible.right() - EDGE_SCROLL {
                            (at.x - (visible.right() - EDGE_SCROLL)).min(EDGE_SCROLL)
                        } else {
                            0.0
                        };
                        if step != 0.0 && width > visible.width() {
                            view.scroll_to = Some((scrolled + step).max(0.0));
                            ui.ctx().request_repaint();
                        }
                    }
                    if response.drag_stopped() && std::env::var_os("GSCORE_DEBUG_DRAG").is_some() {
                        let index = view.drag.map(|drag| drag.index);
                        let old = index
                            .and_then(|index| state.points.get(index))
                            .map(|point| point.media_micros);
                        let wanted = view.drag.map(|drag| drag.micros);
                        let moved = index.and_then(|index| {
                            view.drag
                                .and_then(|drag| move_point(&state.points, index, drag.micros))
                        });
                        log::info!(
                            "strip drag stopped: index={index:?} old={old:?} wanted={wanted:?} \
                             move_point returned {}",
                            if moved.is_some() { "Some" } else { "None" }
                        );
                    }
                    if enabled
                        && response.drag_stopped()
                        && let Some(drag) = view.drag.take()
                        && let Some(old) = state.points.get(drag.index)
                        && let Some(mut points) = move_point(&state.points, drag.index, drag.micros)
                        && points
                            .get(drag.index)
                            .is_some_and(|point| point.media_micros != old.media_micros)
                    {
                        // Placed by hand now: a new automatic sync keeps it.
                        if let Some(point) = points.get_mut(drag.index) {
                            point.auto = false;
                        }
                        actions.push(Action::Write(MediaState {
                            points,
                            ..state.clone()
                        }));
                    }
                    // A click chooses the marker there (or none) and gives the strip the
                    // keyboard; a double-click pins or unpins it.
                    if enabled
                        && (response.clicked() || response.double_clicked())
                        && let Some(at) = pointer
                    {
                        view.chosen = mark_at(at);
                        view.keys = true;
                        view.keys_tab = Some(tab_id);
                        view.last_nudge = None;
                    }
                    if enabled
                        && response.double_clicked()
                        && let Some(at) = pointer
                        && let Some(mark) = mark_at(at)
                        && let Some(sequence) = sequence.as_deref()
                        && let Some((tick, micros)) =
                            media_marks::where_now(&marks, mark, sequence, lead)
                    {
                        actions.push(Action::Write(MediaState {
                            points: media_marks::toggle(&state.points, &ticks, mark, tick, micros),
                            ..state.clone()
                        }));
                    }
                    // The score follows a click: the recording is heard through the
                    // score's playback, so the click moves it there. In sync mode the click
                    // moves only the audio cursor.
                    if enabled
                        && response.clicked()
                        && let Some(at) = pointer
                        && let Some(sequence) = sequence.as_deref()
                    {
                        let micros = micros_of(at.x);
                        if sync_mode {
                            actions.push(Action::SeekAudio(micros));
                        } else {
                            let piece = u64::try_from(micros + lead).unwrap_or(0);
                            actions.push(Action::Seek(sequence.tempo.tick_at(piece)));
                        }
                    }
                    if enabled
                        && response.secondary_clicked()
                        && let Some(at) = pointer
                    {
                        view.menu = Some((micros_of(at.x), near(at, chosen_point)));
                    }
                    if enabled {
                        let menu = view.menu;
                        response.context_menu(|ui| {
                            let Some((micros, marker)) = menu else {
                                return;
                            };
                            if ui
                                .add(egui::Button::new(format!(
                                    "Pin Bar {} Here…",
                                    cursor_measure.saturating_add(1)
                                )))
                                .on_hover_text(
                                    "Pin a bar (or a later beat) at this place of the recording; \
                                 choose which in the dialogue",
                                )
                                .clicked()
                            {
                                actions.push(Action::OpenSyncMarker(Some(micros)));
                                ui.close();
                            }
                            let sync_tip = "Put the video's current frame at this place of the \
                                        recording, as one offset (one undo step)";
                            let sync_video = ui
                                .add_enabled(
                                    video_linked && video_available,
                                    egui::Button::new("Sync Video Here"),
                                )
                                .on_hover_text(sync_tip)
                                .on_disabled_hover_text(if video_linked {
                                    format!("{sync_tip}\nThis build has no video player")
                                } else {
                                    format!("{sync_tip}\nLink a YouTube video first")
                                });
                            if sync_video.clicked() {
                                actions.push(Action::PinVideoHere(micros));
                                ui.close();
                            }
                            if let Some(index) = marker
                                && ui.button("Remove This Sync Point").clicked()
                            {
                                let mut points = state.points.clone();
                                if index < points.len() {
                                    points.remove(index);
                                }
                                actions.push(Action::Write(MediaState {
                                    points,
                                    ..state.clone()
                                }));
                                ui.close();
                            }
                        });
                    }
                });
                ui.spacing_mut().scroll.kinetic.rubber_band = rubber_band;
                self.recording.view.scrolled = shown.state.clamped_offset().x;
            }
        }

        // The recording's path at the waveform's bottom-left, over a translucent dark
        // strip so it reads against the waveform. The volume and mute (the speaker in the
        // icon row) float above it.
        let heard = if sync_mode {
            Heard::recording()
        } else {
            state.heard()
        };
        let media_audible = heard.recording || heard.video;
        if name_fits && !name_hidden {
            ui.painter()
                .rect_filled(name_background, 3.0, Color32::from_black_alpha(190));
            let name_widget = ui
                .scope_builder(
                    UiBuilder::new()
                        .max_rect(name_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(name.clone())
                                    .size(10.5)
                                    .color(tokens.text_weak),
                            )
                            .truncate(),
                        )
                    },
                )
                .inner;
            name_widget.on_hover_text(name.as_str());
        }

        if self.recording.view.show_volume && (state.source.is_some() || state.has_video()) {
            // Right under the speaker that opened it, over the waveform.
            let box_rect = self.recording.view.volume_button.map_or_else(
                || {
                    Rect::from_min_size(
                        pos2(name_row.left(), name_row.top() - 46.0),
                        vec2(92.0, 40.0),
                    )
                },
                |button| {
                    Rect::from_min_size(
                        pos2(button.left(), button.bottom() + 4.0),
                        vec2(92.0, 40.0),
                    )
                },
            );
            // A solid box above the waveform, so the markers and playhead neither cover
            // the knob and mute nor take their clicks.
            ui.painter().rect_filled(box_rect, 4.0, tokens.panel);
            ui.painter().rect_stroke(
                box_rect,
                4.0,
                Stroke::new(1.0, tokens.line),
                egui::StrokeKind::Inside,
            );
            let _shield = ui.interact(
                box_rect,
                ui.scope_id().with("media_volume_box"),
                Sense::click_and_drag(),
            );
            let knob_rect = Rect::from_min_size(
                pos2(box_rect.left() + 5.0, box_rect.top() + 4.0),
                vec2(22.0, 22.0),
            );
            let volume = (self.recording.view.volume.unwrap_or(state.recording.volume) * 127.0)
                .round()
                .clamp(0.0, 127.0) as u8;
            let knob = ui
                .add_enabled_ui(media_audible, |ui| {
                    mixer::send_knob(
                        ui,
                        knob_rect,
                        volume,
                        ("media_volume", 0),
                        "Volume",
                        "The recording's volume",
                        127,
                    )
                })
                .inner;
            if let Some((value, merge)) = knob.change {
                let gain = f32::from(value) / 127.0;
                self.recording.view.volume = Some(gain);
                if media_audible && !state.recording.muted {
                    actions.push(Action::Gain(gain));
                }
                let mut next = state.clone();
                next.recording.volume = gain;
                actions.push(if merge {
                    Action::WriteOn(next)
                } else {
                    Action::Write(next)
                });
            }
            if knob.boundary {
                self.recording.view.volume = None;
            }
            let mute_rect = Rect::from_min_size(
                pos2(knob_rect.right() + 4.0, knob_rect.center().y - 8.0),
                vec2(20.0, 16.0),
            );
            let mute = ui
                .put(mute_rect, style::mute_button(state.recording.muted))
                .on_hover_text(if state.recording.muted {
                    "Unmute"
                } else {
                    "Mute"
                });
            ui.ctx().accesskit_node_builder(mute.id, |node| {
                node.set_label(if state.recording.muted {
                    "Unmute"
                } else {
                    "Mute"
                });
            });
            if mute.clicked() {
                let mut next = state.clone();
                next.recording.muted = !state.recording.muted;
                actions.push(Action::Write(next));
            }
            ui.painter().text(
                pos2(box_rect.left() + 5.0, box_rect.bottom() - 7.0),
                Align2::LEFT_CENTER,
                mixer::db_text(volume, mixer::TRACK_UNITY),
                FontId::monospace(9.5),
                if state.recording.muted {
                    tokens.text_weak
                } else {
                    tokens.text
                },
            );
        }

        for action in actions {
            match action {
                Action::Write(state) => self.write_strip_state(state, false, tab_id),
                Action::WriteOn(state) => self.write_strip_state(state, true, tab_id),
                Action::Gain(gain) => self.playback.set_media_gain(gain),
                Action::Seek(tick) => self.seek_from_strip(tick),
                Action::Relink => self.link_recording(ui.ctx()),
                Action::UnlinkRecording => self.ask_unlink_recording(),
                Action::SaveInFile(on) => self.save_recording_in_file(on),
                Action::ToggleSyncMode => self.toggle_sync_mode(tab_id, now, ui.ctx()),
                Action::SeekAudio(micros) => self.seek_audio(micros),
                Action::OpenSyncMarker(at) => self.open_sync_marker(at, now, ui.ctx()),
                Action::PinVideoHere(micros) => self.pin_video_at(micros),
                Action::AutoSync => self.sync_automatically(ui.ctx(), SyncOrigin::Manual),
            }
        }
    }

    /// Writes a strip edit: a changed or newly hand-set point marks the automatic sync as
    /// able to realign itself (the icon turns yellow).
    fn write_strip_state(&mut self, state: MediaState, merge: bool, tab_id: TabId) {
        if !state.enabled && self.recording.view.sync_mode == Some(tab_id) {
            self.recording.view.sync_mode = None;
            self.recording.view.sync_start_micros = None;
        }
        let before = self
            .tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()))
            .map_or_else(Vec::new, |state| state.points);
        if state.points != before {
            self.recording.view.sync_stale = state
                .points
                .iter()
                .any(|point| !point.auto)
                .then_some(tab_id);
        }
        self.apply_command(
            Command::SetSongMedia {
                state: Some(state.to_json()),
            },
            merge,
        );
    }

    /// A click on the waveform: the cursor moves there, and so does where playing starts
    /// (Stop then comes back here, not to the old place); while playing, playback goes on
    /// from there.
    fn seek_from_strip(&mut self, tick: u64) {
        if self.playback.state() != PlayState::Stopped
            && let Err(error) = self.playback.seek_tick(tick)
        {
            self.notice = Some(error);
            return;
        }
        // The strip's own sequence: playback has none before the song is first played.
        let Some(sequence) = self.strip_sequence() else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let cursor = tab.document.editor().cursor();
        let Some(at) = sequence.beat_at(tab.document.song(), cursor.position(), tick) else {
            return;
        };
        tab.document.editor_mut().set_cursor(gscore_edit::Cursor {
            measure: at.measure,
            voice: at.voice,
            beat: at.beat,
            ..cursor
        });
        tab.turn_to_cursor = true;
        // The line stays where the click was; the cursor is the nearest beat.
        self.recording.view.clicked = Some((tab.id, tab.document.editor().cursor(), tick));
        // Playing or paused, Stop now comes back here.
        if let Some(origin) = tab.play_origin.as_mut() {
            origin.cursor = tab.document.editor().cursor();
            origin.selection = tab.document.editor().selection();
            origin.measures = tab.selection;
        }
    }
}

/// The song's sequence on the recording's time: synchronized to its points when they fit,
/// at the score's own tempo otherwise (as playback does).
fn synchronized(song: &Song, state: &MediaState) -> Option<Arc<Sequence>> {
    let sequence = Sequence::new(song, None).ok()?;
    let points = state.sync_points();
    let sequence = match gscore_play::MediaSync::new(song, &sequence, &points) {
        Ok(sync) if !points.is_empty() => sync.synchronize(&sequence),
        _ => sequence,
    };
    Some(Arc::new(sequence))
}

/// Each point's played tick, `None` for one that does not fit the score.
pub(super) fn point_ticks(
    song: &Song,
    sequence: &Sequence,
    points: &[MediaPoint],
) -> Vec<Option<u64>> {
    points
        .iter()
        .map(|point| {
            resolve_point(
                song,
                sequence,
                &SyncPoint {
                    measure: MeasureIndex::new(point.measure),
                    beat: BeatIndex::new(point.beat),
                    occurrence: point.occurrence,
                    media_micros: 0,
                },
            )
            .ok()
        })
        .collect()
}

/// The tempo the recording plays at from each point to the next, in quarters a minute, where
/// it is another than before (`ticks`: where the points are played). The last point goes on
/// as before it, so it has none.
fn tempo_labels(points: &[MediaPoint], ticks: &[Option<u64>]) -> Vec<Option<String>> {
    let mut labels = vec![None; points.len()];
    let mut placed: Vec<(usize, u64, i64)> = points
        .iter()
        .zip(ticks)
        .enumerate()
        .filter_map(|(index, (point, tick))| Some((index, (*tick)?, point.media_micros)))
        .collect();
    placed.sort_by_key(|(_, _, micros)| *micros);
    let mut before = None;
    for pair in placed.windows(2) {
        let [(index, tick, micros), (_, next_tick, next_micros)] = pair else {
            continue;
        };
        let quarters = next_tick.saturating_sub(*tick) as f64 / f64::from(gscore_play::PPQ);
        let minutes = next_micros.saturating_sub(*micros) as f64 / 60_000_000.0;
        if quarters <= 0.0 || minutes <= 0.0 {
            continue;
        }
        // In tenths: what is shown decides whether it changed.
        let tempo = (quarters / minutes * 10.0).round() / 10.0;
        if before != Some(tempo) {
            before = Some(tempo);
            if let Some(label) = labels.get_mut(*index) {
                *label = Some(format!("{tempo} BPM"));
            }
        }
    }
    labels
}

/// Puts `new` (whose beat plays at `tick`) among `points` (played at `ticks`): it replaces
/// the point of the same beat and pass, and those that would no longer be in order with it
/// (earlier in the score but later in the recording, or the other way round) go. The
/// points stay sorted by their time in the recording.
pub(super) fn place_point(
    points: &mut Vec<MediaPoint>,
    ticks: &[Option<u64>],
    new: MediaPoint,
    tick: u64,
) {
    let kept: Vec<MediaPoint> = points
        .iter()
        .zip(ticks.iter().copied().chain(std::iter::repeat(None)))
        .filter(|(point, at)| {
            let same = point.measure == new.measure
                && point.beat == new.beat
                && point.occurrence == new.occurrence;
            let in_order = match at {
                Some(at) => {
                    (*at < tick && point.media_micros < new.media_micros)
                        || (*at > tick && point.media_micros > new.media_micros)
                }
                // A point that fits nowhere is left for its owner to see.
                None => true,
            };
            !same && in_order
        })
        .map(|(point, _)| *point)
        .collect();
    *points = kept;
    points.push(new);
    points.sort_by_key(|point| point.media_micros);
}

/// The part of a recording (`whole`: its first and last microsecond shown) that a song
/// playing from `first` to `last` in it takes, with a margin either side; `None` when the
/// song fills most of the recording anyway.
fn song_span(first: i64, last: i64, whole: (i64, i64)) -> Option<(i64, i64)> {
    let from = first.saturating_sub(SONG_MARGIN_MICROS).max(whole.0);
    let to = last.saturating_add(SONG_MARGIN_MICROS).min(whole.1);
    let all = whole.1.saturating_sub(whole.0) as f64;
    let short = ((to - from) as f64) < all * SONG_SPAN_SHARE;
    let cut = from > whole.0 || to < whole.1;
    (to > from && cut && short).then_some((from, to))
}

/// Which pass of its measure the played bar `index` is (0: its first).
fn occurrence(sequence: &Sequence, index: usize) -> usize {
    let Some(span) = sequence.measures.get(index) else {
        return 0;
    };
    sequence
        .measures
        .iter()
        .take(index)
        .filter(|other| other.measure == span.measure)
        .count()
}

/// The played pass of `measure` that plays nearest to `micros` now, of those `fits` accepts,
/// and its start tick.
fn closest_pass(
    sequence: &Sequence,
    measure: usize,
    micros: i64,
    fits: impl Fn(&gscore_play::MeasureSpan) -> bool,
) -> Option<(usize, u64)> {
    sequence
        .measures
        .iter()
        .enumerate()
        .filter(|(_, span)| span.measure.get() == measure && fits(span))
        .min_by_key(|(_, span)| (sequence.tempo.micros_at(span.start) as i64).abs_diff(micros))
        .map(|(index, span)| (index, span.start))
}

/// The points after moving point `index` to `micros`; the automatic points it crosses make
/// room as for a pin set there ([`make_room`]). `None` when it would cross a hand-set point
/// (the drag stops there).
pub(super) fn move_point(
    points: &[MediaPoint],
    index: usize,
    micros: i64,
) -> Option<Vec<MediaPoint>> {
    let old = points.get(index)?.media_micros;
    let mut moved = points.to_vec();
    let later = micros > old;
    // The points on the side it moves to, the nearest first.
    let side = if later {
        moved.iter_mut().skip(index.saturating_add(1)).collect()
    } else {
        moved.iter_mut().take(index).rev().collect()
    };
    if micros != old {
        make_room(side, later, (old, micros), NEIGHBOUR_GAP_MICROS).ok()?;
    }
    moved.get_mut(index)?.media_micros = micros;
    Some(moved)
}

/// A pin that would cross a marker placed by hand: the marker in the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PinConflict {
    pub(super) hand: MediaPoint,
}

/// What Pin would write: the new state, the automatic points it moves, and where the pin
/// plays.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PinPlan {
    pub(super) state: MediaState,
    /// The automatic points that move: (measure, before, after).
    pub(super) moved: Vec<(usize, i64, i64)>,
    pub(super) micros: i64,
    /// "Bar 12", or "Bar 12, beat 3".
    pub(super) where_: String,
}

/// The state a Pin would write for the dialogue's bar, beat and time, or why it cannot:
/// the automatic points the new pin crosses make room ([`insert_point`]), hand-set points
/// never move, and a pin that would cross one is refused.
pub(super) fn pin_preview(
    song: &Song,
    sequence: &Sequence,
    state: &MediaState,
    dialog: &SyncMarkerDialog,
) -> Result<PinPlan, String> {
    let bar = dialog
        .bar
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("Type the bar to pin (1 to {}).", song.measure_count()))?;
    if bar == 0 || bar > song.measure_count() {
        return Err(format!(
            "Bar {bar} is outside the song (1 to {}).",
            song.measure_count()
        ));
    }
    let beat = match dialog.beat.trim() {
        "" => 0,
        text => text
            .parse::<usize>()
            .map_err(|_| "Type the beat in the bar, or leave it empty for the first.".to_owned())?
            .saturating_sub(1),
    };
    let micros = parse_dialog_time(&dialog.time).ok_or_else(|| {
        format!(
            "\"{}\" is not a time: use M:SS.mmm, or seconds.",
            dialog.time.trim()
        )
    })?;
    let micros = micros.clamp(-MAX_LEAD_MICROS, MAX_MEDIA_MICROS as i64);
    let lead = state.lead() as i64;
    let piece = micros.saturating_add(lead);
    let hands: Vec<(u64, i64)> = point_ticks(song, sequence, &state.points)
        .into_iter()
        .zip(&state.points)
        .filter(|(_, point)| !point.auto)
        .filter_map(|(at, point)| Some((at?, point.media_micros)))
        .collect();
    // Of a repeated bar, a pass that is in order with the hand-set points, if there is one.
    let (index, _) = closest_pass(sequence, bar - 1, piece, |span| {
        hands.iter().all(|&(at, time)| {
            (at >= span.start || time < micros) && (at < span.end || time > micros)
        })
    })
    .or_else(|| closest_pass(sequence, bar - 1, piece, |_| true))
    .ok_or_else(|| format!("The score does not play bar {bar}."))?;
    let point = MediaPoint {
        measure: bar - 1,
        beat,
        occurrence: occurrence(sequence, index),
        media_micros: micros,
        auto: false,
    };
    let tick = resolve_point(
        song,
        sequence,
        &SyncPoint {
            measure: MeasureIndex::new(point.measure),
            beat: BeatIndex::new(point.beat),
            occurrence: point.occurrence,
            media_micros: 0,
        },
    )
    .map_err(|_| {
        format!(
            "Bar {bar} has no beat {} to pin.",
            point.beat.saturating_add(1)
        )
    })?;
    let points = insert_point(
        song,
        sequence,
        &state.points,
        point,
        tick,
        NEIGHBOUR_GAP_MICROS,
    )
    .map_err(|conflict| {
        format!(
            "Bar {bar} would cross the marker you placed on bar {} at {}; move that one \
             first.",
            marker_label(conflict.hand),
            dialog_time(conflict.hand.media_micros)
        )
    })?;
    let moved = moved_points(&state.points, &points);
    let where_ = if point.beat == 0 {
        format!("Bar {bar}")
    } else {
        format!("Bar {bar}, beat {}", point.beat.saturating_add(1))
    };
    let mut state = state.clone();
    state.points = points;
    Ok(PinPlan {
        state,
        moved,
        micros,
        where_,
    })
}

/// The points after inserting `new` (whose beat plays at `tick`). Hand-set points never
/// move: a pin that would cross one is refused. Automatic points the pin crosses move out of
/// its way ([`make_room`]).
pub(super) fn insert_point(
    song: &Song,
    sequence: &Sequence,
    points: &[MediaPoint],
    new: MediaPoint,
    tick: u64,
    gap: i64,
) -> Result<Vec<MediaPoint>, PinConflict> {
    let ticks = point_ticks(song, sequence, points);
    // A pin on a beat replaces that beat's pass.
    let mut kept: Vec<(MediaPoint, Option<u64>)> = points
        .iter()
        .copied()
        .zip(ticks)
        .filter(|(point, _)| {
            !(point.measure == new.measure
                && point.beat == new.beat
                && point.occurrence == new.occurrence)
        })
        .collect();
    for later in [true, false] {
        // The points on this side in play order, the nearest first.
        let mut side: Vec<(u64, &mut MediaPoint)> = kept
            .iter_mut()
            .filter_map(|(point, at)| at.map(|at| (at, point)))
            .filter(|(at, _)| if later { *at > tick } else { *at < tick })
            .collect();
        side.sort_by_key(|(at, _)| at.abs_diff(tick));
        let Some((nearest, point)) = side.first() else {
            continue;
        };
        // Where the pinned beat was until now, by the tempo it was played in.
        let played = |at: u64| i64::try_from(sequence.tempo.micros_at(at)).unwrap_or(i64::MAX);
        let old = point
            .media_micros
            .saturating_add(played(tick).saturating_sub(played(*nearest)));
        let side = side.into_iter().map(|(_, point)| point).collect();
        make_room(side, later, (old, new.media_micros), gap.max(1))?;
    }
    let mut points: Vec<MediaPoint> = kept.into_iter().map(|(point, _)| point).collect();
    points.push(new);
    points.sort_by_key(|point| point.media_micros);
    Ok(points)
}

/// Moves the automatic points on one side of a beat out of its way, if it crosses any as it
/// goes from the time `old` to `pin` in the recording. Those up to the next hand-set point
/// share the time there as before; with no hand-set point that way they keep their spacing.
/// `side`: that side's points (`later` in the song, or earlier), the nearest first.
fn make_room(
    mut side: Vec<&mut MediaPoint>,
    later: bool,
    (old, pin): (i64, i64),
    gap: i64,
) -> Result<(), PinConflict> {
    // Times counted away from the pin, whichever side it is.
    let away = |micros: i64| {
        let away = micros.saturating_sub(pin);
        if later { away } else { away.saturating_neg() }
    };
    let place = |away: i64| pin.saturating_add(if later { away } else { away.saturating_neg() });
    if let Some(hand) = side
        .iter()
        .find(|point| !point.auto && away(point.media_micros) <= 0)
    {
        return Err(PinConflict { hand: **hand });
    }
    let hand = side.iter().position(|point| !point.auto);
    let bound = hand.and_then(|hand| side.get(hand)).map(|hand| **hand);
    side.truncate(hand.unwrap_or(side.len()));
    if side.iter().all(|point| away(point.media_micros) > 0) {
        return Ok(());
    }
    let start = away(old);
    let times: Vec<i64> = side.iter().map(|point| away(point.media_micros)).collect();
    let new = match bound {
        Some(hand) => shared(&times, start, away(hand.media_micros)).ok_or(PinConflict { hand })?,
        None => {
            let (mut at, mut before) = (0, start);
            times
                .iter()
                .map(|&time| {
                    let spacing = time.saturating_sub(before).max(gap);
                    at = if time > at {
                        time
                    } else {
                        at.saturating_add(spacing)
                    };
                    before = time;
                    at
                })
                .collect()
        }
    };
    for (point, new) in side.iter_mut().zip(new) {
        point.media_micros = place(new);
    }
    Ok(())
}

/// `times`, which shared the time from `start` to `end`, sharing that from 0 to `end` in the
/// same proportions, or evenly when they were not in order there. `None`: no room.
fn shared(times: &[i64], start: i64, end: i64) -> Option<Vec<i64>> {
    let in_order = |times: &[i64]| {
        let mut before = 0;
        times
            .iter()
            .all(|&time| time > std::mem::replace(&mut before, time))
            && before < end
    };
    let scale = |part: i128, whole: i128| -> Option<i64> {
        let time = i128::from(end)
            .checked_mul(part)?
            .checked_div(whole.max(1))?;
        i64::try_from(time).ok()
    };
    let whole = i128::from(end).saturating_sub(start.into());
    let kept: Option<Vec<i64>> = times
        .iter()
        .map(|&time| scale(i128::from(time).saturating_sub(start.into()), whole))
        .collect();
    let steps = i128::try_from(times.len()).ok()?.saturating_add(1);
    kept.filter(|times| in_order(times))
        .or_else(|| (1..steps).map(|step| scale(step, steps)).collect())
        .filter(|times| in_order(times))
}

/// The automatic points that `after` moves from `before`: (measure, before, after), in
/// score order.
fn moved_points(before: &[MediaPoint], after: &[MediaPoint]) -> Vec<(usize, i64, i64)> {
    after
        .iter()
        .filter_map(|point| {
            let old = before.iter().find(|other| {
                other.measure == point.measure
                    && other.beat == point.beat
                    && other.occurrence == point.occurrence
            })?;
            (old.media_micros != point.media_micros).then_some((
                point.measure,
                old.media_micros,
                point.media_micros,
            ))
        })
        .collect()
}

/// "Bars 13–16 move 2.4 s later." (or earlier), when a pin moves automatic points.
fn move_summary(moved: &[(usize, i64, i64)]) -> Option<String> {
    let first = moved.iter().map(|(measure, _, _)| *measure).min()?;
    let last = moved.iter().map(|(measure, _, _)| *measure).max()?;
    let (_, old, new) = moved.first()?;
    let delta = new.saturating_sub(*old);
    let direction = if delta < 0 { "earlier" } else { "later" };
    let shift = |(_, old, new): &(usize, i64, i64)| new.abs_diff(*old);
    let most = moved.iter().map(shift).max()?;
    // The points between two pins share the time, so they move by different amounts.
    let least = moved.iter().map(shift).min()?;
    let up_to = if most.abs_diff(least) < 100_000 {
        ""
    } else {
        "up to "
    };
    let seconds = most as f64 / 1e6;
    Some(if first == last {
        format!(
            "Bar {} moves {seconds:.1} s {direction}.",
            first.saturating_add(1)
        )
    } else {
        format!(
            "Bars {}–{} move {up_to}{seconds:.1} s {direction}.",
            first.saturating_add(1),
            last.saturating_add(1)
        )
    })
}

/// A time as the dialogue writes it: `M:SS.mmm`, with a minus before the recording's start.
pub(super) fn dialog_time(micros: i64) -> String {
    let sign = if micros < 0 { "-" } else { "" };
    let abs = micros.unsigned_abs();
    let minutes = abs / 60_000_000;
    let seconds = (abs % 60_000_000) / 1_000_000;
    let millis = (abs % 1_000_000) / 1_000;
    format!("{sign}{minutes}:{seconds:02}.{millis:03}")
}

/// The time a dialogue field holds: `M:SS.mmm`, `M:SS`, or seconds; `None` if it is no
/// time. A negative time is before the recording's start (a pickup bar's rests).
pub(super) fn parse_dialog_time(text: &str) -> Option<i64> {
    let text = text.trim();
    let (sign, text) = if let Some(rest) = text.strip_prefix('-') {
        (-1_i64, rest)
    } else {
        (1_i64, text.strip_prefix('+').unwrap_or(text))
    };
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let magnitude = if let Some((minutes, rest)) = text.split_once(':') {
        let minutes: u64 = minutes.trim().parse().ok()?;
        let (seconds, millis) = rest.trim().split_once('.').unwrap_or((rest.trim(), ""));
        let seconds: u64 = seconds.parse().ok()?;
        let millis = fraction_millis(millis)?;
        minutes
            .checked_mul(60_000_000)?
            .checked_add(seconds.checked_mul(1_000_000)?)?
            .checked_add(millis.checked_mul(1_000)?)?
    } else {
        let seconds: f64 = text.parse().ok()?;
        if !seconds.is_finite() || seconds.abs() > 1e12 {
            return None;
        }
        let micros = (seconds * 1e6).round();
        if !(0.0..=9e18).contains(&micros) {
            return None;
        }
        micros as u64
    };
    i64::try_from(magnitude).ok()?.checked_mul(sign)
}

/// The milliseconds a fraction of a second writes: up to three digits, shorter ones padded
/// ("5" is 500 ms, "05" is 50 ms). `None` for anything but digits.
fn fraction_millis(text: &str) -> Option<u64> {
    if !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut millis = 0_u64;
    for (index, digit) in text.chars().take(3).enumerate() {
        let digit = digit.to_digit(10)?;
        millis = millis.saturating_mul(10).saturating_add(u64::from(digit));
        if index == 2 {
            break;
        }
    }
    let digits = text.chars().take(3).count();
    for _ in digits..3 {
        millis = millis.saturating_mul(10);
    }
    Some(millis)
}

/// Among the points within reach at `x` (index, their x, whether automatic), the one a
/// press takes: a hand-set point before an automatic one (a hand marker must never look
/// stuck under an automatic point sharing its time), then the nearest; a repeated press
/// cycles through distinct points drawn on the same place.
pub(super) fn pick_marker(
    candidates: &[(usize, f32, bool)],
    x: f32,
    chosen: Option<usize>,
) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    let hand = candidates.iter().any(|&(_, _, auto)| !auto);
    let pool: Vec<(usize, f32)> = candidates
        .iter()
        .filter(|&&(_, _, auto)| !auto == hand)
        .map(|&(index, at, _)| (index, (at - x).abs()))
        .collect();
    let best = pool
        .iter()
        .map(|(_, distance)| *distance)
        .fold(f32::INFINITY, f32::min);
    let tied: Vec<usize> = pool
        .iter()
        .filter(|(_, distance)| (*distance - best).abs() <= 0.5)
        .map(|(index, _)| *index)
        .collect();
    if tied.len() > 1
        && let Some(chosen) = chosen
        && let Some(at) = tied.iter().position(|index| *index == chosen)
    {
        return tied.get((at + 1) % tied.len()).copied();
    }
    pool.iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, _)| *index)
}

/// The times point `index` may be dragged to: between its neighbours in the recording,
/// inside `range`. A hand-set point ignores automatic neighbours (it pushes them).
pub(super) fn drag_bounds(
    points: &[MediaPoint],
    index: usize,
    range: (i64, i64),
    gap: i64,
) -> (i64, i64) {
    bounds(points, index, range, gap, true)
}

/// Like [`drag_bounds`], but every neighbour bounds the point (the marker keys keep an
/// automatic marker between its neighbours; only dragging a hand-set marker pushes them).
pub(super) fn drag_bounds_all(
    points: &[MediaPoint],
    index: usize,
    range: (i64, i64),
    gap: i64,
) -> (i64, i64) {
    bounds(points, index, range, gap, false)
}

fn bounds(
    points: &[MediaPoint],
    index: usize,
    range: (i64, i64),
    gap: i64,
    hand_only: bool,
) -> (i64, i64) {
    let Some(this) = points.get(index) else {
        return range;
    };
    let others = points
        .iter()
        .enumerate()
        .filter(|(other, point)| *other != index && !(hand_only && point.auto));
    let low = others
        .clone()
        .filter(|(_, point)| point.media_micros < this.media_micros)
        .map(|(_, point)| point.media_micros.saturating_add(gap))
        .max()
        .unwrap_or(range.0);
    let high = others
        .filter(|(_, point)| point.media_micros > this.media_micros)
        .map(|(_, point)| point.media_micros.saturating_sub(gap))
        .min()
        .unwrap_or(range.1);
    (low.min(this.media_micros), high.max(this.media_micros))
}

/// The height after dragging the strip's top border by `drag_y` (positive is down).
pub(super) fn resized_height(start: f32, drag_y: f32) -> f32 {
    (start - drag_y).clamp(STRIP_MIN_HEIGHT, STRIP_MAX_HEIGHT)
}

/// A marker's flag: its bar (and beat), and which time the bar is played when repeated.
pub(super) fn marker_label(point: MediaPoint) -> String {
    let mut label = (point.measure + 1).to_string();
    if point.beat > 0 {
        label.push_str(&format!(".{}", point.beat + 1));
    }
    if point.occurrence > 0 {
        label.push_str(&format!(" ({}×)", point.occurrence + 1));
    }
    label
}

/// How strongly the Audio row's color fills the waveform in the grid's narrow row, and in the
/// strip, where the same color covers far more: the markers and the playhead stand out.
pub(super) const ROW_WAVE: f32 = 0.75;
const STRIP_WAVE: f32 = 0.45;

/// The color of the recording's waveform, with the Audio row's color `own` at `strength`.
pub(super) fn wave_color(own: Option<TrackColor>, strength: f32) -> Color32 {
    own.map_or(Color32::from_rgb(0x9C, 0xA3, 0xAE), |own| {
        color32(own).gamma_multiply(strength)
    })
}

/// The marker color: hand-set points red, automatic ones blue.
fn marker_color(auto: bool) -> Color32 {
    if auto {
        Color32::from_rgb(0x5C, 0x92, 0xE6)
    } else {
        Color32::from_rgb(0xE0, 0x5C, 0x5C)
    }
}

/// A time as the playback player writes it (`MM:SS`), with a minus before the recording's
/// start.
/// The linked recording as shown in the strip: its full path when it has one, else its
/// name (the waveform clips it; the tooltip has it all).
fn source_label(state: &MediaState) -> String {
    match &state.source {
        Some(MediaSource::Local { path, name }) => {
            if path.is_empty() {
                name.clone()
            } else {
                path.clone()
            }
        }
        Some(MediaSource::Embedded { name }) => format!("{name} (the file's backing track)"),
        None => String::new(),
    }
}

fn strip_time(micros: i64) -> String {
    let sign = if micros < 0 { "-" } else { "" };
    format!("{sign}{}", super::toolbar::time_text(micros.unsigned_abs()))
}

/// The part of the recording from `from` to `to` (microseconds) squeezed into `rect`, one
/// line per column that shows in `visible`, in `color`.
pub(super) fn draw_span_peaks(
    painter: &egui::Painter,
    rect: Rect,
    visible: Rect,
    recording: &gscore_audio::Recording,
    (from, to): (i64, i64),
    color: Color32,
) {
    let peaks = recording.peaks();
    let peak_micros =
        gscore_audio::PEAK_FRAMES as f64 * 1e6 / f64::from(recording.sample_rate().max(1));
    let per_point = (to - from) as f64 / f64::from(rect.width().max(1.0));
    let middle = rect.center().y;
    let half = rect.height() * 0.45;
    let left = visible.left().max(rect.left()).floor();
    let right = visible.right().min(rect.right()).ceil();
    let mut x = left;
    while x < right {
        let start = from as f64 + f64::from(x - rect.left()) * per_point;
        let index = |micros: f64| (micros / peak_micros).max(0.0) as usize;
        let first = index(start);
        let last = index(start + per_point).max(first + 1);
        let (low, high) = peaks
            .get(first.min(peaks.len())..last.min(peaks.len()))
            .unwrap_or_default()
            .iter()
            .fold((0_i16, 0_i16), |(low, high), &(l, h)| {
                (low.min(l), high.max(h))
            });
        if high > low {
            let top = middle - f32::from(high) / 32768.0 * half;
            let bottom = middle - f32::from(low) / 32768.0 * half;
            painter.line_segment(
                [pos2(x + 0.5, top), pos2(x + 0.5, bottom.max(top + 1.0))],
                Stroke::new(1.0, color),
            );
        }
        x += 1.0;
    }
}

/// The recording's overview, one line per column that shows.
#[allow(clippy::too_many_arguments)]
fn draw_peaks(
    painter: &egui::Painter,
    rect: Rect,
    start: f32,
    visible: Rect,
    recording: &gscore_audio::Recording,
    scale: f32,
    color: Color32,
) {
    let peaks = recording.peaks();
    let peak_seconds = gscore_audio::PEAK_FRAMES as f32 / recording.sample_rate().max(1) as f32;
    let middle = rect.center().y;
    let half = rect.height() * 0.45;
    let left = visible.left().max(start).floor();
    let right = visible.right().min(rect.right()).ceil();
    let mut x = left;
    while x < right {
        let from = ((x - start) / scale / peak_seconds) as usize;
        let to = (((x + 1.0 - start) / scale / peak_seconds).ceil() as usize).max(from + 1);
        let (low, high) = peaks
            .get(from.min(peaks.len())..to.min(peaks.len()))
            .unwrap_or_default()
            .iter()
            .fold((0_i16, 0_i16), |(low, high), &(l, h)| {
                (low.min(l), high.max(h))
            });
        if high > low {
            let top = middle - f32::from(high) / 32768.0 * half;
            let bottom = middle - f32::from(low) / 32768.0 * half;
            painter.line_segment(
                [pos2(x + 0.5, top), pos2(x + 0.5, bottom.max(top + 1.0))],
                Stroke::new(1.0, color),
            );
        }
        x += 1.0;
    }
}

/// Whether the strip's view goes after the playhead at `x` while playing, with `visible`
/// the view's left and right: a page on as the line, on screen at the last frame
/// (`seen.0`), reaches the right edge, and once at a fresh start (`seen.1` false: it was
/// not playing) if the line is out of sight. A view scrolled away by hand stays there.
fn follows_playhead(seen: (bool, bool), x: f32, visible: (f32, f32)) -> bool {
    let (line_seen, was_playing) = seen;
    let inside = (visible.0..=visible.1).contains(&x);
    let leaving = line_seen && x > visible.1 - 20.0;
    let started = !was_playing && !inside;
    leaving || started
}

/// The score's bars where they play in the recording now: a faint line each, numbered
/// where there is room.
fn draw_bars(
    painter: &egui::Painter,
    rect: Rect,
    sequence: &Sequence,
    x_of: &dyn Fn(i64) -> f32,
    label_from: f32,
    tokens: &style::Tokens,
    dim: f32,
) {
    let line = Color32::from_white_alpha(40).gamma_multiply(dim);
    let faint = Color32::from_white_alpha(14).gamma_multiply(dim);
    let mut labelled = f32::NEG_INFINITY;
    for span in &sequence.measures {
        let x = x_of(sequence.tempo.micros_at(span.start) as i64);
        if x > rect.right() {
            break;
        }
        painter.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom() - 10.0)],
            Stroke::new(1.0, faint),
        );
        painter.line_segment(
            [pos2(x, rect.bottom() - 10.0), pos2(x, rect.bottom())],
            Stroke::new(1.0, line),
        );
        if x >= label_from && x - labelled >= 28.0 {
            let text = (span.measure.get() + 1).to_string();
            let font = FontId::proportional(9.0);
            let at = pos2(x + 2.0, rect.bottom() - 1.0);
            let galley = painter.layout_no_wrap(text, font, tokens.text_weak);
            let text_rect = Align2::LEFT_BOTTOM.anchor_size(at, galley.size());
            painter.rect_filled(
                text_rect.expand2(vec2(2.0, 1.0)),
                2.0,
                Color32::from_black_alpha(190),
            );
            painter.galley(text_rect.min, galley, tokens.text_weak);
            labelled = x;
        }
    }
}

/// The recording's transposition, as the toolbar's is for the score: the tuning fork that
/// switches it on and off (an A/B listen), the semitones with their step pair, and the
/// cents. Laid out right to left. The new value when it changed, and whether it goes on with
/// a drag (one undo step).
fn pitch_controls(ui: &mut egui::Ui, state: &MediaState) -> Option<(Pitch, bool)> {
    const FIELD: egui::Vec2 = vec2(30.0, 22.0);
    const CENTS: egui::Vec2 = vec2(46.0, 22.0);
    let pitch = state.pitch;
    let linked = state.source.is_some();
    let mut next = pitch;
    let mut merge = false;
    let why = if state.has_video() {
        "A YouTube video cannot be transposed: its player has no such control. Link an audio \
         file, or transpose the score to the video with the toolbar's tuning fork"
    } else {
        "No recording is linked"
    };
    // One plate, as the toolbar's groups: a shade lighter than the strip, which has the
    // colour of theirs, and the fields a shade lighter again.
    let tokens = style::tokens(ui);
    let plate = egui::Frame::new()
        .fill(tokens.control)
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(4, 1));
    let group = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        // No higher than the row, or everything in it would sit lower.
        ui.spacing_mut().interact_size.y = FIELD.y;
        ui.spacing_mut().button_padding.y = 0.0;
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.bg_fill = tokens.control_hover;
        widgets.inactive.weak_bg_fill = tokens.control_hover;
        widgets.hovered.bg_fill = tokens.control_active;
        widgets.hovered.weak_bg_fill = tokens.control_active;
        let mut field = |ui: &mut egui::Ui, value: &mut i32, most: i32, size, unit: &str, name| {
            let suffix = unit.to_owned();
            let field = egui::DragValue::new(value)
                .range(-most..=most)
                .speed(0.2)
                .custom_formatter(move |value, _| match value.round() as i32 {
                    0 => format!("0{suffix}"),
                    value => format!("{value:+}{suffix}"),
                })
                .custom_parser(|text| {
                    text.trim_end_matches(|c: char| !c.is_ascii_digit())
                        .trim()
                        .parse()
                        .ok()
                });
            let response = ui
                .add_enabled_ui(linked, |ui| ui.add_sized(size, field))
                .inner;
            merge |= response.dragged() && !response.drag_started();
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_label(name));
            response
        };
        field(
            ui,
            &mut next.cents,
            Pitch::MAX_CENTS,
            CENTS,
            " ct",
            "Audio cents",
        )
        .on_hover_text("Cents on top, for a recording between two tunings")
        .on_disabled_hover_text(why);
        let (down, up) = icons::step_pair_high(
            ui,
            FIELD.y,
            (
                "Transpose the audio down a semitone",
                "The audio a semitone lower",
                linked && pitch.semitones > -Pitch::MAX_SEMITONES,
            ),
            (
                "Transpose the audio up a semitone",
                "The audio a semitone higher",
                linked && pitch.semitones < Pitch::MAX_SEMITONES,
            ),
        );
        next.semitones = next
            .semitones
            .saturating_sub(i32::from(down))
            .saturating_add(i32::from(up));
        field(
            ui,
            &mut next.semitones,
            Pitch::MAX_SEMITONES,
            FIELD,
            "",
            "Audio semitones",
        )
        .on_hover_text("Semitones the audio is moved; the score keeps its pitch")
        .on_disabled_hover_text(why);
        // Another value is meant to be heard.
        if next != pitch {
            next.off = false;
        }
        let shift = pitch.text();
        let tip = if shift.is_empty() {
            "Transpose the audio".to_owned()
        } else {
            format!("Transpose the audio: {shift}")
        };
        let fork = ui
            .add_enabled_ui(linked && !shift.is_empty(), |ui| {
                icons::toggle_button_sized(
                    ui,
                    Icon::TuningFork,
                    "Transpose the audio",
                    &tip,
                    !pitch.off && !shift.is_empty(),
                    FIELD,
                )
            })
            .inner
            .on_disabled_hover_text(format!(
                "Transpose the audio\n{}",
                if linked {
                    "Set a transposition first"
                } else {
                    why
                }
            ));
        if fork.clicked() {
            next.off = !pitch.off;
        }
    };
    plate.show(ui, |ui| ui.horizontal(group));
    (next != pitch).then_some((next, merge))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_short_in_its_recording_is_shown_alone() {
        let minute = 60_000_000;
        // A four-minute song at 20 minutes into an hour's recording.
        assert_eq!(
            song_span(20 * minute, 24 * minute, (-2_000_000, 60 * minute)),
            Some((
                20 * minute - SONG_MARGIN_MICROS,
                24 * minute + SONG_MARGIN_MICROS
            ))
        );
        // The song fills its recording: the whole recording.
        assert_eq!(
            song_span(0, 3 * minute, (-2_000_000, 3 * minute + 5_000_000)),
            None
        );
        // The margin stays inside the recording.
        assert_eq!(
            song_span(2_000_000, 4 * minute, (-2_000_000, 60 * minute)),
            Some((-2_000_000, 4 * minute + SONG_MARGIN_MICROS))
        );
    }

    #[test]
    fn an_automatic_point_pushes_the_next_automatic_point() {
        let point = |media_micros, auto| MediaPoint {
            measure: 0,
            beat: 0,
            occurrence: 0,
            media_micros,
            auto,
        };
        let points = vec![
            point(1_000_000, true),
            point(2_000_000, true),
            point(5_000_000, false),
        ];
        let moved = move_point(&points, 0, 2_500_000).expect("the auto point pushes");
        assert_eq!(moved[0].media_micros, 2_500_000);
        assert!(moved[1].media_micros > 2_500_000 && moved[1].media_micros < 5_000_000);
    }

    #[test]
    fn an_automatic_point_can_move_past_a_duplicate() {
        let point = |media_micros| MediaPoint {
            measure: 0,
            beat: 0,
            occurrence: 0,
            media_micros,
            auto: true,
        };
        let points = vec![point(1_000_000), point(1_000_000), point(2_000_000)];
        assert!(move_point(&points, 0, 1_500_000).is_some());
    }

    #[test]
    fn duplicate_times_do_not_block_a_drag() {
        let point = |measure, media_micros| MediaPoint {
            measure,
            beat: 0,
            occurrence: 0,
            media_micros,
            auto: true,
        };
        let points = vec![
            point(0, 1_000_000),
            point(1, 1_000_000),
            point(2, 2_000_000),
        ];
        assert!(move_point(&points, 0, 500_000).is_some());
    }

    #[test]
    fn the_strip_shows_without_a_recording_to_offer_the_picker() {
        use std::path::PathBuf;

        use crate::document::Document;

        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            crate::Keymap::default(),
            None,
            crate::Settings::default(),
            None,
        );
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).expect("song");
        app.push_tab(Document::new(
            PathBuf::from("song.gp"),
            song,
            gscore_session::FileFormat::Gp,
        ));
        assert!(!app.links_recording());
        assert!(!app.shows_media_strip(), "the strip starts hidden");
        app.view.show_sync_strip = true;
        assert!(app.shows_media_strip());
        app.view.show_sync_strip = false;
        assert!(!app.shows_media_strip());
    }

    #[test]
    fn sync_mode_adds_a_hand_point_at_the_audio_time_for_the_cursor() {
        use std::path::PathBuf;

        use super::super::media::MediaSource;
        use crate::document::Document;

        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            crate::Keymap::default(),
            None,
            crate::Settings::default(),
            None,
        );
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).expect("song");
        app.push_tab(Document::new(
            PathBuf::from("song.gp"),
            song,
            gscore_session::FileFormat::Gp,
        ));
        let state = MediaState {
            source: Some(MediaSource::Local {
                path: "/x/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            ..MediaState::default()
        };
        app.apply_command(
            Command::SetSongMedia {
                state: Some(state.to_json()),
            },
            false,
        );
        if let Some(tab) = app.tabs.get_mut(0) {
            let mut cursor = tab.document.editor().cursor();
            cursor.measure = MeasureIndex::new(1);
            cursor.beat = BeatIndex::new(0);
            tab.document.editor_mut().set_cursor(cursor);
        }
        let sequence = app.strip_sequence().expect("a sequence");
        let song = app.document().expect("a document").song();
        let current = MediaState::of_song(song).expect("a state");
        let dialog = SyncMarkerDialog {
            tab: app.tabs.first().expect("a tab").id,
            bar: "2".to_owned(),
            beat: "1".to_owned(),
            time: "1.500".to_owned(),
            pos: None,
            focused: false,
            error: None,
        };
        let added = pin_preview(song, &sequence, &current, &dialog)
            .expect("a point fits the bar")
            .state;
        assert_eq!(added.points.len(), 1);
        assert_eq!(added.points[0].measure, 1);
        assert_eq!(added.points[0].media_micros, 1_500_000);
        assert!(!added.points[0].auto);
    }

    #[test]
    fn a_hand_point_pushes_the_automatic_points_it_crosses() {
        let auto = |measure: usize, micros: i64| MediaPoint {
            auto: true,
            ..point(measure, 0, micros)
        };
        // Moving past the 5 s automatic point pushes it along by the same 7 s.
        let points = vec![point(0, 0, 0), auto(1, 5_000_000)];
        let moved = move_point(&points, 0, 7_000_000).expect("pushes");
        assert_eq!(moved[0].media_micros, 7_000_000);
        assert_eq!(moved[1].media_micros, 12_000_000);
        assert!(moved[1].auto);

        // Before the next hand-set point, it keeps its share of the time (a quarter).
        let room = vec![point(0, 0, 0), auto(1, 5_000_000), point(2, 0, 20_000_000)];
        let moved = move_point(&room, 0, 7_000_000).expect("pushes with room");
        assert_eq!(moved[1].media_micros, 10_250_000);

        // Also where pushing it along would cross that point; only the drag itself may not.
        let blocked = vec![point(0, 0, 0), auto(1, 5_000_000), point(2, 0, 10_000_000)];
        let moved = move_point(&blocked, 0, 6_000_000).expect("they share the time");
        assert_eq!(moved[1].media_micros, 8_000_000);
        assert!(move_point(&blocked, 0, 10_000_000).is_none());

        // Two automatic points ahead: the tail follows, keeping its spacing, instead of the
        // first pushed one overtaking the second and refusing the whole drag (a hand marker
        // beside a dense automatic sync could then not move at all).
        let dense = vec![point(0, 0, 500_000), auto(1, 1_500_000), auto(2, 2_500_000)];
        let moved = move_point(&dense, 0, 2_000_000).expect("the tail follows");
        assert_eq!(moved[0].media_micros, 2_000_000);
        assert_eq!(moved[1].media_micros, 3_000_000);
        assert_eq!(moved[2].media_micros, 4_000_000);
        // With a hand-set point after it, the tail shares the time up to there.
        let dense_blocked = vec![
            point(0, 0, 500_000),
            auto(1, 1_500_000),
            auto(2, 2_500_000),
            point(3, 0, 3_500_000),
        ];
        let moved = move_point(&dense_blocked, 0, 2_000_000).expect("they share the time");
        let times: Vec<i64> = moved.iter().map(|point| point.media_micros).collect();
        assert_eq!(times, [2_000_000, 2_500_000, 3_000_000, 3_500_000]);

        // To the left, the same, with no previous hand-set point.
        let left = vec![auto(0, 5_000_000), point(1, 0, 10_000_000)];
        let moved = move_point(&left, 1, 4_000_000).expect("pushes left");
        assert_eq!(moved[0].media_micros, -1_000_000);
        assert_eq!(moved[1].media_micros, 4_000_000);
        // Towards a previous hand-set point, up to it.
        let moved = move_point(&blocked, 2, 4_000_000).expect("they share the time");
        assert_eq!(moved[1].media_micros, 2_000_000);
        assert!(move_point(&blocked, 2, 0).is_none());
    }

    #[test]
    fn the_view_follows_the_playhead_only_while_it_is_seen() {
        let view = (0.0, 1000.0);
        assert!(
            follows_playhead((true, true), 990.0, view),
            "a page on at the edge"
        );
        assert!(
            !follows_playhead((true, true), 500.0, view),
            "mid view: nothing"
        );
        // Scrolled ahead (or back) by hand while playing: the view stays.
        assert!(!follows_playhead((false, true), -300.0, view));
        assert!(!follows_playhead((false, true), 1300.0, view));
        // Play pressed with the line out of sight: shown once.
        assert!(follows_playhead((false, false), 1300.0, view));
    }

    fn point(measure: usize, occurrence: usize, media_micros: i64) -> MediaPoint {
        MediaPoint {
            measure,
            beat: 0,
            occurrence,
            media_micros,
            auto: false,
        }
    }

    fn sequence(bars: usize, repeat: Option<(usize, usize)>) -> (Song, Sequence) {
        let mut song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], bars).expect("song");
        if let Some((start, end)) = repeat {
            let _ = song
                .set_repeat(
                    MeasureIndex::new(start),
                    gscore_model::Repeat {
                        start: true,
                        end_repeats: None,
                        endings: 0,
                    },
                )
                .expect("start");
            let _ = song
                .set_repeat(
                    MeasureIndex::new(end),
                    gscore_model::Repeat {
                        start: false,
                        end_repeats: Some(1),
                        endings: 0,
                    },
                )
                .expect("end");
        }
        let sequence = Sequence::new(&song, None).expect("sequence");
        (song, sequence)
    }

    #[test]
    fn a_marker_says_the_tempo_from_it_on_where_it_changes() {
        let at = |measure, seconds: f64| MediaPoint {
            measure,
            beat: 0,
            occurrence: 0,
            media_micros: (seconds * 1e6) as i64,
            auto: false,
        };
        let bar = u64::from(gscore_play::PPQ) * 4;
        // 120, 120 again (a hair off), then 96, a point that does not fit, and the last.
        let points = [
            at(0, 1.0),
            at(1, 3.0),
            at(2, 5.000_1),
            at(9, 6.0),
            at(3, 7.500_1),
        ];
        let ticks = [Some(0), Some(bar), Some(bar * 2), None, Some(bar * 3)];
        let labels = tempo_labels(&points, &ticks);
        let shown: Vec<Option<&str>> = labels.iter().map(Option::as_deref).collect();
        assert_eq!(shown, [Some("120 BPM"), None, Some("96 BPM"), None, None]);
        assert!(tempo_labels(&[], &[]).is_empty());
    }

    #[test]
    fn placing_a_point_replaces_its_pass_and_drops_what_it_puts_out_of_order() {
        let (song, sequence) = sequence(6, None);
        let mut points = vec![point(0, 0, 1_000_000), point(2, 0, 5_000_000)];
        let ticks = point_ticks(&song, &sequence, &points);
        // Bar 3 again, earlier: the old one goes.
        let bar3 = sequence.measures[2].start;
        place_point(&mut points, &ticks, point(2, 0, 4_000_000), bar3);
        assert_eq!(points, vec![point(0, 0, 1_000_000), point(2, 0, 4_000_000)]);
        // Bar 2 after bar 3 in the recording: bar 3 is out of order and goes.
        let ticks = point_ticks(&song, &sequence, &points);
        let bar2 = sequence.measures[1].start;
        place_point(&mut points, &ticks, point(1, 0, 4_500_000), bar2);
        assert_eq!(points, vec![point(0, 0, 1_000_000), point(1, 0, 4_500_000)]);
        // The result always makes a media time map.
        let sync: Vec<SyncPoint> = points
            .iter()
            .map(|p| SyncPoint {
                measure: MeasureIndex::new(p.measure),
                beat: BeatIndex::new(p.beat),
                occurrence: p.occurrence,
                media_micros: p.media_micros as u64,
            })
            .collect();
        assert!(gscore_play::MediaSync::new(&song, &sequence, &sync).is_ok());
    }

    #[test]
    fn repeated_bars_count_their_passes() {
        // Bars 2–3 repeated: 1 2 3 2 3 4.
        let (_, sequence) = sequence(4, Some((1, 2)));
        let played: Vec<usize> = sequence.measures.iter().map(|m| m.measure.get()).collect();
        assert_eq!(played, vec![0, 1, 2, 1, 2, 3]);
        let passes: Vec<usize> = (0..6).map(|index| occurrence(&sequence, index)).collect();
        assert_eq!(passes, vec![0, 0, 0, 1, 1, 0]);
    }

    #[test]
    fn a_marker_stays_between_its_neighbours() {
        let points = [
            point(0, 0, 1_000_000),
            point(2, 0, 3_000_000),
            point(4, 0, 6_000_000),
        ];
        assert_eq!(
            drag_bounds(&points, 1, (0, 9_000_000), NEIGHBOUR_GAP_MICROS),
            (1_010_000, 5_990_000)
        );
        assert_eq!(
            drag_bounds(&points, 0, (0, 9_000_000), NEIGHBOUR_GAP_MICROS),
            (0, 2_990_000)
        );
        assert_eq!(
            drag_bounds(&points, 2, (0, 9_000_000), NEIGHBOUR_GAP_MICROS),
            (3_010_000, 9_000_000)
        );
    }

    #[test]
    fn the_cursor_bar_pins_its_nearest_pass() {
        let (_, sequence) = sequence(4, Some((1, 2)));
        let second = sequence.measures[3].clone();
        let micros = sequence.tempo.micros_at(second.start) as i64;
        assert_eq!(
            closest_pass(&sequence, 1, micros + 1, |_| true),
            Some((3, second.start))
        );
        assert_eq!(occurrence(&sequence, 3), 1);
        assert_eq!(closest_pass(&sequence, 9, micros, |_| true), None);
    }

    #[test]
    fn pinning_after_a_later_automatic_point_moves_it_later() {
        let (song, sequence) = sequence(6, None);
        let auto = |measure: usize, micros: i64| MediaPoint {
            auto: true,
            ..point(measure, 0, micros)
        };
        let points = vec![auto(4, 7_000_000), auto(5, 8_000_000)];
        let tick = sequence.measures[2].start;
        let out = insert_point(
            &song,
            &sequence,
            &points,
            point(2, 0, 9_000_000),
            tick,
            NEIGHBOUR_GAP_MICROS,
        )
        .expect("automatic points move");
        let times: Vec<(usize, i64)> = out
            .iter()
            .map(|point| (point.measure, point.media_micros))
            .collect();
        // Bar 3 was at 3 s: the points after it move by the same 6 s.
        assert_eq!(
            times,
            vec![(2, 9_000_000), (4, 13_000_000), (5, 14_000_000),]
        );
    }

    #[test]
    fn pinning_before_an_earlier_automatic_point_moves_it_earlier() {
        let (song, sequence) = sequence(6, None);
        let auto = |measure: usize, micros: i64| MediaPoint {
            auto: true,
            ..point(measure, 0, micros)
        };
        let points = vec![auto(0, 1_000_000), auto(1, 2_000_000)];
        let tick = sequence.measures[2].start;
        let out = insert_point(
            &song,
            &sequence,
            &points,
            point(2, 0, 500_000),
            tick,
            NEIGHBOUR_GAP_MICROS,
        )
        .expect("automatic points move");
        let times: Vec<(usize, i64)> = out
            .iter()
            .map(|point| (point.measure, point.media_micros))
            .collect();
        assert_eq!(times, vec![(0, -2_500_000), (1, -1_500_000), (2, 500_000),]);
    }

    #[test]
    fn automatic_points_between_a_pin_and_a_hand_point_share_the_time_there() {
        let (song, sequence) = sequence(12, None);
        let auto = |measure: usize, micros: i64| MediaPoint {
            auto: true,
            ..point(measure, 0, micros)
        };
        // Bars two seconds long; the last one set by hand, the automatic ones too early.
        let mut points: Vec<MediaPoint> = (0..11).map(|m| auto(m, m as i64 * 2_000_000)).collect();
        points.push(point(11, 0, 30_000_000));
        let pin = |points: &[MediaPoint], measure: usize, micros: i64| {
            let tick = sequence.measures[measure].start;
            let new = point(measure, 0, micros);
            let out = insert_point(&song, &sequence, points, new, tick, NEIGHBOUR_GAP_MICROS);
            let out = out.expect("only automatic points are in the way");
            assert!(
                out.windows(2).all(|w| w[0].measure < w[1].measure),
                "{out:?}"
            );
            assert!(
                out.windows(2)
                    .all(|w| w[0].media_micros < w[1].media_micros)
            );
            assert_eq!(out[measure], new);
            out
        };
        // Bar 6 from 10 s to 20 s: 5 bars had 20 s to the hand-set one, now they have 10.
        let out = pin(&points, 5, 20_000_000);
        let times: Vec<i64> = out.iter().map(|point| point.media_micros).collect();
        assert_eq!(times[..5], [0, 2_000_000, 4_000_000, 6_000_000, 8_000_000]);
        assert_eq!(times[6..], [21, 22, 23, 24, 25, 30].map(|s| s * 1_000_000));
        // The other way, towards a hand-set one before it.
        points[0].auto = false;
        points[11].auto = true;
        let out = pin(&points, 5, 1_000_000);
        let times: Vec<i64> = out.iter().map(|point| point.media_micros).collect();
        assert_eq!(times[..5], [0, 200_000, 400_000, 600_000, 800_000]);
        assert_eq!(times[6..], [12, 14, 16, 18, 20, 30].map(|s| s * 1_000_000));
    }

    #[test]
    fn dragging_a_marker_and_setting_it_give_the_same_points() {
        let (song, sequence) = sequence(12, None);
        // Bars two seconds long; all automatic, or with hand-set ones on both sides.
        for hands in [vec![5], vec![0, 5, 11], vec![5, 8], vec![2, 5]] {
            let points: Vec<MediaPoint> = (0..12)
                .map(|measure| MediaPoint {
                    auto: !hands.contains(&measure),
                    ..point(measure, 0, measure as i64 * 2_000_000)
                })
                .collect();
            let tick = sequence.measures[5].start;
            for time in [-3, 1, 5, 7, 9, 10, 11, 13, 15, 17, 21, 30].map(|s| s * 1_000_000) {
                let new = point(5, 0, time);
                let gap = NEIGHBOUR_GAP_MICROS;
                let set = insert_point(&song, &sequence, &points, new, tick, gap).ok();
                assert_eq!(move_point(&points, 5, time), set, "{hands:?} to {time}");
            }
        }
    }

    #[test]
    fn a_repeated_bar_is_pinned_in_the_pass_the_hand_points_leave() {
        // Bars 2–3 repeated: 1 2 3 2 3 4. The first bar 3 is set by hand at 9 s, so bar 2
        // at 8 s is its first pass, though its second plays nearer to that.
        let (song, sequence) = sequence(4, Some((1, 2)));
        let state = MediaState {
            points: vec![point(2, 0, 9_000_000)],
            ..MediaState::default()
        };
        let dialog = SyncMarkerDialog {
            bar: "2".to_owned(),
            time: "0:08.000".to_owned(),
            tab: TabId::for_tests(1),
            beat: String::new(),
            pos: None,
            focused: false,
            error: None,
        };
        let plan = pin_preview(&song, &sequence, &state, &dialog).expect("a pass fits");
        assert_eq!(plan.state.points[0], point(1, 0, 8_000_000));
    }

    #[test]
    fn a_pin_never_crosses_a_hand_point() {
        let (song, sequence) = sequence(6, None);
        let auto = MediaPoint {
            auto: true,
            ..point(0, 0, 1_000_000)
        };
        // A hand-set point later in the score but earlier in the recording.
        let hand = point(4, 0, 5_000_000);
        let points = vec![auto, hand];
        let tick = sequence.measures[2].start;
        let conflict = insert_point(
            &song,
            &sequence,
            &points,
            point(2, 0, 6_000_000),
            tick,
            NEIGHBOUR_GAP_MICROS,
        )
        .expect_err("the hand point is in the way");
        assert_eq!(conflict.hand, hand);
        // The mirror: a hand-set point before the pin but after its time.
        let hand = point(1, 0, 7_000_000);
        let points = vec![hand];
        let conflict = insert_point(
            &song,
            &sequence,
            &points,
            point(2, 0, 6_000_000),
            tick,
            NEIGHBOUR_GAP_MICROS,
        )
        .expect_err("the hand point is in the way");
        assert_eq!(conflict.hand, hand);
    }

    #[test]
    fn pins_follow_the_played_order_of_repeated_bars() {
        // Bars 2–3 repeated: 1 2 3 2 3 4.
        let (song, sequence) = sequence(4, Some((1, 2)));
        let auto = |measure: usize, occurrence: usize, micros: i64| MediaPoint {
            auto: true,
            ..point(measure, occurrence, micros)
        };
        let points = vec![
            auto(0, 0, 1_000_000),
            auto(2, 1, 6_000_000),
            auto(3, 0, 10_000_000),
        ];
        // A pin on bar 2's second pass (the fourth played bar) at 8 s.
        let tick = sequence.measures[3].start;
        let out = insert_point(
            &song,
            &sequence,
            &points,
            point(1, 1, 8_000_000),
            tick,
            NEIGHBOUR_GAP_MICROS,
        )
        .expect("automatic points move");
        let by_measure = |measure: usize, occurrence: usize| {
            out.iter()
                .find(|point| point.measure == measure && point.occurrence == occurrence)
                .map(|point| point.media_micros)
        };
        assert_eq!(by_measure(0, 0), Some(1_000_000));
        assert_eq!(by_measure(1, 1), Some(8_000_000));
        // Bar 3's second pass plays after the pin and is crossed; bar 4 follows it.
        assert_eq!(by_measure(2, 1), Some(10_000_000));
        assert_eq!(by_measure(3, 0), Some(14_000_000));
    }

    #[test]
    fn a_press_prefers_the_hand_point_at_the_same_place() {
        let candidates = [(0, 100.0, true), (1, 100.0, false)];
        assert_eq!(pick_marker(&candidates, 100.0, None), Some(1));
        // Two hand-set points drawn at the same place: a repeated press cycles.
        let candidates = [(0, 100.0, false), (1, 100.0, false)];
        assert_eq!(pick_marker(&candidates, 100.0, Some(0)), Some(1));
        assert_eq!(pick_marker(&candidates, 100.0, Some(1)), Some(0));
        // Nothing within reach: nothing taken.
        assert_eq!(pick_marker(&[], 300.0, None), None);
    }

    #[test]
    fn a_pin_reads_and_writes_its_time() {
        assert_eq!(dialog_time(83_456_000), "1:23.456");
        assert_eq!(dialog_time(-1_500_000), "-0:01.500");
        assert_eq!(parse_dialog_time("1:23.456"), Some(83_456_000));
        assert_eq!(parse_dialog_time("1:23"), Some(83_000_000));
        assert_eq!(parse_dialog_time("-0:01.500"), Some(-1_500_000));
        assert_eq!(parse_dialog_time("83.456"), Some(83_456_000));
        assert_eq!(parse_dialog_time("nonsense"), None);
        assert_eq!(parse_dialog_time(""), None);
    }

    #[test]
    fn labels_and_clock() {
        assert_eq!(marker_label(point(4, 0, 0)), "5");
        assert_eq!(
            marker_label(MediaPoint {
                beat: 2,
                ..point(4, 1, 0)
            }),
            "5.3 (2×)"
        );
        assert_eq!(strip_time(83_450_000), "01:23");
        assert_eq!(strip_time(-1_500_000), "-00:01");
    }
}
