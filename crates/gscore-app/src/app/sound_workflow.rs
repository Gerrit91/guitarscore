//! A song's own sound across the crates that carry it: a tone and a reverb set in the app
//! (`gscore-sound-state`) are saved and opened, or lost in a crash and recovered
//! (`gscore-session`, `gscore-io`), and must then render the same samples (`gscore-play`,
//! `gscore-guitar`, `gscore-audio`).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{GuitarScoreApp, Keymap, Settings};
use crate::chain_settings::{BlockChoice, BlockSetting};
use gscore_edit::Command;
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

/// The test song every workflow starts from.
fn copy_song(path: &Path) {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/steel_guitar_dadgad.gp");
    std::fs::copy(source, path).unwrap();
}

fn open(app: &mut GuitarScoreApp, ctx: &egui::Context, path: &Path) {
    app.open(path.to_path_buf(), ctx);
    settle(app, ctx);
}

fn save(app: &mut GuitarScoreApp, ctx: &egui::Context, path: &Path) {
    let id = app.tabs[app.active].id;
    assert!(app.save_close.begin(id, None));
    app.start_save(path.to_path_buf(), false, ctx);
    settle(app, ctx);
    assert!(!app.tabs[app.active].document.is_dirty());
}

fn set_amp(app: &mut GuitarScoreApp) {
    let mut tone = app.track_tone(0, gscore_play::StringKind::Steel);
    let mut amp = BlockSetting::of(BlockChoice::Amp);
    amp.drive = 0.9;
    tone.chain.blocks[0] = amp;
    app.set_track_tone(0, tone);
    let song = app.document().unwrap().song();
    let state = song.track(TrackIndex::new(0)).unwrap().sound_state();
    assert!(state.is_some(), "the tone is the song's");
}

fn set_reverb(app: &mut GuitarScoreApp) {
    let mut reverb = crate::settings::ReverbBus::default();
    reverb.block.size = 0.3;
    app.set_song_reverb_bus(reverb);
    // Without a send, nothing of it is heard.
    let track = TrackIndex::new(0);
    app.apply_command(Command::SetTrackReverb { track, reverb: 100 }, false);
}

/// Each score view's name, with the names and staves of its tracks.
fn views(app: &GuitarScoreApp) -> Vec<(String, Vec<(String, &'static str)>)> {
    let song = app.document().unwrap().song();
    let track = |entry: &gscore_model::ViewTrack| {
        let name = song.track(entry.track).unwrap().name().to_owned();
        (name, entry.staves.id())
    };
    let views = song.score_views().into_iter();
    views
        .map(|view| (view.name, view.tracks.iter().map(track).collect()))
        .collect()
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
    let path = dir.0.join("song.gp");
    copy_song(&path);
    let mut first = app(&ctx, &dir.0);
    open(&mut first, &ctx, &path);
    let plain = exported(&mut first, &ctx, &dir.0);
    set_amp(&mut first);
    let with_amp = exported(&mut first, &ctx, &dir.0);
    set_reverb(&mut first);
    let with_both = exported(&mut first, &ctx, &dir.0);
    // Both are heard, or the comparison below would prove nothing.
    assert!(plain != with_amp, "the amplifier is heard");
    assert!(with_amp != with_both, "the reverb is heard");
    save(&mut first, &ctx, &path);

    let mut second = app(&ctx, &dir.0);
    open(&mut second, &ctx, &path);
    assert!(exported(&mut second, &ctx, &dir.0) == with_both);
}

#[test]
fn a_songs_own_sound_is_heard_the_same_after_a_crash() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("crashed");
    let path = dir.0.join("song.gp");
    copy_song(&path);
    let mut first = app(&ctx, &dir.0);
    open(&mut first, &ctx, &path);
    set_amp(&mut first);
    set_reverb(&mut first);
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

#[test]
fn a_merge_plays_the_sound_each_side_changed_before_and_after_its_save() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("merged");
    let base = dir.0.join("base.gp");
    copy_song(&base);
    let side = |name: &str, change: &dyn Fn(&mut GuitarScoreApp)| {
        let mut app = app(&ctx, &dir.0);
        open(&mut app, &ctx, &base);
        change(&mut app);
        let path = dir.0.join(name);
        save(&mut app, &ctx, &path);
        path
    };
    // One side sets the amplifier, the other the reverb and a recording to play along with.
    let set_reverb_and_recording = |app: &mut GuitarScoreApp| {
        set_reverb(app);
        app.use_picked_recording(dir.0.join("take.wav"));
    };
    let mine = side("mine.gp", &set_amp);
    let theirs = side("theirs.gp", &set_reverb_and_recording);
    let both = side("both.gp", &|app| {
        set_amp(app);
        set_reverb_and_recording(app);
    });
    let heard = |path: &Path| {
        let mut app = app(&ctx, &dir.0);
        open(&mut app, &ctx, path);
        let media = app.document().unwrap().song().media_state();
        assert!(media.is_some(), "the recording's link is kept");
        exported(&mut app, &ctx, &dir.0)
    };
    let expected = heard(&both);

    let mut app = app(&ctx, &dir.0);
    let output = dir.0.join("merged.gp");
    app.open_merge(base.clone(), mine, theirs, output.clone(), &ctx);
    settle(&mut app, &ctx);
    assert!(app.is_merge_tab());
    app.sync_song_sound();
    assert!(exported(&mut app, &ctx, &dir.0) == expected, "the tab");
    save(&mut app, &ctx, &output);
    assert!(heard(&output) == expected, "the saved file");
}

#[test]
fn both_sides_of_a_comparison_are_heard_with_their_own_sound() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("compared");
    let (plain, changed) = (dir.0.join("plain.gp"), dir.0.join("changed.gp"));
    copy_song(&plain);
    let mut editor = app(&ctx, &dir.0);
    open(&mut editor, &ctx, &plain);
    set_amp(&mut editor);
    save(&mut editor, &ctx, &changed);
    let expected = exported(&mut editor, &ctx, &dir.0);

    let mut app = app(&ctx, &dir.0);
    app.open_diff(plain, changed, None, &ctx);
    settle(&mut app, &ctx);
    assert!(exported(&mut app, &ctx, &dir.0) == expected, "the new side");
    app.swap_diff_sides();
    let diff = app.tabs[app.active].diff.as_deref_mut().unwrap();
    diff.heard_old = true;
    assert!(exported(&mut app, &ctx, &dir.0) == expected, "the old side");
}

/// Runs one command line on the open song.
fn command(app: &mut GuitarScoreApp, line: &str) {
    let command = gscore_edit::parse_line(line).unwrap().unwrap();
    app.apply_command(command, false);
    assert!(app.notice.is_none(), "{line}: {:?}", app.notice);
}

/// A second sound through the amplifier, from the middle of the bar on; the first stays clean.
fn switch_to_amp(app: &mut GuitarScoreApp) {
    app.add_track_sound(0, Some("Lead"));
    set_amp(app);
    command(
        app,
        "set_sound_switch track=1 measure=1 position=500 sound=2",
    );
}

#[test]
fn a_sound_change_is_heard_the_same_after_saving_and_after_a_crash() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("automation");
    let path = dir.0.join("song.gp");
    copy_song(&path);
    let mut first = app(&ctx, &dir.0);
    open(&mut first, &ctx, &path);
    let clean = exported(&mut first, &ctx, &dir.0);
    switch_to_amp(&mut first);
    let switched = exported(&mut first, &ctx, &dir.0);
    command(
        &mut first,
        "remove_sound_switch track=1 measure=1 position=500",
    );
    let without = exported(&mut first, &ctx, &dir.0);
    command(
        &mut first,
        "set_sound_switch track=1 measure=1 position=500 sound=2",
    );
    assert!(switched != clean, "the change is heard");
    assert!(without == clean, "and nothing of the sound without it");
    assert!(first.tabs[0].document.record_changes().is_none());
    drop(first);

    let mut sessions = gscore_session::find_sessions(&dir.0.join("recovery"));
    let mut second = app(&ctx, &dir.0);
    second.start_recovery(sessions.remove(0), &ctx);
    settle(&mut second, &ctx);
    assert!(exported(&mut second, &ctx, &dir.0) == switched, "recovered");
    save(&mut second, &ctx, &path);

    let mut third = app(&ctx, &dir.0);
    third.recovery_dir = None;
    open(&mut third, &ctx, &path);
    assert!(exported(&mut third, &ctx, &dir.0) == switched, "opened");
}

#[test]
fn the_live_input_plays_through_the_sound_the_song_is_at() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("monitor");
    let path = dir.0.join("song.gp");
    copy_song(&path);
    let mut app = app(&ctx, &dir.0);
    open(&mut app, &ctx, &path);
    switch_to_amp(&mut app);
    app.sync_song_sound();
    let song = app.document().unwrap().song().clone();
    app.playback.follow_song(&song).unwrap();
    // Both sounds have their chain ready, each its own.
    let chains = app.playback.monitor_chains(0);
    let amp = |sound: usize| {
        let chain = chains.iter().find(|chain| chain.sound == sound).unwrap();
        chain.setting.blocks[0].choice == BlockChoice::Amp && chain.setting.blocks[0].drive == 0.9
    };
    assert_eq!((amp(0), amp(1)), (false, true));
    // Stopped, the sound at the cursor; playing, the one at playback's place.
    assert_eq!(app.sound_now(0), 0);
    app.playback.play_pause(&song, None).unwrap();
    settle(&mut app, &ctx);
    let bar = app.playback.sequence().unwrap().measures[0].clone();
    let middle = bar.start + (bar.end - bar.start) / 2;
    for (tick, sound) in [(bar.start, 0), (middle, 1), (middle - 1, 0)] {
        app.playback.seek_tick(tick).unwrap();
        assert_eq!(app.sound_now(0), sound, "at {tick}");
    }
    // Silent, the track keeps its chains and the input goes on following its changes.
    let mute = |mute| Command::SetTrackMute {
        track: TrackIndex::new(0),
        mute,
    };
    let master = r#"{"song_muted":true,"rows":true}"#.to_owned();
    for silence in ["mute", "master"] {
        if silence == "mute" {
            app.apply_command(mute(true), false);
        } else {
            app.apply_command(mute(false), false);
            let sequence = app.playback.sequence().unwrap();
            assert!(!sequence.performance.tracks.is_empty());
            let mut song = song.clone();
            let _ = song.set_media_state(Some(master.clone())).unwrap();
            app.playback.score_mute_changed(&song).unwrap();
        }
        let sequence = app.playback.sequence().unwrap();
        assert!(sequence.performance.tracks.is_empty(), "{silence}");
        assert_eq!(app.playback.monitor_chains(0), chains, "{silence}");
        for (tick, sound) in [(bar.start, 0), (middle, 1)] {
            app.playback.seek_tick(tick).unwrap();
            assert_eq!(app.sound_now(0), sound, "{silence} at {tick}");
        }
    }
    // The tempo is the one heard.
    let written = song.measure_tempos()[0] as f32;
    app.playback.set_speed(0.5).unwrap();
    assert!((app.monitor_tempo() - 0.5 * written).abs() < 0.01);
}

#[test]
fn a_sound_change_stays_at_its_music_when_the_other_side_inserted_a_bar() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("automation-merge");
    let base = dir.0.join("base.gp");
    copy_song(&base);
    let side = |name: &str, change: &dyn Fn(&mut GuitarScoreApp)| {
        let mut app = app(&ctx, &dir.0);
        app.recovery_dir = None;
        open(&mut app, &ctx, &base);
        change(&mut app);
        let path = dir.0.join(name);
        save(&mut app, &ctx, &path);
        (path, exported(&mut app, &ctx, &dir.0))
    };
    let insert = |app: &mut GuitarScoreApp| command(app, "insert_measure measure=1");
    let (mine, _) = side("mine.gp", &switch_to_amp);
    let (theirs, _) = side("theirs.gp", &insert);
    let (_, expected) = side("both.gp", &|app| {
        switch_to_amp(app);
        insert(app);
    });
    let mut app = app(&ctx, &dir.0);
    let output = dir.0.join("merged.gp");
    app.open_merge(base.clone(), mine, theirs, output.clone(), &ctx);
    settle(&mut app, &ctx);
    assert!(exported(&mut app, &ctx, &dir.0) == expected, "the tab");
    save(&mut app, &ctx, &output);
    let mut opened = self::app(&ctx, &dir.0);
    open(&mut opened, &ctx, &output);
    assert!(exported(&mut opened, &ctx, &dir.0) == expected, "the file");
}

#[test]
fn a_change_goes_to_the_right_one_of_two_sounds_added_with_one_name() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("same-name");
    let path = dir.0.join("song.gp");
    copy_song(&path);
    let mut first = app(&ctx, &dir.0);
    open(&mut first, &ctx, &path);
    // Two of the same name and program: the first stays clean, the change is to the second.
    first.add_track_sound(0, Some("Lead"));
    first.add_track_sound(0, Some("Lead"));
    set_amp(&mut first);
    command(
        &mut first,
        "set_sound_switch track=1 measure=1 position=500 sound=3",
    );
    let expected = exported(&mut first, &ctx, &dir.0);
    save(&mut first, &ctx, &path);

    let mut second = app(&ctx, &dir.0);
    open(&mut second, &ctx, &path);
    assert!(exported(&mut second, &ctx, &dir.0) == expected);
    let song = second.document().unwrap().song();
    let names = song.sound_entries(TrackIndex::new(0)).into_iter();
    let names: Vec<String> = names.map(|entry| entry.name).collect();
    assert_eq!(names[1..], ["Lead", "Lead 2"]);
}

#[test]
fn a_score_view_follows_its_tracks_through_saves_and_merges() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("views");
    let base = dir.0.join("base.gp");
    let mut app = app(&ctx, &dir.0);
    copy_song(&base);
    open(&mut app, &ctx, &base);
    command(&mut app, "insert_track track=2");
    command(&mut app, "rename_track track=2 name=Lead");
    command(&mut app, "set_score_view view=1 name=Solo tracks=2:tab");
    save(&mut app, &ctx, &base);
    let lead = |name: &str, staves| (name.to_owned(), vec![("Lead".to_owned(), staves)]);

    // One adds a track above; the other changes the view.
    let side = |name: &str, lines: &[&str]| {
        let mut app = self::app(&ctx, &dir.0);
        open(&mut app, &ctx, &base);
        assert_eq!(views(&app), [lead("Solo", "tab")]);
        for line in lines {
            command(&mut app, line);
        }
        let path = dir.0.join(name);
        save(&mut app, &ctx, &path);
        path
    };
    let above = ["insert_track track=1", "rename_track track=1 name=Voice"];
    let added = side("added.gp", &above);
    let changed = side(
        "changed.gp",
        &["set_score_view view=1 name=Everything tracks=2:both"],
    );
    let untouched = side("untouched.gp", &["set_tempo tempo=99"]);
    for (mine, theirs, expected) in [
        (&added, &untouched, lead("Solo", "tab")),
        (&untouched, &added, lead("Solo", "tab")),
        (&added, &changed, lead("Everything", "both")),
        (&changed, &added, lead("Everything", "both")),
    ] {
        let mut app = self::app(&ctx, &dir.0);
        let output = dir.0.join("merged.gp");
        app.open_merge(
            base.clone(),
            mine.clone(),
            theirs.clone(),
            output.clone(),
            &ctx,
        );
        settle(&mut app, &ctx);
        let info = app.merge_info().unwrap();
        assert!(info.conflicts.is_empty(), "{:?}", info.conflicts);
        assert_eq!(views(&app), std::slice::from_ref(&expected));
        save(&mut app, &ctx, &output);
        let mut opened = self::app(&ctx, &dir.0);
        open(&mut opened, &ctx, &output);
        assert_eq!(views(&opened), [expected]);
    }
}

#[test]
fn a_share_link_carries_the_sound_the_views_and_the_video() {
    use super::media::{MediaState, VideoLink};
    use super::share_dialog::{ShareBuild, ShareDialog, link_payload};

    let ctx = egui::Context::default();
    let dir = TempDir::new("shared");
    let path = dir.0.join("song.gp");
    copy_song(&path);
    let mut sender = app(&ctx, &dir.0);
    open(&mut sender, &ctx, &path);
    set_amp(&mut sender);
    set_reverb(&mut sender);
    command(&mut sender, "rename_track track=1 name=Lead");
    command(&mut sender, "insert_track track=1");
    command(&mut sender, "rename_track track=1 name=Voice");
    command(&mut sender, "set_score_view view=1 name=Solo tracks=2:tab");
    let videos = vec![VideoLink {
        video: "aB3_dE5-gH7".to_owned(),
        title: String::new(),
        offset_micros: 1_500_000,
    }];
    let state = MediaState {
        videos: videos.clone(),
        ..MediaState::default()
    };
    let state = Some(state.to_json());
    sender.apply_command(Command::SetSongMedia { state }, false);
    let heard = exported(&mut sender, &ctx, &dir.0);
    let solo = [("Solo".to_owned(), vec![("Lead".to_owned(), "tab")])];
    assert_eq!(views(&sender), solo);

    // The whole song, then without the empty track above the one the view shows.
    for keep_voice in [true, false] {
        sender.share_link_active(&ctx);
        settle(&mut sender, &ctx);
        if let Some(ShareDialog::Make(make)) = &mut sender.share_dialog {
            make.options.tracks = vec![keep_voice, true];
        }
        sender.share_options_changed(&ctx);
        settle(&mut sender, &ctx);
        let Some(ShareDialog::Make(make)) = &sender.share_dialog else {
            panic!("the link's window");
        };
        let ShareBuild::Ready { url, .. } = &make.build else {
            panic!("no link: {:?}", make.build);
        };
        let payload = link_payload(url).unwrap();

        let mut receiver = app(&ctx, &dir.0);
        let imported = gscore_io::import_shared_bytes(&payload).unwrap();
        receiver.open_shared("Shared.gp".into(), imported, &ctx);
        settle(&mut receiver, &ctx);
        let saved = dir.0.join(format!("shared-{keep_voice}.gp"));
        // As it opens, then saved and opened again.
        for step in ["opened", "saved"] {
            let context = format!("{step}, with the empty track: {keep_voice}");
            let song = receiver.document().unwrap().song();
            assert_eq!(song.track_count(), if keep_voice { 2 } else { 1 });
            let media = MediaState::of_song(song).unwrap();
            assert_eq!(media.videos, videos, "{context}");
            assert_eq!(views(&receiver), solo, "{context}");
            assert!(exported(&mut receiver, &ctx, &dir.0) == heard, "{context}");
            if step == "opened" {
                save(&mut receiver, &ctx, &saved);
                receiver = app(&ctx, &dir.0);
                open(&mut receiver, &ctx, &saved);
            }
        }
    }
}

/// Settings of an older Guitar Pro that a `.gp` file has no place for are named once: with
/// the first save, not with the next one or after opening the new file.
#[test]
fn what_an_old_songs_first_save_leaves_out_is_said_once() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("old-format");
    let source = dir.0.join("source.gp");
    copy_song(&source);
    let plain = gscore_session::open(&source).unwrap().song;
    let old = gscore_model::testing::with_old_sound(&plain);
    let gp5 = dir.0.join("old.gp5");
    let (bytes, _) = gscore_session::export_bytes(&old, gscore_session::FileFormat::Gp5).unwrap();
    std::fs::write(&gp5, bytes).unwrap();
    let mut app = app(&ctx, &dir.0);
    open(&mut app, &ctx, &gp5);
    let path = dir.0.join("new.gp");
    let note = "Not kept: equalizers, humanize";
    save(&mut app, &ctx, &path);
    assert_eq!(
        app.status.as_deref(),
        Some(format!("Saved new.gp. {note}").as_str())
    );
    let listed = |app: &GuitarScoreApp| {
        let latest = app.inbox.latest().map(|message| message.text.clone());
        latest.is_some_and(|text| text == format!("new.gp: {note}"))
    };
    assert!(listed(&app));
    save(&mut app, &ctx, &path);
    assert_eq!(app.status.as_deref(), Some("Saved new.gp"));
    let again = dir.0.join("again.gp");
    open(&mut app, &ctx, &path);
    save(&mut app, &ctx, &again);
    assert_eq!(app.status.as_deref(), Some("Saved again.gp"));
}

#[test]
fn sounds_keep_their_settings_and_pins_whichever_way_one_is_deleted_or_moved() {
    let ctx = egui::Context::default();
    let dir = TempDir::new("sound-list");
    let path = dir.0.join("song.gp");
    copy_song(&path);
    let trims = |app: &GuitarScoreApp| -> Vec<Option<f32>> {
        let sounds = app.tabs[app.active].track_sounds(0);
        (0..sounds.sound_count())
            .map(|index| sounds.sound(index).unwrap().trim_db)
            .collect()
    };
    // Typed into the palette, and from a window.
    for window in [false, true] {
        let mut app = app(&ctx, &dir.0);
        open(&mut app, &ctx, &path);
        app.add_track_sound(0, Some("Lead"));
        app.add_track_sound(0, Some("Solo"));
        let mut sounds = app.tabs[app.active].track_sounds(0);
        for (index, trim) in [1.0, 2.0, 3.0].into_iter().enumerate() {
            let mut sound = sounds.sound(index).unwrap();
            sound.trim_db = Some(trim);
            sounds.set_sound(index, &sound);
        }
        app.apply_command(
            Command::SetTrackSound {
                track: TrackIndex::new(0),
                state: sounds.json(),
            },
            false,
        );
        let active = app.active;
        app.tabs[active].set_selected_sound(0, 2);
        let _ = app.tabs[active].sound_pins.insert(0, 2);
        let run = |app: &mut GuitarScoreApp, line: &str| {
            if window {
                let command = gscore_edit::parse_line(line).unwrap().unwrap();
                app.run_command_from_window(command).unwrap();
            } else {
                command(app, line);
            }
        };

        run(&mut app, "delete_track_sound track=1 sound=1");
        assert_eq!(trims(&app), [Some(2.0), Some(3.0)]);
        assert_eq!(app.tabs[active].selected_sound(0), 1, "still Solo");
        assert_eq!(app.tabs[active].pinned_sound(0), Some(1), "still Solo");

        run(&mut app, "move_track_sound track=1 sound=2 to=1");
        assert_eq!(trims(&app), [Some(3.0), Some(2.0)]);
        assert_eq!(app.tabs[active].selected_sound(0), 0);
        assert_eq!(app.tabs[active].pinned_sound(0), Some(0));

        run(&mut app, "delete_track_sound track=1 sound=1");
        assert_eq!(app.tabs[active].pinned_sound(0), None, "its sound is gone");
    }
}

/// A frame at `time` with the pointer, moved a little, on `choice` in the first track's list, or
/// on none.
fn hover(
    app: &mut GuitarScoreApp,
    ctx: &egui::Context,
    time: f64,
    on: Option<(&super::tone_picker::PickerChoice, Option<usize>)>,
) {
    hover_at(app, ctx, time, egui::pos2(time as f32, 0.0), on);
}

/// The same with the pointer at `at`.
fn hover_at(
    app: &mut GuitarScoreApp,
    ctx: &egui::Context,
    time: f64,
    at: egui::Pos2,
    on: Option<(&super::tone_picker::PickerChoice, Option<usize>)>,
) {
    let input = egui::RawInput {
        time: Some(time),
        events: vec![egui::Event::PointerMoved(at)],
        ..egui::RawInput::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        if let Some((choice, sound)) = on {
            super::tone_hover::note_choice(ui.ctx(), choice, sound);
            app.take_hovered_tone(ui.ctx(), 0);
        }
        app.step_tone_hover(ui.ctx());
    });
    // Nothing draws these.
    output.textures_delta.clear();
}

#[test]
fn a_tone_the_pointer_rests_on_is_heard_without_an_edit() {
    use super::tone_picker::PickerChoice;
    let ctx = egui::Context::default();
    let dir = TempDir::new("tone-hover");
    let path = dir.0.join("song.gp");
    copy_song(&path);
    let mut app = app(&ctx, &dir.0);
    open(&mut app, &ctx, &path);
    app.add_track_sound(0, Some("Lead"));
    app.tabs[app.active].set_selected_sound(0, 0);
    app.sync_song_sound();
    let song = app.document().unwrap().song().clone();
    let chain = |app: &GuitarScoreApp, sound: usize| {
        let chains = app.playback.monitor_chains(0);
        let chain = chains.iter().find(|chain| chain.sound == sound);
        chain.map(|chain| chain.setting.blocks.clone())
    };
    let state = |app: &GuitarScoreApp| {
        let tab = &app.tabs[app.active];
        let editor = tab.document.editor();
        (
            editor.revision(),
            editor.last_undo_id(),
            tab.tone_choice.clone(),
            tab.tone_basis.clone(),
            tab.sound_selection.clone(),
            tab.document
                .song()
                .track_sound(TrackIndex::new(0))
                .unwrap()
                .program,
        )
    };
    let electric: Vec<_> = crate::tone_library::all()
        .iter()
        .filter(|tone| tone.tone.kind == gscore_play::StringKind::Electric)
        .map(|tone| {
            let choice = PickerChoice::BuiltIn(tone.name.clone());
            (choice, &tone.tone.chain.blocks)
        })
        .collect();
    let (first, first_chain) = &electric[0];
    let mut others = electric.iter();
    let (second, second_chain) = others.find(|(_, chain)| chain != first_chain).unwrap();

    // Stopped, resting on a row does nothing.
    app.playback.follow_song(&song).unwrap();
    let (own, own_lead, before) = (chain(&app, 0), chain(&app, 1), state(&app));
    hover(&mut app, &ctx, 1.0, Some((first, None)));
    hover(&mut app, &ctx, 2.0, Some((first, None)));
    assert!(chain(&app, 0) == own);

    app.playback.play_pause(&song, None).unwrap();
    settle(&mut app, &ctx);
    app.playback.test_advance(100);
    let at = app.playback.position();
    // Not while the pointer only passes.
    hover(&mut app, &ctx, 3.0, Some((first, None)));
    hover(&mut app, &ctx, 3.1, Some((first, None)));
    assert_eq!(chain(&app, 0), own);
    hover(&mut app, &ctx, 3.4, Some((first, None)));
    assert_eq!(chain(&app, 0).as_ref(), Some(*first_chain));
    assert_eq!(chain(&app, 1), own_lead, "the other sound");
    // A frame's own look at the song does not take it back.
    app.sync_song_sound_if_changed();
    hover(&mut app, &ctx, 3.5, Some((first, None)));
    assert_eq!(chain(&app, 0).as_ref(), Some(*first_chain));
    // The next row: the one before until it is heard. This one is for the other sound.
    hover(&mut app, &ctx, 3.6, Some((second, Some(1))));
    assert_eq!(chain(&app, 0).as_ref(), Some(*first_chain));
    hover(&mut app, &ctx, 4.0, Some((second, Some(1))));
    assert_eq!(chain(&app, 0), own);
    assert_eq!(chain(&app, 1).as_ref(), Some(*second_chain));
    // Away from the list everything is as it was, and it played on.
    hover(&mut app, &ctx, 4.1, None);
    assert_eq!((chain(&app, 0), chain(&app, 1)), (own.clone(), own_lead));
    assert_eq!(state(&app), before);
    assert_eq!(app.playback.position(), at);
    assert_eq!(app.playback.state(), gscore_play::PlayState::Playing);

    // Scrolling moves the rows under a pointer that stands still: silent until it moves.
    let still = egui::pos2(50.0, 50.0);
    hover_at(&mut app, &ctx, 4.2, still, Some((first, None)));
    hover_at(&mut app, &ctx, 4.6, still, Some((first, None)));
    assert_eq!(chain(&app, 0).as_ref(), Some(*first_chain));
    hover_at(&mut app, &ctx, 4.7, still, Some((second, None)));
    assert_eq!(chain(&app, 0), own, "scrolled away");
    hover_at(&mut app, &ctx, 5.5, still, Some((second, None)));
    assert_eq!(chain(&app, 0), own);
    let moved = egui::pos2(51.0, 50.0);
    hover_at(&mut app, &ctx, 5.6, moved, Some((second, None)));
    hover_at(&mut app, &ctx, 6.0, moved, Some((second, None)));
    assert_eq!(chain(&app, 0).as_ref(), Some(*second_chain));
    hover(&mut app, &ctx, 6.1, None);
    assert_eq!(chain(&app, 0), own);

    // Chosen, it stays, and leaving the row changes nothing.
    hover(&mut app, &ctx, 7.0, Some((first, None)));
    hover(&mut app, &ctx, 7.4, Some((first, None)));
    app.choose_sound(0, first.clone());
    let chosen = state(&app);
    assert_ne!(chosen.0, before.0);
    hover(&mut app, &ctx, 7.5, Some((first, None)));
    hover(&mut app, &ctx, 7.6, None);
    assert_eq!(chain(&app, 0).as_ref(), Some(*first_chain));
    assert_eq!(state(&app), chosen);
    // Pausing ends it too.
    hover(&mut app, &ctx, 8.0, Some((second, None)));
    hover(&mut app, &ctx, 8.4, Some((second, None)));
    assert_eq!(chain(&app, 0).as_ref(), Some(*second_chain));
    let song = app.document().unwrap().song().clone();
    app.playback.play_pause(&song, None).unwrap();
    hover(&mut app, &ctx, 8.5, Some((second, None)));
    assert_eq!(chain(&app, 0).as_ref(), Some(*first_chain));
    assert_eq!(app.notice, None);
}

#[test]
fn a_program_the_pointer_rests_on_is_heard_and_given_back() {
    use super::tone_picker::PickerChoice;
    let ctx = egui::Context::default();
    let dir = TempDir::new("program-hover");
    let path = dir.0.join("song.gp");
    copy_song(&path);
    let mut app = app(&ctx, &dir.0);
    open(&mut app, &ctx, &path);
    app.set_track_engine(0, gscore_play::TrackEngine::SoundFont);
    let song = app.document().unwrap().song().clone();
    let own = song.track_sound(TrackIndex::new(0)).unwrap().program;
    app.playback.play_pause(&song, None).unwrap();
    settle(&mut app, &ctx);
    let played = |app: &GuitarScoreApp| {
        let sequence = app.playback.sequence().unwrap();
        sequence.performance.tracks[0].sound.program
    };
    assert_eq!(played(&app), own);
    let organ = PickerChoice::Program(19);
    hover(&mut app, &ctx, 1.0, Some((&organ, None)));
    hover(&mut app, &ctx, 1.4, Some((&organ, None)));
    assert_eq!(played(&app), 19);
    hover(&mut app, &ctx, 1.5, None);
    assert_eq!(played(&app), own);
    let now = app.document().unwrap().song();
    assert_eq!(now.track_sound(TrackIndex::new(0)).unwrap().program, own);
}

/// In the whole app, frame after frame, for each of the track's sounds: what the lists show
/// stays the song's own sound, so no list scrolls away under the pointer; playback keeps the
/// tone it was given, and plays on, also when the row is chosen.
#[test]
fn a_tone_stays_heard_and_its_list_still_while_the_pointer_rests_on_it() {
    use egui_kittest::kittest::Queryable;
    type App<'a> = egui_kittest::Harness<'a, GuitarScoreApp>;
    let electric = Some(gscore_play::TrackEngine::Modelled(
        gscore_play::StringKind::Electric,
    ));
    let soundfont = Some(gscore_play::TrackEngine::SoundFont);
    // As it comes; played by electric strings without a tone; by the SoundFont.
    let engines = [None, electric, soundfont];
    for (engine, edited) in engines.into_iter().flat_map(|e| [(e, 0), (e, 1)]) {
        let dir = TempDir::new("tone-hover-app");
        let path = dir.0.join("song.gp");
        copy_song(&path);
        let mut harness: App<'_> = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .build_eframe(|cc| {
                let ctx = &cc.egui_ctx;
                let mut app = app(ctx, &dir.0);
                open(&mut app, ctx, &path);
                switch_to_amp(&mut app);
                let active = app.active;
                app.tabs[active].set_selected_sound(0, edited);
                if let Some(engine) = engine {
                    app.set_track_engine(0, engine);
                }
                app.sync_song_sound();
                let song = app.document().unwrap().song().clone();
                app.playback.play_pause(&song, None).unwrap();
                settle(&mut app, ctx);
                app
            });
        harness.run_steps(4);
        // The panel shows the sound at the cursor first.
        let active = harness.state().active;
        harness.state_mut().tabs[active].set_selected_sound(0, edited);
        harness.run_steps(4);
        assert_eq!(harness.state().tabs[active].selected_sound(0), edited);
        let what = format!("{engine:?}, sound {edited}");
        let rows = |harness: &App<'_>| harness.state().sound_rows(0);
        let playing =
            |harness: &App<'_>| harness.state().playback.state() == gscore_play::PlayState::Playing;
        let given = |harness: &App<'_>| {
            let app = harness.state();
            let mut chains = Vec::new();
            for chain in app.playback.monitor_chains(0) {
                chains.push((chain.sound, chain.setting.blocks));
            }
            (chains, app.playback.sequence().cloned())
        };
        let place = |harness: &App<'_>, label: &str| {
            let node = harness.query_all_by_label(label).next();
            node.map(|node| node.rect())
        };
        // The pointer is drawn as a loudspeaker while another sound is heard.
        let loudspeaker = |harness: &App<'_>| {
            harness.output().platform_output.cursor_icon == egui::CursorIcon::None
        };
        let before = rows(&harness);
        let own = given(&harness);
        assert!(!loudspeaker(&harness), "{what}");
        // The rows in view of the list, which shows eight.
        let title = harness.query_all_by_label_contains("TONE PRESETS").next();
        let top = title.expect("the list's title").rect().bottom();
        let in_view = egui::Rangef::new(top + 40.0, top + 180.0);
        let mut heard = None;
        for row in before.iter().filter(|row| !row.selected) {
            let now = place(&harness, &row.label);
            let Some(rect) = now.filter(|rect| in_view.contains(rect.center().y)) else {
                continue;
            };
            // Beside its loudspeaker the row is silent.
            harness.hover_at(rect.center());
            harness.run_steps(12);
            assert!(given(&harness) == own, "{what}: {} is only read", row.label);
            harness.hover_at(rect.right_center() - egui::vec2(12.0, 0.0));
            for _ in 0..8 {
                harness.step();
                assert!(playing(&harness), "{what}: {} stops it", row.label);
            }
            let first = given(&harness);
            for _ in 0..12 {
                harness.step();
                assert_eq!(loudspeaker(&harness), first != own, "{what}: {}", row.label);
                assert!(playing(&harness), "{what}: {} stops it", row.label);
                assert!(given(&harness) == first, "{what}: {} goes", row.label);
                assert_eq!(rows(&harness), before, "{what}: {}", row.label);
                assert_eq!(place(&harness, &row.label), Some(rect), "{what}");
            }
            if first != own {
                heard = Some((rect, row.label.clone()));
            }
        }
        let (rect, label) = heard.unwrap_or_else(|| panic!("{what}: nothing was heard"));
        harness.hover_at(egui::pos2(600.0, 500.0));
        harness.run_steps(3);
        assert!(given(&harness) == own, "{what}");
        assert!(!loudspeaker(&harness), "{what}: away from the list");
        assert!(playing(&harness), "{what}");
        // Chosen, it plays on too.
        assert_eq!(place(&harness, &label), Some(rect));
        harness.drag_at(rect.center());
        harness.step();
        harness.drop_at(rect.center());
        harness.run_steps(3);
        assert!(rows(&harness) != before, "{what}: {label} is chosen");
        assert!(
            !loudspeaker(&harness),
            "{what}: {label} is the song's own now"
        );
        assert!(playing(&harness), "{what}: choosing {label} stops it");
    }
}

/// Tracks moved, copied, removed and added (and all of it undone) while the song plays, or
/// is paused: it goes on where it is, each track with its own sound.
#[test]
fn playback_goes_on_when_the_tracks_change() {
    use gscore_play::PlayState;
    let ctx = egui::Context::default();
    let dir = TempDir::new("tracks");
    let path = dir.0.join("song.gp");
    copy_song(&path);
    let mut app = app(&ctx, &dir.0);
    open(&mut app, &ctx, &path);
    let track = TrackIndex::new;
    let copy = Command::DuplicateTrack { track: track(0) };
    app.apply_command(copy.clone(), false);
    // Only the first of the two has the amp.
    set_amp(&mut app);
    let amp_on = |app: &GuitarScoreApp, track: usize| {
        let chains = app.playback.monitor_chains(track);
        chains[0].setting.blocks[0].drive == 0.9
    };
    let song = app.document().unwrap().song().clone();
    app.playback.play_pause(&song, None).unwrap();
    settle(&mut app, &ctx);
    app.playback.set_fixed_tempo(&song, Some(90)).unwrap();
    for state in [PlayState::Playing, PlayState::Paused] {
        if state == PlayState::Paused {
            let song = app.document().unwrap().song().clone();
            app.playback.play_pause(&song, None).unwrap();
        }
        app.playback.test_advance(700);
        let at = app.playback.position();
        assert!(at > 0);
        let check = |app: &mut GuitarScoreApp, what: &str, amp: usize| {
            assert_eq!(app.notice, None, "{what}");
            assert_eq!(app.playback.state(), state, "{what}");
            assert_eq!(app.playback.position(), at, "{what}");
            assert_eq!(app.playback.fixed_tempo(), Some(90), "{what}");
            let song = app.document().unwrap().song().clone();
            assert_eq!(app.playback.plays_song(&song), Some(Ok(())), "{what}");
            for track in 0..song.track_count() {
                assert_eq!(amp_on(app, track), track == amp, "{what}: {track}");
            }
        };
        let (from, to) = (track(0), track(1));
        app.apply_command(Command::MoveTrack { from, to }, false);
        check(&mut app, "moved", 1);
        app.apply_command(copy.clone(), false);
        check(&mut app, "copied", 2);
        app.apply_command(Command::DeleteTrack { track: track(0) }, false);
        check(&mut app, "removed", 1);
        for (what, amp) in [("copy back", 2), ("copy undone", 1), ("move undone", 0)] {
            app.perform_action(
                gscore_edit::Action::Plain(gscore_edit::ActionId::Undo),
                &ctx,
            );
            check(&mut app, what, amp);
        }
    }
    // Stopped, it stays stopped.
    app.playback.stop().unwrap();
    let (from, to) = (track(0), track(1));
    app.apply_command(Command::MoveTrack { from, to }, false);
    assert_eq!(app.playback.state(), PlayState::Stopped);
}
