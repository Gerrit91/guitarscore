//! Which tracks the score shows: the cursor's track (as before), every track Guitar Pro
//! shows together (its multitrack view; a track hidden with its eye stays out), or one of
//! the song's named score views (GuitarScore's own: tracks in their order, their staves,
//! and whether empty staves are left out). Several tracks are stacked in every system with
//! their beats lined up; on screen the cursor's track is always among them.

use gscore_edit::{ActionId, Command, Cursor};
use gscore_model::{
    BeatIndex, BeatKind, Duration, LineScope, MeasureIndex, Song, SystemBreak, TrackIndex,
    TrackStaves, VoiceIndex,
};

/// The tracks a tab's score shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ScoreTracks {
    /// Only the cursor's track.
    #[default]
    Cursor,
    /// Every track shown in Guitar Pro's multitrack view, in song order.
    All,
    /// The song's score view at this position (all tracks once it is gone).
    View(usize),
}

/// What a score shows, resolved against the song.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ShownScore {
    /// The tracks, top to bottom.
    pub(crate) tracks: Vec<usize>,
    /// The staves a track shows instead of its own.
    pub(crate) staves: Vec<(TrackIndex, TrackStaves)>,
    /// Whether empty staves are left out: the view's own choice; `None` for the program's
    /// setting (one track, or all tracks).
    pub(crate) hide_empty_staves: Option<bool>,
    /// Whose rules its lines follow.
    pub(crate) lines: LineScope,
}

impl ScoreTracks {
    /// What the score shows for `song` with the cursor on `cursor`. With `cursor_shown`
    /// (on screen, where it must stay editable) the cursor's track is added where a view
    /// leaves it out; printed, the view is exactly as built.
    pub(crate) fn resolve(&self, song: &Song, cursor: usize, cursor_shown: bool) -> ShownScore {
        let count = song.track_count();
        let all = || -> Vec<usize> {
            song.tracks()
                .filter(|track| track.is_visible())
                .map(|track| track.index().get())
                .collect()
        };
        let mut shown = match self {
            ScoreTracks::Cursor => ShownScore {
                tracks: vec![cursor],
                ..ShownScore::default()
            },
            ScoreTracks::All => ShownScore {
                tracks: all(),
                ..ShownScore::default()
            },
            ScoreTracks::View(index) => match song.score_views().into_iter().nth(*index) {
                Some(view) => ShownScore {
                    tracks: view.tracks.iter().map(|entry| entry.track.get()).collect(),
                    staves: view
                        .tracks
                        .iter()
                        .map(|entry| (entry.track, entry.staves))
                        .collect(),
                    hide_empty_staves: Some(view.hide_empty_staves),
                    ..ShownScore::default()
                },
                None => ShownScore {
                    tracks: all(),
                    ..ShownScore::default()
                },
            },
        };
        shown.lines = self.lines(song, cursor);
        shown.tracks.retain(|&track| track < count);
        let missing = !shown.tracks.contains(&cursor);
        if (cursor_shown || shown.tracks.is_empty()) && missing && cursor < count {
            // Among all tracks, the cursor's goes in song order; a view gets it last.
            shown.tracks.push(cursor);
            if !matches!(self, ScoreTracks::View(_)) {
                shown.tracks.sort_unstable();
            }
        }
        if shown.tracks.is_empty() && count > 0 {
            shown.tracks.push(0);
        }
        shown
    }

    /// Whose rules the score's lines follow with the cursor on `cursor`.
    pub(crate) fn lines(&self, song: &Song, cursor: usize) -> LineScope {
        match self {
            ScoreTracks::Cursor => LineScope::Track(TrackIndex::new(cursor)),
            ScoreTracks::View(index) if *index < song.score_views().len() => {
                LineScope::View(*index)
            }
            ScoreTracks::All | ScoreTracks::View(_) => LineScope::Song,
        }
    }

    /// The tracks to lay out on screen, top to bottom (the cursor's among them).
    pub(crate) fn tracks(&self, song: &Song, cursor: usize) -> Vec<usize> {
        self.resolve(song, cursor, true).tracks
    }

    /// All tracks, or back to the cursor's alone (the View menu's "All tracks" key).
    pub(crate) fn toggle_all(&mut self) {
        *self = match self {
            ScoreTracks::Cursor => ScoreTracks::All,
            ScoreTracks::All | ScoreTracks::View(_) => ScoreTracks::Cursor,
        };
    }

    /// The track shown above (`step` -1) or below (`step` 1) `cursor`'s, if there is one:
    /// where Up past the top string and Down past the bottom one go.
    pub(crate) fn neighbour(&self, song: &Song, cursor: usize, step: isize) -> Option<usize> {
        let tracks = self.tracks(song, cursor);
        let at = tracks.iter().position(|&track| track == cursor)?;
        let next = at.checked_add_signed(step)?;
        tracks.get(next).copied()
    }

    /// The name the toolbar and menus show for this choice.
    pub(crate) fn label(&self, song: &Song) -> String {
        match self {
            ScoreTracks::Cursor => "One track".to_owned(),
            ScoreTracks::All => "All tracks".to_owned(),
            ScoreTracks::View(index) => song
                .score_views()
                .into_iter()
                .nth(*index)
                .map_or_else(|| "All tracks".to_owned(), |view| view.name),
        }
    }
}

/// The width of the eye's menu.
const MENU_WIDTH: f32 = 190.0;
/// The room for a menu row's checkmark, before its text.
const CHECK_ROOM: f32 = 22.0;

impl super::GuitarScoreApp {
    /// Shows `choice` in the active tab. A view that leaves the cursor's track out takes
    /// the cursor to its first track, at the same place in the music.
    pub(super) fn choose_score_tracks(&mut self, choice: ScoreTracks) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        tab.score = choice;
        let song = tab.document.song();
        let shown = choice.resolve(song, tab.track, false);
        if !shown.tracks.contains(&tab.track)
            && let Some(&first) = shown.tracks.first()
        {
            let from = tab.document.editor().cursor();
            let to = cursor_in_track(song, from, first, true);
            tab.track = first;
            tab.document.editor_mut().set_cursor(to);
        }
    }

    /// The toolbar's eye: a menu of which tracks the score shows (one track, all tracks,
    /// or one of the song's score views), what it leaves out (empty staves, runs of
    /// rests), and the dialog that builds the views.
    pub(super) fn score_view_button(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let current = tab.score;
        let mut entries = vec![
            (ScoreTracks::Cursor, "One track".to_owned()),
            (ScoreTracks::All, "All tracks".to_owned()),
        ];
        entries.extend(
            song.score_views()
                .into_iter()
                .enumerate()
                .map(|(index, view)| (ScoreTracks::View(index), view.name)),
        );
        let tip = format!("Score view: {}", current.label(song));
        let response =
            super::icons::toolbar_button(ui, super::icons::Icon::Eye, "Score view", &tip);
        let mut chosen = None;
        let mut edit = false;
        let view = &mut self.view;
        egui::Popup::menu(&response)
            // The switches stay open while ticked; a view chosen closes the menu.
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                // As wide as its longest name; the rows fill whatever they are given.
                let font = egui::TextStyle::Button.resolve(ui.style());
                let longest = entries
                    .iter()
                    .map(|(_, name)| {
                        let ink = egui::Color32::PLACEHOLDER;
                        let text = ui.painter().layout_no_wrap(name.clone(), font.clone(), ink);
                        text.size().x + CHECK_ROOM + 8.0
                    })
                    .fold(MENU_WIDTH, f32::max);
                ui.set_width(longest);
                for (choice, name) in &entries {
                    if check_row(ui, name, *choice == current).clicked() {
                        chosen = Some(*choice);
                        ui.close();
                    }
                }
                ui.separator();
                if check_row(ui, "Hide empty staves", view.hide_empty_staves)
                    .on_hover_text(
                        "With all tracks: leave a track out of a line where it plays nothing \
                         (each score view has its own choice)",
                    )
                    .clicked()
                {
                    view.hide_empty_staves = !view.hide_empty_staves;
                }
                if check_row(ui, "Multi-bar rests", view.multi_bar_rests)
                    .on_hover_text(
                        "Write a run of bars where every shown track rests as one bar with \
                         the number of bars above it",
                    )
                    .clicked()
                {
                    view.multi_bar_rests = !view.multi_bar_rests;
                }
                ui.separator();
                if check_row(ui, "Views and layouts…", false).clicked() {
                    edit = true;
                    ui.close();
                }
            });
        if let Some(choice) = chosen {
            self.choose_score_tracks(choice);
        }
        if edit {
            self.open_score_views();
        }
    }

    /// The View menu's choice of tracks: the cursor's track, all tracks, or one of the
    /// song's score views; and the dialog that builds the views.
    pub(super) fn score_view_menu(&mut self, ui: &mut egui::Ui) {
        let hint = super::toolbar::key_hint(&self.keymap, ActionId::ToggleMultitrack);
        let Some(tab) = self.tabs.get(self.active) else {
            ui.add_enabled(false, egui::Button::new("All tracks"));
            return;
        };
        let current = tab.score;
        let views: Vec<String> = tab
            .document
            .song()
            .score_views()
            .into_iter()
            .map(|view| view.name)
            .collect();
        let mut chosen = None;
        if ui
            .radio(current == ScoreTracks::Cursor, "One track")
            .on_hover_text("Only the track the cursor is on")
            .clicked()
        {
            chosen = Some(ScoreTracks::Cursor);
        }
        if ui
            .radio(current == ScoreTracks::All, "All tracks")
            .on_hover_text(format!(
                "Every track in one score, their beats lined up (the tracks Guitar Pro \
                 shows together){hint}"
            ))
            .clicked()
        {
            chosen = Some(ScoreTracks::All);
        }
        for (index, name) in views.iter().enumerate() {
            if ui
                .radio(current == ScoreTracks::View(index), name)
                .on_hover_text("A score view of this song")
                .clicked()
            {
                chosen = Some(ScoreTracks::View(index));
            }
        }
        if let Some(choice) = chosen {
            self.choose_score_tracks(choice);
            ui.close();
        }
        ui.checkbox(&mut self.view.hide_empty_staves, "Hide empty staves")
            .on_hover_text(
                "With all tracks: leave a track out of a line where it plays nothing (the \
                 first line and the cursor's track always show). Each score view has its own \
                 choice.",
            );
        ui.checkbox(&mut self.view.multi_bar_rests, "Multi-bar rests")
            .on_hover_text(
                "Write a run of bars where every shown track rests as one bar with the \
                 number of bars above it, as parts are printed",
            );
        if ui
            .button("Views and layouts…")
            .on_hover_text(
                "Build views of the score: which tracks, in what order, with which staves, and \
                 how many bars a line holds",
            )
            .clicked()
        {
            self.open_score_views();
            ui.close();
        }
    }
}

/// The break the score with the `shown` tracks has before `measure`: the track's own, or with
/// several shown, the multitrack line break, or a page break if any of them has one.
pub(crate) fn shown_break(
    song: &Song,
    track: TrackIndex,
    measure: MeasureIndex,
    shown: &[usize],
) -> SystemBreak {
    if shown.len() <= 1 {
        return own_break(song, track, measure);
    }
    if !page_break_tracks(song, shown, measure).is_empty() {
        return SystemBreak::Page;
    }
    if song
        .score_line_breaks()
        .get(measure.get())
        .copied()
        .unwrap_or(false)
    {
        SystemBreak::Line
    } else {
        SystemBreak::None
    }
}

/// Those of the `shown` tracks that start a page at `measure`: one is enough for all.
pub(super) fn page_break_tracks(
    song: &Song,
    shown: &[usize],
    measure: MeasureIndex,
) -> Vec<TrackIndex> {
    let tracks = shown.iter().copied().map(TrackIndex::new);
    tracks
        .filter(|&track| own_break(song, track, measure) == SystemBreak::Page)
        .collect()
}

fn own_break(song: &Song, track: TrackIndex, measure: MeasureIndex) -> SystemBreak {
    song.track(track)
        .and_then(|view| view.measure(measure))
        .map_or(SystemBreak::None, |view| view.system_break())
}

/// `command` as the score with the `shown` tracks means it: with several, a line break (from
/// the Bar menu or the palette) is the multitrack layout's, not the track's own; a page
/// break stays the track's, and is removed from every shown track that has it. Other commands
/// are unchanged.
pub(crate) fn for_score(command: Command, song: &Song, shown: &[usize]) -> Command {
    let Command::SetSystemBreak {
        track,
        measure,
        kind,
    } = command
    else {
        return command;
    };
    if shown.len() <= 1 {
        return command;
    }
    let score = song
        .score_line_breaks()
        .get(measure.get())
        .copied()
        .unwrap_or(false);
    let no_page = |track| Command::SetSystemBreak {
        track,
        measure,
        kind: SystemBreak::None,
    };
    let mut commands = Vec::new();
    match kind {
        SystemBreak::Page => return command,
        SystemBreak::Line => {
            commands.push(Command::SetScoreLineBreak { measure, on: true });
            if own_break(song, track, measure) == SystemBreak::Page {
                commands.push(no_page(track));
            }
        }
        SystemBreak::None => {
            if score {
                commands.push(Command::SetScoreLineBreak { measure, on: false });
            }
            let tracks = page_break_tracks(song, shown, measure);
            commands.extend(tracks.into_iter().map(no_page));
        }
    }
    match commands.len() {
        // Nothing to remove: the original does no harm.
        0 => command,
        1 => commands.pop().unwrap_or(command),
        _ => Command::Batch { commands },
    }
}

/// The cursor moved to `track`: the same measure, the beat of its first voice that
/// sounds when the cursor's beat starts, on its top string (`top`) or bottom string.
pub(crate) fn cursor_in_track(song: &Song, from: Cursor, track: usize, top: bool) -> Cursor {
    let track = TrackIndex::new(track);
    let strings = song.track(track).map_or(1, |view| view.string_count());
    let string = if top {
        1
    } else {
        u8::try_from(strings.max(1)).unwrap_or(1)
    };
    let onset = beat_onset(song, from.track, from.measure, from.voice, from.beat);
    let voice = VoiceIndex::new(0);
    // The last beat that starts at or before the cursor's beat.
    let mut beat = BeatIndex::new(0);
    if let Some(onset) = onset
        && let Some(view) = song
            .track(track)
            .and_then(|view| view.measure(from.measure))
            .and_then(|measure| measure.voice(voice))
    {
        let mut at = Duration::ZERO;
        for candidate in view.beats() {
            if candidate.kind() == BeatKind::Empty || candidate.is_grace() {
                continue;
            }
            if at > onset {
                break;
            }
            beat = candidate.index();
            let Some(next) = candidate
                .duration()
                .ok()
                .and_then(|d| at.checked_add(d).ok())
            else {
                break;
            };
            at = next;
        }
    }
    Cursor {
        staff: gscore_model::StaffIndex::new(0),
        track,
        measure: from.measure,
        voice,
        beat,
        string,
    }
}

/// When beat `beat` of `voice` starts in its measure; `None` if the model cannot tell.
fn beat_onset(
    song: &Song,
    track: TrackIndex,
    measure: MeasureIndex,
    voice: VoiceIndex,
    beat: BeatIndex,
) -> Option<Duration> {
    let view = song.track(track)?.measure(measure)?.voice(voice)?;
    let mut at = Duration::ZERO;
    for candidate in view.beats() {
        if candidate.index() == beat {
            return Some(at);
        }
        if candidate.kind() == BeatKind::Empty || candidate.is_grace() {
            continue;
        }
        at = at.checked_add(candidate.duration().ok()?).ok()?;
    }
    Some(at)
}

/// A menu row with a checkmark column: ticked when `checked`, the text after it.
fn check_row(ui: &mut egui::Ui, text: &str, checked: bool) -> egui::Response {
    let height = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(MENU_WIDTH), height),
        egui::Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, checked, text));
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 3.0, visuals.weak_bg_fill);
    }
    let ink = visuals.text_color();
    if checked {
        let mark = egui::Rect::from_center_size(
            egui::pos2(rect.left() + CHECK_ROOM / 2.0, rect.center().y),
            egui::vec2(10.0, 9.0),
        );
        let stroke = egui::Stroke::new(1.8, ink);
        ui.painter().add(egui::Shape::line(
            vec![
                egui::pos2(mark.left(), mark.center().y),
                egui::pos2(mark.left() + mark.width() * 0.4, mark.bottom()),
                egui::pos2(mark.right(), mark.top()),
            ],
            stroke,
        ));
    }
    ui.painter().text(
        egui::pos2(rect.left() + CHECK_ROOM, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::TextStyle::Button.resolve(ui.style()),
        ink,
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    use gscore_model::{ScoreView, ViewTrack};

    /// A song of `count` guitar tracks.
    fn song(count: usize) -> Song {
        let tunings = vec![gscore_model::testing::GUITAR_6; count];
        gscore_model::testing::song(&tunings, 1).unwrap()
    }

    fn view(tracks: &[usize], hide: bool) -> ScoreView {
        ScoreView {
            name: "Part".to_owned(),
            tracks: tracks
                .iter()
                .map(|&track| ViewTrack {
                    track: TrackIndex::new(track),
                    staves: TrackStaves::TAB_ONLY,
                })
                .collect(),
            hide_empty_staves: hide,
        }
    }

    #[test]
    fn all_tracks_are_those_guitar_pro_shows_and_the_cursors() {
        let mut song = song(4);
        assert_eq!(ScoreTracks::Cursor.tracks(&song, 2), [2]);
        assert_eq!(ScoreTracks::All.tracks(&song, 2), [0, 1, 2, 3]);
        let _ = song.set_track_visible(TrackIndex::new(1), false).unwrap();
        let _ = song.set_track_visible(TrackIndex::new(2), false).unwrap();
        assert_eq!(ScoreTracks::All.tracks(&song, 0), [0, 3]);
        // On screen the cursor's hidden track stays, in song order; printed it does not.
        assert_eq!(ScoreTracks::All.tracks(&song, 2), [0, 2, 3]);
        assert_eq!(ScoreTracks::All.resolve(&song, 2, false).tracks, [0, 3]);
    }

    #[test]
    fn a_view_shows_its_tracks_in_its_order_with_its_staves() {
        let mut song = song(4);
        let _ = song.set_score_views(&[view(&[3, 1], true)]).unwrap();
        let shown = ScoreTracks::View(0).resolve(&song, 3, true);
        assert_eq!(shown.tracks, [3, 1]);
        assert_eq!(
            shown.staves,
            [
                (TrackIndex::new(3), TrackStaves::TAB_ONLY),
                (TrackIndex::new(1), TrackStaves::TAB_ONLY)
            ]
        );
        assert_eq!(shown.hide_empty_staves, Some(true));
        // The cursor elsewhere: last on screen, left out when printed.
        assert_eq!(ScoreTracks::View(0).tracks(&song, 0), [3, 1, 0]);
        assert_eq!(ScoreTracks::View(0).resolve(&song, 0, false).tracks, [3, 1]);
        // A view that is gone shows all tracks.
        assert_eq!(ScoreTracks::View(4).tracks(&song, 0), [0, 1, 2, 3]);
        assert_eq!(ScoreTracks::View(0).label(&song), "Part");
    }

    #[test]
    fn neighbours_are_the_shown_tracks_above_and_below() {
        let mut song = song(6);
        let _ = song.set_score_views(&[view(&[5, 0, 2], false)]).unwrap();
        let shown = ScoreTracks::View(0);
        assert_eq!(shown.neighbour(&song, 0, -1), Some(5));
        assert_eq!(shown.neighbour(&song, 0, 1), Some(2));
        assert_eq!(shown.neighbour(&song, 5, -1), None);
        assert_eq!(shown.neighbour(&song, 2, 1), None);
        assert_eq!(ScoreTracks::Cursor.neighbour(&song, 1, 1), None);
    }

    fn line_break(measure: usize, kind: SystemBreak) -> Command {
        Command::SetSystemBreak {
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(measure),
            kind,
        }
    }

    #[test]
    fn with_several_tracks_a_line_break_is_the_multitrack_layouts() {
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).unwrap();
        // One track: unchanged.
        let one = for_score(line_break(2, SystemBreak::Line), &song, &[0]);
        assert_eq!(one, line_break(2, SystemBreak::Line));
        // Several: the multitrack break.
        let several = for_score(line_break(2, SystemBreak::Line), &song, &[0, 1]);
        assert_eq!(
            several,
            Command::SetScoreLineBreak {
                measure: MeasureIndex::new(2),
                on: true
            }
        );
        // A page break stays the track's; removing nothing changes nothing.
        let page = for_score(line_break(2, SystemBreak::Page), &song, &[0, 1]);
        assert_eq!(page, line_break(2, SystemBreak::Page));
        let none = for_score(line_break(2, SystemBreak::None), &song, &[0, 1]);
        assert_eq!(none, line_break(2, SystemBreak::None));
        // Other commands pass through.
        let tempo = Command::SetTempo { tempo: 90 };
        assert_eq!(for_score(tempo.clone(), &song, &[0, 1]), tempo);
    }

    #[test]
    fn a_page_break_of_any_shown_track_is_seen_and_removed_from_all() {
        let guitar = gscore_model::testing::GUITAR_6;
        let mut song = gscore_model::testing::song(&[guitar, guitar, guitar], 4).unwrap();
        let at = MeasureIndex::new(2);
        for track in [1, 2] {
            let _ = song
                .set_system_break(TrackIndex::new(track), at, SystemBreak::Page)
                .unwrap();
        }
        let first = TrackIndex::new(0);
        assert_eq!(shown_break(&song, first, at, &[0]), SystemBreak::None);
        assert_eq!(shown_break(&song, first, at, &[0, 1]), SystemBreak::Page);
        let remove = for_score(line_break(2, SystemBreak::None), &song, &[0, 1]);
        let _ = remove.apply(&mut song).unwrap();
        assert_eq!(shown_break(&song, first, at, &[0, 1]), SystemBreak::None);
        // A track that is not shown keeps its own.
        assert_eq!(
            page_break_tracks(&song, &[0, 1, 2], at),
            [TrackIndex::new(2)]
        );
    }
}
