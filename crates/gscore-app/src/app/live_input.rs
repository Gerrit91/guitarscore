//! The live audio input (M28): one open input shared by the tuner and the monitor.
//!
//! Signal path (owner, 2026-12-21): input (the Mixer's Input strip, with its own mute) →
//! the tuner reads it → the tuner's passthrough → the monitored track's sound chain →
//! the monitor's output. The input opens while the tuner listens or a track is
//! monitored, and closes when neither does or the Input strip mutes it. A lost input is
//! opened again every two seconds, the same device only; monitoring then resumes.
//!
//! Which track is monitored is the grid's loudspeaker icon (stringed tracks only). It is
//! never saved. The first time monitoring starts in a session it asks to confirm (low
//! volume, headphones), unless Audio I/O turns that warning off.

use gscore_audio::tuner_input::{Listener, Meter, Monitor, MonitorLatency, MonitorSettings};

use super::GuitarScoreApp;
use super::tab::TabId;
use crate::AudioInputSettings;
use crate::chain_settings::ChainSetting;

mod buses;
mod latency;

/// Seconds between attempts to open a lost input again.
pub(super) const RECONNECT_EVERY: f64 = 2.0;

/// The input's state between frames.
#[derive(Debug, Default)]
pub(super) struct LiveInput {
    session: Option<(Listener, AudioInputSettings)>,
    /// The input went away: when the last attempt failed and why.
    lost: Option<(f64, String)>,
    /// Why the input does not open (permission, settings): waits for Retry.
    error: Option<String>,
    /// This frame's reading, if one arrived (the tuner's readout takes each one).
    fresh: Option<Meter>,
    /// The newest reading, for the Input strip's meter.
    latest: Option<Meter>,
    /// The Input strip's mute: closes the input.
    pub(super) muted: bool,
    /// The monitored track and the tab whose song it is in.
    monitored: Option<(TabId, usize)>,
    monitor: Option<Monitor>,
    monitor_buffer: Option<u32>,
    latency: latency::Readout,
    /// The chains the monitor was given last, by the track's sound, and the sound the
    /// input plays through.
    sent: Vec<(usize, ChainSetting)>,
    sound: usize,
    buses: buses::Sent,
    /// Why monitoring stopped by itself (loud input, output failed).
    pub(super) monitor_error: Option<String>,
    /// Monitoring was confirmed this session.
    confirmed: bool,
    /// A track waiting for the feedback confirmation.
    pub(super) confirming: Option<usize>,
    /// The tuner was shown last frame listening, with its passthrough open or not.
    tuner_seen: Option<bool>,
    tuner: Option<bool>,
}

/// What the tuner needs to show about the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InputState {
    /// No input chosen in Audio I/O.
    NoDevice,
    /// The Input strip mutes it.
    Muted,
    /// Opening, or open.
    Open,
    /// Waiting for a lost input to come back.
    Lost,
    /// Refused or unusable: waits for Retry.
    Failed,
}

impl LiveInput {
    fn close(&mut self) {
        self.latency = latency::Readout::default();
        self.monitor = None;
        self.sent.clear();
        self.session = None;
        self.fresh = None;
        self.latest = None;
    }

    /// Whether `now` is a moment to open the input.
    fn due(&self, now: f64) -> bool {
        self.session.is_none()
            && self.error.is_none()
            && self
                .lost
                .as_ref()
                .is_none_or(|(at, _)| now - at >= RECONNECT_EVERY)
    }

    /// The tuner is shown listening this frame; `passthrough`: its input reaches the
    /// monitored chain.
    pub(super) fn tuner_listening(&mut self, passthrough: bool) {
        self.tuner_seen = Some(passthrough);
    }

    /// This frame's reading, if one arrived.
    pub(super) fn fresh(&self) -> Option<Meter> {
        self.fresh
    }

    /// The newest reading.
    pub(super) fn latest(&self) -> Option<Meter> {
        self.latest
    }

    /// The input's state, for the tuner and the Input strip.
    pub(super) fn state(&self, settings: &AudioInputSettings) -> InputState {
        if settings.device.is_none() {
            InputState::NoDevice
        } else if self.muted {
            InputState::Muted
        } else if self.error.is_some() {
            InputState::Failed
        } else if self.lost.is_some() {
            InputState::Lost
        } else {
            InputState::Open
        }
    }

    /// Why the input is not open, if it is not.
    pub(super) fn problem(&self) -> Option<&str> {
        self.error
            .as_deref()
            .or(self.lost.as_ref().map(|(_, why)| why.as_str()))
    }

    /// Whether the input is open and has delivered a reading.
    pub(super) fn listening(&self) -> bool {
        self.session.is_some() && self.lost.is_none()
    }

    /// Opens the input again after a refusal, at once.
    pub(super) fn retry(&mut self) {
        self.error = None;
        self.lost = None;
    }

    /// The monitored track of the tab `tab`.
    pub(super) fn monitored(&self, tab: TabId) -> Option<usize> {
        self.monitored
            .and_then(|(owner, track)| (owner == tab).then_some(track))
    }

    /// The open input's rate and frames per callback.
    pub(super) fn stream_info(&self) -> Option<(u32, Option<u32>)> {
        self.session
            .as_ref()
            .and_then(|(listener, _)| listener.stream_info())
    }

    /// The monitor's latency, once it plays.
    pub(super) fn latency(&self) -> Option<MonitorLatency> {
        self.monitor.as_ref()?;
        self.latency.shown
    }
}

impl GuitarScoreApp {
    /// Each frame: opens, polls, reconnects or closes the input, and keeps the monitor on
    /// the monitored track's chain.
    pub(super) fn poll_live_input(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let input = self.settings.audio_input.clone();
        let live = &mut self.live_input;
        live.tuner = live.tuner_seen.take();
        live.fresh = None;
        // A monitored track that went away (tab closed or switched, track deleted, no
        // tuning any more) is no longer monitored.
        let active = self.tabs.get(self.active).map(|tab| tab.id);
        if let Some((tab, track)) = live.monitored
            && (Some(tab) != active || !self.track_has_tuning(track))
        {
            self.live_input.monitored = None;
        }
        let live = &mut self.live_input;
        let wanted = !live.muted
            && input.device.is_some()
            && (live.tuner.is_some() || live.monitored.is_some());
        if !wanted {
            live.close();
            live.lost = None;
            if input.device.is_none() || live.muted {
                live.error = None;
            }
            return;
        }
        if live
            .session
            .as_ref()
            .is_some_and(|(_, opened)| !opened.same_stream(&input))
        {
            // Other settings: open again with them, at once.
            live.close();
            live.lost = None;
            live.error = None;
        }
        if live.due(now) {
            let output_rate = self
                .playback
                .device_sample_rate()
                .or(self.playback.sample_rate());
            match input.listen(output_rate) {
                Ok(listener) => live.session = Some((listener, input.clone())),
                Err(error) => {
                    live.lost = None;
                    live.error = Some(error);
                }
            }
        }
        let Some((listener, _)) = &live.session else {
            if live.lost.is_some() {
                ctx.request_repaint_after_secs(RECONNECT_EVERY as f32);
            }
            return;
        };
        ctx.request_repaint_after_secs(0.033);
        match listener.poll() {
            Ok(Some(meter)) => {
                live.lost = None;
                live.fresh = Some(meter);
                live.latest = Some(meter);
            }
            Ok(None) => {}
            Err(stopped) => {
                live.close();
                if stopped.lost {
                    live.lost = Some((now, stopped.message));
                } else {
                    live.lost = None;
                    live.error = Some(stopped.message);
                }
                return;
            }
        }
        self.keep_monitor(&input);
        let live = &mut self.live_input;
        live.latency
            .update(now, live.monitor.as_ref().and_then(Monitor::latency));
    }

    /// Starts, feeds or stops the monitor for the monitored track.
    fn keep_monitor(&mut self, input: &AudioInputSettings) {
        let Some((_, track)) = self.live_input.monitored else {
            self.live_input.monitor = None;
            self.live_input.sent.clear();
            return;
        };
        if let Some(error) = self.live_input.monitor.as_ref().and_then(Monitor::error) {
            self.notice = Some(format!("Monitoring stopped. {error}"));
            self.live_input.monitor_error = Some(error.to_owned());
            self.live_input.monitor = None;
            self.live_input.sent.clear();
            self.live_input.monitored = None;
            return;
        }
        if self.live_input.monitor.is_some()
            && self.live_input.monitor_buffer != input.monitor_buffer_frames
        {
            // Drop only the output. Give its worker a frame to release the device.
            self.live_input.monitor = None;
            self.live_input.sent.clear();
            return;
        }
        let settings = MonitorSettings {
            buffer_frames: input.monitor_buffer_frames,
            level: input.monitor_level,
            trim_db: input.trim_db,
            passthrough: self.live_input.tuner.unwrap_or(true),
        };
        if self.live_input.monitor.is_none() {
            let Some((listener, _)) = &self.live_input.session else {
                return;
            };
            if !listener.ready() {
                return;
            }
            match listener.monitor(self.playback.output_device().map(str::to_owned), settings) {
                Ok(monitor) => {
                    self.live_input.monitor = Some(monitor);
                    self.live_input.monitor_buffer = settings.buffer_frames;
                    self.live_input.sent.clear();
                    self.live_input.buses = buses::Sent::default();
                }
                Err(error) => {
                    self.notice = Some(format!("Monitoring did not start. {error}"));
                    self.live_input.monitor_error = Some(error);
                    self.live_input.monitored = None;
                    return;
                }
            }
        }
        self.send_monitor_chains(track);
        self.update_monitor_buses(track);
        if let Some(monitor) = &self.live_input.monitor {
            monitor.set_level(settings.level);
            monitor.set_trim_db(settings.trim_db);
            monitor.set_passthrough(settings.passthrough);
            monitor.set_tempo(self.monitor_tempo());
        }
    }

    /// Gives the monitor the chains of `track`'s sounds that changed, and moves it to the
    /// sound the song plays now.
    fn send_monitor_chains(&mut self, track: usize) {
        let mut chains = self.playback.monitor_chains(track);
        // A sound without a chain of its own plays through the track's.
        let sound = Some(self.sound_now(track))
            .filter(|sound| chains.iter().any(|chain| chain.sound == *sound))
            .unwrap_or(0);
        self.live_input.sound = sound;
        // The one to hear is prepared first.
        chains.sort_by_key(|chain| chain.sound != sound);
        for wanted in chains {
            let sent = self
                .live_input
                .sent
                .iter()
                .position(|(known, _)| *known == wanted.sound);
            let old = sent.and_then(|at| self.live_input.sent.get(at));
            if old.is_some_and(|(_, old)| *old == wanted.setting) {
                continue;
            }
            if old.is_some_and(|(_, old)| old.same_structure(&wanted.setting)) {
                if let Some(monitor) = &self.live_input.monitor {
                    monitor.set_knobs(wanted.sound, wanted.setting.chain_knobs());
                }
            } else {
                let (spec, knobs) = self.playback.monitor_spec(wanted.lane, &wanted.setting);
                if let Some(monitor) = &self.live_input.monitor
                    && let Err(error) = monitor.set_chain(wanted.sound, spec, knobs)
                {
                    self.status = Some(error);
                    return;
                }
            }
            let entry = (wanted.sound, wanted.setting);
            match sent.and_then(|at| self.live_input.sent.get_mut(at)) {
                Some(slot) => *slot = entry,
                None => self.live_input.sent.push(entry),
            }
        }
        if let Some(monitor) = &self.live_input.monitor {
            monitor.set_sound(sound);
        }
    }

    /// Which of `track`'s sounds the song plays now: where playback is, or stopped, at the
    /// cursor. A pinned track keeps its pinned sound.
    pub(super) fn sound_now(&self, track: usize) -> usize {
        let Some(tab) = self.tabs.get(self.active) else {
            return 0;
        };
        if let Some(pinned) = tab.pinned_sound(track) {
            return pinned;
        }
        let song = tab.document.song();
        let index = gscore_model::TrackIndex::new(track);
        if self.playback.state() != gscore_play::PlayState::Stopped
            && let Some(sequence) = self.playback.sequence()
        {
            return sequence.sound_index_at(song, index, self.playback.display_position());
        }
        let cursor = tab.document.editor().cursor().position();
        let place = super::sound_automation::beat_share(song, cursor);
        song.sound_at(index, cursor.measure, place)
    }

    /// The tempo synced effects follow, quarter notes a minute: the song's where playback
    /// is, or stopped, at the cursor, with the playback speed.
    pub(super) fn monitor_tempo(&self) -> f32 {
        let Some(tab) = self.tabs.get(self.active) else {
            return 120.0;
        };
        let playing = self.playback.state() != gscore_play::PlayState::Stopped;
        let bpm = match self.playback.sequence() {
            Some(sequence) if playing => sequence.tempo.bpm_at(self.playback.display_position()),
            _ => {
                let measure = tab.document.editor().cursor().measure;
                let song = tab.document.song();
                if crate::playback::tempo_is_off(song) {
                    song.tempo()
                } else {
                    song.tempo_at(measure)
                }
            }
        };
        bpm as f32 * self.playback.speed()
    }

    /// The grid's loudspeaker on `track`: monitor through its chain, move monitoring
    /// there, or (on the monitored track) stop it.
    pub(super) fn toggle_monitor(&mut self, track: usize) {
        let Some(tab) = self.tabs.get(self.active).map(|tab| tab.id) else {
            return;
        };
        let live = &mut self.live_input;
        if live.monitored(tab) == Some(track) {
            live.monitored = None;
            return;
        }
        if self.settings.audio_input.device.is_none() {
            self.notice = Some(
                "Choose an audio input on the Audio I/O page in Settings to hear your instrument."
                    .into(),
            );
            return;
        }
        live.monitor_error = None;
        if !live.confirmed && self.settings.audio_input.warn_feedback {
            live.confirming = Some(track);
            return;
        }
        self.start_monitoring(track);
    }

    fn start_monitoring(&mut self, track: usize) {
        let Some(tab) = self.tabs.get(self.active).map(|tab| tab.id) else {
            return;
        };
        let live = &mut self.live_input;
        live.confirmed = true;
        live.confirming = None;
        if live.monitored.is_some_and(|(_, old)| old != track) {
            // Another chain: the old one is not heard while the new one is prepared.
            live.monitor = None;
            live.sent.clear();
        }
        live.monitored = Some((tab, track));
        // Unmuting by choosing a track would surprise; the mute stays as it is.
        // Before the first play the track's tone is not known yet: read the song.
        if let Some(tab) = self.tabs.get(self.active)
            && let Err(error) = self.playback.follow_song(tab.document.song())
        {
            self.status = Some(error);
        }
    }

    /// The once-per-session confirmation before monitoring starts: the app's own alert,
    /// naming the input and the track, with a way to the input settings.
    pub(super) fn show_monitor_confirmation(&mut self, ctx: &egui::Context) {
        use super::alert::{AlertIcon, Answer, Reply, alert};

        let Some(track) = self.live_input.confirming else {
            return;
        };
        let name = self.track_name(track);
        let input = &self.settings.audio_input;
        let device = input
            .name
            .clone()
            .or_else(|| input.device.clone())
            .unwrap_or_default();
        let channel = if input.channel == 0 {
            "all channels mixed".to_owned()
        } else {
            format!("channel {}", input.channel)
        };
        let reply = alert(
            ctx,
            "Monitoring",
            AlertIcon::Warning,
            "Start monitoring?",
            |ui| {
                ui.label(format!(
                    "You’ll hear {device} ({channel}) with the effects from “{name}”."
                ));
                ui.add_space(4.0);
                ui.label(
                    "Start with the volume low. If you’re using a microphone, headphones \
                     can help prevent feedback.",
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("You can turn off this reminder in Audio I/O settings.")
                        .weak(),
                );
            },
            &[
                Answer {
                    text: "Input settings…",
                    main: false,
                },
                Answer {
                    text: "Cancel",
                    main: false,
                },
                Answer {
                    text: "Start monitoring",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Open => {}
            Reply::Answer(0) => {
                self.live_input.confirming = None;
                self.open_input_settings();
            }
            Reply::Answer(2) => self.start_monitoring(track),
            Reply::Answer(_) | Reply::Closed => self.live_input.confirming = None,
        }
    }

    /// Whether the active song's `track` is stringed: a tuning, and not a drum kit (the
    /// grid's loudspeaker shows on those).
    pub(super) fn track_has_tuning(&self, track: usize) -> bool {
        self.tabs.get(self.active).is_some_and(|tab| {
            let song = tab.document.song();
            let index = gscore_model::TrackIndex::new(track);
            song.track(index)
                .and_then(|track| track.tuning().ok().flatten())
                .is_some()
                && !song
                    .track_sound(index)
                    .is_some_and(|sound| sound.percussion)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_input_is_opened_again_every_two_seconds_but_an_error_waits_for_retry() {
        let mut live = LiveInput::default();
        assert!(live.due(0.0), "wanted input opens at once");
        live.lost = Some((10.0, "Input unavailable.".into()));
        assert!(!live.due(11.0));
        assert!(live.due(12.0));
        live.lost = None;
        live.error = Some("Microphone access denied.".into());
        assert!(!live.due(100.0), "a refusal is not retried by itself");
        live.retry();
        assert!(live.due(100.0));
    }

    /// A harness on a song with a guitar, an input chosen and the question asked for its
    /// first track.
    fn asked() -> egui_kittest::Harness<'static, GuitarScoreApp> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/basic/note_lengths.gp");
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .wgpu()
            .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(path)));
        let started = crate::Instant::now();
        while harness.state().is_busy() {
            assert!(started.elapsed() < std::time::Duration::from_secs(30));
            harness.step();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let app = harness.state_mut();
        app.settings.audio_input.device = Some("alsa:test".into());
        app.settings.audio_input.name = Some("USB Audio Interface".into());
        app.settings.audio_input.channel = 1;
        // Muted: the test opens no real input.
        app.live_input.muted = true;
        app.toggle_monitor(0);
        harness.run();
        harness
    }

    #[test]
    fn the_monitor_question_names_the_input_and_opens_its_settings() {
        use egui_kittest::kittest::Queryable as _;

        let _gpu = crate::test_support::lock_gpu();
        let mut harness = asked();
        harness.get_by_label_contains("USB Audio Interface");
        harness.snapshot("monitor_confirmation");
        harness.get_by_label("Input settings…").click();
        // The window looks for sound devices as long as it is open: it does not settle.
        harness.run_steps(4);
        let app = harness.state();
        assert_eq!(app.live_input.confirming, None);
        assert_eq!(
            app.live_input.monitored, None,
            "settings do not start monitoring"
        );
        assert!(
            app.settings_window
                .as_ref()
                .is_some_and(|w| { w.audio_part == crate::app::settings_window::AudioPart::Input })
        );

        let mut harness = asked();
        harness.get_by_label("Start monitoring").click();
        harness.run();
        let app = harness.state();
        assert_eq!(app.live_input.monitored.map(|(_, track)| track), Some(0));
        assert!(app.live_input.confirmed, "asked once per session");
        assert!(
            !app.playback.monitor_chains(0).is_empty(),
            "the track's chain is known before anything played"
        );
    }

    #[test]
    fn the_state_names_why_the_tuner_cannot_listen() {
        let mut live = LiveInput::default();
        let mut settings = AudioInputSettings::default();
        assert_eq!(live.state(&settings), InputState::NoDevice);
        settings.device = Some("alsa:x".into());
        assert_eq!(live.state(&settings), InputState::Open);
        live.lost = Some((0.0, "gone".into()));
        assert_eq!(live.state(&settings), InputState::Lost);
        live.muted = true;
        assert_eq!(live.state(&settings), InputState::Muted);
    }
}
