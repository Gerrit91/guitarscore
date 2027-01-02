//! The voices on the page, as Guitar Pro shows them: the voice written in keeps the usual
//! ink and lends its color to the cursor, the others are gray and a click does not reach
//! them. In the multivoice mode every voice is black and open to edits.

use egui::Color32;
use gscore_edit::{Cursor, Selection};
use gscore_layout::{Hit, Layout, Point, Rgb, Theme};
use gscore_model::{BeatKind, Song, TrackIndex, VoiceIndex};

use super::tab::Tab;

/// The color of each voice, for the cursor and the voice buttons (Guitar Pro's yellow, green,
/// pink and purple, dark enough for white paper).
const COLORS: [Rgb; 4] = [
    Rgb(0xd9, 0x95, 0x00),
    Rgb(0x2e, 0x9e, 0x4f),
    Rgb(0xd6, 0x45, 0x7f),
    Rgb(0x8a, 0x4f, 0xd0),
];

/// The color of `voice` and that of a text on it.
pub(super) fn colors(voice: VoiceIndex) -> (Color32, Color32) {
    let fill = COLORS.get(voice.get()).copied().unwrap_or(Rgb(0, 0, 0));
    let text = if voice.get() == 0 {
        Color32::from_rgb(0x20, 0x18, 0x00)
    } else {
        Color32::WHITE
    };
    (crate::canvas::color(fill), text)
}

/// Whether a voice after the first one has notes somewhere in `track`. A voice can be there
/// without any: its notes were moved away or deleted and left rests, or the file writes two
/// voices for every bar.
fn uses_voices(song: &Song, track: TrackIndex) -> bool {
    song.track(track).is_some_and(|track| {
        track.all_staves().any(|staff| {
            let bars = staff.view().measures();
            bars.into_iter().any(|bar| {
                let mut others = bar.voices().skip(1);
                others.any(|voice| voice.beats().any(|beat| beat.notes().next().is_some()))
            })
        })
    })
}

/// Whether `track` has beats in `voice`.
fn has_voice(song: &Song, track: TrackIndex, voice: VoiceIndex) -> bool {
    song.track(track).is_some_and(|track| {
        track.all_staves().any(|staff| {
            let bars = staff.view().measures();
            bars.into_iter()
                .any(|bar| bar.voice(voice).is_some_and(|voice| !voice.is_empty()))
        })
    })
}

/// The first note of `track` in `voice`, the highest string of its beat, or its first rest
/// when it has no notes; `None` when the voice is empty.
fn first_beat(song: &Song, track: TrackIndex, voice: VoiceIndex) -> Option<Cursor> {
    let first = |rests: bool| {
        let staves = song.track(track)?.all_staves();
        let firsts = staves.filter_map(|staff| {
            staff.view().measures().into_iter().find_map(|bar| {
                bar.voice(voice)?.beats().find_map(|beat| {
                    let strings = beat.notes().filter_map(|note| note.string().ok());
                    let string = strings.map(|string| string.get()).min();
                    let rest = rests && beat.kind() != BeatKind::Empty;
                    Some(Cursor {
                        track,
                        staff: staff.index(),
                        measure: bar.index(),
                        voice,
                        beat: beat.index(),
                        string: string.or(rest.then_some(1))?,
                    })
                })
            })
        });
        firsts.min_by_key(|cursor| (cursor.measure, cursor.staff))
    };
    first(false).or_else(|| first(true))
}

/// Which tracks were looked at for more than one voice, at which revision, and the answer.
#[derive(Debug, Default)]
pub(super) struct Seen {
    revision: u64,
    tracks: Vec<usize>,
    several: Option<bool>,
}

/// Whether the voices of `tracks` are told apart: one of them has more than one, or the
/// cursor is in another than the first. The answer is kept until the song changes.
pub(super) fn told_apart(tab: &mut Tab, tracks: &[usize]) -> bool {
    let editor = tab.document.editor();
    if editor.cursor().voice.get() > 0 {
        return true;
    }
    let (revision, song) = (editor.revision(), editor.song());
    let seen = &mut tab.voices;
    if seen.several.is_none() || seen.revision != revision || seen.tracks != tracks {
        let mut tracks_of = tracks.iter().copied().map(TrackIndex::new);
        *seen = Seen {
            revision,
            tracks: tracks.to_vec(),
            several: Some(tracks_of.any(|track| uses_voices(song, track))),
        };
    }
    seen.several == Some(true)
}

/// What [`told_apart`] last answered for the page, for what is drawn beside it.
pub(super) fn seen_apart(tab: &Tab) -> bool {
    tab.voices.several == Some(true) || tab.document.editor().cursor().voice.get() > 0
}

/// The color `selection` is marked in: selected beats are of one voice and take its color
/// where the voices are told apart (`apart`), everything else `usual`.
pub(super) fn selection_color(usual: Rgb, selection: Option<Selection>, apart: bool) -> Color32 {
    match selection {
        Some(Selection::Beats { voice, .. }) if apart => colors(voice).0,
        _ => crate::canvas::color(usual),
    }
}

/// `theme` with the cursor in the color of `voice`, and the other voices gray unless every
/// voice is open to edits (`multi`).
pub(super) fn theme(theme: &Theme, voice: VoiceIndex, multi: bool) -> Theme {
    let Rgb(red, green, blue) = theme.paper;
    let dark = u16::from(red)
        .saturating_add(green.into())
        .saturating_add(blue.into())
        < 384;
    let gray = if dark {
        Rgb(0x62, 0x66, 0x6c)
    } else {
        Rgb(0xb0, 0xb0, 0xb0)
    };
    let mut own = theme.clone();
    own.cursor = COLORS.get(voice.get()).copied().unwrap_or(theme.cursor);
    for (index, ink) in own.voices.iter_mut().enumerate() {
        *ink = (!multi && index != voice.get()).then_some(gray);
    }
    own
}

/// Where the cursor goes for a point of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Spot {
    /// The beat, and the string of the tablature or of the note on the line.
    pub(super) cursor: Cursor,
    /// On standard notation: the line or space (see `TabEditor::staff_cursor`).
    pub(super) step: Option<i32>,
}

impl Spot {
    /// Puts the editor's cursor there, for the keyboard to go on from.
    pub(super) fn go(self, editor: &mut gscore_edit::TabEditor) {
        match self.step {
            Some(step) => editor.set_cursor_on_staff(self.cursor, step),
            None => {
                editor.choose_notation(false);
                editor.set_cursor(self.cursor);
            }
        }
    }
}

/// What `point` is on: the beat and string of a tablature, or the beat and line of a notation
/// staff. With `near`, a note right beside the line is meant, as a click is seldom exact.
pub(super) fn spot(
    layout: &Layout,
    song: &Song,
    cursor: Cursor,
    point: Point,
    near: bool,
) -> Option<Spot> {
    let of = |track: TrackIndex, hit: Hit| Cursor {
        staff: hit.staff,
        track,
        measure: hit.measure,
        voice: hit.voice,
        beat: hit.beat,
        string: hit.string,
    };
    let Some((track, line)) = layout.line_at(point) else {
        let (track, hit) = hit(layout, song, cursor, point)?;
        return Some(Spot {
            cursor: of(track, hit),
            step: None,
        });
    };
    let places = layout.staff_places(track, line.staff)?;
    let key = song.key_signature(line.measure).map_or(0, |own| own.key);
    let staff = song.staff(track, line.staff)?;
    // The note of a beat on the line, or right beside it.
    let note = |at: Cursor| {
        let beat = song.beat(at.position())?;
        let octave = song.octave_at(at.position());
        beat.notes()
            .filter(|note| note.kind() != gscore_model::NoteKind::Rest)
            .filter_map(|note| {
                let step = staff.written_step(&note, key, octave)?;
                Some((step, note.string().ok()?))
            })
            .filter(|(step, _)| step.abs_diff(line.step) <= u32::from(near))
            .min_by_key(|(step, _)| step.abs_diff(line.step))
    };
    // On the staff itself, where every beat can be found.
    let on_staff = Point::new(point.x, places.line_y(line.measure, places.middle(line)?)?);
    let own = if track == cursor.track || has_voice(song, track, cursor.voice) {
        cursor.voice
    } else {
        VoiceIndex::new(0)
    };
    let in_voice = |voice| {
        let hit = layout.hit_in_voice_on(on_staff, track, line.staff, voice)?;
        Some(of(track, hit))
    };
    let mut at = in_voice(own)?;
    if song.multi_voice() {
        let away = |at: &Cursor| {
            let x = places.beat_x(at.measure, at.voice, at.beat);
            x.map_or(f32::INFINITY, |(x, _)| (x - point.x).abs())
        };
        let nearest = places.hit(on_staff).map(|hit| of(track, hit))?;
        let reach = away(&nearest) + 0.05;
        at = (0..COLORS.len())
            .filter_map(|voice| in_voice(VoiceIndex::new(voice)))
            .find(|at| away(at) <= reach && note(*at).is_some())
            .unwrap_or(nearest);
    }
    let found = note(at);
    Some(Spot {
        cursor: Cursor {
            string: found.map_or(at.string, |(_, string)| string.get()),
            ..at
        },
        step: Some(found.map_or(line.step, |(step, _)| step)),
    })
}

/// What `point` is on for the cursor: a beat of its own voice, or in the multivoice mode the
/// beat with a note on the string there. In a track that does not use the cursor's voice it
/// is the first one.
fn hit(layout: &Layout, song: &Song, cursor: Cursor, point: Point) -> Option<(TrackIndex, Hit)> {
    let (track, hit) = layout.hit(point)?;
    if !song.multi_voice() {
        let voice = if track == cursor.track || has_voice(song, track, cursor.voice) {
            cursor.voice
        } else {
            VoiceIndex::new(0)
        };
        let own = layout.hit_in_voice_on(point, track, hit.staff, voice);
        return Some((track, own.unwrap_or(hit)));
    }
    let places = layout
        .staff_places(track, hit.staff)
        .unwrap_or(&layout.places);
    let away = |hit: &Hit| {
        let column = places.column_rect(hit.measure, hit.voice, hit.beat);
        column.map_or(f32::INFINITY, |column| {
            (column.origin.x + column.width / 2.0 - point.x).abs()
        })
    };
    let nearest = away(&hit);
    let with_note = (0..COLORS.len())
        .filter_map(|voice| layout.hit_in_voice_on(point, track, hit.staff, VoiceIndex::new(voice)))
        .filter(|other| away(other) <= nearest + 0.05)
        .find(|other| {
            let at = Cursor {
                staff: other.staff,
                track,
                measure: other.measure,
                voice: other.voice,
                beat: other.beat,
                string: other.string,
            };
            song.beat(at.position()).is_some_and(|beat| {
                beat.notes().any(|note| {
                    note.string()
                        .is_ok_and(|string| string.get() == other.string)
                })
            })
        });
    Some((track, with_note.unwrap_or(hit)))
}

impl super::GuitarScoreApp {
    /// A click on a voice's button: the cursor goes to that voice, or when it is in it
    /// already, to the voice's first note in the track (a rest in one without notes), scrolled into view. The voice's beats
    /// of that bar are selected then.
    pub(super) fn click_voice(&mut self, voice: VoiceIndex) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let editor = tab.document.editor_mut();
        let cursor = editor.cursor();
        if cursor.voice != voice {
            editor.choose_voice(voice);
            return;
        }
        let Some(first) = first_beat(editor.song(), cursor.track, voice) else {
            let number = voice.get().saturating_add(1);
            self.notice = Some(format!("Voice {number} has no notes in this track"));
            return;
        };
        self.place_cursor_at(first.track.get(), first.measure.get());
        if let Some(tab) = self.tabs.get_mut(self.active) {
            let editor = tab.document.editor_mut();
            editor.set_cursor(first);
            let bar = editor.song().measure_at(first.position());
            let beats = bar.and_then(|bar| Some(bar.voice(voice)?.beats().len()));
            let spot = |beat| gscore_edit::BeatSpot {
                measure: first.measure,
                beat: gscore_model::BeatIndex::new(beat),
            };
            editor.set_selection(Some(Selection::Beats {
                track: first.track,
                staff: first.staff,
                voice,
                anchor: spot(0),
                focus: spot(beats.unwrap_or(1).saturating_sub(1)),
            }));
            // Scrolled to even when the cursor was there already.
            tab.shown_cursor = None;
        }
    }

    /// A voice chosen while the song plays counts for the places remembered from its start
    /// too: the note the palette shows, and where Stop goes back to.
    pub(super) fn keep_chosen_voice(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let now = tab.document.editor().cursor();
        let song = tab.document.song();
        let choose = |cursor: &mut Cursor, selection: &mut Option<Selection>| {
            if (cursor.track, cursor.staff) != (now.track, now.staff) || cursor.voice == now.voice {
                return;
            }
            *cursor = cursor.in_voice(song, now.voice);
            // Selected beats are of one voice.
            if matches!(selection, Some(Selection::Beats { voice, .. }) if *voice != now.voice) {
                *selection = None;
            }
        };
        if let Some((cursor, selection)) = &mut tab.palette_anchor {
            choose(cursor, selection);
        }
        if let Some(origin) = &mut tab.play_origin {
            choose(&mut origin.cursor, &mut origin.selection);
        }
    }

    /// Tells playback which voice alone is heard of the cursor's track, if any: not in the
    /// practice view, which has no switch for it.
    pub(super) fn sync_one_voice(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let on = tab.one_voice && !self.practice.shown && !tab.is_diff() && !tab.is_merge();
        let cursor = tab.document.editor().cursor();
        let only = on.then_some(gscore_play::OneVoice {
            track: cursor.track,
            voice: cursor.voice,
        });
        if let Err(error) = self.playback.set_one_voice(tab.document.song(), only) {
            self.notice = Some(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::{Key, Modifiers, PointerButton, Pos2, vec2};
    use egui_kittest::kittest::Queryable as _;
    use gscore_edit::Selection;
    use gscore_model::testing::{self, TestNote};
    use gscore_model::{BeatIndex, TrackStaves};

    use super::super::{Document, GuitarScoreApp};
    use super::*;

    type App = egui_kittest::Harness<'static, GuitarScoreApp>;

    /// Chords in quarters whose bass, two half notes, is the second voice.
    fn app() -> App {
        let both = [
            TestNote::new(6, 3),
            TestNote::new(1, 5),
            TestNote::new(2, 6),
        ];
        let high = [TestNote::new(1, 7), TestNote::new(2, 8)];
        let mut song =
            testing::song_with_notes(&[(4, &both), (4, &high), (4, &both), (4, &high)]).unwrap();
        let track = TrackIndex::new(0);
        let _ = song
            .set_track_staves(track, TrackStaves::NOTATION_AND_TAB)
            .unwrap();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(1200.0, 700.0))
            .build_eframe(|cc| {
                let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
                app.playback.use_test_player();
                app.push_tab(Document::new(
                    "voices.gp".into(),
                    song.clone(),
                    gscore_session::FileFormat::Gp,
                ));
                app
            });
        harness.run_steps(3);
        harness
    }

    fn edit(harness: &mut App, line: &str) {
        let command = gscore_edit::parse_line(line).unwrap().unwrap();
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        let _ = editor.execute_command(command).unwrap();
        harness.run();
    }

    fn cursor(harness: &App) -> Cursor {
        harness.state().document().unwrap().editor().cursor()
    }

    /// Where a beat's string is on the screen: the cursor goes there and back.
    fn place(harness: &mut App, voice: usize, beat: usize, string: u8) -> Pos2 {
        let before = cursor(harness);
        let there = Cursor {
            voice: VoiceIndex::new(voice),
            beat: BeatIndex::new(beat),
            string,
            ..before
        };
        let set = |harness: &mut App, cursor| {
            let editor = harness.state_mut().document_mut().unwrap().editor_mut();
            editor.set_cursor(cursor);
            harness.run();
        };
        set(harness, there);
        let column = harness.state().tabs[0].cursor_on_screen.unwrap();
        set(harness, before);
        // The column spans the standard staff and the tablature under it.
        let step = f32::from(6 - string) * 12.0;
        Pos2::new(column.center().x, column.bottom() - 8.0 - step)
    }

    fn click(harness: &mut App, at: Pos2) {
        harness.hover_at(at);
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        harness.run();
    }

    /// Clicks a button of the palette, scrolled into sight.
    fn press(harness: &mut App, label: &str) {
        harness.get_by_label(label).scroll_to_me();
        harness.run_steps(8);
        harness.get_by_label(label).click();
        harness.run_steps(3);
    }

    #[test]
    fn a_click_stays_in_the_voice_unless_all_are_edited() {
        let _gpu = crate::test_support::lock_gpu();
        let mut harness = app();
        edit(
            &mut harness,
            "move_to_voice track=1 from=1 to=1 strings=6 to_voice=2",
        );
        let bass = place(&mut harness, 0, 2, 6);
        click(&mut harness, bass);
        let own = cursor(&harness);
        assert_eq!((own.voice.get(), own.beat.get(), own.string), (0, 2, 6));
        harness.snapshot("voices_first");
        // The buttons take the cursor to the other voice, at the same time.
        press(&mut harness, "Voice 2");
        harness.run();
        assert_eq!(cursor(&harness).voice.get(), 1);
        let high = place(&mut harness, 0, 0, 1);
        click(&mut harness, high);
        assert_eq!(cursor(&harness).voice.get(), 1);
        harness.snapshot("voices_second");
        // With every voice open to edits, a click takes the note it is on.
        harness.key_press_modifiers(Modifiers::COMMAND, Key::M);
        harness.run();
        assert!(harness.state().document().unwrap().song().multi_voice());
        click(&mut harness, high);
        assert_eq!(cursor(&harness).voice.get(), 0);
        click(&mut harness, bass);
        assert_eq!(cursor(&harness).voice.get(), 1);
        harness.snapshot("voices_all");
    }

    #[test]
    fn the_notation_tiles_move_and_swap_voices() {
        let _gpu = crate::test_support::lock_gpu();
        let mut harness = app();
        let bass = place(&mut harness, 0, 0, 6);
        click(&mut harness, bass);
        let mut choose = |tile: &str, entry: &str, picture: &str| {
            harness.get_by_label(tile).scroll_to_me();
            harness.run();
            harness.get_by_label(tile).click();
            harness.run();
            harness.snapshot(picture);
            harness.get_by_label_contains(entry).click();
            harness.run();
            harness.state().document().unwrap().song().clone()
        };
        let strings = |song: &Song, voice: usize| -> Vec<u8> {
            let at = Cursor {
                voice: VoiceIndex::new(voice),
                ..Cursor::start(TrackIndex::new(0))
            };
            let beat = song.beat(at.position()).unwrap();
            beat.notes()
                .map(|note| note.string().unwrap().get())
                .collect()
        };
        let moved = choose(
            "Move to another voice",
            "Move to voice 2",
            "voices_move_menu",
        );
        assert_eq!((strings(&moved, 0).len(), strings(&moved, 1)), (2, vec![6]));
        let swapped = choose("Swap two voices", "Swap with voice 2", "voices_swap_menu");
        assert_eq!(
            (strings(&swapped, 0), strings(&swapped, 1).len()),
            (vec![6], 2)
        );
    }

    #[test]
    fn the_keys_choose_a_voice_and_move_a_note() {
        let mut harness = app();
        let bass = place(&mut harness, 0, 0, 6);
        click(&mut harness, bass);
        harness.key_press_modifiers(Modifiers::ALT, Key::Num2);
        harness.run();
        let song = harness.state().document().unwrap().song().clone();
        assert!(uses_voices(&song, TrackIndex::new(0)));
        assert_eq!(cursor(&harness).voice.get(), 0);
        harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Num2);
        harness.run();
        assert_eq!(cursor(&harness).voice.get(), 1);
        // Moved again from where it is not: a notice, no change.
        harness.key_press_modifiers(Modifiers::ALT, Key::Num2);
        harness.run();
        assert!(harness.state().notice().is_some());
        let now = harness.state().document().unwrap().song();
        assert!(gscore_model::differences(&song, now).is_empty());
        assert!(!matches!(
            harness.state().document().unwrap().editor().selection(),
            Some(Selection::Beats { .. })
        ));
    }

    #[test]
    fn a_voice_whose_notes_were_all_moved_away_is_not_in_use() {
        let mut harness = app();
        let bass = place(&mut harness, 0, 0, 6);
        click(&mut harness, bass);
        let tracks = [0];
        let apart = |harness: &mut App| told_apart(&mut harness.state_mut().tabs[0], &tracks);
        assert!(!apart(&mut harness));
        edit(
            &mut harness,
            "move_to_voice track=1 from=1 to=1 strings=6 to_voice=2",
        );
        assert!(apart(&mut harness));
        edit(
            &mut harness,
            "move_to_voice track=1 from=1 to=1 from_voice=2 to_voice=1",
        );
        let song = harness.state().document().unwrap().song();
        assert!(!has_voice(song, TrackIndex::new(0), VoiceIndex::new(1)));
        assert_eq!(cursor(&harness).voice.get(), 0);
        assert!(!apart(&mut harness), "the cursor has its usual color again");
    }

    /// The notes of a voice are deleted: its rests keep no color, and can be found and
    /// removed.
    #[test]
    fn a_voice_with_only_rests_is_not_told_apart_but_found() {
        let mut harness = app();
        let second = VoiceIndex::new(1);
        for line in [
            "insert_measure measure=2",
            "set_fret track=1 measure=2 beat=1 string=4 fret=7",
            "move_to_voice track=1 from=2 to=2 strings=4 to_voice=2",
        ] {
            edit(&mut harness, line);
        }
        let apart = |harness: &mut App| told_apart(&mut harness.state_mut().tabs[0], &[0]);
        assert!(apart(&mut harness));
        edit(
            &mut harness,
            "clear_note track=1 measure=2 voice=2 beat=1 string=4",
        );
        let used = |harness: &App| {
            let song = harness.state().document().unwrap().song();
            has_voice(song, TrackIndex::new(0), second)
        };
        assert!(used(&harness), "a rest is left");
        assert!(!apart(&mut harness));
        press(&mut harness, "Voice 2");
        press(&mut harness, "Voice 2");
        let at = cursor(&harness);
        assert_eq!((at.measure.get(), at.voice, at.beat.get()), (1, second, 0));
        harness.key_press(Key::Delete);
        harness.run();
        assert!(!used(&harness), "the rest is gone");
        assert!(harness.state().notice().is_none());
        press(&mut harness, "Voice 1");
        assert!(!apart(&mut harness));
    }

    /// The right-click menu of a voice's button: the whole track, or only the selected bars.
    #[test]
    fn a_right_click_on_a_voice_clears_it() {
        let _gpu = crate::test_support::lock_gpu();
        let mut harness = app();
        for line in [
            "insert_measure measure=2",
            "set_fret track=1 measure=2 beat=1 string=4 fret=7",
            "move_to_voice track=1 from=1 to=1 strings=6 to_voice=2",
            "move_to_voice track=1 from=2 to=2 strings=4 to_voice=2",
        ] {
            edit(&mut harness, line);
        }
        let menu = |harness: &mut App, voice: &str| {
            harness.get_by_label(voice).scroll_to_me();
            harness.run_steps(8);
            harness.get_by_label(voice).click_secondary();
            harness.run_steps(3);
        };
        let used = |harness: &App| {
            let song = harness.state().document().unwrap().song();
            [0, 1].map(|bar| {
                let at = Cursor {
                    measure: gscore_model::MeasureIndex::new(bar),
                    ..Cursor::start(TrackIndex::new(0))
                };
                let bar = song.measure_at(at.position()).unwrap();
                bar.voice(VoiceIndex::new(1))
                    .is_some_and(|voice| !voice.is_empty())
            })
        };
        press(&mut harness, "Voice 2");
        let bar = Selection::Measures {
            anchor: gscore_model::MeasureIndex::new(1),
            focus: gscore_model::MeasureIndex::new(1),
            track: Some(TrackIndex::new(0)),
        };
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        editor.set_selection(Some(bar));
        harness.run();
        menu(&mut harness, "Voice 2");
        harness.snapshot("voice_menu");
        harness.get_by_label("Clear voice 2").click();
        harness.run();
        assert_eq!(used(&harness), [true, false]);
        assert_eq!(cursor(&harness).voice.get(), 0, "the cursor goes along");
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        editor.set_selection(None);
        harness.run();
        menu(&mut harness, "Voice 1");
        assert!(harness.query_by_label("Clear voice 1").is_none());
        harness.get_by_label("Clear all voices").click();
        harness.run();
        assert_eq!(used(&harness), [false, false]);
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        harness.run();
        assert_eq!(used(&harness), [true, false], "one undo step");
    }

    #[test]
    fn a_second_click_on_a_voice_goes_to_its_first_note() {
        let _gpu = crate::test_support::lock_gpu();
        let mut harness = app();
        for line in [
            "insert_measure measure=2",
            "insert_measure measure=3",
            "set_fret track=1 measure=2 beat=1 string=4 fret=7",
            "set_fret track=1 measure=2 beat=1 string=3 fret=7",
            "move_to_voice track=1 from=2 to=2 strings=4 to_voice=2",
        ] {
            edit(&mut harness, line);
        }
        let at = |harness: &App| {
            let at = cursor(harness);
            (at.measure.get(), at.voice.get(), at.beat.get(), at.string)
        };
        let start = Cursor {
            measure: gscore_model::MeasureIndex::new(2),
            ..Cursor::start(TrackIndex::new(0))
        };
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        editor.set_cursor(start);
        harness.run();
        press(&mut harness, "Voice 2");
        assert_eq!((at(&harness).0, at(&harness).1), (2, 1), "only the voice");
        press(&mut harness, "Voice 2");
        assert_eq!(at(&harness), (1, 1, 0, 4));
        let selection = |harness: &App| harness.state().document().unwrap().editor().selection();
        let selected = selection(&harness).unwrap();
        let song = harness.state().document().unwrap().song();
        let positions = selected.positions(song);
        assert!(!positions.is_empty());
        assert!(
            positions
                .iter()
                .all(|at| (at.measure.get(), at.voice.get()) == (1, 1))
        );
        let blue = Rgb(1, 2, 3);
        let own = colors(VoiceIndex::new(1)).0;
        assert_eq!(selection_color(blue, Some(selected), true), own);
        assert_eq!(
            selection_color(blue, Some(selected), false),
            crate::canvas::color(blue)
        );
        harness.snapshot("voices_second_click");
        // A voice without notes: the cursor stays, and a notice says why.
        press(&mut harness, "Voice 3");
        let before = at(&harness);
        press(&mut harness, "Voice 3");
        assert_eq!(at(&harness), before);
        let notice = harness.state().notice().unwrap_or_default().to_owned();
        assert_eq!(notice, "Voice 3 has no notes in this track");
    }

    #[test]
    fn copied_bars_go_into_one_voice_from_the_paste_window() {
        let _gpu = crate::test_support::lock_gpu();
        let mut harness = app();
        let track = TrackIndex::new(0);
        let bar = Selection::Measures {
            anchor: gscore_model::MeasureIndex::new(0),
            focus: gscore_model::MeasureIndex::new(0),
            track: Some(track),
        };
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        editor.set_selection(Some(bar));
        let _ = editor.copy_selection().unwrap();
        harness.run();
        harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::V);
        harness.run();
        harness.get_by_label("Into voice 2").click();
        harness.run();
        harness.snapshot("paste_into_voice");
        harness.get_by_label("Paste").click();
        harness.run();
        let song = harness.state().document().unwrap().song();
        assert_eq!(
            song.measure_count(),
            1,
            "beside the notes there, no new bars"
        );
        assert!(uses_voices(song, track));
        assert_eq!(cursor(&harness).voice.get(), 1);
    }

    #[test]
    fn only_the_chosen_voice_is_heard_while_asked_for() {
        let mut harness = app();
        edit(
            &mut harness,
            "move_to_voice track=1 from=1 to=1 strings=6 to_voice=2",
        );
        harness.state_mut().play_pause();
        harness.run_steps(3);
        let heard = |harness: &App| -> Vec<u8> {
            let sequence = harness.state().playback.sequence().unwrap();
            let notes = sequence.performance.notes.iter();
            let mut strings: Vec<u8> = notes.map(|note| note.string).collect();
            strings.sort_unstable();
            strings.dedup();
            strings
        };
        assert_eq!(heard(&harness), [1, 2, 6]);
        press(&mut harness, "Hear only this voice");
        harness.run_steps(3);
        assert_eq!(heard(&harness), [1, 2]);
        press(&mut harness, "Voice 2");
        harness.run_steps(3);
        assert_eq!(heard(&harness), [6]);
        let state = harness.state().playback.state();
        assert_eq!(state, gscore_play::PlayState::Playing, "it plays on");
        press(&mut harness, "Hear only this voice");
        harness.run_steps(3);
        assert_eq!(heard(&harness), [1, 2, 6]);
    }

    #[test]
    fn a_voice_chosen_during_playback_stays_chosen() {
        let mut harness = app();
        edit(
            &mut harness,
            "move_to_voice track=1 from=1 to=1 strings=6 to_voice=2",
        );
        let shown = |harness: &App| {
            let app = harness.state();
            let tab = app.tabs.get(app.active).unwrap();
            let palette = super::super::edit_palette::palette_position(&app.playback, tab);
            palette.0.voice.get()
        };
        harness.state_mut().play_pause();
        harness.run_steps(3);
        press(&mut harness, "Voice 2");
        assert_eq!((cursor(&harness).voice.get(), shown(&harness)), (1, 1));
        // The keys do the same.
        harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Num1);
        harness.run_steps(3);
        assert_eq!((cursor(&harness).voice.get(), shown(&harness)), (0, 0));
        press(&mut harness, "Voice 2");
        let state = harness.state().playback.state();
        assert_eq!(state, gscore_play::PlayState::Playing);
        harness.state_mut().settings.return_on_stop = true;
        harness.state_mut().stop_playback();
        harness.run_steps(3);
        let at = cursor(&harness);
        assert_eq!((at.measure.get(), at.beat.get(), at.voice.get()), (0, 0, 1));
        assert_eq!(shown(&harness), 1);
    }

    #[test]
    fn the_page_shows_the_chosen_voices_dynamics() {
        let _gpu = crate::test_support::lock_gpu();
        let mut harness = app();
        edit(
            &mut harness,
            "move_to_voice track=1 from=1 to=1 strings=6 to_voice=2",
        );
        let soft = gscore_model::Dynamic::Pp;
        let mut at = Cursor::start(TrackIndex::new(0));
        at.voice = VoiceIndex::new(1);
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        let _ = editor
            .execute_command(gscore_edit::Command::SetDynamic {
                at: at.position(),
                dynamic: soft,
            })
            .unwrap();
        harness.run();
        press(&mut harness, "Voice 2");
        harness.run();
        harness.snapshot("voices_dynamics_second");
        press(&mut harness, "Voice 1");
        harness.run();
        harness.snapshot("voices_dynamics_first");
    }
}
