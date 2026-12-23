//! Compare clipboard edits with the source, independently of the paste code.

use super::*;

/// The test files, read as the app reads them.
fn test_files() -> Vec<(String, gscore_model::Song)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| matches!(ext, "gp" | "gp5" | "gpx"))
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let bytes = std::fs::read(&path).unwrap();
            let song = gscore_io::import_guitar_pro_from_bytes(&bytes)
                .unwrap()
                .song;
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                song,
            )
        })
        .collect()
}

/// What copying `song`'s music and pasting it back over itself changed (nothing, when copy
/// and paste keep everything): whole bars of every track, the bars of each track, and each
/// beat at the cursor.
fn copy_paste_losses(name: &str, song: &gscore_model::Song) -> Vec<String> {
    let mut problems = Vec::new();
    let last = MeasureIndex::new(song.measure_count().saturating_sub(1));
    let mut tracks: Vec<Option<TrackIndex>> = vec![None];
    tracks.extend((0..song.track_count()).map(|track| Some(TrackIndex::new(track))));
    for track in tracks {
        let selection = Selection::Measures {
            anchor: MeasureIndex::new(0),
            focus: last,
            track,
        };
        let mut copied = TabEditor::new(song.clone(), track.unwrap_or(TrackIndex::new(0)));
        copied.set_selection(Some(selection));
        if let Err(error) = copied.perform(Action::Plain(ActionId::Copy), 0) {
            problems.push(format!("{name}, bars of {track:?}: copy failed: {error}"));
            continue;
        }
        // Pasted as into another open song: over the selection, not after it.
        let mut e = TabEditor::new(song.clone(), track.unwrap_or(TrackIndex::new(0)));
        e.set_clipboard(copied.clipboard());
        e.set_selection(Some(selection));
        if let Err(error) = e.perform(Action::Plain(ActionId::Paste), 0) {
            problems.push(format!("{name}, bars of {track:?}: paste failed: {error}"));
        }
        let found = differences(song, e.song());
        if !found.is_empty() {
            problems.push(format!("{name}, bars of {track:?}: {found:?}"));
        }
    }
    // Each beat of each track's first voice, copied at the cursor and pasted on itself.
    for track in 0..song.track_count() {
        let mut e = TabEditor::new(song.clone(), TrackIndex::new(track));
        for measure in 0..song.measure_count() {
            let beats = song
                .track(TrackIndex::new(track))
                .and_then(|view| view.measure(MeasureIndex::new(measure)))
                .and_then(|view| view.voice(VoiceIndex::new(0)))
                .map_or(0, |voice| voice.beats().len());
            for beat in 0..beats {
                let pos = BeatPosition {
                    track: TrackIndex::new(track),
                    ..at(measure, beat)
                };
                if song
                    .beat(pos)
                    .is_none_or(|b| b.is_grace() || b.kind() == gscore_model::BeatKind::Empty)
                {
                    continue;
                }
                // Paste selects its result. Moving the cursor alone keeps that
                // selection, so the next copy would still read the previous beat.
                e.set_selection(None);
                go(&mut e, measure, beat);
                if let Err(error) = e.perform(Action::Plain(ActionId::Copy), 0) {
                    problems.push(format!("{name}, track {track}, measure {measure}, beat {beat}: copy failed: {error}"));
                    continue;
                }
                if let Err(error) = e.perform(Action::Plain(ActionId::Paste), 0) {
                    problems.push(format!("{name}, track {track}, measure {measure}, beat {beat}: paste failed: {error}"));
                }
            }
        }
        let found = differences(song, e.song());
        if !found.is_empty() {
            problems.push(format!("{name}, beats of track {track}: {found:?}"));
        }
    }
    problems
}

/// Copying music and pasting it back over itself changes nothing: whatever copy and paste
/// drop (an effect, a grace note, a text, ...) shows up here as a difference.
#[test]
fn copy_and_paste_over_the_same_music_changes_nothing() {
    let problems: Vec<String> = test_files()
        .iter()
        .flat_map(|(name, song)| copy_paste_losses(name, song))
        .collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The same over a folder of the user's own files (`GSCORE_COPY_AUDIT_DIR`, at most
/// `GSCORE_COPY_AUDIT_LIMIT` files): run by hand, never with files in the repository.
#[test]
#[ignore = "needs GSCORE_COPY_AUDIT_DIR"]
fn copy_and_paste_keep_everything_in_a_folder_of_files() {
    audit_folder(copy_paste_losses);
}

fn audit_folder(check: impl Fn(&str, &gscore_model::Song) -> Vec<String>) {
    let Ok(dir) = std::env::var("GSCORE_COPY_AUDIT_DIR") else {
        return;
    };
    let limit: usize = std::env::var("GSCORE_COPY_AUDIT_LIMIT")
        .ok()
        .and_then(|limit| limit.parse().ok())
        .unwrap_or(200);
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    let mut folders = vec![std::path::PathBuf::from(dir)];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
            if path.is_symlink() {
                continue;
            } else if path.is_dir() {
                folders.push(path);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "gp" | "gp3" | "gp4" | "gp5" | "gpx"
                    )
                })
            {
                files.push(path);
            }
        }
    }
    files.sort();
    let mut problems = Vec::new();
    let mut checked = 0;
    for path in files.iter().take(limit) {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let imported = gscore_io::import_guitar_pro_from_bytes(&bytes)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        checked += 1;
        let name = path.display().to_string();
        let issues = check(&name, &imported.song);
        eprintln!("{name}: {} problems", issues.len());
        problems.extend(issues);
    }
    eprintln!("{checked} files checked, {} problems", problems.len());
    assert!(checked > 0, "no Guitar Pro file could be read there");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
#[ignore = "needs GSCORE_COPY_AUDIT_DIR"]
fn cross_track_folder() {
    audit_folder(|name, song| {
        let mut problems = Vec::new();
        let mut count = 0;
        let mut seed = 41_u32;
        for from in song
            .tracks()
            .filter(|t| t.staff_count() == 1 && !t.is_percussion())
        {
            for to in song.tracks().filter(|t| {
                t.staff_count() == 1
                    && !t.is_percussion()
                    && t.index() != from.index()
                    && t.string_count() == from.string_count()
            }) {
                if song.measure_count() == 0 {
                    continue;
                }
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let start = seed as usize % song.measure_count();
                let end = (start + 1 + (seed >> 16) as usize % 8).min(song.measure_count());
                count += 1;
                if let Err(reason) = check_transfer(song, from.index(), to.index(), start..end) {
                    problems.push(format!(
                        "{name}, {} to {}, bars {}-{end}: {reason}",
                        from.index(),
                        to.index(),
                        start + 1
                    ));
                }
            }
        }
        eprintln!("{count} track pairs");
        problems
    });
}

#[test]
fn cross_track_ranges_match_direct_voice_copies() {
    let mut song = testing::song(&[GUITAR_6, GUITAR_6], 9).unwrap();
    for bar in 0..9 {
        for track in 0..2 {
            let pos = BeatPosition {
                track: TrackIndex::new(track),
                ..at(bar, bar % 4)
            };
            let _ = song
                .set_note(
                    pos,
                    StringNumber::new(1).unwrap(),
                    gscore_model::Fret::new((bar + track * 9) as u8).unwrap(),
                )
                .unwrap();
        }
    }
    for start in 0..9 {
        for end in start + 1..=9 {
            check_transfer(&song, TrackIndex::new(0), TrackIndex::new(1), start..end).unwrap();
        }
    }
}

fn check_transfer(
    song: &gscore_model::Song,
    from: TrackIndex,
    to: TrackIndex,
    bars: std::ops::Range<usize>,
) -> Result<(), String> {
    let selection = |track| Selection::Measures {
        track: Some(track),
        anchor: MeasureIndex::new(bars.start),
        focus: MeasureIndex::new(bars.end - 1),
    };
    let mut editor = TabEditor::new(song.clone(), from);
    editor.set_selection(Some(selection(from)));
    editor.copy_selection().map_err(|e| e.to_string())?;
    editor.set_track(to);
    editor.set_selection(Some(selection(to)));
    editor.paste_clipboard().map_err(|e| e.to_string())?;
    let expected = testing::with_copied_voices(song, from, to, bars).unwrap();
    if let Some(d) = differences(&expected, editor.song()).first() {
        return Err(format!("paste: {}", d.readable()));
    }
    let line = editor.last_command().unwrap().to_line();
    let command = gscore_edit::parse_line(&line)
        .map_err(|e| e.to_string())?
        .unwrap();
    let mut replayed = song.clone();
    let _ = command.apply(&mut replayed).map_err(|e| e.to_string())?;
    if let Some(d) = differences(&expected, &replayed).first() {
        return Err(format!("replay: {}", d.readable()));
    }
    let reload = |s| {
        let bytes =
            gscore_io::export_to_bytes(s, gscore_io::FileFormat::Gp).map_err(|e| e.to_string())?;
        gscore_io::import_guitar_pro_from_bytes(&bytes)
            .map(|i| i.song)
            .map_err(|e| e.to_string())
    };
    if let Some(d) = differences(&reload(&expected)?, &reload(&replayed)?).first() {
        return Err(format!("reopened: {}", d.readable()));
    }
    editor
        .perform(Action::Plain(ActionId::Undo), 0)
        .map_err(|e| e.to_string())?;
    if let Some(d) = differences(song, editor.song()).first() {
        return Err(format!("undo: {}", d.readable()));
    }
    Ok(())
}
