//! Automatic song loudness (Settings › Audio I/O, off by default; desktop only).
//!
//! The tones are levelled per instrument, so a song with few instruments (a voice and an
//! acoustic guitar) plays much quieter than a full band. As streaming services do, each
//! song's integrated loudness (ITU-R BS.1770, `gscore_audio::measure_loudness`) is
//! measured offline in the background, and playback gets the gain that brings it to
//! [`TARGET_LUFS`], within `gscore_audio::LOUDNESS_RANGE_DB`. The gain sits on the mix
//! before the master's chain, so the master compressor and the safety limiter hear
//! every song at about the same level; the measurement renders the mix without the
//! master chain for the same reason.
//!
//! A song is measured when its tab is first shown and again, [`DEBOUNCE`] after the last
//! change, when an edit or a tone changed its sound. The whole song is measured with
//! every track sounding, the song's master volume at unity (so mute, solo and the master
//! fader still do what they say), and its own track volumes. Until a measurement is in,
//! playback keeps the gain it had. Audio export uses the same gain.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eframe::egui::{self, RichText, Ui};
use gscore_model::{Song, TrackIndex};
use gscore_play::Sequence;

use super::GuitarScoreApp;
use super::tab::TabId;
use crate::Instant;
use crate::tasks::AudioExport;

/// The loudness every song is brought to, LUFS (about what streaming services play at;
/// the master's compressor and limiter come after).
pub(crate) const TARGET_LUFS: f32 = -14.0;
/// How long after the last change a song is measured again: one gesture (a fader drag,
/// a run of typed frets) is one measurement.
const DEBOUNCE: Duration = Duration::from_millis(1_500);
/// How often the sound settings outside the song are looked at for a change.
const FINGERPRINT_EVERY: Duration = Duration::from_millis(500);
/// The sample rate songs are measured at (the loudness hardly depends on it).
const MEASURE_RATE: u32 = 48_000;

/// What a measurement found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Loudness {
    /// The song's integrated loudness, LUFS.
    Lufs(f32),
    /// Nothing sounds (an empty song, every track silent).
    Silent,
}

/// The playback gain (dB) that brings a song of `loudness` to [`TARGET_LUFS`], within
/// `gscore_audio::LOUDNESS_RANGE_DB`; a silent song gets none.
pub(crate) fn gain_for(loudness: Loudness) -> f32 {
    let (low, high) = gscore_audio::LOUDNESS_RANGE_DB;
    match loudness {
        Loudness::Lufs(lufs) if lufs.is_finite() => (TARGET_LUFS - lufs).clamp(low, high),
        Loudness::Lufs(_) | Loudness::Silent => 0.0,
    }
}

/// What a song's sound depends on: its tab's revision and the sound settings outside it.
type SoundKey = (u64, u64);

/// One tab's measurement.
#[derive(Debug, Default)]
struct Entry {
    /// The last finished one: for which key, the sequence it rendered (an edit that
    /// changes no note, volume or tone builds the same one, and is not rendered again),
    /// and what it found.
    measured: Option<(SoundKey, Arc<Sequence>, Loudness)>,
    /// The key last seen, and when it changed (the debounce runs from there).
    seen: Option<(SoundKey, Instant)>,
    /// Why the measurement of a key failed (not tried again for that key).
    failed: Option<(SoundKey, String)>,
}

/// A measurement running in the background.
#[derive(Debug)]
struct Job {
    tab: TabId,
    key: SoundKey,
    cancel: Arc<AtomicBool>,
    result: Receiver<Result<(Arc<Sequence>, Loudness), String>>,
}

/// The automatic song loudness: every open tab's measurement and the one running.
#[derive(Debug, Default)]
pub(super) struct SongLoudness {
    entries: HashMap<TabId, Entry>,
    job: Option<Job>,
    /// The SoundFont read for the last measurement (reading one takes seconds).
    bank: Arc<Mutex<Option<(PathBuf, gscore_audio::SoundBank)>>>,
    /// The sound settings' fingerprint, and when it was taken.
    fingerprint: Option<(u64, Instant)>,
    /// Whether songs are measured in a test binary too (a test that checks it asks).
    in_tests: bool,
}

impl Drop for SongLoudness {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Release);
        }
    }
}

impl SongLoudness {
    /// The gain for `tab`: from its last measurement (also while a newer one runs), or
    /// `None` when it has none yet.
    fn gain(&self, tab: TabId) -> Option<f32> {
        let (_, _, loudness) = self.entries.get(&tab)?.measured.as_ref()?;
        Some(gain_for(*loudness))
    }

    /// Whether `tab`'s song should be measured now for `key`: it has never been (at once),
    /// or its sound changed [`DEBOUNCE`] ago and has stayed so since.
    fn due(&mut self, tab: TabId, key: SoundKey, now: Instant) -> bool {
        let running = self
            .job
            .as_ref()
            .is_some_and(|job| job.tab == tab && job.key == key);
        let entry = self.entries.entry(tab).or_default();
        if entry.seen.as_ref().is_none_or(|(seen, _)| *seen != key) {
            entry.seen = Some((key, now));
        }
        let measured = entry.measured.as_ref().is_some_and(|(at, ..)| *at == key);
        let failed = entry.failed.as_ref().is_some_and(|(at, _)| *at == key);
        if running || measured || failed {
            return false;
        }
        // A song never measured is measured at once, unless its first measurement is
        // still running: then typing on does not restart it with every key.
        let first_running = self.job.as_ref().is_some_and(|job| job.tab == tab);
        let since = entry.seen.as_ref().map_or(now, |(_, since)| *since);
        (entry.measured.is_none() && !first_running)
            || now.saturating_duration_since(since) >= DEBOUNCE
    }

    /// When the pending measurement of `tab` is due, for a repaint then.
    fn wait(&self, tab: TabId, now: Instant) -> Option<Duration> {
        let entry = self.entries.get(&tab)?;
        let (key, since) = entry.seen.as_ref()?;
        let settled = entry.measured.as_ref().is_some_and(|(at, ..)| at == key)
            || entry.failed.as_ref().is_some_and(|(at, _)| at == key);
        (!settled).then(|| DEBOUNCE.saturating_sub(now.saturating_duration_since(*since)))
    }

    /// Takes a finished measurement in. Returns whether one came.
    fn poll(&mut self) -> bool {
        let Some(job) = &self.job else {
            return false;
        };
        let outcome = match job.result.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("the measurement stopped".to_owned()),
        };
        let (tab, key) = (job.tab, job.key);
        self.job = None;
        let entry = self.entries.entry(tab).or_default();
        match outcome {
            Ok((sequence, loudness)) => {
                entry.measured = Some((key, sequence, loudness));
                entry.failed = None;
            }
            Err(error) => entry.failed = Some((key, error)),
        }
        true
    }

    /// Starts measuring `song` of `tab` for `key` with `audio` (cancelling the one
    /// running).
    fn start(&mut self, tab: TabId, key: SoundKey, song: Song, audio: AudioExport) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Release);
        }
        let previous = self
            .entries
            .get(&tab)
            .and_then(|entry| entry.measured.as_ref())
            .map(|(_, sequence, loudness)| (Arc::clone(sequence), *loudness));
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, result) = std::sync::mpsc::sync_channel(1);
        let (bank, stop) = (Arc::clone(&self.bank), Arc::clone(&cancel));
        let spawned = std::thread::Builder::new()
            .name("gscore-loudness".to_owned())
            .spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    measure(&song, &audio, previous, &bank, &stop)
                }))
                .unwrap_or_else(|_| Err("the measurement failed".to_owned()));
                let _ = sender.send(outcome);
            });
        match spawned {
            Ok(_) => {
                self.job = Some(Job {
                    tab,
                    key,
                    cancel,
                    result,
                });
            }
            Err(error) => {
                self.entries.entry(tab).or_default().failed =
                    Some((key, format!("cannot start the measurement: {error}")));
            }
        }
    }

    /// Forgets the tabs that are closed.
    fn keep_only(&mut self, open: &[TabId]) {
        self.entries.retain(|tab, _| open.contains(tab));
    }

    /// The line the setting shows for `tab`.
    fn describe(&self, tab: Option<TabId>) -> String {
        let Some(tab) = tab else {
            return "Open a song to see its loudness.".to_owned();
        };
        let running = self.job.as_ref().is_some_and(|job| job.tab == tab);
        let entry = self.entries.get(&tab);
        let measured = entry.and_then(|entry| entry.measured.as_ref());
        let stale = entry.is_some_and(|entry| {
            entry.seen.as_ref().map(|(key, _)| key) != measured.map(|(key, ..)| key)
        });
        if let Some((_, _, loudness)) = measured {
            let found = match loudness {
                Loudness::Lufs(lufs) => format!(
                    "This song measures {} LUFS and plays {} dB",
                    signed(*lufs),
                    signed(gain_for(*loudness))
                ),
                Loudness::Silent => "This song is silent: it plays at 0 dB".to_owned(),
            };
            return if running || stale {
                format!("{found} (measuring the changes…).")
            } else {
                format!("{found}.")
            };
        }
        if let Some((_, error)) = entry.and_then(|entry| entry.failed.as_ref()) {
            return format!("This song could not be measured: {error}.");
        }
        "Measuring this song…".to_owned()
    }
}

/// `value` with one decimal and its sign (a minus sign, not a hyphen).
fn signed(value: f32) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if rounded > 0.0 {
        format!("+{rounded:.1}")
    } else if rounded < 0.0 {
        format!("\u{2212}{:.1}", -rounded)
    } else {
        "0.0".to_owned()
    }
}

/// Measures `song` as `audio` renders it (the work of a [`Job`]): the sequence it
/// rendered and what it found. When the sequence is the same as `previous`'s, that
/// result stands without a render.
fn measure(
    song: &Song,
    audio: &AudioExport,
    previous: Option<(Arc<Sequence>, Loudness)>,
    bank: &Mutex<Option<(PathBuf, gscore_audio::SoundBank)>>,
    cancel: &AtomicBool,
) -> Result<(Arc<Sequence>, Loudness), String> {
    let mut song = crate::playback::with_heard_tempo(song).into_owned();
    for index in 0..song.track_count() {
        let track = TrackIndex::new(index);
        let _ = song
            .set_track_mute(track, false)
            .map_err(|e| e.to_string())?;
        let _ = song
            .set_track_solo(track, false)
            .map_err(|e| e.to_string())?;
    }
    let _ = song
        .set_master_volume(gscore_model::MASTER_UNITY)
        .map_err(|e| e.to_string())?;
    let sequence = Arc::new(crate::playback::with_engines(
        Sequence::new(&song, None).map_err(|e| e.to_string())?,
        audio.modelled,
        &audio.engines,
    ));
    if let Some((before, loudness)) = previous
        && *before == *sequence
    {
        return Ok((before, loudness));
    }
    let soundfont = audio
        .soundfont
        .clone()
        .or_else(gscore_audio::find_soundfont)
        .ok_or_else(|| "no SoundFont found".to_owned())?;
    let bank = {
        let mut held = bank.lock().unwrap_or_else(PoisonError::into_inner);
        match held.as_ref() {
            Some((path, bank)) if *path == soundfont => bank.clone(),
            _ => {
                let opened =
                    gscore_audio::SoundBank::open(&soundfont).map_err(|e| e.to_string())?;
                *held = Some((soundfont, opened.clone()));
                opened
            }
        }
    };
    let (track_models, chains) = audio.tones.resolve(&sequence);
    // The mix as the loudness gain hears it: without the master's chain, without a gain.
    let buses = gscore_audio::BusChoices {
        master: None,
        loudness_db: 0.0,
        ..audio.buses.clone()
    };
    let choices = gscore_audio::RenderChoices {
        models: &audio.models,
        track_models: &track_models,
        chains: &chains,
        trims: &audio.trims,
        rooms: &audio.rooms,
        kits: &audio.kits,
        parts: &audio.parts,
        buses: &buses,
    };
    let found = gscore_audio::measure_loudness(&sequence, &bank, MEASURE_RATE, &choices, &|| {
        !cancel.load(Ordering::Acquire)
    })
    .map_err(|e| e.to_string())?;
    Ok((sequence, found.map_or(Loudness::Silent, Loudness::Lufs)))
}

impl GuitarScoreApp {
    /// Measures the open song when it is new or its sound changed, takes finished
    /// measurements in and gives playback the gain (0 dB with the setting off).
    pub(super) fn update_song_loudness(&mut self, ctx: &egui::Context) {
        if !self.settings.auto_loudness {
            self.playback.set_loudness_gain(0.0);
            return;
        }
        if self.loudness.poll() {
            ctx.request_repaint();
        }
        let open: Vec<TabId> = self.tabs.iter().map(|tab| tab.id).collect();
        self.loudness.keep_only(&open);
        let Some((tab, revision)) = self
            .tabs
            .get(self.active)
            .map(|tab| (tab.id, tab.document.editor().revision()))
        else {
            return;
        };
        let now = Instant::now();
        let fingerprint = match self.loudness.fingerprint {
            Some((value, at)) if now.saturating_duration_since(at) < FINGERPRINT_EVERY => value,
            _ => {
                let value = self.playback.sound_fingerprint();
                self.loudness.fingerprint = Some((value, now));
                value
            }
        };
        let key = (revision, fingerprint);
        // Every app test would render its song otherwise.
        let allowed = self.loudness.in_tests || !gscore_audio::in_test_binary();
        if allowed
            && self.loudness.due(tab, key, now)
            && let Some(song) = self
                .tabs
                .get(self.active)
                .map(|tab| tab.document.song().clone())
        {
            let audio = self.audio_export();
            self.loudness.start(tab, key, song, audio);
        }
        if let Some(gain) = self.loudness.gain(tab) {
            self.playback.set_loudness_gain(gain);
        }
        // Look again when the debounce ends, and while a measurement runs.
        if let Some(wait) = self.loudness.wait(tab, now) {
            ctx.request_repaint_after(wait.max(Duration::from_millis(200)));
        }
    }

    /// Lets a test binary measure songs (only a test that checks the measurement asks).
    #[doc(hidden)]
    pub fn measure_song_loudness_in_tests(&mut self) {
        self.loudness.in_tests = true;
    }

    /// The loudness gain the open song plays with now, dB.
    pub fn song_loudness_gain(&self) -> f32 {
        self.playback.loudness_gain()
    }

    /// The setting in Settings › Audio I/O, with what the open song measured.
    pub(super) fn song_loudness_setting(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        let mut enabled = self.settings.auto_loudness;
        if ui
            .add(super::style::switch(&mut enabled, "Even out song loudness"))
            .changed()
        {
            self.settings.auto_loudness = enabled;
        }
        let active = self.tabs.get(self.active).map(|tab| tab.id);
        let now = if enabled {
            format!("{} ", self.loudness.describe(active))
        } else {
            String::new()
        };
        ui.label(
            RichText::new(format!(
                "{now}Every song plays at about {} LUFS, as on streaming services: a \
                 quiet duo as loud as a full band. Measured in the background when a song \
                 opens and after changes; also used for audio export.",
                signed(TARGET_LUFS)
            ))
            .weak(),
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn test_sequence() -> Arc<Sequence> {
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).unwrap();
        Arc::new(Sequence::new(&song, None).unwrap())
    }

    #[test]
    fn a_quiet_song_is_turned_up_and_a_loud_one_down() {
        // A voice and an acoustic guitar against a full band.
        assert!((gain_for(Loudness::Lufs(-21.5)) - 7.5).abs() < 1e-4);
        assert!((gain_for(Loudness::Lufs(-11.0)) - -3.0).abs() < 1e-4);
        assert_eq!(gain_for(Loudness::Lufs(TARGET_LUFS)), 0.0);
    }

    #[test]
    fn the_gain_is_clamped_and_silence_or_nonsense_gets_none() {
        let (low, high) = gscore_audio::LOUDNESS_RANGE_DB;
        assert_eq!(gain_for(Loudness::Lufs(-60.0)), high);
        assert_eq!(gain_for(Loudness::Lufs(10.0)), low);
        assert_eq!(gain_for(Loudness::Silent), 0.0);
        assert_eq!(gain_for(Loudness::Lufs(f32::NAN)), 0.0);
        assert_eq!(gain_for(Loudness::Lufs(f32::NEG_INFINITY)), 0.0);
    }

    #[test]
    fn a_song_is_measured_at_once_and_again_only_after_its_changes_settle() {
        let mut loudness = SongLoudness::default();
        let tab = TabId::for_tests(1);
        let start = Instant::now();
        // Never measured: at once.
        assert!(loudness.due(tab, (1, 0), start));
        let sequence = test_sequence();
        loudness.entries.entry(tab).or_default().measured =
            Some(((1, 0), Arc::clone(&sequence), Loudness::Lufs(-20.0)));
        assert!(!loudness.due(tab, (1, 0), start));
        assert_eq!(loudness.gain(tab), Some(6.0));
        // An edit: not before the debounce, and every further edit restarts it.
        assert!(!loudness.due(tab, (2, 0), start));
        let later = start + DEBOUNCE / 2;
        assert!(!loudness.due(tab, (3, 0), later));
        assert!(!loudness.due(tab, (3, 0), later + DEBOUNCE / 2));
        assert!(loudness.due(tab, (3, 0), later + DEBOUNCE));
        // The old gain plays meanwhile.
        assert_eq!(loudness.gain(tab), Some(6.0));
        // A failed key is not tried again; another tab is on its own.
        loudness.entries.entry(tab).or_default().failed = Some(((3, 0), "no".to_owned()));
        assert!(!loudness.due(tab, (3, 0), later + DEBOUNCE * 2));
        assert!(loudness.due(TabId::for_tests(2), (1, 0), start));
        loudness.keep_only(&[tab]);
        assert_eq!(loudness.entries.len(), 1);
    }

    #[test]
    fn the_setting_line_says_what_was_measured() {
        let mut loudness = SongLoudness::default();
        let tab = TabId::for_tests(1);
        assert!(loudness.describe(None).contains("Open a song"));
        assert_eq!(loudness.describe(Some(tab)), "Measuring this song…");
        let now = Instant::now();
        let _ = loudness.due(tab, (1, 0), now);
        loudness.entries.entry(tab).or_default().measured =
            Some(((1, 0), test_sequence(), Loudness::Lufs(-18.04)));
        assert_eq!(
            loudness.describe(Some(tab)),
            "This song measures \u{2212}18.0 LUFS and plays +4.0 dB."
        );
        let _ = loudness.due(tab, (2, 0), now);
        assert!(
            loudness
                .describe(Some(tab))
                .ends_with("(measuring the changes…).")
        );
    }
}
