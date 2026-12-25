use super::*;

#[test]
fn layout_score_view_media_and_metadata_are_one_line_summaries() {
    let before = rest_bars(4);
    let mut after = before.clone();
    let mut setup = after.page_setup();
    setup.width_mm = 216;
    setup.height_mm = 279;
    after.set_page_setup(setup).unwrap();
    after
        .set_bars_per_system(TrackIndex::new(0), Some(2))
        .unwrap();
    after
        .set_system_break(TrackIndex::new(0), MeasureIndex::new(2), SystemBreak::Line)
        .unwrap();
    after
        .set_score_line_break(MeasureIndex::new(3), true)
        .unwrap();
    after
        .set_measure_scale(ScaleScope::Song, MeasureIndex::new(1), Some(1.5))
        .unwrap();
    after
        .set_score_views(&[ScoreView {
            name: "Guitar".to_owned(),
            tracks: vec![ViewTrack {
                track: TrackIndex::new(0),
                staves: TrackStaves::TAB_ONLY,
            }],
            hide_empty_staves: true,
        }])
        .unwrap();
    let points = |frames: &[(i32, i64)]| -> Vec<EmbeddedSyncPoint> {
        frames
            .iter()
            .map(|&(bar, frame)| EmbeddedSyncPoint {
                bar,
                position: 0.0,
                bar_index: bar,
                bar_occurrence: 0,
                modified_tempo: None,
                original_tempo: None,
                frame_offset: Some(frame),
            })
            .collect()
    };
    let with_audio = |song: Song, bytes: Vec<u8>, points: &[EmbeddedSyncPoint]| {
        let mut song = song;
        {
            let inner = song.inner_mut();
            inner.backing_track_audio = Some(bytes);
            inner.backing_track_audio_path = Some("track.ogg".to_owned());
            inner.backing_track_enabled = Some(true);
            inner.backing_track_frame_padding = 0;
        }
        song.with_embedded_sync_points(points)
    };
    let mut media_before = before.clone();
    media_before = with_audio(media_before, vec![1, 2], &points(&[(0, 100), (1, 200)]));
    let mut media_after = with_audio(
        after.clone(),
        vec![1, 2, 3],
        &points(&[(0, 100), (1, 250), (2, 300)]),
    );
    media_after
        .set_media_state(Some("{\"source\":\"recording.mp4\"}".to_owned()))
        .unwrap();
    let media_diff = diff(&media_before, &media_after);
    let media = media_diff
        .summaries
        .iter()
        .find(|summary| summary.what == "media")
        .unwrap_or_else(|| panic!("expected media summary: {:#?}", media_diff.summaries));
    assert!(
        media
            .after
            .contains("Guitar Pro sync points: 3 (1 moved, 1 added, 0 removed)"),
        "{}",
        media.after
    );
    let removed_diff = diff(
        &media_before,
        &with_audio(before.clone(), vec![1, 2], &points(&[(0, 100)])),
    );
    let removed = removed_diff
        .summaries
        .iter()
        .find(|summary| summary.what == "media")
        .unwrap();
    assert!(
        removed
            .after
            .contains("Guitar Pro sync points: 1 (0 moved, 0 added, 1 removed)"),
        "{}",
        removed.after
    );
    {
        let inner = after.inner_mut();
        inner.date = "2026-01-02".to_owned();
        inner.transcriber = "Tabber".to_owned();
        inner.comments = "A comment".to_owned();
        inner.tempo_name = "Allegro".to_owned();
        inner.page_header = "Header".to_owned();
        inner.page_footer = "Footer".to_owned();
        inner.first_page_header = "First header".to_owned();
        inner.first_page_footer = "First footer".to_owned();
        inner.words_and_music = "Words & Music".to_owned();
        inner.hide_tempo = true;
        inner.anacrusis = true;
        inner.version.number = (7, 0, 0);
    }
    let diff = diff(&before, &after);
    let layout = diff
        .summaries
        .iter()
        .find(|summary| summary.what == "layout")
        .unwrap_or_else(|| panic!("expected layout summary: {:#?}", diff.summaries));
    assert!(layout.after.contains("Letter"), "{}", layout.after);
    assert!(layout.after.contains("bars per line 2"), "{}", layout.after);
    assert!(layout.after.contains("bar 3 line"), "{}", layout.after);
    assert!(layout.after.contains("×1.50"), "{}", layout.after);
    let views = diff
        .summaries
        .iter()
        .find(|summary| summary.what == "score views")
        .unwrap();
    assert!(views.after.contains("Guitar"), "{}", views.after);
    let metadata = diff
        .summaries
        .iter()
        .find(|summary| summary.what == "file metadata")
        .unwrap_or_else(|| panic!("expected metadata summary: {:#?}", diff.summaries));
    for expected in [
        "2026-01-02",
        "Tabber",
        "A comment",
        "Allegro",
        "Header",
        "Footer",
        "First header",
        "First footer",
        "Words & Music",
        "hide tempo: yes",
        "anacrusis: yes",
        "7.0.0",
    ] {
        assert!(
            metadata.after.contains(expected),
            "missing {expected}: {}",
            metadata.after
        );
    }
    assert_ne!(metadata.before, metadata.after);
}

/// `song` linked to a recording, with markers `(bar, micros, auto)`.
fn with_markers(song: &Song, markers: &[(usize, i64, bool)]) -> Song {
    let points: Vec<String> = markers
        .iter()
        .map(|(bar, micros, auto)| {
            format!(r#"{{"measure":{bar},"media_micros":{micros},"auto":{auto}}}"#)
        })
        .collect();
    // A path so long that the state's start alone tells nothing.
    let path = "x".repeat(200);
    let state = format!(
        r#"{{"source":{{"kind":"local","path":"{path}"}},"enabled":true,"points":[{}]}}"#,
        points.join(",")
    );
    let mut song = song.clone();
    song.set_media_state(Some(state)).unwrap();
    song
}

fn media_of(before: &Song, after: &Song) -> Option<(String, String)> {
    let summaries = diff(before, after).summaries;
    let media = summaries
        .into_iter()
        .find(|summary| summary.what == "media");
    media.map(|media| (media.before, media.after))
}

#[test]
fn changed_sync_markers_are_named_with_their_times() {
    let song = rest_bars(6);
    let before = with_markers(
        &song,
        &[
            (0, 0, true),
            (1, 2_000_000, true),
            (2, 4_000_000, true),
            (5, 10_000_000, false),
        ],
    );
    assert_eq!(media_of(&before, &before), None);
    // Bar 3 pinned by hand, bar 2 pushed along, bar 5 new, bar 6 no longer pinned.
    let after = with_markers(
        &song,
        &[
            (0, 0, true),
            (1, 3_500_000, true),
            (2, 63_250_000, false),
            (4, 70_000_000, true),
        ],
    );
    let (old, new) = media_of(&before, &after).unwrap();
    assert_eq!(
        old,
        "sync marker bar 3: 0:04.000 automatic; sync marker bar 6: 0:10.000 by hand; \
         automatic sync markers: 3"
    );
    assert_eq!(
        new,
        "sync marker bar 3: 1:03.250 by hand; sync marker bar 6: none; \
         automatic sync markers: 3 (1 moved by up to 1.500 s, 1 added)"
    );
    // The whole link new.
    let (old, new) = media_of(&song, &before).unwrap();
    assert!(old.contains("recording: none; ") && new.contains("sync marker bar 6: 0:10.000"));
}

#[test]
fn markers_that_went_with_their_bars_are_no_change() {
    let mut song = rest_bars(3);
    for bar in 0..3 {
        let name = format!("Part {bar}");
        song.inner_mut().measure_headers[bar].marker = Some(gscore_gp::Marker {
            title: name,
            ..gscore_gp::Marker::default()
        });
    }
    let before = with_markers(&song, &[(0, 0, false), (2, 4_000_000, false)]);
    let mut longer = song.clone();
    let _ = longer.insert_measure(MeasureIndex::new(1)).unwrap();
    let same = with_markers(&longer, &[(0, 0, false), (3, 4_000_000, false)]);
    assert_eq!(media_of(&before, &same), None);
    let moved = with_markers(&longer, &[(0, 0, false), (3, 4_500_000, false)]);
    let (old, new) = media_of(&before, &moved).unwrap();
    assert_eq!(old, "sync marker bar 4: 0:04.000 by hand");
    assert_eq!(new, "sync marker bar 4: 0:04.500 by hand");
}
