//! Safe saving: backups, refusals, no leftovers, and that the saved file is the song.

// This whole crate is test code: failing loudly (panic, unwrap, indexing) is how tests
// report problems. clippy's in-test allowances only cover `#[test]` functions, not helpers.
#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use std::path::{Path, PathBuf};

use gscore_io::{FileFormat, import_guitar_pro_from_bytes};
use gscore_model::testing::{self, GUITAR_6};
use gscore_model::{MeasureIndex, Song, TrackColor, TrackIndex, differences, settings_differences};
use gscore_session::{
    Backup, SaveError, SaveOptions, backup_path, export_bytes, save, save_with_backup,
};

/// A fresh, empty directory for one test.
fn temp_dir(name: &str) -> PathBuf {
    // The clock can give two parallel tests the same time; the counter keeps
    // their folders apart.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let dir = std::env::temp_dir().join(format!(
        "gscore-save-{name}-{}-{nanos}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn song(relative: &str) -> Song {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative);
    import_guitar_pro_from_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .song
}

fn gp7() -> SaveOptions {
    SaveOptions {
        format: FileFormat::Gp,
        allow_losses: false,
    }
}

fn read_song(path: &Path) -> Song {
    import_guitar_pro_from_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .song
}

fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn saved_file_reads_back_as_the_same_song() {
    let dir = temp_dir("same");
    for file in [
        "basic/steel_guitar_dadgad.gp",
        "basic/ornaments.gpx",
        "basic/note_lengths.gp5",
    ] {
        let original = song(file);
        let target = dir.join("out.gp");
        let report = save(&original, &target, gp7()).unwrap();
        assert!(report.losses.is_empty(), "{file}");
        let reread = read_song(&target);
        assert_eq!(differences(&original, &reread), [], "{file}");
        assert_eq!(
            settings_differences(&original, &reread),
            [],
            "{file}: track settings did not survive"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// GP7 stores tremolo picking per beat: a chord with it on one note is a format limit
/// (the format-loss question), not a writer defect, and with the losses accepted the saved
/// file reads back with exactly those differences.
#[test]
fn tremolo_picking_on_one_note_of_a_chord_is_a_gp7_format_loss() {
    // A chord picked as a whole, or none of it, loses nothing.
    for picked in [0, 3] {
        let song = testing::chord_with_tremolo_notes(picked).unwrap();
        assert!(gscore_model::gp7_format_losses(&song).is_empty());
        assert!(gscore_session::save_bytes(&song, gp7()).is_ok());
    }
    let song = testing::chord_with_tremolo_notes(1).unwrap();
    match gscore_session::save_bytes(&song, gp7()) {
        Err(SaveError::Losses(losses)) => assert_eq!(losses.len(), 2, "{losses:?}"),
        other => panic!("expected the format-loss question, got {other:?}"),
    }
    let (bytes, losses) = gscore_session::save_bytes(
        &song,
        SaveOptions {
            format: FileFormat::Gp,
            allow_losses: true,
        },
    )
    .unwrap();
    assert_eq!(losses, gscore_model::gp7_format_losses(&song));
    let reread = import_guitar_pro_from_bytes(&bytes).unwrap().song;
    assert_eq!(differences(&song, &reread), losses);
}

#[test]
fn first_overwrite_keeps_the_original_as_backup() {
    let dir = temp_dir("backup");
    let target = dir.join("song.gp");
    let backup = backup_path(&target).unwrap();
    assert_eq!(backup, dir.join("song.gp.bak"));

    // A new file gets no backup.
    let report = save(&song("basic/steel_guitar_dadgad.gp"), &target, gp7()).unwrap();
    assert_eq!(report.backup, None);
    let original = std::fs::read(&target).unwrap();

    // The first overwrite copies the original.
    let report = save(&song("basic/ornaments.gp"), &target, gp7()).unwrap();
    assert_eq!(report.backup.as_deref(), Some(backup.as_path()));
    assert_eq!(std::fs::read(&backup).unwrap(), original);

    // Later overwrites keep that backup unchanged.
    let report = save(&song("basic/note_lengths.gp"), &target, gp7()).unwrap();
    assert_eq!(report.backup, None);
    assert_eq!(std::fs::read(&backup).unwrap(), original);
    assert_eq!(
        read_song(&target).title(),
        song("basic/note_lengths.gp").title()
    );

    // No temporary files are left behind.
    assert_eq!(file_names(&dir), ["song.gp", "song.gp.bak"]);
    std::fs::remove_dir_all(dir).unwrap();
}

fn testdata_bytes(relative: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata")
            .join(relative),
    )
    .unwrap()
}

#[test]
fn our_saves_carry_the_mark_and_other_files_do_not() {
    let bytes = gscore_io::export_to_bytes(&song("basic/ornaments.gp"), FileFormat::Gp).unwrap();
    assert!(gscore_io::written_by_guitarscore(&bytes));
    // The test files predate the mark (and some come from Guitar Pro itself).
    assert!(!gscore_io::written_by_guitarscore(&testdata_bytes(
        "basic/ornaments.gp"
    )));
    for not_ours in [&b""[..], b"PK\x03\x04 broken", b"FICHIER GUITAR PRO v5.00"] {
        assert!(!gscore_io::written_by_guitarscore(not_ours));
    }
}

#[test]
fn the_never_rule_leaves_no_backup_beside_the_file() {
    // Git's merge driver writes a temporary file in the working copy; a backup beside it
    // would stay behind as an untracked file.
    let dir = temp_dir("never");
    let target = dir.join(".merge_file_abc");
    std::fs::write(&target, testdata_bytes("basic/note_lengths.gp")).unwrap();
    let report =
        save_with_backup(&song("basic/ornaments.gp"), &target, gp7(), Backup::Never).unwrap();
    assert_eq!(report.backup, None);
    assert_eq!(file_names(&dir), [".merge_file_abc"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_app_backs_up_only_what_another_program_wrote() {
    let dir = temp_dir("other-program");
    let target = dir.join("song.gp");
    let backup = backup_path(&target).unwrap();
    let app_save = |relative: &str| {
        save_with_backup(&song(relative), &target, gp7(), Backup::OtherProgram).unwrap()
    };

    // A new file gets no backup.
    assert_eq!(app_save("basic/steel_guitar_dadgad.gp").backup, None);
    // Saving over our own file makes none either.
    assert_eq!(app_save("basic/ornaments.gp").backup, None);
    assert_eq!(file_names(&dir), ["song.gp"]);

    // Another program saved it (no mark): the next save keeps that version.
    let foreign = testdata_bytes("basic/note_lengths.gp");
    std::fs::write(&target, &foreign).unwrap();
    let report = app_save("basic/ornaments.gp");
    assert_eq!(report.backup.as_deref(), Some(backup.as_path()));
    assert_eq!(std::fs::read(&backup).unwrap(), foreign);
    // ... and leaves it alone while the file stays ours.
    assert_eq!(app_save("basic/steel_guitar_dadgad.gp").backup, None);
    assert_eq!(std::fs::read(&backup).unwrap(), foreign);

    // Edited in the other program again: the backup becomes that newer version.
    let newer = testdata_bytes("basic/staff.gp");
    std::fs::write(&target, &newer).unwrap();
    let report = app_save("basic/ornaments.gp");
    assert_eq!(report.backup.as_deref(), Some(backup.as_path()));
    assert_eq!(std::fs::read(&backup).unwrap(), newer);
    assert_eq!(file_names(&dir), ["song.gp", "song.gp.bak"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_blocked_backup_preserves_the_original_and_the_same_edit_can_be_retried() {
    for policy in [Backup::OtherProgram, Backup::FirstOverwrite] {
        let dir = temp_dir("blocked-backup");
        let target = dir.join("song.gp");
        let backup = backup_path(&target).unwrap();
        let original = testdata_bytes("basic/note_lengths.gp");
        std::fs::write(&target, &original).unwrap();
        let mut edited = read_song(&target);
        assert_ne!(edited.tempo(), 177);
        let _ = edited.set_tempo(177).unwrap();

        // A directory cannot hold a backup file at the same path, even as root.
        std::fs::create_dir(&backup).unwrap();
        let save_edit = || save_with_backup(&edited, &target, gp7(), policy);
        let error = save_edit().unwrap_err();
        assert!(matches!(error, SaveError::Io { .. }), "{policy:?}: {error}");
        assert!(error.to_string().contains("song.gp.bak"), "{error}");
        assert_eq!(std::fs::read(&target).unwrap(), original);
        assert_eq!(file_names(&dir), ["song.gp", "song.gp.bak"]);
        std::fs::remove_dir(&backup).unwrap();

        let report = save_edit().unwrap();
        assert_eq!(report.backup.as_deref(), Some(backup.as_path()));
        assert_eq!(std::fs::read(&backup).unwrap(), original);
        assert_eq!(differences(&edited, &read_song(&target)), []);
        assert_eq!(file_names(&dir), ["song.gp", "song.gp.bak"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn a_backup_symlink_cannot_redirect_a_save_into_another_file() {
    for policy in [Backup::OtherProgram, Backup::FirstOverwrite] {
        let dir = temp_dir("linked-backup");
        let target = dir.join("song.gp");
        let unrelated = dir.join("other.gp");
        let original = testdata_bytes("basic/note_lengths.gp");
        std::fs::write(&target, &original).unwrap();
        std::fs::write(&unrelated, b"keep me").unwrap();
        std::os::unix::fs::symlink(&unrelated, backup_path(&target).unwrap()).unwrap();
        let result = save_with_backup(&song("basic/ornaments.gp"), &target, gp7(), policy);
        assert!(
            std::fs::read(unrelated).unwrap() == b"keep me",
            "{policy:?} redirected backup"
        );
        assert!(
            std::fs::read(target).unwrap() == original,
            "{policy:?} replaced the score"
        );
        assert!(matches!(result, Err(SaveError::Io { .. })));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_file_too_large_to_back_up_is_refused_not_read_whole() {
    // Review R-5: the whole file was read into memory, however large.
    let dir = temp_dir("too-large");
    let target = dir.join("song.gp");
    let size = u64::try_from(gscore_io::MAX_INPUT_BYTES).unwrap() + 1;
    // Sparse: no disk is used for the hole.
    std::fs::File::create(&target)
        .unwrap()
        .set_len(size)
        .unwrap();
    // The app's rule and the command-line tool's (review R-4: that one copied without a
    // bound or a sync).
    for backup in [Backup::OtherProgram, Backup::FirstOverwrite] {
        let error =
            save_with_backup(&song("basic/ornaments.gp"), &target, gp7(), backup).unwrap_err();
        assert!(
            error.to_string().contains("larger than a song file"),
            "{error}"
        );
        // Nothing was replaced and no backup was made.
        assert_eq!(std::fs::metadata(&target).unwrap().len(), size);
        assert_eq!(file_names(&dir), ["song.gp"]);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unsupported_formats_are_refused_before_writing() {
    let dir = temp_dir("unsupported");
    let target = dir.join("song.gp5");
    for format in [
        FileFormat::Gp5,
        FileFormat::Gpx,
        FileFormat::Gp4,
        FileFormat::Gp3,
    ] {
        let options = SaveOptions {
            format,
            allow_losses: true,
        };
        let err = save(&song("basic/steel_guitar_dadgad.gp"), &target, options).unwrap_err();
        assert!(matches!(err, SaveError::UnsupportedFormat(f) if f == format));
    }
    assert!(file_names(&dir).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_failed_save_leaves_no_files_and_the_original_untouched() {
    let dir = temp_dir("failure");
    // The directory does not exist: creating the temporary file fails.
    let target = dir.join("missing").join("song.gp");
    let err = save(&song("basic/steel_guitar_dadgad.gp"), &target, gp7()).unwrap_err();
    assert!(matches!(err, SaveError::Io { .. }), "{err}");
    assert!(file_names(&dir).is_empty());

    // A path without a file name is an error, not a panic.
    assert!(save(&Song::default(), Path::new("/"), gp7()).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_gp5_export_reports_the_lyrics_of_other_tracks_it_cannot_keep() {
    use gscore_model::{BeatIndex, BeatPosition, Fret, StaffIndex, StringNumber, VoiceIndex};

    let mut song = testing::song(&[GUITAR_6, GUITAR_6], 1).unwrap();
    let at = BeatPosition {
        track: TrackIndex::new(1),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let fret = Fret::new(7).unwrap();
    let _ = song
        .set_note(at, StringNumber::new(1).unwrap(), fret)
        .unwrap();
    for (track, text) in [(0, "one two"), (1, "alpha beta")] {
        let _ = song
            .set_lyric_line(TrackIndex::new(track), 0, MeasureIndex::new(0), text)
            .unwrap();
    }
    let (gp7, gp7_losses) = export_bytes(&song, FileFormat::Gp).unwrap();
    let restored = import_guitar_pro_from_bytes(&gp7).unwrap().song;
    assert_eq!(differences(&song, &restored), []);
    assert!(
        !gp7_losses.iter().any(|loss| loss.what == "lyrics"),
        "{gp7_losses:?}"
    );
    let (gp5, losses) = export_bytes(&song, FileFormat::Gp5).unwrap();
    let lyrics: Vec<_> = losses.iter().filter(|loss| loss.what == "lyrics").collect();
    assert_eq!(lyrics.len(), 1, "GP5 keeps one track's lyrics: {losses:?}");
    assert!(
        lyrics[0].readable().contains("lyrics"),
        "{}",
        lyrics[0].readable()
    );
    // Only the lyric track's lyrics survive a GP5 round trip; the losing side is reported.
    let reread = import_guitar_pro_from_bytes(&gp5).unwrap().song;
    assert_eq!(
        reread
            .lyric_lines(TrackIndex::new(0))
            .first()
            .map(|line| line.text.as_str()),
        Some("one two")
    );
    assert!(reread.lyric_lines(TrackIndex::new(1)).is_empty());
    // The reported loss must not also drop the note on the affected track.
    assert_eq!(
        reread
            .beat(at)
            .unwrap()
            .notes()
            .next()
            .unwrap()
            .fret()
            .unwrap(),
        fret
    );
}

/// Overwriting a file keeps the permissions the person gave it (`craft-atomic` stages
/// privately and puts the old mode back, which the tap-to-open-and-edit case needs).
#[cfg(unix)]
#[test]
fn an_overwrite_keeps_the_files_permissions() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = temp_dir("permissions");
    let target = dir.join("song.gp");
    save(&song("basic/steel_guitar_dadgad.gp"), &target, gp7()).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o640)).unwrap();

    save(&song("basic/ornaments.gp"), &target, gp7()).unwrap();
    let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o640);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A song reached through a symbolic link (a sync folder, a link into a library) is written
/// through: the link stays a link and the file it names holds the song. Before `craft-atomic`
/// the save replaced the link with a plain file.
#[cfg(unix)]
#[test]
fn a_save_through_a_symbolic_link_keeps_the_link() {
    let dir = temp_dir("symlink");
    let real = dir.join("real.gp");
    let link = dir.join("song.gp");
    save(&song("basic/steel_guitar_dadgad.gp"), &real, gp7()).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();

    save(&song("basic/ornaments.gp"), &link, gp7()).unwrap();
    let metadata = std::fs::symlink_metadata(&link).unwrap();
    assert!(metadata.file_type().is_symlink(), "the link stays a link");
    assert_eq!(read_song(&real).title(), song("basic/ornaments.gp").title());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn mixer_and_track_settings_survive_a_save() {
    let dir = temp_dir("mixer");
    let mut original = song("basic/steel_guitar_dadgad.gp");
    let track = TrackIndex::new(0);
    let _ = original.set_track_volume(track, 90).unwrap();
    let _ = original.set_track_pan(track, 20).unwrap();
    let _ = original.set_track_reverb(track, 55).unwrap();
    let _ = original.set_track_chorus(track, 17).unwrap();
    let _ = original.set_track_mute(track, true).unwrap();
    let _ = original
        .set_track_color(track, TrackColor::new(0x123456))
        .unwrap();

    let target = dir.join("mixer.gp");
    let report = save(&original, &target, gp7()).unwrap();
    assert!(report.losses.is_empty(), "{:?}", report.losses);
    let reread = read_song(&target);
    assert!(settings_differences(&original, &reread).is_empty());
    let sound = reread.track_sound(track).unwrap();
    assert_eq!((sound.volume, sound.pan), (90, 20));
    assert_eq!((sound.reverb, sound.chorus), (55, 17));
    let track = reread.track(track).unwrap();
    assert!(track.is_muted());
    assert!(!track.is_soloed());
    assert_eq!(track.color(), TrackColor::new(0x123456));

    // Solo is a separate playback state; it survives as well.
    let mut original = reread;
    let _ = original.set_track_mute(TrackIndex::new(0), false).unwrap();
    let _ = original.set_track_solo(TrackIndex::new(0), true).unwrap();
    let report = save(&original, &target, gp7()).unwrap();
    assert!(report.losses.is_empty(), "{:?}", report.losses);
    let reread = read_song(&target);
    let track = reread.track(TrackIndex::new(0)).unwrap();
    assert!(track.is_soloed());
    assert!(!track.is_muted());

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_song_with_tracks_on_several_midi_ports_keeps_every_mixer_value() {
    // More than 16 tracks put the later ones on another port; the written channel must
    // stay that track's own, or the save reads back another track's pan and sends.
    let dir = temp_dir("ports");
    let mut original = Song::new_score().unwrap();
    for index in 1..20 {
        let _ = original.insert_track(TrackIndex::new(index)).unwrap();
    }
    for index in 0..20 {
        let track = TrackIndex::new(index);
        let _ = original.set_track_volume(track, 60 + index as u8).unwrap();
        let _ = original
            .set_track_pan(track, (index * 6) as u8 % 128)
            .unwrap();
        let _ = original.set_track_reverb(track, 20 + index as u8).unwrap();
        let _ = original.set_track_chorus(track, 10 + index as u8).unwrap();
    }

    let target = dir.join("ports.gp");
    let report = save(&original, &target, gp7()).expect("the save round trip is clean");
    assert!(report.losses.is_empty(), "{:?}", report.losses);
    let reread = read_song(&target);
    assert!(
        settings_differences(&original, &reread).is_empty(),
        "{:?}",
        settings_differences(&original, &reread)
    );
    std::fs::remove_dir_all(dir).unwrap();
}
