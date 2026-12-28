//! The track and song grid (the bottom panel): one row per track with its color, instrument
//! and mixer controls, and a measure matrix that fills a square where a track has notes.
//!
//! Clicking a square moves the edit cursor there; dragging selects a range of measures (for
//! copy/paste and looping later); the measure being played is highlighted. Track commands
//! go through `gscore-edit`, so every change can be undone.

use super::media_strip::MasterWave;
use egui::{Align, Color32, Layout, Margin, RichText, vec2};
use gscore_edit::Command;
use gscore_model::TrackIndex;

use super::GuitarScoreApp;
use super::media::{Heard, MediaState, heard_playable};
use super::page_menu::MenuChoice;
use super::shape_editor::Outcome;
use super::style;
use super::written_pitch::WrittenPitch;
use crate::chain_settings::{BlockSetting, DrumPart};
use crate::document::GridData;
use crate::plugins::Owner;
use crate::state::MeasureSelection;

use rows::TrackRow;

mod bar;
pub(super) mod lane;
pub(super) mod lane_point;
pub(super) mod lane_table;
mod matrix;
pub(super) mod mixer;
mod rows;
pub(super) mod strips;

pub(crate) use strips::MixerState;

/// How wide the handle on the column's right edge is.
const COLUMN_HANDLE: f32 = 6.0;
/// Height of one track row.
pub(super) const ROW_HEIGHT: f32 = 24.0;
/// Height of the ruler above the matrix (measure numbers, and the sections below them).
pub(super) const RULER_HEIGHT: f32 = 30.0;
/// Most track rows the panel shows when it opens; more tracks scroll.
pub(crate) const OPEN_ROWS: usize = 8;
/// The panel's margins and the horizontal scroll bar, around the rows.
const PANEL_EXTRA: f32 = 22.0;

/// The panel's height for `rows` rows plus the master row.
pub(crate) fn height_for(rows: usize) -> f32 {
    RULER_HEIGHT + (rows as f32 + 1.0) * ROW_HEIGHT + PANEL_EXTRA
}

/// How many media rows the grid shows: one for the recording and one for a linked video,
/// between the last track and the master.
pub(crate) fn media_row_count(media: Option<&MediaState>) -> usize {
    media.map_or(0, |media| {
        usize::from(media.source.is_some()) + usize::from(media.has_video())
    })
}

/// The rows above the master: the song's tracks and the media rows.
fn row_count(rows: &[TrackRow], media: Option<&MediaState>) -> usize {
    rows.len().saturating_add(media_row_count(media))
}

/// Default height of the mixer view, and the range it may be dragged to.
pub(crate) const MIXER_HEIGHT: f32 = 390.0;
pub(crate) const MIXER_MIN_HEIGHT: f32 = 240.0;
pub(crate) const MIXER_MAX_HEIGHT: f32 = 620.0;

/// The height the panel opens at: up to eight track rows plus every media row, and the
/// master row.
pub(crate) fn opening_height(tracks: usize, media_rows: usize) -> f32 {
    height_for(tracks.min(OPEN_ROWS).saturating_add(media_rows))
}

/// Width of one measure column: the same as a row, so every cell is a square.
pub(super) const MEASURE_WIDTH: f32 = ROW_HEIGHT;
/// Padding inside a matrix square: none, the squares touch.
pub(super) const CELL_PADDING: f32 = 0.0;

/// What the grid asks the app to do after drawing.
#[derive(Debug)]
pub(super) enum GridAction {
    /// Run a track command; `merge` continues the previous undo step (one slider drag).
    Command { command: Command, merge: bool },
    /// Write the song's media state (an audio or video row's level); one undo step per
    /// drag.
    SetMedia { state: String, merge: bool },
    /// Open the new-track popup, inserting before this track.
    NewTrack { at: usize },
    /// Run a command of an automation lane.
    Lane(Command),
    /// Switch between the measure grid and the mixer.
    ToggleMixer,
    /// Open the Sound automation window for the shown track.
    SoundAutomation,
    /// Open an automation lane under its track, or close it when it is open.
    ToggleLane(lane::OpenLane),
    /// Open these lanes too, those of all hidden automation.
    ShowLanes(Vec<lane::OpenLane>),
    /// Close every open lane; the automation stays.
    HideLanes,
    /// Unfold an open lane for editing (the one unfolded before folds), or fold it again.
    UnfoldLane(lane::OpenLane),
    /// Open the window a point of a lane is typed into.
    EnterPoint(Box<lane_point::PointForm>),
    /// Open the table of a lane's points.
    PointTable(lane::OpenLane),
    /// Show or hide the sync strip above the grid (only while a recording is linked).
    ToggleSyncStrip,
    /// Show or hide the video pane (or window, when the grid is hidden).
    ToggleVideo,
    /// Open the Link a video dialogue for the Video row.
    EditVideoLink,
    /// Run a command, then show `track` (a track that was added or moved).
    CommandShowing { command: Command, track: usize },
    /// A slider drag started or ended: the next command starts a new undo step.
    BreakMerge,
    /// An action that completes the undo step before it, even though a press began it: a
    /// double click's reset is one step with the click that starts it. The inner action asks
    /// to merge (its `merge` is true), which the join lets it do.
    JoinPrevious(Box<GridAction>),
    /// What was chosen in the right-click menu of the bars.
    Menu(Vec<MenuChoice>),
    /// Move the cursor to the first beat of a track and measure.
    MoveCursor { track: usize, measure: usize },
    /// A plain click on a bar: drop the selection (and the loop it turned on), put the
    /// cursor on the bar's first beat and, while playing, play on from there.
    Place { track: usize, measure: usize },
    /// Replace the selected measures.
    Select(MeasureSelection),
    /// Drop the selection (a section drag starts: only the dragged section is marked).
    ClearSelection,
    /// Swap the bars of the sections that start at `from` and `at` (dragging a section's
    /// name in the master row onto another section).
    SwapSections { from: usize, to: usize },
    /// Move the `count` bars starting at `from` so they start at `to`, in every track
    /// (dragging the bar selection).
    MoveBars {
        from: usize,
        count: usize,
        to: usize,
    },
    /// Open the rename window for a track.
    Rename { track: usize },
    /// Show the track in the score's current view, or leave it out (the row's eye).
    ToggleShown { track: usize },
    /// Hear the input through this track's chain, or stop (the row's loudspeaker).
    /// Desktop only, as the next three.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    ToggleMonitor { track: usize },
    /// Mute or unmute the input (the Mixer's Input strip): muted, it is closed.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    InputMute(bool),
    /// Gain before the monitored chain, in dB (a setting).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    InputTrim(f32),
    /// The monitor's linear output gain, 0 to 4 (a setting).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    MonitorLevel(f32),
    /// Show a track in the track panel.
    ShowTrack { track: usize },
    /// Set the metronome's click volume (0 to 1).
    SetMetronomeVolume(f32),
    /// Set the measure columns' width factor (the zoom buttons).
    SetGridZoom(f32),
    /// Set the track column's width (dragged at its edge); `done` once the drag ends.
    SetTrackColumn { width: f32, done: bool },
    /// Open the window of the mixer's reverb bus.
    OpenReverbBus,
    /// Set the mixer's reverb bus (an edit of the song, heard at once).
    ReverbBus { bus: crate::settings::ReverbBus },
    /// Open the window of the mixer's compressor bus.
    OpenCompressorBus,
    /// Set the mixer's compressor bus (an edit of the song, heard at once).
    CompressorBus { bus: crate::settings::CompressorBus },
    /// Open the window of the mixer's chorus bus.
    OpenChorusBus,
    /// Set the mixer's chorus bus (an edit of the song, heard at once).
    ChorusBus { bus: crate::settings::ChorusBus },
    /// Open the master's sound chain window.
    OpenMasterChain,
    /// Open `track`'s sound chain window.
    OpenSoundChain { track: usize },
    /// Open the editor of the plugin block at `place` of `track`'s chain.
    OpenPluginEditor {
        track: usize,
        place: usize,
        name: String,
    },
    /// Open the sound chain of `part` of a drum track.
    OpenSoundChainPart { track: usize, part: DrumPart },
    /// A drum part's level, pan, room send, mute or solo, kept with the song.
    DrumPart {
        track: usize,
        part: DrumPart,
        level: u8,
        pan: u8,
        room: u8,
        muted: bool,
        soloed: bool,
        /// A fader drag continues the previous undo step.
        merge: bool,
    },
    /// A track's send into the compressor bus (0-127), kept with the song.
    CompSend { track: usize, value: u8 },
    /// A drum kit's own send into its room (0-127), kept with the song.
    DrumRoomSend { track: usize, value: u8 },
    /// A block dropped on a track's (or part's) mixer strip: into its chain's first free
    /// place.
    PasteBlock {
        track: usize,
        part: Option<DrumPart>,
        block: BlockSetting,
    },
}

/// Said when a slider that follows its track's changes is moved while the song plays.
pub(super) const AUTOMATED_NOTICE: &str =
    "This follows its automation while the song plays: change it in its lane";

/// Whether `command` sets a volume or pan that `automated` (the changes in force) sets now.
pub(super) fn sets_automated(command: &Command, automated: &gscore_play::AutomatedSong) -> bool {
    match command {
        Command::SetMasterVolume { .. } => automated.master.volume.is_some(),
        Command::SetMasterPan { .. } => automated.master.pan.is_some(),
        Command::SetTrackVolume { track, .. } => automated
            .tracks
            .get(track.get())
            .is_some_and(|mix| mix.volume.is_some()),
        Command::SetTrackPan { track, .. } => automated
            .tracks
            .get(track.get())
            .is_some_and(|mix| mix.pan.is_some()),
        _ => false,
    }
}

impl GridAction {
    /// Whether it moves a slider that follows its track's changes now.
    fn moves_automated(&self, automated: &gscore_play::AutomatedSong) -> bool {
        match self {
            GridAction::Command { command, .. } => sets_automated(command, automated),
            GridAction::JoinPrevious(action) => action.moves_automated(automated),
            _ => false,
        }
    }
}

/// The rename window's state.
#[derive(Debug)]
pub(super) struct RenameTrack {
    /// The track being renamed.
    pub track: usize,
    /// The text typed so far.
    pub name: String,
    /// The short name typed so far (written before the track's staves).
    pub short_name: String,
    /// The musician assigned to this part.
    pub performer: String,
    /// How the instrument is written, for a track with pitches.
    pub written: Option<WrittenPitch>,
    /// Whether the text field has been focused yet.
    pub focused: bool,
    /// Where the window sits (remembered while it is open).
    pub pos: Option<egui::Pos2>,
}

impl GuitarScoreApp {
    /// The bottom panel: track headers and the measure matrix.
    pub(super) fn track_grid(&mut self, ui: &mut egui::Ui) {
        // The linked recording, for the master row (none yet in the browser).
        let wave = self.master_wave();
        // The first plugin of each track's chain, for the mixer strips' editor icons. Read
        // before the active tab is borrowed mutably below; only the mixer needs it.
        let plugin_editors: Vec<Option<(usize, String)>> = match self.tabs.get(self.active) {
            Some(tab) if self.view.grid_mixer => (0..tab.document.song().track_count())
                .map(|track| self.track_plugin_editor(track))
                .collect(),
            _ => Vec::new(),
        };
        // The drum tracks' parts and room, as they are mixed.
        let mut drum_mixes: std::collections::BTreeMap<usize, _> = match self.tabs.get(self.active)
        {
            Some(tab) if self.view.grid_mixer => (0..tab.document.song().track_count())
                .filter_map(|track| Some((track, self.track_drum_parts(track)?)))
                .collect(),
            _ => std::collections::BTreeMap::new(),
        };
        let sync_strip_available = self.document().is_some();
        let sync_mode = self.sync_mode_active();
        let silent_video = self.follows_silent_video();
        let video_linked = self.links_video();
        let video_available = self.video.available();
        let video_shown = !self.video.hidden;
        // Read before the document's tab is borrowed mutably.
        let recording_loaded = self.loaded_recording().is_some();
        let (monitored, input_view) = self.input_view();
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let sound = tab.sound();
        let shown = tab.shown_score(false).tracks;
        let several = shown.len() > 1;
        let document = &mut tab.document;
        let grid = document.grid();
        let cursor = document.editor().cursor();
        // The grid follows the cursor to another bar (from the score, the keys, a
        // shift-click), bringing it into sight when it is out of it. The first frame only
        // notes where the cursor is, so opening a song does not scroll.
        let cursor_measure = cursor.measure.get();
        if tab.grid_followed != Some(cursor_measure) {
            if tab.grid_followed.is_some() && tab.grid_reveal.is_none() {
                tab.grid_reveal = Some(cursor_measure);
            }
            tab.grid_followed = Some(cursor_measure);
        }
        let mut rows = rows::track_rows(document, &shown, &sound);
        // While the song plays, the sliders move with the tracks' volume and pan changes.
        let automated = self.playback.automated_mix(document.song());
        for (row, mix) in rows.iter_mut().zip(&automated.tracks) {
            row.follow(*mix);
        }
        let mut lanes = lane::Lanes::read(document.song(), &grid.tempos, &rows, &tab.lanes);
        let media = MediaState::of_song(document.song());
        lanes.tempo_switch(media.as_ref());
        // Grey whenever the sync is on, also while nothing plays along: the switch is what is
        // seen, and the lane's note tells the rest.
        if self.playback.media_linked() {
            lanes.tempo_is_synced(if silent_video {
                lane::Synced::SilentVideo
            } else if self.playback.follows_media() {
                lane::Synced::PlaysAlong
            } else {
                lane::Synced::Waits
            });
        }
        let open_lanes: Vec<lane::OpenLane> = lanes.open.iter().map(|lane| lane.open).collect();
        let hidden_lanes: Vec<lane::OpenLane> = lanes.hidden.iter().map(|lane| lane.open).collect();
        // What is actually heard: a missing recording or an unplayable video falls back to
        // the score, so the grid shows the score sounding rather than greyed as if muted.
        let heard = media.as_ref().map_or(Heard::song(), |media| {
            heard_playable(media, recording_loaded, video_available)
        });
        let song_heard = heard.song;
        lanes.mark_muted(&rows, song_heard);
        let song_silence = if heard.song {
            None
        } else {
            media.as_ref().and_then(MediaState::song_silence)
        };
        let own = document.song().master_mix();
        let master = gscore_model::MasterMix {
            volume: automated.master.volume.unwrap_or(own.volume),
            pan: automated.master.pan.unwrap_or(own.pan),
        };
        let measure_count = document.song().measure_count();
        let playing = if sync_mode {
            None
        } else {
            self.playback.current_measure().map(|m| m.saturating_sub(1))
        };
        let estimates: Vec<f32> = (0..rows.len())
            .map(|index| self.playback.track_level(TrackIndex::new(index)))
            .collect();
        let midi_out: Vec<bool> = (0..rows.len())
            .map(|index| self.playback.track_is_midi_out(index))
            .collect();
        let reverb_bus = sound
            .buses
            .reverb
            .clone()
            .unwrap_or_else(|| self.settings.reverb_bus.clone());
        let compressor_bus = sound
            .buses
            .compressor
            .clone()
            .unwrap_or_else(|| self.settings.compressor_bus.clone());
        let chorus_bus = sound
            .buses
            .chorus
            .clone()
            .unwrap_or_else(|| self.settings.chorus_bus.clone());
        let mut plugin_editors = plugin_editors.into_iter();
        let extras: Vec<strips::StripExtras> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let own = sound.tracks.get(index);
                let extras = strips::StripExtras {
                    comp_send: own.map_or(0, |track| track.comp_send),
                    plugin_editor: plugin_editors.next().flatten(),
                    ..strips::StripExtras::default()
                };
                if !row.drums {
                    return extras;
                }
                let any_soloed = own.is_some_and(|track| {
                    track
                        .drum_parts
                        .iter()
                        .any(|part| part.soloed && part.part().is_some())
                });
                let (parts, room_send) = drum_mixes.remove(&index).unwrap_or_default();
                let parts = parts
                    .into_iter()
                    .map(|mix| strips::PartRow {
                        part: mix.part,
                        level: mix.level,
                        pan: mix.pan,
                        room: mix.room,
                        muted: mix.muted,
                        soloed: mix.soloed,
                        any_soloed,
                    })
                    .collect();
                strips::StripExtras {
                    room_send: Some(room_send),
                    parts,
                    ..extras
                }
            })
            .collect();
        let meters = self.playback.meters();
        // A bus's meter without measured levels: the loudest send into it, through its own
        // (square-law) level.
        let estimate_bus = |sends: &dyn Fn(usize) -> u8, level: u8, muted: bool| {
            if muted {
                return 0.0;
            }
            let loudest = (0..rows.len())
                .filter(|index| !midi_out.get(*index).copied().unwrap_or(false))
                .map(|index| {
                    f32::from(sends(index).min(127)) / 127.0
                        * estimates.get(index).copied().unwrap_or(0.0)
                })
                .fold(0.0_f32, f32::max);
            let level = f32::from(level.min(127)) / 127.0;
            loudest * level * level
        };
        let bus_level = estimate_bus(
            &|index| rows.get(index).map_or(0, |row| row.reverb),
            reverb_bus.level,
            reverb_bus.muted,
        );
        let compressor_level = estimate_bus(
            &|index| extras.get(index).map_or(0, |track| track.comp_send),
            compressor_bus.level,
            compressor_bus.muted,
        );
        let chorus_level = estimate_bus(
            &|index| rows.get(index).map_or(0, |row| row.chorus),
            chorus_bus.level,
            chorus_bus.muted,
        );
        // What the meters show: measured by the built-in synthesizer, or estimated from the
        // notes (MIDI output, the browser).
        let readings = match &meters {
            Some(meters) => strips::Readings {
                tracks: rows
                    .iter()
                    .enumerate()
                    .map(|(index, row)| {
                        // A hardware synthesizer's audio never reaches the mixer: its strip
                        // shows the notes it plays instead of a measured level.
                        if midi_out.get(index).copied().unwrap_or(false) {
                            strips::Reading::estimated(
                                estimates.get(index).copied().unwrap_or(0.0),
                                row.pan,
                            )
                        } else {
                            strips::Reading::measured(meters.track(index))
                        }
                    })
                    .collect(),
                parts: rows
                    .iter()
                    .enumerate()
                    .map(|(index, row)| {
                        if !row.drums {
                            return Vec::new();
                        }
                        DrumPart::ALL
                            .into_iter()
                            .map(|part| strips::Reading::measured(meters.part(index, part.index())))
                            .collect()
                    })
                    .collect(),
                bus: strips::Reading::measured(meters.reverb()),
                compressor: strips::Reading::measured(meters.compressor()),
                chorus: strips::Reading::measured(meters.chorus()),
                master: strips::Reading::measured(meters.master()),
            },
            None => strips::Readings {
                tracks: rows
                    .iter()
                    .zip(&estimates)
                    .map(|(row, &level)| strips::Reading::estimated(level, row.pan))
                    .collect(),
                // Without meters the parts have nothing measured to show.
                parts: extras
                    .iter()
                    .map(|track| vec![strips::Reading::estimated(0.0, 64); track.parts.len()])
                    .collect(),
                bus: strips::Reading::estimated(bus_level, 64),
                compressor: strips::Reading::estimated(compressor_level, 64),
                chorus: strips::Reading::estimated(chorus_level, 64),
                master: strips::Reading::estimated(
                    estimates
                        .iter()
                        .enumerate()
                        .filter(|(index, _)| !midi_out.get(*index).copied().unwrap_or(false))
                        .map(|(_, &level)| level)
                        .fold(0.0_f32, f32::max),
                    master.pan,
                ),
            },
        };
        // The song grid's activity bars follow the meters.
        let levels: Vec<f32> = readings.tracks.iter().map(strips::Reading::bar).collect();
        if meters.as_ref().is_some_and(|meters| meters.moving()) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
        let mut actions = Vec::new();
        draw(
            ui,
            &self.keymap,
            wave.as_ref(),
            media.as_ref(),
            &rows,
            &lanes,
            master,
            &grid,
            matrix::BarMenu {
                document: &tab.document,
                keymap: &self.keymap,
                several,
            },
            strips::Buses {
                reverb: reverb_bus,
                compressor: compressor_bus,
                chorus: chorus_bus,
            },
            &readings,
            GridView {
                measure_count,
                cursor_measure: cursor.measure.get(),
                cursor_track: cursor.track.get(),
                playing,
                cursor_color: crate::canvas::color(
                    self.view
                        .theme
                        .palette(self.applied_theme.is_some_and(|(_, dark)| dark))
                        .cursor,
                ),
                // The grid shows the score's selection too (the bars a beat selection
                // spans), in that track.
                selection: tab.loop_measures(),
                show_selection: self.playback.state() != gscore_play::PlayState::Playing,
                selection_color: crate::canvas::color(
                    self.view
                        .theme
                        .palette(self.applied_theme.is_some_and(|(_, dark)| dark))
                        .selection,
                ),
                shown_track: tab.track,
                master_row: row_count(&rows, media.as_ref()),
                lanes: &open_lanes,
                hidden_lanes: &hidden_lanes,
                unfolded: tab.unfolded,
                mixer: self.view.grid_mixer,
                media_heard: heard,
                sync_strip: self.view.show_sync_strip,
                sync_strip_available,
                video_linked,
                video_available,
                video_shown,
                song_heard,
                song_silence,
                zoom: self.view.grid_zoom,
                metronome: (
                    self.playback.metronome_volume(),
                    self.playback.metronome_level(),
                ),
                track_column: self.view.grid_track_column(),
                stripes: self.settings.grid_stripes,
                reveal: tab.grid_reveal.take(),
                monitor_available: input_view.is_some(),
                monitored,
                input: input_view,
            },
            &levels,
            &extras,
            &mut tab.mixer,
            &mut actions,
        );
        let ctx = ui.ctx().clone();
        for action in actions {
            if let GridAction::OpenPluginEditor { track, place, name } = action {
                let where_ = self.track_name(track);
                self.open_plugin_editor(Owner::track(track, place), &name, &where_, &ctx);
            } else if let GridAction::Menu(choices) = action {
                self.run_menu_choices(choices, &ctx);
            } else if action.moves_automated(&automated) {
                self.status = Some(AUTOMATED_NOTICE.to_owned());
            } else {
                self.apply_grid_action(action);
            }
        }
    }

    /// The monitored track and the Mixer's Input strip (desktop; none in the browser).
    #[cfg(not(target_arch = "wasm32"))]
    fn input_view(&self) -> (Option<usize>, Option<strips::InputView>) {
        use super::live_input::InputState;
        let input = &self.settings.audio_input;
        let live = &self.live_input;
        let monitored = self
            .tabs
            .get(self.active)
            .and_then(|tab| live.monitored(tab.id));
        let state = live.state(input);
        let rate = live.latest().map_or(48_000, |meter| meter.rate).max(1);
        let latency = live.latency().map(|latency| strips::LatencyView {
            total_ms: latency.total().as_secs_f32() * 1000.0,
            input_ms: latency.input.as_secs_f32() * 1000.0,
            plugins_ms: latency.chain_frames as f32 * 1000.0 / rate as f32,
        });
        (
            monitored,
            Some(strips::InputView {
                configured: input.device.is_some(),
                muted: live.muted,
                peak: if live.listening() {
                    live.latest().map_or(0.0, |meter| meter.peak)
                } else {
                    0.0
                },
                trim_db: input.trim_db,
                level: input.monitor_level,
                latency,
                waiting: matches!(state, InputState::Lost | InputState::Failed),
            }),
        )
    }

    #[cfg(target_arch = "wasm32")]
    fn input_view(&self) -> (Option<usize>, Option<strips::InputView>) {
        (None, None)
    }

    /// Shows the mixer in the bottom panel instead of the measure grid, and back (the
    /// View menu, F3 and the grid's own button). The choice is remembered. In the practice
    /// view it shows or hides the practice view's mixer instead.
    pub(super) fn toggle_mixer(&mut self) {
        if self.practice.shown {
            self.practice.mixer = !self.practice.mixer;
            return;
        }
        self.view.grid_mixer = !self.view.grid_mixer;
        self.save_settings();
    }

    /// Whether the bottom panel shows the mixer. The sync strip and the docked video give
    /// it the room while it does, and come back as they were with the grid.
    pub(super) fn mixer_on_screen(&self) -> bool {
        self.view.grid_mixer && self.view.show_track_grid && !self.practice.shown
    }

    /// Runs one action from the grid (or the score's right-click menu).
    pub(super) fn apply_grid_action(&mut self, action: GridAction) {
        match action {
            GridAction::Command { command, merge } => self.apply_command(command, merge),
            GridAction::Lane(command) => self.apply_command(command, false),
            GridAction::SetMedia { state, merge } => {
                self.apply_command(Command::SetSongMedia { state: Some(state) }, merge)
            }
            GridAction::CommandShowing { command, track } => {
                let revision = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.editor().revision());
                self.apply_command(command, false);
                if self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.editor().revision())
                    != revision
                    && let Some(tab) = self.tabs.get_mut(self.active)
                {
                    tab.track = track;
                }
            }
            GridAction::NewTrack { at } => self.begin_new_track(at),
            GridAction::ToggleMixer => self.toggle_mixer(),
            GridAction::SoundAutomation => {
                let shown = self.shown_track();
                self.open_sound_automation(shown);
            }
            GridAction::UnfoldLane(lane) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.unfolded = (tab.unfolded != Some(lane)).then_some(lane);
                }
            }
            GridAction::EnterPoint(form) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.lane_point = Some(*form);
                }
            }
            GridAction::PointTable(lane) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.point_table = Some(lane_table::PointTable::new(lane));
                }
            }
            GridAction::ToggleLane(lane) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    if tab.lanes.contains(&lane) {
                        tab.lanes.retain(|open| *open != lane);
                        tab.unfolded = tab.unfolded.filter(|open| *open != lane);
                    } else {
                        tab.lanes.push(lane);
                        tab.lanes.sort();
                    }
                }
            }
            GridAction::ShowLanes(hidden) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.lanes.extend(hidden);
                    tab.lanes.sort();
                }
            }
            GridAction::HideLanes => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.lanes.clear();
                    tab.unfolded = None;
                }
            }
            GridAction::ToggleSyncStrip => {
                self.view.show_sync_strip = !self.view.show_sync_strip;
                // The strip's state is remembered across restarts, like the mixer's.
                self.save_settings();
            }
            GridAction::ToggleVideo => self.video.hidden = !self.video.hidden,
            GridAction::EditVideoLink => self.ask_for_video(),
            GridAction::BreakMerge => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.document.editor_mut().break_merge();
                }
            }
            GridAction::JoinPrevious(action) => {
                let target = self.join_target;
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    let editor = tab.document.editor_mut();
                    // Join the entry the click before this press began, but only while
                    // nothing was added since (a press that moved the value starts its own).
                    if target.is_some() && editor.last_undo_id() == target {
                        editor.join_previous();
                    } else {
                        editor.break_merge();
                    }
                }
                // The sound changes a strip's fader makes count as continuing too (they
                // otherwise need the pointer down), for this action only.
                self.join_next = true;
                self.apply_grid_action(*action);
                self.join_next = false;
            }
            GridAction::MoveCursor { track, measure } => {
                self.move_cursor_to(track, measure);
                self.grid_takes_keys();
            }
            GridAction::Place { track, measure } => {
                self.place_cursor_at(track, measure);
                self.grid_takes_keys();
            }
            GridAction::Select(selection) => {
                self.grid_takes_keys();
                self.select_measures(selection);
            }
            GridAction::SwapSections { from, to } => self.swap_sections(from, to),
            GridAction::MoveBars { from, count, to } => self.move_bars(from, count, to),
            GridAction::ClearSelection => {
                let Some(tab) = self.tabs.get_mut(self.active) else {
                    return;
                };
                if tab.has_loop_selection() {
                    self.playback.set_loop_selection(false);
                }
                tab.selection = None;
                tab.had_loop_selection = false;
                tab.document.editor_mut().set_selection(None);
            }
            GridAction::ToggleShown { track } => self.toggle_track_shown(track),
            #[cfg(not(target_arch = "wasm32"))]
            GridAction::ToggleMonitor { track } => self.toggle_monitor(track),
            #[cfg(not(target_arch = "wasm32"))]
            GridAction::InputMute(muted) => self.live_input.muted = muted,
            #[cfg(not(target_arch = "wasm32"))]
            // Saved once the drag settles (the settings store waits for that).
            #[cfg(not(target_arch = "wasm32"))]
            GridAction::InputTrim(db) => {
                self.settings.audio_input.trim_db = db.clamp(-24.0, 24.0);
                self.save_settings();
            }
            #[cfg(not(target_arch = "wasm32"))]
            GridAction::MonitorLevel(level) => {
                self.settings.audio_input.monitor_level = level.clamp(0.0, 4.0);
                self.save_settings();
            }
            // The browser has no audio input.
            #[cfg(target_arch = "wasm32")]
            GridAction::ToggleMonitor { .. }
            | GridAction::InputMute(_)
            | GridAction::InputTrim(_)
            | GridAction::MonitorLevel(_) => {}
            GridAction::Rename { track } => self.open_track_properties(track),
            GridAction::ShowTrack { track } => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.track = track;
                }
                self.view.show_track_panel = true;
            }
            GridAction::SetMetronomeVolume(volume) => self.set_metronome_volume(volume),
            GridAction::SetTrackColumn { width, done } => {
                self.view.set_grid_track_column(width);
                if done {
                    self.save_settings();
                }
            }
            GridAction::SetGridZoom(zoom) => {
                self.view.set_grid_zoom(zoom);
                self.save_settings();
            }
            GridAction::OpenReverbBus => self.open_reverb_bus_window(),
            GridAction::ReverbBus { bus } => self.set_song_reverb_bus(bus),
            GridAction::OpenCompressorBus => self.open_compressor_bus_window(),
            GridAction::CompSend { track, value } => self.set_comp_send(track, value),
            GridAction::DrumRoomSend { track, value } => {
                self.set_track_drum_room_send(track, value)
            }
            GridAction::CompressorBus { bus } => self.set_song_compressor_bus(bus),
            GridAction::OpenChorusBus => self.open_chorus_bus_window(),
            GridAction::ChorusBus { bus } => self.set_song_chorus_bus(bus),
            GridAction::OpenMasterChain => self.open_master_chain_window(),
            GridAction::OpenSoundChain { track } => self.open_sound_chain(track),
            // Opening a window needs the context; `show_grid` handles it there.
            GridAction::OpenPluginEditor { .. } | GridAction::Menu(_) => {}
            GridAction::OpenSoundChainPart { track, part } => {
                self.open_sound_chain_part(track, part);
            }
            GridAction::PasteBlock { track, part, block } => match part {
                Some(part) => self.paste_block_into_part(track, part, block),
                None => self.paste_block_into_track(track, block),
            },
            GridAction::DrumPart {
                track,
                part,
                level,
                pan,
                room,
                muted,
                soloed,
                merge,
            } => {
                let mut own = self.track_drum_part(track, part);
                own.level = level.min(127);
                own.pan = pan.min(127);
                own.room = room.min(127);
                own.muted = muted;
                own.soloed = soloed;
                self.set_track_drum_part(track, part, Some(own), merge);
            }
        }
    }

    /// Moves the cursor to the first beat of `track`, `measure`. While playing, choosing a
    /// track (or the measure that is already playing) keeps playback going where it is; only
    /// a different measure seeks.
    pub(super) fn move_cursor_to(&mut self, track: usize, measure: usize) {
        let sync_mode = self.sync_mode_active();
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let document = &mut tab.document;
        let playing_measure =
            if !sync_mode && self.playback.state() == gscore_play::PlayState::Playing {
                self.playback
                    .current_measure()
                    .map(|measure| measure.saturating_sub(1))
            } else {
                None
            };
        let same_measure = playing_measure == Some(measure);
        let mut cursor = document.editor().cursor();
        cursor.track = TrackIndex::new(track);
        cursor.measure = gscore_model::MeasureIndex::new(measure);
        if !same_measure {
            cursor.voice = gscore_model::VoiceIndex::new(0);
            cursor.beat = gscore_model::BeatIndex::new(0);
        }
        document.editor_mut().set_cursor(cursor);
        tab.track = track;
        if !same_measure {
            self.jump_playback_to(track, measure);
        }
    }

    /// The grid was clicked: Shift with the arrows selects bars there from now on.
    fn grid_takes_keys(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.grid_keys = true;
            // The pointer chose the rows: the keys start from the selection as it is.
            tab.grid_rows = None;
        }
    }

    /// After a click in the grid, Shift+Left/Right extends the grid's bar selection by a
    /// bar and Shift+Home/End to the song's first or last bar (from the cursor's bar, in
    /// its track, when nothing is selected), as a drag in the grid would. Shift+Up or
    /// Shift+Down takes in every track, as a drag leaving the row does; the other one then
    /// goes back to the track the selection started in. Pressing the same one again does
    /// nothing more. Returns whether the grid took `action`.
    pub(super) fn grid_select_key(&mut self, action: gscore_edit::ActionId) -> bool {
        use gscore_edit::ActionId;
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        if !tab.grid_keys
            || !matches!(
                action,
                ActionId::SelectLeft
                    | ActionId::SelectRight
                    | ActionId::SelectHome
                    | ActionId::SelectEnd
                    | ActionId::SelectLineUp
                    | ActionId::SelectLineDown
            )
        {
            return false;
        }
        let Some(last) = tab.document.song().measure_count().checked_sub(1) else {
            return true;
        };
        let cursor = tab.document.editor().cursor();
        let current = tab
            .selection
            .unwrap_or_else(|| MeasureSelection::on(cursor.track.get(), cursor.measure.get()));
        // A selection of every track has nothing to take in: the key narrows it to the
        // cursor's track (the other direction then takes in every track again). Without
        // this, a section's selection (every track) would not answer the keys at all.
        if matches!(action, ActionId::SelectLineUp | ActionId::SelectLineDown)
            && current.track.is_none()
        {
            let narrowed = MeasureSelection {
                track: Some(cursor.track.get()),
                ..current
            };
            self.apply_grid_action(GridAction::Select(narrowed));
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.grid_rows = Some((cursor.track.get(), 0));
            }
            return true;
        }
        // The track the selection started in and which way the keys left it: -1 up, 1
        // down, 0 still on it (from a pointer's selection of every track: its cursor's
        // track, as if on it).
        let (track, rows) = tab
            .grid_rows
            .unwrap_or((current.track.unwrap_or(cursor.track.get()), 0));
        let rows = match action {
            ActionId::SelectLineUp => (rows - 1).max(-1),
            ActionId::SelectLineDown => (rows + 1).min(1),
            _ => rows,
        };
        let selection = match action {
            ActionId::SelectLeft => current.to(current.focus.saturating_sub(1)),
            ActionId::SelectRight => current.to(current.focus.saturating_add(1).min(last)),
            ActionId::SelectHome => current.to(0),
            ActionId::SelectEnd => current.to(last),
            _ => MeasureSelection {
                track: (rows == 0).then_some(track),
                ..current
            },
        };
        self.apply_grid_action(GridAction::Select(selection));
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.grid_rows = Some((track, rows));
        }
        true
    }

    /// A plain click on a bar: no selection, no loop from it, the cursor on the bar's first
    /// beat, and playback (while playing) going on from there.
    pub(super) fn place_cursor_at(&mut self, track: usize, measure: usize) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.has_loop_selection() {
            // Loop came on with that selection; without it, playback goes on normally.
            self.playback.set_loop_selection(false);
        }
        tab.selection = None;
        tab.had_loop_selection = false;
        let document = &mut tab.document;
        document.editor_mut().set_selection(None);
        let cursor = gscore_edit::Cursor {
            track: TrackIndex::new(track),
            measure: gscore_model::MeasureIndex::new(measure),
            voice: gscore_model::VoiceIndex::new(0),
            beat: gscore_model::BeatIndex::new(0),
            ..document.editor().cursor()
        };
        document.editor_mut().set_cursor(cursor);
        tab.track = track;
        tab.turn_to_cursor = true;
        self.jump_playback_to(track, measure);
    }

    /// While playing, continues playback at the first beat of `track`, `measure` (after a
    /// new count-in when it is on).
    /// Selects the measures of `selection` (the grid and the page share it) and, while
    /// playing, moves playback to its first measure unless that one is already playing.
    pub(super) fn select_measures(&mut self, selection: MeasureSelection) {
        let sync_mode = self.sync_mode_active();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.selection = Some(selection);
            tab.document
                .editor_mut()
                .set_selection(Some(gscore_edit::Selection::Measures {
                    anchor: gscore_model::MeasureIndex::new(selection.start()),
                    focus: gscore_model::MeasureIndex::new(selection.end()),
                    track: selection.track.map(TrackIndex::new),
                }));
            if let Some(track) = selection.track {
                tab.track = track;
            }
        }
        // While playing, playback goes to the selection's first measure, unless
        // that measure is already playing (the selection just follows it).
        let playing_measure =
            if !sync_mode && self.playback.state() == gscore_play::PlayState::Playing {
                self.playback
                    .current_measure()
                    .map(|measure| measure.saturating_sub(1))
            } else {
                None
            };
        if playing_measure != Some(selection.start()) {
            let track = self.tabs.get(self.active).map_or(0, |tab| tab.track);
            self.jump_playback_to(track, selection.start());
        }
    }

    fn jump_playback_to(&mut self, track: usize, measure: usize) {
        // In the alternative sync mode a click in the grid moves only the score cursor.
        if self.sync_mode_active() {
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let document = &tab.document;
        let at = gscore_model::BeatPosition {
            staff: gscore_model::StaffIndex::new(0),
            track: TrackIndex::new(track),
            measure: gscore_model::MeasureIndex::new(measure),
            voice: gscore_model::VoiceIndex::new(0),
            beat: gscore_model::BeatIndex::new(0),
        };
        if let Err(error) = self.playback.jump_to(document.song(), at) {
            self.notice = Some(error);
        }
        self.move_play_origin_to_cursor();
    }

    /// Opens the window with the names, performer and written pitch of `track`.
    pub(super) fn open_track_properties(&mut self, track: usize) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(view) = tab.document.song().track(TrackIndex::new(track)) else {
            return;
        };
        tab.renaming = Some(RenameTrack {
            track,
            name: view.name().to_owned(),
            short_name: view.short_name().to_owned(),
            performer: tab.sound().performer(track).to_owned(),
            written: WrittenPitch::of(&view),
            focused: false,
            pos: None,
        });
    }

    /// The rename window, in the same layout as the other dialogs: a title bar, a hint, the
    /// name field (focused at once) and Cancel/Rename.
    pub(super) fn show_rename_window(&mut self, ctx: &egui::Context) {
        let Some(mut rename) = self
            .tabs
            .get_mut(self.active)
            .and_then(|tab| tab.renaming.take())
        else {
            return;
        };
        let title = "Track properties";
        let width = 420.0;
        let size = vec2(width + 32.0, 440.0);
        let pos = *rename
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        let mut outcome = Outcome::Open;
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut rename.pos) {
                    outcome = Outcome::Cancel;
                }
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.label(
                            RichText::new(
                                "The name shown in the track panel, the song grid and the score.",
                            )
                            .weak(),
                        );
                        ui.add_space(6.0);
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut rename.name)
                                .hint_text("Track name")
                                .desired_width(width),
                        );
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            node.set_label("Track name");
                        });
                        if !rename.focused {
                            response.request_focus();
                            rename.focused = true;
                        }
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(
                                "The short name, written before the track's staves when \
                                 several tracks are shown (empty: the name).",
                            )
                            .weak(),
                        );
                        ui.add_space(6.0);
                        let short = ui.add(
                            egui::TextEdit::singleline(&mut rename.short_name)
                                .hint_text("Short name, such as el.guit.")
                                .char_limit(gscore_model::MAX_SHORT_NAME_CHARS)
                                .desired_width(width),
                        );
                        ui.ctx().accesskit_node_builder(short.id, |node| {
                            node.set_label("Short name");
                        });
                        ui.add_space(6.0);
                        ui.label("Played by (optional)");
                        let player = ui.add(
                            egui::TextEdit::singleline(&mut rename.performer)
                                .hint_text("Optional performer name")
                                .char_limit(
                                    gscore_sound_state::state::TrackSound::MAX_PERFORMER_CHARS,
                                )
                                .desired_width(width),
                        );
                        ui.ctx()
                            .accesskit_node_builder(player.id, |node| node.set_label("Played by"));
                        if let Some(written) = &mut rename.written {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(
                                    "The notes on the staff, for an instrument that reads in \
                                     another key. Tablature and sound do not change.",
                                )
                                .weak(),
                            );
                            ui.add_space(6.0);
                            written.line(ui);
                        }
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 30.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                let button =
                                    |text: &str| egui::Button::new(text).min_size(vec2(84.0, 28.0));
                                if ui.add(button("Cancel")).clicked() {
                                    outcome = Outcome::Cancel;
                                }
                                let tokens = style::tokens(ui);
                                let ok =
                                    egui::Button::new(RichText::new("OK").color(tokens.on_accent))
                                        .fill(tokens.accent)
                                        .min_size(vec2(84.0, 28.0));
                                if ui.add_enabled(!rename.name.trim().is_empty(), ok).clicked() {
                                    outcome = Outcome::Apply;
                                }
                            },
                        );
                        if outcome == Outcome::Open {
                            ui.input(|input| {
                                if input.key_pressed(egui::Key::Escape) {
                                    outcome = Outcome::Cancel;
                                } else if input.key_pressed(egui::Key::Enter)
                                    && !rename.name.trim().is_empty()
                                {
                                    outcome = Outcome::Apply;
                                }
                            });
                        }
                    });
            });
        match outcome {
            Outcome::Apply => {
                let track = TrackIndex::new(rename.track);
                let (name, short_name) = (rename.name.trim(), rename.short_name.trim());
                let (old_name, old_short) = self
                    .tabs
                    .get(self.active)
                    .and_then(|tab| tab.document.song().track(track))
                    .map_or_else(Default::default, |view| {
                        (view.name().to_owned(), view.short_name().to_owned())
                    });
                // What changed, as one undo step.
                let mut commands = Vec::new();
                if name != old_name {
                    commands.push(Command::RenameTrack {
                        track,
                        name: name.to_owned(),
                    });
                }
                if short_name != old_short {
                    commands.push(Command::SetTrackShortName {
                        track,
                        short_name: short_name.to_owned(),
                    });
                }
                if let Some(tab) = self.tabs.get(self.active) {
                    let mut state = tab.track_sounds(rename.track);
                    if rename.performer.trim() != state.performer {
                        state.performer = rename.performer.trim().to_owned();
                        commands.push(Command::SetTrackSound {
                            track,
                            state: state.json(),
                        });
                    }
                }
                let view = self
                    .tabs
                    .get(self.active)
                    .and_then(|tab| tab.document.song().track(track));
                if let Some(written) = rename.written
                    && view.is_some_and(|view| WrittenPitch::of(&view) != Some(written))
                {
                    commands.push(written.command(track));
                }
                self.apply_commands(commands);
            }
            Outcome::Cancel => {}
            Outcome::Open | Outcome::Remove | Outcome::Listen => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.renaming = Some(rename);
                }
            }
        }
    }
}

/// What the grid needs to know about the app while drawing.
#[derive(Clone, Copy)]
pub(super) struct GridView<'a> {
    measure_count: usize,
    cursor_measure: usize,
    cursor_track: usize,
    playing: Option<usize>,
    /// The score's playing cursor color, for the playing measure.
    cursor_color: Color32,
    selection: Option<MeasureSelection>,
    /// Whether the selection is drawn (and its bars can be dragged): not while playing,
    /// as in the score. It stays selected (a loop plays it).
    show_selection: bool,
    /// The score's selection color, so a selection looks the same in both views.
    selection_color: Color32,
    shown_track: usize,
    /// The master's row: below the tracks and the media.
    master_row: usize,
    /// The open automation lanes, by track, the volume first; the master's last.
    lanes: &'a [lane::OpenLane],
    /// The automation that has no open lane.
    hidden_lanes: &'a [lane::OpenLane],
    /// The one of them unfolded for editing.
    unfolded: Option<lane::OpenLane>,
    mixer: bool,
    /// Whether the sync strip above the grid is shown, and whether a recording can show it.
    sync_strip: bool,
    sync_strip_available: bool,
    /// Whether a YouTube video is linked, whether this build can play it, and whether its
    /// pane is shown (the grid header's eye).
    video_linked: bool,
    video_available: bool,
    video_shown: bool,
    /// Whether the score's own tracks are heard; a soloed media row (or the score's own
    /// mute) leaves them silent, and they look muted.
    song_heard: bool,
    /// Why the score's tracks are silent, for the hover text of a greyed track.
    song_silence: Option<&'static str>,
    /// What is actually heard of the media: a missing recording or an unplayable video
    /// falls back to the score, and its row then looks idle.
    media_heard: Heard,
    /// The width of one measure column, relative to a square cell (0.2 to 3).
    zoom: f32,
    /// The metronome's volume and how loud it sounds right now (both 0 to 1).
    metronome: (f32, f32),
    /// The track column's width.
    track_column: f32,
    /// Whether every other row has a lighter background (a setting).
    stripes: bool,
    /// A bar to scroll into sight this frame, if it is out of it.
    reveal: Option<usize>,
    /// The rows offer the input monitor's loudspeaker (desktop).
    monitor_available: bool,
    /// The track the input is monitored through.
    monitored: Option<usize>,
    /// The Mixer's Input strip (desktop).
    input: Option<strips::InputView>,
}

impl GridView<'_> {
    /// The row `lane` is below.
    fn lane_row(&self, lane: lane::OpenLane) -> usize {
        lane.track().unwrap_or(self.master_row)
    }

    /// How high all rows are, with the master's and every lane.
    fn height(&self) -> f32 {
        self.row_offset(self.master_row.saturating_add(1))
    }

    /// How high `lane` is.
    fn lane_height(&self, lane: lane::OpenLane) -> f32 {
        lane.rows(self.unfolded) as f32 * ROW_HEIGHT
    }

    /// Where `row` starts, from the first row's top: the rows below an open automation lane
    /// make room for it.
    fn row_offset(&self, row: usize) -> f32 {
        let above = self.lanes.iter().filter(|lane| self.lane_row(**lane) < row);
        row as f32 * ROW_HEIGHT + above.map(|lane| self.lane_height(*lane)).sum::<f32>()
    }

    /// Where `lane` starts, from the first row's top: below its track's row, and the track's
    /// lanes before it.
    fn lane_offset(&self, lane: lane::OpenLane) -> f32 {
        let same = self.lanes.iter().filter(|open| open.owner == lane.owner);
        let before = same.take_while(|open| **open != lane);
        let before = before.map(|lane| self.lane_height(*lane)).sum::<f32>();
        self.row_offset(self.lane_row(lane)) + ROW_HEIGHT + before
    }

    /// The row `y` below the first row's top; `None` in an open lane.
    fn row_at(&self, y: f32) -> Option<usize> {
        let mut lanes = 0.0;
        for lane in self.lanes {
            let top = self.lane_offset(*lane);
            let height = self.lane_height(*lane);
            if (top..top + height).contains(&y) {
                return None;
            }
            if y >= top {
                lanes += height;
            }
        }
        (y >= 0.0).then(|| ((y - lanes) / ROW_HEIGHT) as usize)
    }

    /// The selection as drawn: none while playing.
    fn shown_selection(&self) -> Option<MeasureSelection> {
        self.selection.filter(|_| self.show_selection)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    ui: &mut egui::Ui,
    keymap: &gscore_edit::Keymap,
    wave: Option<&MasterWave>,
    media: Option<&MediaState>,
    rows: &[TrackRow],
    lanes: &lane::Lanes,
    master: gscore_model::MasterMix,
    grid: &GridData,
    menu: matrix::BarMenu,
    buses: strips::Buses,
    readings: &strips::Readings,
    view: GridView,
    levels: &[f32],
    extras: &[strips::StripExtras],
    mixer_state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) {
    if view.mixer {
        bar::header(ui, rows, view, keymap, actions);
        strips::strips(
            ui,
            media,
            rows,
            master,
            buses,
            readings,
            extras,
            view,
            mixer_state,
            actions,
        );
        return;
    }
    // The top line - the track actions and the mixer switch, beside the measure ruler -
    // stays put; only the tracks below scroll, however many there are.
    ui.spacing_mut().item_spacing.y = 0.0;
    let scroll_id = ui.make_persistent_id("song_grid_scroll");
    // The matrix's scroll offset and the width it shows (without its vertical bar), as
    // last drawn: the ruler follows both.
    let last = ui
        .ctx()
        .data(|data| data.get_temp::<(egui::Vec2, f32)>(scroll_id));
    let offset = last.map(|(offset, _)| offset).unwrap_or_default();
    ui.horizontal_top(|ui| {
        rows::header(ui, rows, view, keymap, actions);
        let width = last.map(|(_, width)| width);
        matrix::ruler(ui, grid, view, offset.x, width, actions);
    });
    let scrolled = ui.horizontal_top(|ui| {
        body(
            ui,
            keymap,
            wave,
            media,
            rows,
            lanes,
            master,
            grid,
            menu,
            view,
            levels,
            offset,
            mixer_state,
            actions,
        )
    });
    if Some(scrolled.inner) != last {
        // The ruler and the track column follow the matrix on the next frame.
        ui.ctx()
            .data_mut(|data| data.insert_temp(scroll_id, scrolled.inner));
        ui.ctx().request_repaint();
    }
    column_handle(ui, view, actions);
}

/// The track rows beside the measure matrix, scrolled together; returns the scroll offset
/// and the width of the measures shown.
///
/// The matrix scrolls both ways in one area, so both its scroll bars stay at the panel's
/// edges, in sight with any number of tracks, and they are always drawn (solid, not egui's
/// floating bars that appear only under the pointer). The track column has no bar of its
/// own: it follows the matrix up and down, and a wheel over it scrolls both.
#[allow(clippy::too_many_arguments)]
fn body(
    ui: &mut egui::Ui,
    keymap: &gscore_edit::Keymap,
    wave: Option<&MasterWave>,
    media: Option<&MediaState>,
    rows: &[TrackRow],
    lanes: &lane::Lanes,
    master: gscore_model::MasterMix,
    grid: &GridData,
    menu: matrix::BarMenu,
    view: GridView,
    levels: &[f32],
    offset: egui::Vec2,
    mixer_state: &mut MixerState,
    actions: &mut Vec<GridAction>,
) -> (egui::Vec2, f32) {
    ui.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
    let height = ui.available_height();
    let bar = ui.spacing().scroll.allocated_width();
    let matrix_width = ui.available_width() - view.track_column - ui.spacing().item_spacing.x;
    let wide = view.measure_count as f32 * MEASURE_WIDTH * view.zoom > matrix_width;
    let column = egui::ScrollArea::vertical()
        .id_salt("song_grid_rows")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .vertical_scroll_offset(offset.y)
        .max_height(height)
        .auto_shrink([true, false])
        .show(ui, |ui| {
            // The area takes the panel's sideways layout; the rows and the room below go down.
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                rows::body(
                    ui,
                    rows,
                    lanes,
                    media,
                    master,
                    view,
                    keymap,
                    levels,
                    mixer_state,
                    actions,
                );
                // Room for the matrix's horizontal bar, so both scroll down equally far.
                if wide {
                    ui.add_space(bar);
                }
            });
        });
    let mut area = egui::ScrollArea::both()
        .id_salt("song_grid")
        .vertical_scroll_offset(column.state.clamped_offset().y);
    // A section chosen in the Song tab: its first bar comes into sight, a bar from the
    // left edge, unless it is in sight already.
    if let Some(measure) = view.reveal {
        let column_width = MEASURE_WIDTH * view.zoom;
        let left = measure as f32 * column_width;
        let shown = matrix_width.max(column_width);
        if left < offset.x || left + column_width > offset.x + shown {
            area = area.horizontal_scroll_offset((left - column_width).max(0.0));
        }
    }
    let scrolled = area
        .max_width(ui.available_width())
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            matrix::matrix(ui, wave, media, rows, lanes, grid, view, menu, actions)
        });
    (scrolled.state.clamped_offset(), scrolled.inner_rect.width())
}

/// The track column's right edge, dragged to make the column wider or narrower.
fn column_handle(ui: &mut egui::Ui, view: GridView, actions: &mut Vec<GridAction>) {
    let area = ui.min_rect();
    let x = area.left() + view.track_column;
    let rect = egui::Rect::from_min_max(
        egui::pos2(x - COLUMN_HANDLE / 2.0, area.top()),
        egui::pos2(x + COLUMN_HANDLE / 2.0, area.bottom()),
    );
    let response = ui.interact(
        rect,
        ui.scope_id().with("track_column_handle"),
        egui::Sense::drag(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Splitter, true, "Track column width")
    });
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        ui.painter().vline(
            x,
            area.y_range(),
            egui::Stroke::new(2.0, ui.visuals().selection.bg_fill),
        );
    }
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        actions.push(GridAction::SetTrackColumn {
            width: pointer.x - area.left(),
            done: false,
        });
    }
    if response.drag_stopped() {
        actions.push(GridAction::SetTrackColumn {
            width: view.track_column,
            done: true,
        });
    }
}
