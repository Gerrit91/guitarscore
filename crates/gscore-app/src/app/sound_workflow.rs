//! A song's own sound across the crates that carry it: a tone and a reverb set in the app
//! (`gscore-sound-state`) are saved and opened, or lost in a crash and recovered
//! (`gscore-session`, `gscore-io`), and must then render the same samples (`gscore-play`,
//! `gscore-guitar`, `gscore-audio`).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{GuitarScoreApp, Keymap, Settings};
use crate::chain_settings::{BlockChoice, BlockSetting};
use gscore_model::TrackIndex;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("gscore-sound-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The app playing with a small SoundFont, its journals in `dir`.
fn app(ctx: &egui::Context, dir: &Path) -> GuitarScoreApp {
    let font = dir.join("sine.sf2");
    std::fs::write(&font, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut app = GuitarScoreApp::with_settings(
        ctx,
        None,
        Keymap::default(),
        None,
        Settings::default(),
        None,
    );
    // Its own font: a test must not depend on what is installed.
    app.playback.use_soundfont(font);
    app.playback.use_test_player();
    app.recovery_dir = Some(dir.join("recovery"));
    app
}

fn settle(app: &mut GuitarScoreApp, ctx: &egui::Context) {
    let started = crate::Instant::now();
    app.handle_events(ctx);
    while app.is_busy() {
        assert!(started.elapsed() < Duration::from_secs(60), "timed out");
        std::thread::sleep(Duration::from_millis(2));
        app.handle_events(ctx);
    }
    assert_eq!(app.notice, None);
}

/// A copy of a test song, opened, with an amplifier and a reverb of its own.
fn open_with_a_sound(app: &mut GuitarScoreApp, ctx: &egui::Context, dir: &Path) -> PathBuf {
    let path = dir.join("song.gp");
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/steel_guitar_dadgad.gp");
    std::fs::copy(source, &path).unwrap();
    app.open(path.clone(), ctx);
    settle(app, ctx);
    let kind = gscore_play::StringKind::Steel;
    let mut tone = app.track_tone(0, kind);
    let mut amp = BlockSetting::of(BlockChoice::Amp);
    amp.drive = 0.9;
    tone.chain.blocks[0] = amp;
    app.set_track_tone(0, tone);
    let mut reverb = crate::settings::ReverbBus::default();
    reverb.block.size = 0.3;
    app.set_song_reverb_bus(reverb);
    let song = app.document().unwrap().song();
    let state = song.track(TrackIndex::new(0)).unwrap().sound_state();
    assert!(state.is_some(), "the tone is the song's");
    path
}

/// What File › Export writes for the song shown.
fn exported(app: &mut GuitarScoreApp, ctx: &egui::Context, dir: &Path) -> Vec<u8> {
    let path = dir.join("export.wav");
    app.sync_song_sound();
    let song = app.document().unwrap().song().clone();
    let audio = app.audio_export();
    let format = gscore_audio::AudioFileFormat::Wav;
    app.tasks
        .export_audio(song, path.clone(), format, audio, ctx)
        .unwrap();
    settle(app, ctx);
    std::fs::read(path).unwrap()
}

#[test]
fn a_songs_own_sound_is_heard_the_same_after_saving_and_opening() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("saved");
    let mut first = app(&ctx, &dir.0);
    let path = open_with_a_sound(&mut first, &ctx, &dir.0);
    let with_sound = exported(&mut first, &ctx, &dir.0);
    let id = first.tabs[0].id;
    assert!(first.save_close.begin(id, None));
    first.start_save(path.clone(), false, &ctx);
    settle(&mut first, &ctx);
    assert!(!first.tabs[0].document.is_dirty());

    let mut second = app(&ctx, &dir.0);
    second.open(path, &ctx);
    settle(&mut second, &ctx);
    assert!(exported(&mut second, &ctx, &dir.0) == with_sound);

    // Its sound is what makes the difference.
    let plain = dir.0.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let mut third = app(&ctx, &plain);
    let _ = open_with_a_sound(&mut third, &ctx, &plain);
    let editor = third.document_mut().unwrap().editor_mut();
    // The reverb, then the tone.
    let _ = editor.undo().unwrap();
    let _ = editor.undo().unwrap();
    assert!(exported(&mut third, &ctx, &plain) != with_sound);
}

#[test]
fn a_songs_own_sound_is_heard_the_same_after_a_crash() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("crashed");
    let mut first = app(&ctx, &dir.0);
    let _ = open_with_a_sound(&mut first, &ctx, &dir.0);
    let with_sound = exported(&mut first, &ctx, &dir.0);
    assert!(first.tabs[0].document.record_changes().is_none());
    // Dropped without closing, as in a crash.
    drop(first);
    let mut sessions = gscore_session::find_sessions(&dir.0.join("recovery"));
    assert_eq!(sessions.len(), 1);

    let mut second = app(&ctx, &dir.0);
    second.start_recovery(sessions.remove(0), &ctx);
    settle(&mut second, &ctx);
    assert_eq!(second.tabs.len(), 1);
    assert!(exported(&mut second, &ctx, &dir.0) == with_sound);
}
