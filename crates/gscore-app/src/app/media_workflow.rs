//! Workflows of a linked recording across crates: a song (`gscore-edit`) is rendered to a
//! real file and decoded and matched again (`gscore-audio`) by the real workers, while the
//! person goes on working, then saved and opened (`gscore-session`) and played along with
//! (`gscore-play`).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::media::{MediaPoint, MediaState};
use super::media_recording::SyncOrigin;
use super::{Document, GuitarScoreApp, Keymap, Settings};
use gscore_edit::Command;
use gscore_model::{
    BeatIndex, BeatPosition, Fret, MeasureIndex, Song, StaffIndex, StringNumber, TrackIndex,
    VoiceIndex, testing,
};

/// A song of `bars` bars, each with a note of its own.
fn tune(bars: usize) -> Song {
    let mut song = testing::song(&[testing::GUITAR_6], bars).unwrap();
    for bar in 0..bars {
        let at = BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(bar),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        };
        let string = StringNumber::new(u8::try_from(bar % 3 + 1).unwrap()).unwrap();
        let fret = Fret::new(u8::try_from(bar * 3 % 11).unwrap()).unwrap();
        let _ = song.set_note(at, string, fret).unwrap();
    }
    song
}

/// Renders `song` into `path`, as a band would record it.
fn record(song: &Song, path: &Path) {
    let sequence = gscore_play::Sequence::new(song, None).unwrap();
    let bank = gscore_audio::SoundBank::from_bytes(&gscore_audio::testing::sine_soundfont("Sine"))
        .unwrap();
    let mut wav = Vec::new();
    gscore_audio::write_wav_at(&mut wav, &sequence, &bank, 22_050).unwrap();
    std::fs::write(path, wav).unwrap();
}

struct Desk {
    ctx: egui::Context,
    app: GuitarScoreApp,
    dir: PathBuf,
}

impl Desk {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("gscore-media-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = egui::Context::default();
        let app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            Keymap::default(),
            None,
            Settings::default(),
            None,
        );
        Desk { ctx, app, dir }
    }

    /// Opens `song` in a tab of its own, linked to `recording` with `points`.
    fn open(&mut self, name: &str, song: &Song, recording: &Path, points: Vec<MediaPoint>) {
        self.app.push_tab(Document::new(
            self.dir.join(name),
            song.clone(),
            gscore_session::FileFormat::Gp,
        ));
        self.app.use_picked_recording(recording.to_path_buf());
        if !points.is_empty() {
            self.place(self.app.active, points);
        }
    }

    fn media(&self, tab: usize) -> MediaState {
        MediaState::of_song(self.app.tabs[tab].document.song()).unwrap()
    }

    fn place(&mut self, tab: usize, points: Vec<MediaPoint>) {
        let state = MediaState {
            points,
            ..self.media(tab)
        };
        let _ = self.app.tabs[tab]
            .document
            .editor_mut()
            .execute_command_merged(
                Command::SetSongMedia {
                    state: Some(state.to_json()),
                },
                false,
            )
            .unwrap();
    }

    /// Shows `tab`, as a click on it does, for one frame.
    fn show(&mut self, tab: usize) {
        self.app.active = tab;
        self.frame();
    }

    fn frame(&mut self) {
        self.app.handle_events(&self.ctx);
        self.app.sync_recording(&self.ctx);
    }

    /// Frames until every worker has answered.
    fn settle(&mut self) {
        let started = crate::Instant::now();
        self.frame();
        while self.app.is_busy() {
            assert!(started.elapsed() < Duration::from_secs(60), "timed out");
            std::thread::sleep(Duration::from_millis(2));
            self.frame();
        }
        self.frame();
    }

    fn sync(&mut self) {
        self.app.sync_automatically(&self.ctx, SyncOrigin::Manual);
        assert!(self.app.syncing());
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn by_hand(measure: usize, media_micros: i64) -> MediaPoint {
    MediaPoint {
        measure,
        beat: 0,
        occurrence: 0,
        media_micros,
        auto: false,
    }
}

#[test]
fn a_sync_finds_the_bars_and_they_survive_saving_and_opening() {
    let mut desk = Desk::new("saved");
    let song = tune(5);
    let recording = desk.dir.join("take.wav");
    record(&song, &recording);
    desk.open("song.gp", &song, &recording, Vec::new());
    // Decoded, then synced without being asked.
    desk.settle();
    let synced = desk.media(0);
    assert_eq!(synced.points.len(), 5);
    let path = desk.dir.join("song.gp");
    assert!(desk.app.save_close.begin(desk.app.tabs[0].id, None));
    desk.app.start_save(path.clone(), false, &desk.ctx);
    desk.settle();
    assert!(
        !desk.app.tabs[0].document.is_dirty(),
        "{:?}",
        desk.app.notice
    );
    desk.app.tabs.clear();
    desk.app.open(path, &desk.ctx);
    desk.settle();
    assert_eq!(desk.media(0), synced);
    assert!(desk.app.loaded_recording().is_some());
    // Bars are two seconds long, in the recording as in the score.
    for (bar, point) in synced.points.iter().enumerate() {
        let expected = i64::try_from(bar).unwrap() * 2_000_000;
        assert!((point.media_micros - expected).abs() < 60_000, "{point:?}");
    }
}

#[test]
fn a_sync_goes_to_the_song_it_was_started_for() {
    let mut desk = Desk::new("other-tab");
    let song = tune(5);
    let recording = desk.dir.join("take.wav");
    record(&song, &recording);
    // Two versions of a song share the recording; the second was synced by hand.
    let placed = vec![by_hand(0, 0), by_hand(2, 4_100_000)];
    desk.open("first.gp", &song, &recording, vec![by_hand(0, 0)]);
    desk.settle();
    desk.open("second.gp", &tune(3), &recording, placed.clone());
    desk.show(0);
    desk.settle();
    desk.sync();
    desk.show(1);
    desk.settle();
    assert_eq!(desk.media(1).points, placed, "the other song's stay");
    assert_eq!(desk.media(0).points.len(), 5, "its own song has them");
}

#[test]
fn switching_songs_back_and_forth_reports_no_failure() {
    let mut desk = Desk::new("back-and-forth");
    let song = tune(30);
    let (one, two) = (desk.dir.join("one.wav"), desk.dir.join("two.wav"));
    record(&song, &one);
    std::fs::copy(&one, &two).unwrap();
    desk.open("first.gp", &song, &one, vec![by_hand(0, 0)]);
    desk.open("second.gp", &song, &two, vec![by_hand(0, 0)]);
    // The first song's decode is given up and started again before it could answer.
    for tab in [0, 1, 0] {
        desk.show(tab);
    }
    desk.settle();
    assert_eq!(desk.app.notice, None);
    assert_eq!(desk.app.recording.error, None);
    assert!(desk.app.loaded_recording().is_some());
    // The same for a sync asked for twice.
    desk.sync();
    desk.sync();
    desk.settle();
    assert_eq!(desk.app.notice, None);
    assert_eq!(desk.media(0).points.len(), 30);
}

#[test]
fn a_bar_placed_during_a_sync_stays_where_it_was_put() {
    let mut desk = Desk::new("placed-meanwhile");
    let song = tune(5);
    let recording = desk.dir.join("take.wav");
    record(&song, &recording);
    desk.open("song.gp", &song, &recording, vec![by_hand(0, 0)]);
    desk.settle();
    desk.sync();
    let mine = by_hand(2, 4_030_000);
    desk.place(0, vec![by_hand(0, 0), mine]);
    desk.settle();
    let points = desk.media(0).points;
    let bar = points.iter().find(|point| point.measure == 2).unwrap();
    assert!(!bar.auto, "{points:?}");
    assert!((bar.media_micros - mine.media_micros).abs() < 60_000);
    assert_eq!(points.len(), 5, "{points:?}");
}

#[test]
fn a_bar_deleted_during_a_sync_gets_no_marker() {
    let mut desk = Desk::new("deleted-meanwhile");
    let song = tune(5);
    let recording = desk.dir.join("take.wav");
    record(&song, &recording);
    desk.open("song.gp", &song, &recording, vec![by_hand(0, 0)]);
    desk.settle();
    desk.sync();
    let _ = desk.app.tabs[0]
        .document
        .editor_mut()
        .execute_command(Command::DeleteMeasure {
            measure: MeasureIndex::new(4),
        })
        .unwrap();
    desk.settle();
    let points = desk.media(0).points;
    assert!(points.iter().all(|point| point.measure < 4), "{points:?}");
    let song = desk.app.tabs[0].document.song();
    let sequence = gscore_play::Sequence::new(song, None).unwrap();
    let sync = desk.media(0).sync_points();
    assert!(gscore_play::MediaSync::new(song, &sequence, &sync).is_ok());
}

/// Where the recording is when each bar's first beat plays, in milliseconds.
fn bar_times(desk: &Desk) -> Vec<u64> {
    let song = desk.app.tabs[0].document.song();
    let sequence = gscore_play::Sequence::new(song, None).unwrap();
    let state = desk.media(0);
    let sync = gscore_play::MediaSync::new(song, &sequence, &state.sync_points()).unwrap();
    let bars = sequence.measures.iter();
    bars.map(|bar| sync.media_micros_at(bar.start) / 1000)
        .collect()
}

/// Bars inserted and deleted in a synced song: every other bar still plays where it was
/// placed in the recording, and undo brings everything back.
#[test]
fn the_markers_stay_with_their_bars_when_bars_come_and_go() {
    let mut desk = Desk::new("bars-edited");
    let song = tune(5);
    let recording = desk.dir.join("take.wav");
    record(&song, &recording);
    let placed: Vec<MediaPoint> = [0, 2_100_000, 4_300_000, 6_200_000, 8_500_000]
        .into_iter()
        .enumerate()
        .map(|(bar, micros)| by_hand(bar, micros))
        .collect();
    desk.open("song.gp", &song, &recording, placed.clone());
    desk.settle();
    assert_eq!(bar_times(&desk), [0, 2_100, 4_300, 6_200, 8_500]);
    let edit = |desk: &mut Desk, line: &str| {
        let command = gscore_edit::parse_line(line).unwrap().unwrap();
        desk.app.apply_command(command, false);
        assert_eq!(desk.app.notice, None, "{line}");
        desk.settle();
        assert_eq!(desk.app.notice, None, "{line}");
    };
    for (line, expected) in [
        // The new bar shares the time of the one before it.
        (
            "insert_measure measure=3",
            vec![0, 2_100, 3_200, 4_300, 6_200, 8_500],
        ),
        ("delete_measure measure=2", vec![0, 4_300, 6_200, 8_500]),
        ("delete_measure measure=1", vec![2_100, 4_300, 6_200, 8_500]),
        // In front the piece starts before the recording, by the bar's written two seconds.
        (
            "insert_measure measure=1",
            vec![0, 2_000, 4_100, 6_300, 8_200, 10_500],
        ),
    ] {
        edit(&mut desk, line);
        assert_eq!(bar_times(&desk), expected, "{line}");
        let _ = desk.app.tabs[0].document.editor_mut().undo().unwrap();
        assert_eq!(desk.media(0).points, placed, "undone: {line}");
    }
}

/// A recording is right and the tab gets corrected: with a few markers placed by hand,
/// deleting a bar that has one leaves the bars before it, and the start, where they were.
#[test]
fn deleting_a_bar_with_a_marker_leaves_the_bars_before_it_in_place() {
    let mut desk = Desk::new("few-markers");
    let song = tune(5);
    let recording = desk.dir.join("take.wav");
    record(&song, &recording);
    let placed = vec![by_hand(0, 1_000_000), by_hand(3, 8_500_000)];
    desk.open("song.gp", &song, &recording, placed.clone());
    desk.settle();
    assert_eq!(bar_times(&desk), [1_000, 3_500, 6_000, 8_500, 11_000]);
    for (line, expected) in [
        // The piece still starts a second into the recording; its bars share the time up to
        // the next marker.
        ("delete_measure measure=1", [1_000, 4_750, 8_500, 12_250]),
        ("delete_measure measure=2", [1_000, 4_750, 8_500, 12_250]),
        ("delete_measure measure=4", [1_000, 3_500, 6_000, 8_500]),
    ] {
        let command = gscore_edit::parse_line(line).unwrap().unwrap();
        desk.app.apply_command(command, false);
        desk.settle();
        assert_eq!(desk.app.notice, None, "{line}");
        assert_eq!(bar_times(&desk), expected, "{line}");
        let _ = desk.app.tabs[0].document.editor_mut().undo().unwrap();
        assert_eq!(desk.media(0).points, placed, "undone: {line}");
    }
}

/// The only marker loses its place and editing goes on: that is said once, however often
/// the bars change and the marker fits for a moment. After a new sync it is said again.
/// A marker on a note inside a bar goes along with it when a beat is put in before it, and
/// stays at its time when the bar is pasted over; undo brings it back.
#[test]
fn a_marker_inside_a_bar_follows_its_note() {
    use gscore_edit::Selection;

    let mut desk = Desk::new("inside-a-bar");
    let mut song = testing::song(&[testing::GUITAR_6], 3).unwrap();
    let at = |bar, beat| BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(bar),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    let string = StringNumber::new(1).unwrap();
    // Bar 1 in eighths, the others in quarters.
    let (quarter, eighth) = (
        gscore_model::NoteValue::new(4, 0, None).unwrap(),
        gscore_model::NoteValue::new(8, 0, None).unwrap(),
    );
    for bar in 0..3 {
        let (count, length) = if bar == 0 { (8, eighth) } else { (4, quarter) };
        for beat in 0..count {
            let _ = song.insert_beat(at(bar, beat), length).unwrap();
            let fret = Fret::new(u8::try_from(beat).unwrap()).unwrap();
            let _ = song.set_note(at(bar, beat), string, fret).unwrap();
        }
        while song.beat(at(bar, count)).is_some() {
            let _ = song.delete_beat(at(bar, count)).unwrap();
        }
    }
    let recording = desk.dir.join("take.wav");
    record(&song, &recording);
    let mine = MediaPoint {
        beat: 2,
        ..by_hand(1, 3_010_000)
    };
    let placed = vec![by_hand(0, 0), by_hand(1, 2_000_000), mine];
    desk.open("song.gp", &song, &recording, placed.clone());
    desk.settle();
    let beat_of = |desk: &Desk| {
        let points = desk.media(0).points;
        let point = points
            .iter()
            .find(|point| point.media_micros == mine.media_micros);
        point.map(|point| (point.measure, point.beat))
    };

    let editor = desk.app.tabs[0].document.editor_mut();
    let insert = Command::InsertBeat {
        at: at(1, 1),
        duration: eighth,
    };
    let _ = editor.execute_command(insert).unwrap();
    assert_eq!(beat_of(&desk), Some((1, 3)));
    let editor = desk.app.tabs[0].document.editor_mut();
    assert_eq!(
        editor
            .song()
            .beat(at(1, 3))
            .unwrap()
            .notes()
            .next()
            .unwrap()
            .fret(),
        Fret::new(2)
    );
    let _ = editor.undo().unwrap();
    assert_eq!(desk.media(0).points, placed);

    // Bar 1's eighths over bar 2: the note of the marker is gone, its time is the fifth's.
    let bars = |bar| Selection::Measures {
        anchor: MeasureIndex::new(bar),
        focus: MeasureIndex::new(bar),
        track: Some(TrackIndex::new(0)),
    };
    let editor = desk.app.tabs[0].document.editor_mut();
    editor.set_selection(Some(bars(0)));
    editor.copy_selection().unwrap();
    editor.set_selection(Some(bars(1)));
    let _ = editor.paste_clipboard().unwrap();
    assert!(editor.song().beat(at(1, 7)).is_some(), "pasted");
    assert_eq!(beat_of(&desk), Some((1, 4)));
    let _ = desk.app.tabs[0].document.editor_mut().undo().unwrap();
    assert_eq!(desk.media(0).points, placed);
}

#[test]
fn a_sync_that_no_longer_fits_is_said_once_while_editing_goes_on() {
    let mut desk = Desk::new("said-once");
    let song = tune(5);
    let recording = desk.dir.join("take.wav");
    record(&song, &recording);
    // As a frame does it with a song that is played, but without a player.
    let hear = |desk: &mut Desk| {
        desk.settle();
        desk.app.sync_song_sound_if_changed();
        let song = desk.app.tabs[0].document.song().clone();
        desk.app.playback.follow_song(&song).unwrap();
        desk.app.tell_media_problem();
        desk.app.collect_notice();
    };
    let told = |desk: &Desk| {
        let messages = desk.app.inbox.messages();
        let told = messages.filter(|message| message.text.contains("own tempo"));
        told.count()
    };
    let second_pass = |measure| MediaPoint {
        occurrence: 1,
        ..by_hand(measure, 4_400_000)
    };
    desk.open("song.gp", &song, &recording, vec![second_pass(3)]);
    hear(&mut desk);
    assert_eq!(told(&desk), 1);
    desk.app.inbox.close();
    for (line, fits) in [
        ("insert_measure measure=1", false),
        ("insert_measure measure=1", false),
        ("delete_measure measure=2", false),
        // Its bar is played twice for a moment.
        ("set_repeat measure=5 start=true end=1 endings=0", true),
        ("set_repeat measure=5 start=false end=0 endings=0", false),
        ("delete_measure measure=1", false),
    ] {
        let command = gscore_edit::parse_line(line).unwrap().unwrap();
        desk.app.apply_command(command, false);
        hear(&mut desk);
        assert_eq!(desk.app.playback.media_sync().is_some(), fits, "{line}");
        assert_eq!(told(&desk), 1, "{line}");
        assert!(!desk.app.inbox.open, "{line} opened the list again");
    }
    desk.sync();
    hear(&mut desk);
    assert!(desk.app.playback.media_sync().is_some());
    desk.app.inbox.close();
    desk.place(0, vec![second_pass(3)]);
    hear(&mut desk);
    assert!(desk.app.inbox.open, "said again after a sync");
    assert_eq!(told(&desk), 1, "moved up, not repeated");
}

/// A marker on a repeat's second pass has no place once the repeat is gone: the others
/// still lead the score, and the marker is back with the repeat.
#[test]
fn a_marker_without_a_place_does_not_undo_the_sync() {
    let mut desk = Desk::new("repeat-removed");
    let mut song = tune(3);
    let bar = MeasureIndex::new(1);
    let _ = Command::SetRepeat {
        measure: bar,
        repeat: gscore_model::Repeat {
            start: true,
            end_repeats: Some(1),
            ..gscore_model::Repeat::default()
        },
    }
    .apply(&mut song)
    .unwrap();
    let recording = desk.dir.join("take.wav");
    record(&song, &recording);
    let second = MediaPoint {
        occurrence: 1,
        ..by_hand(1, 4_400_000)
    };
    let placed = vec![
        by_hand(0, 0),
        by_hand(1, 2_100_000),
        second,
        by_hand(2, 6_600_000),
    ];
    desk.open("song.gp", &song, &recording, placed);
    desk.settle();
    assert_eq!(bar_times(&desk), [0, 2_100, 4_400, 6_600]);
    let command = gscore_edit::parse_line("set_repeat measure=2 start=false end=0 endings=0");
    desk.app.apply_command(command.unwrap().unwrap(), false);
    desk.settle();
    assert_eq!(bar_times(&desk), [0, 2_100, 6_600]);
    let _ = desk.app.tabs[0].document.editor_mut().undo().unwrap();
    assert_eq!(bar_times(&desk), [0, 2_100, 4_400, 6_600]);
}

/// A song with a linked recording, a sound of its own and a mixer setting is edited and
/// lost in a crash: it comes back with all of them, moved along with its bars.
#[test]
fn a_song_restored_after_a_crash_still_has_its_recording_and_sounds() {
    let mut desk = Desk::new("crashed");
    let song = tune(5);
    let recording = desk.dir.join("take.wav");
    record(&song, &recording);
    let placed = (0..5).map(|bar| by_hand(bar, 2_000_000 * i64::try_from(bar).unwrap()));
    desk.open("song.gp", &song, &recording, placed.collect());
    desk.settle();
    let sound = r#"{"transpose":0,"performer":"Second guitar"}"#;
    let _ = desk.app.tabs[0]
        .document
        .editor_mut()
        .execute_command(Command::SetTrackSound {
            track: TrackIndex::new(0),
            state: Some(sound.to_owned()),
        })
        .unwrap();
    let path = desk.dir.join("song.gp");
    assert!(desk.app.save_close.begin(desk.app.tabs[0].id, None));
    desk.app.start_save(path.clone(), false, &desk.ctx);
    desk.settle();
    desk.app.tabs.clear();

    let recovery = desk.dir.join("recovery");
    desk.app.recovery_dir = Some(recovery.clone());
    desk.app.open(path, &desk.ctx);
    desk.settle();
    let edit = gscore_edit::parse_line("insert_measure measure=3").unwrap();
    desk.app.apply_command(edit.unwrap(), false);
    desk.settle();
    let document = &mut desk.app.tabs[0].document;
    assert!(document.record_changes().is_none());
    let left = document.song().clone();
    let sound = |song: &Song| {
        let track = song.track(TrackIndex::new(0)).unwrap();
        track.sound_state().map(str::to_owned)
    };
    assert!(sound(&left).is_some());
    desk.app.tabs.clear();

    let session = gscore_session::find_sessions(&recovery).remove(0);
    desk.app.start_recovery(session, &desk.ctx);
    desk.settle();
    let back = desk.app.tabs[0].document.song();
    assert_eq!(back.media_state(), left.media_state());
    assert_eq!(sound(back), sound(&left));
    assert!(back.notes().eq(left.notes()));
}

#[test]
fn a_diff_of_two_saved_songs_shows_the_marker_that_moved() {
    let mut desk = Desk::new("diff");
    let song = tune(5);
    let recording = desk.dir.join("take.wav");
    record(&song, &recording);
    let mut saved = Vec::new();
    for (name, micros) in [("old.gp", 4_000_000), ("new.gp", 4_500_000)] {
        let points = vec![by_hand(0, 0), by_hand(2, micros)];
        desk.open(name, &song, &recording, points);
        desk.settle();
        let path = desk.dir.join(name);
        let id = desk.app.tabs[desk.app.active].id;
        assert!(desk.app.save_close.begin(id, None));
        desk.app.start_save(path.clone(), false, &desk.ctx);
        desk.settle();
        desk.app.tabs.clear();
        desk.app.open(path, &desk.ctx);
        desk.settle();
        saved.push(desk.app.document().unwrap().song().clone());
        desk.app.tabs.clear();
    }
    let diff = gscore_model::diff(&saved[0], &saved[1]);
    let [media] = &diff.summaries[..] else {
        panic!("{:?}", diff.summaries);
    };
    assert_eq!(media.before, "sync marker bar 3: 0:04.000 by hand");
    assert_eq!(media.after, "sync marker bar 3: 0:04.500 by hand");
    // The text form for git shows it too.
    let line = (
        "sync marker bar 3".to_owned(),
        "0:04.500 by hand".to_owned(),
    );
    assert!(gscore_model::linked_media_lines(&saved[1]).contains(&line));
}
