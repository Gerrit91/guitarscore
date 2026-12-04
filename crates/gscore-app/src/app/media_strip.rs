//! The sync strip (M27 step 3): a band above the song grid while the open song links a
//! recording. A row of controls (play along, mute, volume, automatic sync, zoom) above the
//! recording's waveform, on which the score's bars are drawn where they play now, the sync
//! points as markers, and the playhead.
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

use egui::{Align, Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use gscore_edit::Command;
use gscore_model::{BeatIndex, MeasureIndex, Song};
use gscore_play::{PlayState, Sequence, SyncPoint, resolve_point};

use std::sync::Arc;

use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::media::{MAX_LEAD_MICROS, MediaPoint, MediaState};
use super::media_marks::{self, Mark, MarkKey};
use super::style;
use super::tab::TabId;

/// The strip's height at first (and its least): its controls and the waveform.
pub(super) const STRIP_HEIGHT: f32 = 104.0;
/// The tallest the strip is dragged.
pub(super) const STRIP_MAX_HEIGHT: f32 = 420.0;
/// The waveform's least height.
const WAVE_HEIGHT: f32 = 56.0;
/// Room under the waveform for its scroll bar.
const SCROLL_BAR_ROOM: f32 = 10.0;
/// How close (in points) the pointer must be to a marker to take it.
const MARKER_GRAB: f32 = 6.0;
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
    /// The volume while its slider is dragged (written to the song on release).
    volume: Option<f32>,
    /// Where the context menu was opened, in recording microseconds, and the marker there.
    menu: Option<(i64, Option<usize>)>,
    /// How far the waveform is scrolled, and where to scroll it next frame (zooming keeps
    /// the place under the pointer).
    scrolled: f32,
    scroll_to: Option<f32>,
    /// The song's sequence, synchronized to its points, for the song and revision it was
    /// built for (playback has none before the song is first played).
    sequence: Option<(SongRevision, Option<Arc<Sequence>>)>,
    /// The exact place last clicked on the waveform (a played tick), with the tab and the
    /// cursor the click put on the nearest beat: while the cursor stays there, the position
    /// line shows that place and playing starts from it.
    clicked: Option<(TabId, gscore_edit::Cursor, u64)>,
    /// A video's place chosen by a click where no sync points say which bar plays (micros
    /// into the video), for the song in that tab: the white line and the video stay there
    /// while a bar is chosen in the score and pinned, until Stop; Play plays the video from it.
    pub(super) spot: Option<(TabId, i64)>,
    /// The strip has the keyboard (a click on the waveform gave it; a press elsewhere
    /// takes it away), for the song in this tab, and where the strip is on screen.
    pub(super) keys: bool,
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
}

/// A change the strip asks for, carried out after drawing.
pub(super) enum Action {
    Write(MediaState),
    /// The same undo step as the write before it.
    WriteOn(MediaState),
    Gain(f32),
    Seek(u64),
    /// A click where no sync points say which bar plays: the score stays; a video shows
    /// that moment (micros into the media).
    Unsynced(i64),
    Relink,
    AutoSync,
    /// Shows or hides the Video window.
    ToggleVideo,
}

/// What the song grid's master row shows of the linked recording: each bar's first pass
/// of it in the bar's column.
pub(super) struct MasterWave {
    pub(super) recording: Arc<gscore_audio::Recording>,
    /// Each measure's first pass in the recording, (start, end) in microseconds, by the
    /// measure's index (`None` for a measure never played).
    pub(super) bars: Vec<Option<(i64, i64)>>,
    /// The sync points on a first pass: their measure and where in it (0 to 1).
    pub(super) markers: Vec<(usize, f32)>,
    /// Where playback is (stopped: the cursor), as a measure and where in it.
    pub(super) position: Option<(usize, f32)>,
}

/// Whether sync points say which bar plays at `micros` of the media: it lies between two
/// of them (a little past the last and before the first counts too).
fn synced_at(points: &[MediaPoint], micros: i64) -> bool {
    const SLACK_MICROS: i64 = 2_000_000;
    let times = points.iter().map(|point| point.media_micros);
    let (Some(first), Some(last)) = (times.clone().min(), times.max()) else {
        return false;
    };
    points.len() >= 2 && (first - SLACK_MICROS..=last + SLACK_MICROS).contains(&micros)
}

impl GuitarScoreApp {
    /// The open song's sequence on the recording's time, built once per revision.
    fn strip_sequence(&mut self) -> Option<Arc<Sequence>> {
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
    fn position_tick(&self, sequence: &Sequence) -> Option<u64> {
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

    /// The video's place chosen on the strip for the open song, if one is.
    pub(super) fn recording_spot(&self) -> Option<i64> {
        let (id, micros) = self.recording.view.spot?;
        let tab = self.tabs.get(self.active)?;
        (tab.id == id).then_some(micros)
    }

    /// The exact tick Play starts from, when it does not resume or start from a loop or
    /// selection (`from_cursor`): a place clicked on a recording's waveform (the cursor is
    /// only the nearest beat to it), or a video's spot chosen on the strip.
    pub(super) fn exact_play_start(&mut self, from_cursor: bool) -> Option<u64> {
        if !from_cursor || self.playback.state() == PlayState::Playing {
            return None;
        }
        self.clicked_tick().or_else(|| self.spot_tick())
    }

    /// The played tick of the video's spot chosen on the strip: Play starts there.
    pub(super) fn spot_tick(&mut self) -> Option<u64> {
        let micros = self.recording_spot()?;
        let sequence = self.strip_sequence()?;
        let song = self.document()?.song();
        let lead = MediaState::of_song(song)?.lead() as i64;
        Some(
            sequence
                .tempo
                .tick_at(u64::try_from(micros + lead).unwrap_or(0)),
        )
    }

    /// The exact place last clicked on the waveform, while the cursor is still on the beat
    /// the click put it on.
    pub(super) fn clicked_tick(&self) -> Option<u64> {
        let (id, cursor, tick) = self.recording.view.clicked?;
        let tab = self.tabs.get(self.active)?;
        (tab.id == id && tab.document.editor().cursor() == cursor).then_some(tick)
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
        // A tick's measure and place in it, when that is the measure's first pass.
        let place = |tick: u64, first_only: bool| {
            let span = sequence
                .measures
                .iter()
                .find(|span| (span.start..span.end).contains(&tick))?;
            if first_only && first_pass(span.measure).map(|first| first.start) != Some(span.start) {
                return None;
            }
            let share = (tick - span.start) as f32 / (span.end - span.start).max(1) as f32;
            Some((span.measure.get(), share))
        };
        let markers = point_ticks(song, &sequence, &state.points)
            .into_iter()
            .flatten()
            .filter_map(|tick| place(tick, true))
            .collect();
        let position = self
            .position_tick(&sequence)
            .and_then(|tick| place(tick, false));
        Some(MasterWave {
            recording,
            bars,
            markers,
            position,
        })
    }

    /// Whether the strip shows: the open song links a recording or a video, and the strip
    /// is not hidden (View › Sync Strip).
    pub(super) fn shows_media_strip(&self) -> bool {
        self.view.show_sync_strip && self.links_media()
    }

    /// Whether the open song links a recording or a video.
    pub(super) fn links_media(&self) -> bool {
        self.tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()))
            .is_some_and(|state| state.source.is_some())
    }

    /// The strip's contents.
    pub(super) fn media_strip(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let Some(state) = MediaState::of_song(song) else {
            return;
        };
        let sequence = self.strip_sequence();
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let playing = self.playback.state();
        // The piece's clock runs `lead` ahead of the recording's (bars before it).
        let lead = state.lead() as i64;
        let tab_id = tab.id;
        let spot = self
            .recording
            .view
            .spot
            .and_then(|(tab, micros)| (tab == tab_id).then_some(micros));
        let now = spot.or_else(|| {
            sequence.as_deref().and_then(|sequence| {
                let tick = self.position_tick(sequence)?;
                Some(sequence.tempo.micros_at(tick) as i64 - lead)
            })
        });
        let cursor_measure = tab.document.editor().cursor().measure.get();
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
                .or_else(|| self.video_length_micros())
                .unwrap_or(0);
            if let Some(action) =
                self.mark_keys(&state, &marks, &ticks, sequence, (now_tick, lead, length))
            {
                actions.push(action);
            }
        }

        // The controls.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let name = match &state.source {
                Some(super::media::MediaSource::Local { path, name }) => {
                    (if name.is_empty() { path } else { name }).clone()
                }
                Some(super::media::MediaSource::YouTube { video, .. }) => {
                    format!("YouTube {video}")
                }
                Some(super::media::MediaSource::Embedded { name }) => {
                    format!("{name} (the file's backing track)")
                }
                None => String::new(),
            };
            let video = matches!(
                state.source,
                Some(super::media::MediaSource::YouTube { .. })
            );
            ui.label(egui::RichText::new(name).strong())
                .on_hover_text(if video {
                    "The video the song plays along with (File › Play Along › Unlink the Video \
                     takes it away)"
                } else {
                    "The recording the song plays along with (File › Play Along › Unlink the \
                     Recording takes it away)"
                });
            if video
                && icons::toggle_button(
                    ui,
                    Icon::Eye,
                    "Show the video",
                    "Show or hide the video's window (it can be moved and resized)",
                    !self.video.hidden,
                )
                .clicked()
            {
                actions.push(Action::ToggleVideo);
            }
            if icons::toggle_button(
                ui,
                Icon::Link,
                "Play along",
                "Play along with the recording: the song follows its time. Off: the song \
                 plays at its own tempo, without the recording",
                state.enabled,
            )
            .clicked()
            {
                actions.push(Action::Write(MediaState {
                    enabled: !state.enabled,
                    ..state.clone()
                }));
            }
            // Either the recording or the song is heard; the song keeps the recording's
            // time either way.
            ui.add_enabled_ui(state.enabled, |ui| {
                for (muted, icon, label, hint) in [
                    (
                        false,
                        Icon::Waveform,
                        "Hear the recording",
                        "Hear the recording; the song's tracks are silent",
                    ),
                    (
                        true,
                        Icon::SongNote,
                        "Hear the song",
                        "Hear the song's tracks at the recording's time; the recording is silent",
                    ),
                ] {
                    if icons::toggle_button(ui, icon, label, hint, state.muted == muted).clicked()
                        && state.muted != muted
                    {
                        actions.push(Action::Write(MediaState {
                            muted,
                            ..state.clone()
                        }));
                    }
                }
            });
            let mut volume = self.recording.view.volume.unwrap_or(state.volume) * 100.0;
            let slider = ui
                .add_sized(
                    vec2(110.0, 18.0),
                    egui::Slider::new(&mut volume, 0.0..=100.0)
                        .suffix(" %")
                        .fixed_decimals(0),
                )
                .on_hover_text("The recording's volume");
            if slider.changed() {
                self.recording.view.volume = Some(volume / 100.0);
                if !state.muted {
                    actions.push(Action::Gain(volume / 100.0));
                }
            }
            if (slider.drag_stopped() || (slider.changed() && !slider.dragged()))
                && let Some(volume) = self.recording.view.volume.take()
            {
                actions.push(Action::Write(MediaState {
                    volume,
                    ..state.clone()
                }));
            }
            ui.separator();
            let syncing = self.syncing();
            let can_sync = self.loaded_recording().is_some() && !syncing;
            let sync = ui
                .add_enabled_ui(can_sync, |ui| {
                    icons::toolbar_button(
                        ui,
                        Icon::AutoSync,
                        "Sync Automatically",
                        "Sync automatically: listen to the recording and place the song's bars \
                         where they are played (done by itself when a recording is linked; \
                         one undo step)",
                    )
                })
                .inner
                .on_disabled_hover_text(if syncing {
                    "Listening to the recording…"
                } else if video {
                    "A YouTube video cannot be synced automatically: its player does not let \
                     the app hear it. Press T on each downbeat while it plays, or right-click \
                     the timeline to pin the cursor's bar there."
                } else {
                    "Waiting for the recording to be read"
                });
            if sync.clicked() {
                actions.push(Action::AutoSync);
            }
            if syncing {
                ui.add(egui::Spinner::new().size(14.0))
                    .on_hover_text("Listening to the recording…");
            }
            if icons::toggle_button(
                ui,
                Icon::Metronome,
                "Steady tempo",
                "Steady tempo: the band played to a click, so Sync Automatically spaces the \
                 bars between the ones you placed evenly, by the written tempo. Off: they go \
                 where the music puts them (a band without a click speeds up and slows down)",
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
                .add_enabled_ui(!state.points.is_empty(), |ui| {
                    icons::toolbar_button(
                        ui,
                        Icon::Delete,
                        "Clear Sync Points",
                        "Clear the sync points: the song plays at its own tempo from the \
                         recording's start",
                    )
                })
                .inner
                .on_disabled_hover_text(
                    "No sync points yet. Press T on a downbeat while the song plays along, \
                     double-click a bar's marker, or right-click the timeline to pin the \
                     cursor's bar there.",
                );
            if clear.clicked() {
                actions.push(Action::Write(MediaState {
                    points: Vec::new(),
                    ..state.clone()
                }));
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                // Hides the strip (View › Sync strip brings it back); playing along goes on.
                if icons::toolbar_button(
                    ui,
                    Icon::WindowClose,
                    "Hide the sync strip",
                    "Hide the sync strip (View › Sync Strip shows it again); the song still \
                     plays along",
                )
                .clicked()
                {
                    self.view.show_sync_strip = false;
                }
                let length = self
                    .loaded_recording()
                    .map(|r| r.duration_micros() as i64)
                    .or_else(|| self.video_length_micros());
                if let (Some(now), Some(length)) = (now, length) {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} / {}",
                            clock(now.min(length)),
                            clock(length)
                        ))
                        .color(tokens.text_weak)
                        .monospace(),
                    );
                }
                if self.recording.view.croppable {
                    let what = if video { "video" } else { "recording" };
                    if icons::toggle_button(
                        ui,
                        Icon::WholeTimeline,
                        &format!("Show the whole {what}"),
                        &format!(
                            "The song is a short part of the {what}: only its part is shown. \
                             On: the whole {what}"
                        ),
                        self.recording.view.whole,
                    )
                    .clicked()
                    {
                        self.recording.view.whole = !self.recording.view.whole;
                        self.recording.view.zoom = 0.0;
                    }
                }
                let zoom = &mut self.recording.view.zoom;
                let zoom_in = ui
                    .add_enabled_ui(*zoom < MAX_ZOOM, |ui| {
                        icons::toolbar_button(ui, Icon::ZoomIn, "Zoom the waveform in", "Zoom in")
                    })
                    .inner;
                if zoom_in.clicked() {
                    // From fitting, the first step is relative to the fitting zoom (drawn
                    // below); a mark of -1 says so.
                    *zoom = if *zoom == 0.0 {
                        -1.0
                    } else {
                        (*zoom * ZOOM_STEP).min(MAX_ZOOM)
                    };
                }
                let zoomed = *zoom != 0.0;
                let fit = ui
                    .add_enabled_ui(zoomed, |ui| {
                        icons::toolbar_button(
                            ui,
                            Icon::FitWidth,
                            "Fit the waveform",
                            "Show the whole recording",
                        )
                    })
                    .inner;
                if fit.clicked() {
                    *zoom = 0.0;
                }
                let zoom_out = ui
                    .add_enabled_ui(zoomed, |ui| {
                        icons::toolbar_button(
                            ui,
                            Icon::ZoomOut,
                            "Zoom the waveform out",
                            "Zoom out",
                        )
                    })
                    .inner;
                if zoom_out.clicked() {
                    *zoom = -(*zoom / ZOOM_STEP);
                }
            });
        });

        // The waveform, as tall as the strip was dragged.
        let wave_height = (ui.available_height() - SCROLL_BAR_ROOM).max(WAVE_HEIGHT);
        // A recording's waveform, or a video's bare timeline (its length from its player).
        let recording = self.loaded_recording().cloned();
        let video = matches!(
            state.source,
            Some(super::media::MediaSource::YouTube { .. })
        );
        let length = recording
            .as_ref()
            .map(|recording| recording.duration_micros() as i64)
            .or_else(|| self.video_length_micros().filter(|_| video));
        match length {
            None => {
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), wave_height), Sense::hover());
                ui.painter().rect_filled(rect, 2.0, tokens.grid_line);
                let (text, relink) = match &self.recording.error {
                    Some(error) => (error.clone(), true),
                    None if video && state.enabled => ("Loading the video…".to_owned(), false),
                    None if state.enabled => ("Reading the recording…".to_owned(), false),
                    None => ("Play along is off.".to_owned(), false),
                };
                ui.painter().text(
                    rect.left_center() + vec2(10.0, 0.0),
                    Align2::LEFT_CENTER,
                    text,
                    FontId::proportional(13.0),
                    tokens.text_weak,
                );
                if relink {
                    let button = Rect::from_min_size(
                        pos2(rect.right() - 130.0, rect.center().y - 11.0),
                        vec2(120.0, 22.0),
                    );
                    if ui
                        .put(button, egui::Button::new("Find the File…"))
                        .clicked()
                    {
                        actions.push(Action::Relink);
                    }
                }
            }
            Some(length) => {
                let length = length.max(1);
                let pre = PRE_ROLL_MICROS.max(lead + PRE_ROLL_MICROS / 2);
                // The shown stretch: the whole recording, or only the song's part of it.
                // The song's start and end in the video as the link dialog has them, else
                // where its first bar and its end play.
                let (start, end) = match &state.source {
                    Some(super::media::MediaSource::YouTube { start, end, .. }) => (*start, *end),
                    _ => (None, None),
                };
                let song = sequence.as_deref().and_then(|sequence| {
                    song_span(
                        start.unwrap_or(sequence.tempo.micros_at(0) as i64 - lead),
                        end.unwrap_or(sequence.tempo.micros_at(sequence.end) as i64 - lead),
                        (-pre, length),
                        start.is_some() || end.is_some(),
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
                let mut area = egui::ScrollArea::horizontal()
                    .id_salt("media_strip")
                    .auto_shrink([false, true]);
                if let Some(offset) = view.scroll_to.take() {
                    area = area.horizontal_scroll_offset(offset.max(0.0));
                }
                let scrolled = view.scrolled;
                let shown = area.show(ui, |ui| {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(width, wave_height), Sense::click_and_drag());
                    // Recording time (negative before its start) and back.
                    let x_of = |micros: i64| rect.left() + (micros - from) as f32 / 1e6 * scale;
                    let micros_of = |x: f32| {
                        ((((x - rect.left()) / scale).max(0.0) as f64 * 1e6) as i64 + from)
                            .min(length)
                    };
                    // Ctrl + wheel (or a pinch) zooms around the pointer.
                    let zoom_by = ui.input(|input| input.zoom_delta());
                    if response.hovered()
                        && (zoom_by - 1.0).abs() > 1e-3
                        && let Some(at) = response.hover_pos()
                    {
                        let into = at.x - rect.left();
                        let wanted = (scale * zoom_by).clamp(fit, MAX_ZOOM);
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
                        draw_peaks(&painter, rect, start, ui.clip_rect(), recording, scale);
                    }
                    if let Some(sequence) = sequence.as_deref() {
                        draw_bars(
                            &painter,
                            rect,
                            sequence,
                            &|piece| x_of(piece - lead),
                            tokens,
                        );
                    }
                    // The markers (the dragged one where it is being dragged).
                    let markers: Vec<(usize, f32)> = state
                        .points
                        .iter()
                        .enumerate()
                        .map(|(index, point)| {
                            let micros = match view.drag {
                                Some(drag) if drag.index == index => drag.micros,
                                _ => point.media_micros,
                            };
                            (index, x_of(micros))
                        })
                        .collect();
                    let near = |x: f32| {
                        markers
                            .iter()
                            .filter(|(_, at)| (at - x).abs() <= MARKER_GRAB)
                            .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))
                            .map(|(index, _)| *index)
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
                    // The marker at `x`: a sync point's first, else a bar's.
                    let mark_at = |x: f32| {
                        near(x)
                            .and_then(|index| state.points.get(index))
                            .map(Mark::of_point)
                            .or_else(|| {
                                mark_xs
                                    .iter()
                                    .filter(|(_, at)| (at - x).abs() <= MARKER_GRAB)
                                    .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))
                                    .map(|(mark, _)| *mark)
                            })
                    };
                    let chosen = view
                        .chosen
                        .filter(|mark| mark_xs.iter().any(|(other, _)| other == mark));
                    let chosen_point = chosen.and_then(|mark| {
                        state.points.iter().position(|point| mark.pinned_by(point))
                    });
                    // The one under the pointer (or being dragged) is drawn in full; of
                    // the others a flag with its bar where there is room, else a handle.
                    let hovered = view
                        .drag
                        .map(|drag| drag.index)
                        .or_else(|| response.hover_pos().and_then(|at| near(at.x)));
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
                    let mut free_from = f32::NEG_INFINITY;
                    let mut flags = Vec::new();
                    for (index, x) in &markers {
                        let Some(&point) = state.points.get(*index) else {
                            continue;
                        };
                        let resolved = ticks.get(*index).copied().flatten().is_some();
                        let color = if resolved { tokens.accent } else { tokens.mute };
                        let line = if on_top(*index) {
                            Stroke::new(2.0, tokens.text)
                        } else {
                            Stroke::new(1.5, color)
                        };
                        painter.line_segment([pos2(*x, rect.top()), pos2(*x, rect.bottom())], line);
                        let galley = painter.layout_no_wrap(
                            marker_label(point),
                            FontId::proportional(11.0),
                            tokens.on_accent,
                        );
                        let size = galley.size() + vec2(6.0, 2.0);
                        if on_top(*index) || *x >= free_from {
                            if !on_top(*index) {
                                free_from = *x + size.x + 2.0;
                            }
                            flags.push((
                                Rect::from_min_size(pos2(*x, rect.top()), size),
                                galley,
                                color,
                                on_top(*index),
                            ));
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
                    for (flag, galley, color, on_top) in flags {
                        let fill = if on_top { tokens.text } else { color };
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
                            Stroke::new(2.0, tokens.text),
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
                    if let Some(at) = response.hover_pos()
                        && (near(at.x).is_some() || view.drag.is_some())
                    {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                    // Where the button went down: a drag starts only once the pointer has
                    // moved a little, by then often off the thin marker.
                    let pressed = ui.input(|input| input.pointer.press_origin()).or(pointer);
                    if response.drag_started()
                        && let Some(at) = pressed
                        && let Some(index) = near(at.x)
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
                        });
                    }
                    if let (Some(drag), Some(at)) = (view.drag.as_mut(), pointer) {
                        drag.micros = micros_of(at.x).clamp(drag.low, drag.high);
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
                    if response.drag_stopped()
                        && let Some(drag) = view.drag.take()
                    {
                        let mut points = state.points.clone();
                        if let Some(point) = points.get_mut(drag.index)
                            && point.media_micros != drag.micros
                        {
                            point.media_micros = drag.micros;
                            // Placed by hand now: a new automatic sync keeps it.
                            point.auto = false;
                            actions.push(Action::Write(MediaState {
                                points,
                                ..state.clone()
                            }));
                        }
                    }
                    // A click chooses the marker there (or none) and gives the strip the
                    // keyboard; a double-click pins or unpins it.
                    if (response.clicked() || response.double_clicked())
                        && let Some(at) = pointer
                    {
                        view.chosen = mark_at(at.x);
                        view.keys = true;
                        view.keys_tab = Some(tab_id);
                        view.last_nudge = None;
                    }
                    if response.double_clicked()
                        && let Some(at) = pointer
                        && let Some(mark) = mark_at(at.x)
                        && let Some(sequence) = sequence.as_deref()
                        && let Some((tick, micros)) =
                            media_marks::where_now(&marks, mark, sequence, lead)
                    {
                        actions.push(Action::Write(MediaState {
                            points: media_marks::toggle(&state.points, &ticks, mark, tick, micros),
                            ..state.clone()
                        }));
                    }
                    // The score follows a click only between two sync points, where they
                    // say which bar plays: elsewhere the bar would be a guess from the
                    // written tempo, and moving the cursor there would change the bar a
                    // right-click pins.
                    if response.clicked()
                        && let Some(at) = pointer
                        && let Some(sequence) = sequence.as_deref()
                    {
                        let micros = micros_of(at.x);
                        let on_spot = spot.is_some_and(|spot| (x_of(spot) - at.x).abs() <= 12.0);
                        // A recording is heard only through the score's playback: there the
                        // click still moves the score.
                        if video && on_spot {
                            // Back on the white line: the keys again, the spot as it is.
                            view.chosen = None;
                        } else if !video || synced_at(&state.points, micros) {
                            let piece = u64::try_from(micros + lead).unwrap_or(0);
                            actions.push(Action::Seek(sequence.tempo.tick_at(piece)));
                        } else {
                            actions.push(Action::Unsynced(micros));
                        }
                    }
                    if response.secondary_clicked()
                        && let Some(at) = pointer
                    {
                        // On the white line of a chosen video spot: exactly its time.
                        let micros = spot
                            .filter(|spot| (x_of(*spot) - at.x).abs() <= 12.0)
                            .unwrap_or_else(|| micros_of(at.x));
                        view.menu = Some((micros, near(at.x)));
                    }
                    let menu = view.menu;
                    response.context_menu(|ui| {
                        let Some((micros, marker)) = menu else {
                            return;
                        };
                        let pin = sequence.as_deref().and_then(|sequence| {
                            closest_pass(sequence, cursor_measure, micros + lead)
                        });
                        if ui
                            .add_enabled(
                                pin.is_some(),
                                egui::Button::new(format!("Pin Bar {} Here", cursor_measure + 1)),
                            )
                            .on_hover_text(
                                "The first beat of the cursor's bar plays at this place \
                                     of the recording",
                            )
                            .clicked()
                            && let (Some((index, tick)), Some(sequence)) =
                                (pin, sequence.as_deref())
                        {
                            let point = MediaPoint {
                                measure: cursor_measure,
                                beat: 0,
                                occurrence: occurrence(sequence, index),
                                media_micros: micros,
                                auto: false,
                            };
                            let mut points = state.points.clone();
                            place_point(&mut points, &ticks, point, tick);
                            actions.push(Action::Write(MediaState {
                                points,
                                ..state.clone()
                            }));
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
                });
                self.recording.view.scrolled = shown.state.clamped_offset().x;
            }
        }

        for action in actions {
            match action {
                Action::Write(state) => self.apply_command(
                    Command::SetSongMedia {
                        state: Some(state.to_json()),
                    },
                    false,
                ),
                Action::WriteOn(state) => self.apply_command(
                    Command::SetSongMedia {
                        state: Some(state.to_json()),
                    },
                    true,
                ),
                Action::Gain(gain) => self.playback.set_media_gain(gain),
                Action::Seek(tick) => {
                    self.recording.view.spot = None;
                    self.seek_from_strip(tick);
                }
                Action::Unsynced(micros) => {
                    if let Some(tab) = self.tabs.get(self.active) {
                        self.recording.view.spot = Some((tab.id, micros));
                    }
                    // The arrows now move the spot, not a marker near the click.
                    self.recording.view.chosen = None;
                    self.show_video_at(micros);
                    self.status = Some(
                        "The video is here now: the Left and Right arrow keys step it frame by \
                         frame (with Shift, a second). Click the bar in the score that plays here, then right-click \
                         the white line: Pin Bar Here."
                            .to_owned(),
                    );
                }
                Action::Relink => self.link_recording(ui.ctx()),
                Action::ToggleVideo => self.video.hidden = !self.video.hidden,
                Action::AutoSync => self.sync_automatically(ui.ctx()),
            }
        }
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
/// song fills most of the recording anyway (unless `chosen`: the times were set by hand).
fn song_span(first: i64, last: i64, whole: (i64, i64), chosen: bool) -> Option<(i64, i64)> {
    let from = first.saturating_sub(SONG_MARGIN_MICROS).max(whole.0);
    let to = last.saturating_add(SONG_MARGIN_MICROS).min(whole.1);
    let all = whole.1.saturating_sub(whole.0) as f64;
    let short = ((to - from) as f64) < all * SONG_SPAN_SHARE;
    let cut = from > whole.0 || to < whole.1;
    (to > from && cut && (short || chosen)).then_some((from, to))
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

/// The played pass of `measure` that plays nearest to `micros` now, and its start tick.
fn closest_pass(sequence: &Sequence, measure: usize, micros: i64) -> Option<(usize, u64)> {
    sequence
        .measures
        .iter()
        .enumerate()
        .filter(|(_, span)| span.measure.get() == measure)
        .min_by_key(|(_, span)| (sequence.tempo.micros_at(span.start) as i64).abs_diff(micros))
        .map(|(index, span)| (index, span.start))
}

/// The times point `index` may be dragged to: between its neighbours in the recording,
/// inside `range`.
pub(super) fn drag_bounds(
    points: &[MediaPoint],
    index: usize,
    range: (i64, i64),
    gap: i64,
) -> (i64, i64) {
    let Some(this) = points.get(index) else {
        return range;
    };
    let others = points
        .iter()
        .enumerate()
        .filter(|(other, _)| *other != index);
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

/// `m:ss.d`, with a minus before the recording's start.
fn clock(micros: i64) -> String {
    let sign = if micros < 0 { "-" } else { "" };
    let tenths = micros.unsigned_abs() / 100_000;
    format!(
        "{sign}{}:{:02}.{}",
        tenths / 600,
        tenths / 10 % 60,
        tenths % 10
    )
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
fn draw_peaks(
    painter: &egui::Painter,
    rect: Rect,
    start: f32,
    visible: Rect,
    recording: &gscore_audio::Recording,
    scale: f32,
) {
    let peaks = recording.peaks();
    let peak_seconds = gscore_audio::PEAK_FRAMES as f32 / recording.sample_rate().max(1) as f32;
    let middle = rect.center().y;
    let half = rect.height() * 0.45;
    let color = Color32::from_rgb(0x9C, 0xA3, 0xAE);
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
    tokens: &style::Tokens,
) {
    let line = Color32::from_white_alpha(40);
    let faint = Color32::from_white_alpha(14);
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
        if x - labelled >= 28.0 {
            painter.text(
                pos2(x + 2.0, rect.bottom() - 1.0),
                Align2::LEFT_BOTTOM,
                (span.measure.get() + 1).to_string(),
                FontId::proportional(9.0),
                tokens.text_weak,
            );
            labelled = x;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use egui_kittest::kittest::Queryable;

    use crate::document::Document;

    /// An app with one 8-bar song linked to a YouTube video, no sync points.
    fn app_with_video(ctx: &egui::Context) -> GuitarScoreApp {
        let mut app = GuitarScoreApp::with_settings(
            ctx,
            None,
            crate::Keymap::default(),
            None,
            crate::Settings::default(),
            None,
        );
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 8).expect("song");
        app.push_tab(Document::new(
            PathBuf::from("video.gp"),
            song,
            gscore_session::FileFormat::Gp,
        ));
        let state = r#"{"source":{"kind":"youtube","video":"aB3_dE5-gH7"}}"#;
        app.document_mut()
            .expect("a document")
            .editor_mut()
            .execute_command(Command::SetSongMedia {
                state: Some(state.to_owned()),
            })
            .expect("media is set");
        app
    }

    /// The linked video's sync points, as (bar, micros).
    fn video_points(app: &GuitarScoreApp) -> Vec<(usize, i64)> {
        let song = app.document().expect("a document").song();
        MediaState::of_song(song)
            .map(|state| {
                state
                    .points
                    .iter()
                    .map(|point| (point.measure, point.media_micros))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn key(harness: &mut egui_kittest::Harness<'static, GuitarScoreApp>, key: egui::Key) {
        for pressed in [true, false] {
            harness.event(egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        harness.run_steps(2);
    }

    fn press_at(
        harness: &mut egui_kittest::Harness<'static, GuitarScoreApp>,
        at: egui::Pos2,
        button: egui::PointerButton,
    ) {
        harness.event(egui::Event::PointerMoved(at));
        harness.step();
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        harness.run_steps(2);
    }

    /// The owner's way to sync a video: click the strip where the video should be, step it
    /// frame by frame, choose the bar in the score, and pin that bar exactly there.
    #[test]
    fn a_video_spot_is_chosen_stepped_played_from_and_pinned() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(1100.0, 720.0))
            .build_eframe(|cc| {
                let mut app = app_with_video(&cc.egui_ctx);
                // The Video window stays closed (no Chromium in a test); the strip knows
                // the video's length as the player would tell it.
                app.video.hidden = true;
                app.set_video_length_for_test(120_000_000);
                app
            });
        harness.run_steps(4);
        let strip = harness
            .state()
            .recording
            .view
            .rect
            .expect("the strip shows");
        // A click on the strip: the video's spot is there; the score's cursor stays.
        let cursor = harness.state().document().unwrap().editor().cursor();
        let at = strip.center();
        press_at(&mut harness, at, egui::PointerButton::Primary);
        let spot = harness.state().recording_spot().expect("a spot is chosen");
        assert!(spot > 0, "{spot}");
        assert_eq!(
            harness.state().document().unwrap().editor().cursor(),
            cursor
        );
        // The arrows step it a frame; Shift a second.
        key(&mut harness, egui::Key::ArrowRight);
        key(&mut harness, egui::Key::ArrowRight);
        assert_eq!(harness.state().recording_spot(), Some(spot + 2 * 33_333));
        key(&mut harness, egui::Key::ArrowLeft);
        let spot = spot + 33_333;
        assert_eq!(harness.state().recording_spot(), Some(spot));
        // Play would start there, to the score's tick (a fraction of a frame).
        let start = harness.state_mut().exact_play_start(true).expect("a start");
        let sequence = harness.state_mut().strip_sequence().expect("a sequence");
        let tick_micros = sequence.tempo.micros_at(start + 1) - sequence.tempo.micros_at(start);
        let played = sequence.tempo.micros_at(start) as i64;
        assert!(
            (played - spot).abs() <= tick_micros as i64,
            "{played} for {spot}"
        );
        // Bar 3 is chosen in the score (its first beat): the spot stays.
        if let Some(tab) = harness.state_mut().tabs.get_mut(0) {
            let mut cursor = tab.document.editor().cursor();
            cursor.measure = MeasureIndex::new(2);
            cursor.beat = BeatIndex::new(0);
            tab.document.editor_mut().set_cursor(cursor);
        }
        harness.run_steps(2);
        assert_eq!(harness.state().recording_spot(), Some(spot));
        // A right-click near the white line pins bar 3 at the spot's exact time.
        press_at(
            &mut harness,
            at + vec2(4.0, 0.0),
            egui::PointerButton::Secondary,
        );
        harness.get_by_label("Pin Bar 3 Here").click();
        harness.run_steps(3);
        assert_eq!(video_points(harness.state()), [(2, spot)]);
    }

    #[test]
    fn play_starts_at_a_videos_chosen_spot_not_at_the_cursor() {
        let mut app = app_with_video(&egui::Context::default());
        assert_eq!(app.exact_play_start(true), None, "no spot: the cursor");
        let tab = app.tabs[app.active].id;
        let spot = 5_250_000;
        app.recording.view.spot = Some((tab, spot));
        let sequence = app.strip_sequence().expect("a sequence");
        let start = app.exact_play_start(true).expect("Play starts at the spot");
        assert_eq!(sequence.tempo.micros_at(start) as i64, spot);
        // A loop or selection, or resuming, keep their own start.
        assert_eq!(app.exact_play_start(false), None);
        // Another tab's spot is not its song's.
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 8).expect("song");
        app.push_tab(Document::new(
            PathBuf::from("other.gp"),
            song,
            gscore_session::FileFormat::Gp,
        ));
        assert_ne!(app.tabs[app.active].id, tab);
        assert_eq!(app.exact_play_start(true), None);
    }

    #[test]
    fn a_song_short_in_its_video_is_shown_alone() {
        let minute = 60_000_000;
        // A four-minute song at 20 minutes into an hour's concert.
        assert_eq!(
            song_span(20 * minute, 24 * minute, (-2_000_000, 60 * minute), false),
            Some((
                20 * minute - SONG_MARGIN_MICROS,
                24 * minute + SONG_MARGIN_MICROS
            ))
        );
        // The song fills its recording: the whole recording, no choice.
        assert_eq!(
            song_span(0, 3 * minute, (-2_000_000, 3 * minute + 5_000_000), false),
            None
        );
        // Times set in the link dialog cut even a long part of the video.
        assert_eq!(
            song_span(minute, 9 * minute, (-2_000_000, 10 * minute), true),
            Some((minute - SONG_MARGIN_MICROS, 9 * minute + SONG_MARGIN_MICROS))
        );
        // The margin stays inside the video.
        assert_eq!(
            song_span(2_000_000, 4 * minute, (-2_000_000, 60 * minute), false),
            Some((-2_000_000, 4 * minute + SONG_MARGIN_MICROS))
        );
    }

    #[test]
    fn the_score_follows_a_click_only_between_sync_points() {
        let point = |measure, seconds: i64| MediaPoint {
            measure,
            beat: 0,
            occurrence: 0,
            media_micros: seconds * 1_000_000,
            auto: false,
        };
        assert!(!synced_at(&[], 10_000_000));
        assert!(!synced_at(&[point(0, 10)], 10_000_000));
        let points = [point(0, 10), point(40, 100)];
        assert!(synced_at(&points, 50_000_000));
        assert!(synced_at(&points, 101_000_000));
        assert!(!synced_at(&points, 5_000_000));
        assert!(!synced_at(&points, 200_000_000));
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

    use super::*;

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
        let second = sequence.measures[3];
        let micros = sequence.tempo.micros_at(second.start) as i64;
        assert_eq!(
            closest_pass(&sequence, 1, micros + 1),
            Some((3, second.start))
        );
        assert_eq!(occurrence(&sequence, 3), 1);
        assert_eq!(closest_pass(&sequence, 9, micros), None);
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
        assert_eq!(clock(83_450_000), "1:23.4");
    }
}
