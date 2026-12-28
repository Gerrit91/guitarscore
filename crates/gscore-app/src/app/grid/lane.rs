//! The automation lanes of the song grid: under a track its volume or its pan along the
//! bars, under the master row those of the master and the tempo, as a line with a point
//! wherever it changes. The row's menu opens and closes them.
//! A lane is a row high and only shows; one at a time unfolds to be edited.
//!
//! A click adds a point on the nearest beat, a drag moves one (Ctrl: anywhere in the bar), a
//! right click makes it sudden or gradual, opens it to be typed in (`lane_point`) or deletes it. The first point is the mixer's own
//! value, which the song starts with.

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use gscore_edit::Command;
use gscore_model::{MASTER_UNITY, MeasureIndex, MixTarget, Song, TempoChange, TrackIndex};

use super::lane_point::{MOVES, PointForm, STAYS};
use super::rows::{TrackRow, color32};
use super::{GridAction, GridView, MEASURE_WIDTH, mixer};
use crate::app::icons::{self, Icon};
use crate::app::media::MediaState;
use crate::app::style;

/// How many track rows a lane is high, and the one unfolded for editing.
const FOLDED_ROWS: usize = 1;
const UNFOLDED_ROWS: usize = 4;
/// Room above and below the line, so a point at an end is drawn whole.
const MARGIN: f32 = 6.0;
/// The same in a lane or row that only shows the line.
const SHOWN_MARGIN: f32 = 3.0;
/// How big a point is, and how near it the pointer takes it.
const POINT: f32 = 3.5;
const GRAB: f32 = 6.0;
/// How strong the area under the line is.
const FILL: f32 = 0.35;

/// Whose automation a lane shows. The master's lanes are below every track's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(in crate::app) enum LaneOwner {
    Track(usize),
    Master,
}

/// What a lane shows; the tempo is the master's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(in crate::app) enum LaneKind {
    Volume,
    Pan,
    Tempo,
}

impl LaneKind {
    pub(super) const TRACK: [LaneKind; 2] = [LaneKind::Volume, LaneKind::Pan];
    pub(super) const MASTER: [LaneKind; 3] = [LaneKind::Volume, LaneKind::Pan, LaneKind::Tempo];

    fn name(self) -> &'static str {
        match self {
            LaneKind::Volume => "Volume",
            LaneKind::Pan => "Pan",
            LaneKind::Tempo => "Tempo",
        }
    }

    /// `None` for the tempo.
    fn target(self) -> Option<MixTarget> {
        match self {
            LaneKind::Volume => Some(MixTarget::Volume),
            LaneKind::Pan => Some(MixTarget::Pan),
            LaneKind::Tempo => None,
        }
    }
}

/// An open lane: whose it is, and what it shows. In the order they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(in crate::app) struct OpenLane {
    pub(in crate::app) owner: LaneOwner,
    pub(super) kind: LaneKind,
}

impl OpenLane {
    /// The lane of the volume, or the pan, of `track`.
    pub(in crate::app) fn of_track(track: usize, kind: LaneKind) -> Self {
        OpenLane {
            owner: LaneOwner::Track(track),
            kind,
        }
    }

    /// The song's tempo.
    pub(in crate::app) const TEMPO: OpenLane = OpenLane {
        owner: LaneOwner::Master,
        kind: LaneKind::Tempo,
    };

    /// The track it belongs to; none for the master's.
    pub(in crate::app) fn track(self) -> Option<usize> {
        match self.owner {
            LaneOwner::Track(track) => Some(track),
            LaneOwner::Master => None,
        }
    }

    /// The same lane after `command` ran (or was `undone`), which may have moved its track;
    /// `None` when the track is gone.
    pub(in crate::app) fn after(self, command: &Command, undone: bool) -> Option<Self> {
        let owner = match self.owner {
            LaneOwner::Track(track) => LaneOwner::Track(command.track_after(track, undone)?),
            LaneOwner::Master => LaneOwner::Master,
        };
        Some(OpenLane { owner, ..self })
    }

    /// The volume that is 0 dB.
    pub(super) fn unity(self) -> u8 {
        match self.owner {
            LaneOwner::Track(_) => mixer::TRACK_UNITY,
            LaneOwner::Master => MASTER_UNITY,
        }
    }

    pub(super) fn value_text(self, value: u16) -> String {
        match self.kind {
            LaneKind::Volume => mixer::db_text(midi(value), self.unity()),
            LaneKind::Pan => mixer::pan_label(midi(value)),
            LaneKind::Tempo => format!("{value} BPM"),
        }
    }

    /// How many track rows it is high, when `unfolded` is the lane being edited.
    pub(in crate::app) fn rows(self, unfolded: Option<OpenLane>) -> usize {
        if unfolded == Some(self) {
            UNFOLDED_ROWS
        } else {
            FOLDED_ROWS
        }
    }
}

fn midi(value: u16) -> u8 {
    u8::try_from(value).unwrap_or(127).min(127)
}

/// How far before its beat the first point of a jump is, in thousandths of a bar: not to be
/// heard, and far enough that a tempo is not taken for one on the beat.
const JUMP: u16 = 2;
/// That place before a bar line.
const LAST_PLACE: u16 = 1000 - JUMP;

/// One point as drawn.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Point {
    pub(super) measure: usize,
    /// The place in its bar, in thousandths.
    pub(super) place: u16,
    /// 0 to 127, or a tempo.
    pub(super) value: u16,
    pub(super) gradual: bool,
}

impl Point {
    /// The song's start, whose value is the mixer's.
    pub(super) fn is_start(self) -> bool {
        self.measure == 0 && self.place == 0
    }

    /// Its bar, and its place there.
    pub(super) fn spot(self) -> (usize, u16) {
        (self.measure, self.place)
    }

    fn at_spot(self, (measure, place): (usize, u16)) -> Self {
        Point {
            measure,
            place,
            ..self
        }
    }

    /// Where the first point of a jump on this one's beat is.
    /// None right after the song's start, whose value is the mixer's.
    fn spot_before(self) -> Option<(usize, u16)> {
        match self.place {
            0 => self.measure.checked_sub(1).map(|bar| (bar, LAST_PLACE)),
            place => place.checked_sub(JUMP).map(|place| (self.measure, place)),
        }
        .filter(|spot| *spot != (0, 0))
    }

    /// Whether this is the first point of a jump on the beat of `later`.
    fn jumps_at(self, later: Point) -> bool {
        !self.is_start()
            && if later.place == 0 {
                self.measure.checked_add(1) == Some(later.measure) && self.place >= LAST_PLACE
            } else {
                let gap = later.place.checked_sub(self.place);
                self.measure == later.measure && gap.is_some_and(|gap| (1..=JUMP).contains(&gap))
            }
    }

    /// Where it is, in bars from the song's start.
    pub(super) fn at(self) -> f32 {
        self.measure as f32 + f32::from(self.place) / 1000.0
    }
}

/// What the score writes at a tempo change.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct TempoText {
    /// Written before the tempo, such as "rit.".
    pub(super) label: String,
    /// The tempo is played and not written.
    pub(super) hidden: bool,
}

/// The tracks' automation: the open lanes, and what is hidden.
pub(super) struct Lanes {
    pub(super) open: Vec<LaneData>,
    pub(super) hidden: Vec<LaneData>,
}

impl Lanes {
    /// Reads the lanes in `open`, and those that change something and are not open.
    pub(super) fn read(
        song: &Song,
        tempos: &[TempoChange],
        rows: &[TrackRow],
        open: &[OpenLane],
    ) -> Self {
        let read = |lane: OpenLane| LaneData::read(song, tempos, lane);
        let tracks = rows.iter().enumerate().flat_map(|(track, row)| {
            let owner = LaneOwner::Track(track);
            let kinds = LaneKind::TRACK.into_iter().zip(row.changes);
            kinds.filter_map(move |(kind, changes)| changes.then_some(OpenLane { owner, kind }))
        });
        let owner = LaneOwner::Master;
        let master = LaneKind::MASTER.map(|kind| OpenLane { owner, kind });
        Lanes {
            open: open.iter().copied().filter_map(read).collect(),
            hidden: tracks
                .chain(master)
                .filter(|lane| !open.contains(lane))
                .filter_map(read)
                .filter(LaneData::is_automation)
                .collect(),
        }
    }

    /// Takes the tempo's switch from the song's `settings`.
    pub(super) fn tempo_switch(&mut self, settings: Option<&MediaState>) {
        let mut lanes = self.open.iter_mut().chain(&mut self.hidden);
        if let Some(lane) = lanes.find(|lane| lane.open.kind == LaneKind::Tempo) {
            lane.off = settings.is_some_and(|settings| settings.tempo_off);
            lane.settings = settings.cloned();
        }
    }

    /// The sync of the audio or video is on, and what it does now.
    pub(super) fn tempo_is_synced(&mut self, synced: Synced) {
        for lane in self.open.iter_mut().chain(&mut self.hidden) {
            lane.synced = (lane.open.kind == LaneKind::Tempo).then_some(synced);
        }
    }

    /// Marks the volume and pan of what is muted. The tempo counts without the score's sound.
    pub(super) fn mark_muted(&mut self, rows: &[TrackRow], song_heard: bool) {
        for lane in self.open.iter_mut().chain(&mut self.hidden) {
            let row = lane.open.track().and_then(|track| rows.get(track));
            let heard = song_heard && row.is_none_or(|row| row.audible);
            lane.muted = !heard && lane.open.kind != LaneKind::Tempo;
        }
    }

    /// Which of the master's values change within the song.
    pub(super) fn master_changes(&self) -> [bool; 3] {
        LaneKind::MASTER.map(|kind| {
            let mut lanes = self.open.iter().chain(&self.hidden);
            lanes.any(|lane| {
                lane.open.owner == LaneOwner::Master
                    && lane.open.kind == kind
                    && lane.is_automation()
            })
        })
    }
}

/// The entries of a row's menu that open and close its lanes; `changes` says which of
/// `kinds` have points.
pub(super) fn row_menu(
    ui: &mut egui::Ui,
    owner: LaneOwner,
    kinds: &[LaneKind],
    changes: &[bool],
    view: GridView,
    actions: &mut Vec<GridAction>,
) {
    for (&kind, &changes) in kinds.iter().zip(changes) {
        let lane = OpenLane { owner, kind };
        let verb = if view.lanes.contains(&lane) {
            "Hide"
        } else if changes {
            "Show"
        } else {
            "Add"
        };
        let name = kind.name().to_lowercase();
        if ui.button(format!("{verb} {name} automation")).clicked() {
            actions.push(GridAction::ToggleLane(lane));
            // A new one is there to be edited.
            if verb == "Add" {
                actions.push(GridAction::UnfoldLane(lane));
            }
            ui.close();
        }
    }
    all_lanes_menu(ui, view, actions);
}

/// The right-click menu of a row that has no automation of its own (the audio and video): the
/// lanes of the whole song, if there are any.
pub(super) fn media_menu(response: &egui::Response, view: GridView, actions: &mut Vec<GridAction>) {
    if !view.lanes.is_empty() || !view.hidden_lanes.is_empty() {
        response.context_menu(|ui| all_lanes_menu(ui, view, actions));
    }
}

/// The entries that open and close the lanes of the whole song.
fn all_lanes_menu(ui: &mut egui::Ui, view: GridView, actions: &mut Vec<GridAction>) {
    if !view.hidden_lanes.is_empty() && ui.button("Show all automations").clicked() {
        actions.push(GridAction::ShowLanes(view.hidden_lanes.to_vec()));
        ui.close();
    }
    if !view.lanes.is_empty() && ui.button("Hide all automations").clicked() {
        actions.push(GridAction::HideLanes);
        ui.close();
    }
}

/// What a lane shows, read before drawing.
pub(super) struct LaneData {
    pub(super) open: OpenLane,
    /// In the song's order; the first is the song's start.
    pub(super) points: Vec<Point>,
    /// What is written at the points of a tempo lane, by bar and place, where it is anything.
    texts: Vec<((usize, u16), TempoText)>,
    /// The beats of each bar.
    beats: Vec<u8>,
    /// The changes are switched off.
    off: bool,
    /// The audio's or video's sync is on: its tempo holds instead while it plays along.
    synced: Option<Synced>,
    /// Its track or the score is muted. The sliders still move with the changes.
    muted: bool,
    /// Where the tempo's switch is kept; the others are in the song.
    settings: Option<MediaState>,
}

impl LaneData {
    /// Reads `open`; `tempos` are the song's tempo changes.
    pub(super) fn read(song: &Song, tempos: &[TempoChange], open: OpenLane) -> Option<Self> {
        let first = TrackIndex::new(open.track().unwrap_or(0));
        let bars = || (0..song.measure_count()).map(MeasureIndex::new);
        let mix = |(measure, point): (MeasureIndex, gscore_model::MixPoint)| Point {
            measure: measure.get(),
            place: (point.position * 1000.0).round().clamp(0.0, 1000.0) as u16,
            value: u16::from(point.value),
            gradual: point.gradual,
        };
        let (start, changes, off): (u16, Vec<Point>, bool) =
            match (open.kind.target(), open.track()) {
                (Some(target), Some(track)) => {
                    let track = TrackIndex::new(track);
                    let sound = song.track_sound(track)?;
                    let start = match target {
                        MixTarget::Volume => sound.volume,
                        MixTarget::Pan => sound.pan,
                    };
                    let points = bars().flat_map(|bar| {
                        let points = song.mix_points(track, bar).into_iter();
                        points.map(move |point| (bar, point))
                    });
                    let points = points.filter(|(_, point)| point.target == target).map(mix);
                    let off = !song.mix_points_play(track, target);
                    (u16::from(start), points.collect(), off)
                }
                (Some(target), None) => {
                    let master = song.master_mix();
                    let start = match target {
                        MixTarget::Volume => master.volume,
                        MixTarget::Pan => master.pan,
                    };
                    let points = song.written_master_points(target).into_iter().map(mix);
                    let off = !song.master_points_play(target);
                    (u16::from(start), points.collect(), off)
                }
                (None, _) => {
                    let bpm = |tempo: u32| u16::try_from(tempo).unwrap_or(u16::MAX);
                    let points = tempos.iter().map(|change| Point {
                        measure: change.measure.get(),
                        place: change.place,
                        value: bpm(change.tempo),
                        gradual: change.gradual,
                    });
                    (bpm(song.tempo()), points.collect(), false)
                }
            };
        let mut points = vec![Point {
            value: start,
            ..Point::default()
        }];
        for point in changes {
            match points.first_mut() {
                Some(start) if point.is_start() => start.gradual = point.gradual,
                _ => points.push(point),
            }
        }
        let beats = bars()
            .map(|bar| {
                song.track(first)
                    .and_then(|track| track.measure(bar))
                    .and_then(|measure| measure.time_signature().ok())
                    .map_or(4, |signature| signature.numerator().max(1))
            })
            .collect();
        let mut texts = Vec::new();
        if open.kind == LaneKind::Tempo {
            let start = TempoText {
                label: song.tempo_label().to_owned(),
                hidden: song.tempo_is_hidden(MeasureIndex::new(0)),
            };
            texts.push(((0, 0), start));
            let later = tempos.iter().map(|change| {
                let text = TempoText {
                    label: change.label.clone(),
                    hidden: change.hidden,
                };
                ((change.measure.get(), change.place), text)
            });
            texts.extend(later.filter(|(at, _)| *at != (0, 0)));
        }
        Some(LaneData {
            open,
            points,
            texts,
            beats,
            off,
            synced: None,
            muted: false,
            settings: None,
        })
    }

    pub(super) fn bar_count(&self) -> usize {
        self.beats.len()
    }

    /// The value where the line is `at` bars from the song's start.
    pub(super) fn value_at(&self, at: f32) -> u16 {
        let after = self.points.partition_point(|point| point.at() <= at);
        let Some(from) = after.checked_sub(1).and_then(|last| self.points.get(last)) else {
            return self.points.first().map_or(0, |start| start.value);
        };
        match self.points.get(after) {
            Some(to) if from.gradual => {
                let share = (at - from.at()) / (to.at() - from.at()).max(f32::EPSILON);
                egui::lerp(f32::from(from.value)..=f32::from(to.value), share).round() as u16
            }
            _ => from.value,
        }
    }

    /// A new point `at` bars from the song's start, on the line.
    fn point_at(&self, at: f32, free: bool) -> Point {
        let (measure, place) = self.place(at, free);
        let mut point = Point {
            measure,
            place,
            ..Point::default()
        };
        point.value = self.value_at(point.at());
        point
    }

    pub(super) fn beats(&self, measure: usize) -> f32 {
        f32::from(self.beats.get(measure).copied().unwrap_or(4))
    }

    /// The bar and place `at` bars from the song's start, on the nearest beat unless `free`.
    fn place(&self, at: f32, free: bool) -> (usize, u16) {
        let last = self.beats.len().saturating_sub(1);
        let at = at.max(0.0);
        let measure = (at.floor() as usize).min(last);
        let share = (at - measure as f32).clamp(0.0, 1.0);
        if free {
            return (measure, (share * 1000.0).round() as u16);
        }
        let beats = self.beats(measure);
        let beat = (share * beats).round();
        if beat >= beats && measure < last {
            return (measure.saturating_add(1), 0);
        }
        // The song's last bar has no beat after its last one.
        let beat = beat.min(beats - 1.0);
        (measure, (beat / beats * 1000.0).round() as u16)
    }

    /// Sets `point`; at the song's start it only says whether the value moves gradually.
    pub(super) fn set(&self, point: Point) -> Command {
        let (measure, position) = (MeasureIndex::new(point.measure), point.place);
        let gradual = point.gradual;
        let Some(target) = self.open.kind.target() else {
            return Command::SetTempoPoint {
                measure,
                position,
                tempo: u32::from(point.value),
                gradual,
            };
        };
        let value = midi(point.value);
        match self.open.owner {
            LaneOwner::Track(track) => Command::SetMixPoint {
                track: TrackIndex::new(track),
                measure,
                position,
                target,
                value,
                gradual,
            },
            LaneOwner::Master => Command::SetMasterPoint {
                measure,
                position,
                target,
                value,
                gradual,
            },
        }
    }

    /// Whether there are points to delete.
    fn changes(&self) -> bool {
        self.points.len() > 1 || self.points.first().is_some_and(|start| start.gradual)
    }

    /// Whether the song has this automation. A tempo that is only written again is a mark in
    /// the score and none.
    fn is_automation(&self) -> bool {
        match self.open.kind {
            LaneKind::Tempo => self.varies(),
            LaneKind::Volume | LaneKind::Pan => self.changes(),
        }
    }

    /// Whether the changes are not heard.
    fn silent(&self) -> bool {
        self.off || self.synced.is_some() || self.muted
    }

    /// Whether the line is anything but level: a change to the same value (a tempo written
    /// again) is none to see.
    pub(super) fn varies(&self) -> bool {
        let mut values = self.points.iter().map(|point| point.value);
        let start = values.next();
        values.any(|value| Some(value) != start)
    }

    /// Switches the changes on or off. Guitar Pro has no such switch for the tempo: that one
    /// is GuitarScore's own.
    fn switch(&self, on: bool) -> Command {
        let Some(target) = self.open.kind.target() else {
            let settings = self.settings.clone().unwrap_or_default();
            return Command::SetSongMedia {
                state: Some(settings.with_tempo(on).to_json()),
            };
        };
        match self.open.owner {
            LaneOwner::Track(track) => Command::SwitchMixPoints {
                track: TrackIndex::new(track),
                target,
                on,
            },
            LaneOwner::Master => Command::SwitchMasterPoints { target, on },
        }
    }

    /// Removes every point (one undo step). What is added later is heard.
    fn delete(&self) -> Command {
        let points = self.points.iter().map(|point| self.remove(*point));
        let on = self.off.then(|| self.switch(true));
        Command::Batch {
            commands: points.chain(on).collect(),
        }
    }

    fn remove(&self, point: Point) -> Command {
        let (measure, position) = (MeasureIndex::new(point.measure), point.place);
        let Some(target) = self.open.kind.target() else {
            return Command::RemoveTempoPoint { measure, position };
        };
        match self.open.owner {
            LaneOwner::Track(track) => Command::RemoveMixPoint {
                track: TrackIndex::new(track),
                measure,
                position,
                target,
            },
            LaneOwner::Master => Command::RemoveMasterPoint {
                measure,
                position,
                target,
            },
        }
    }

    /// Sets the value the song starts with, which is the mixer's; `None` for the tempo,
    /// whose start is a point like any other.
    fn set_start(&self, value: u16) -> Option<Command> {
        let value = midi(value);
        Some(match (self.open.owner, self.open.kind.target()?) {
            (LaneOwner::Track(track), MixTarget::Volume) => Command::SetTrackVolume {
                track: TrackIndex::new(track),
                volume: value,
            },
            (LaneOwner::Track(track), MixTarget::Pan) => Command::SetTrackPan {
                track: TrackIndex::new(track),
                pan: value,
            },
            (LaneOwner::Master, MixTarget::Volume) => Command::SetMasterVolume { volume: value },
            (LaneOwner::Master, MixTarget::Pan) => Command::SetMasterPan { pan: value },
        })
    }

    /// What is written at `point`.
    pub(super) fn text(&self, point: Point) -> TempoText {
        let at = (point.measure, point.place);
        let known = self.texts.iter().find(|(place, _)| *place == at);
        known.map(|(_, text)| text.clone()).unwrap_or_default()
    }

    /// The point `point` jumps to: the one on the beat right after it, close enough that the
    /// value changes at once there.
    pub(super) fn jumps_to(&self, point: Point) -> Option<Point> {
        let mut later = self.points.iter().copied();
        later.find(|later| point.jumps_at(*later))
    }

    /// The point (not the song's start) that is where `at` is.
    pub(super) fn known_at(&self, at: Point) -> Option<Point> {
        let mut points = self.points.iter().copied();
        points.find(|point| point.spot() == at.spot() && !point.is_start())
    }

    /// The points once `from` is gone and `to` is there, each with the one it was before.
    ///
    /// Two points on one beat make a jump: the value arrives at the first and goes on from the
    /// second. A point from before the beat becomes the first, any other one the second; a
    /// third takes the place of the one it stands for. The first is kept right before the
    /// beat, so files and the player need no order of two points at one place, and goes back
    /// onto the beat when the second leaves.
    fn arranged(&self, from: Option<Point>, to: Option<Point>) -> Vec<(Option<Point>, Point)> {
        let leaves = from.filter(|from| !from.is_start());
        let mut all: Vec<(Option<Point>, Point)> = Vec::new();
        for &point in &self.points {
            if leaves.is_some_and(|from| from.spot() == point.spot()) {
                continue;
            }
            let settles = leaves.filter(|from| {
                point.jumps_at(*from) && to.is_none_or(|to| to.spot() != from.spot())
            });
            let now = settles.map_or(point, |from| point.at_spot(from.spot()));
            all.push((Some(point), now));
        }
        let Some(to) = to else {
            return all;
        };
        let mut placed = to;
        let known = all.iter().find(|(_, now)| now.spot() == to.spot());
        if let Some((_, known)) = known.copied() {
            let again = from.is_none() && known.value == to.value;
            let before = to.spot_before().filter(|_| !to.is_start() && !again);
            // The first point of a jump that is there already has to go, or is the new one.
            let first = |now: &Point| before.is_some() && now.jumps_at(to);
            let had_first = all.iter().any(|(_, now)| first(now));
            match before {
                Some(before) if from.is_some_and(|from| from.at() < to.at()) => {
                    all.retain(|(_, now)| !first(now));
                    placed = to.at_spot(before);
                }
                Some(before) if !had_first => {
                    for (_, now) in &mut all {
                        if now.spot() == to.spot() {
                            *now = now.at_spot(before);
                        }
                    }
                }
                _ => all.retain(|(_, now)| now.spot() != to.spot()),
            }
        }
        all.push((from, placed));
        all.sort_by(|(_, a), (_, b)| a.at().total_cmp(&b.at()));
        all
    }

    /// Puts `to` in, in place of `from`: one undo step. What is written there moves along.
    pub(super) fn put(&self, from: Option<Point>, to: Point) -> Command {
        self.put_with(from, to, self.text(from.unwrap_or(to)))
    }

    /// [`Self::put`] with what is written at a tempo.
    pub(super) fn put_with(&self, from: Option<Point>, to: Point, text: TempoText) -> Command {
        self.rearrange(from, Some((to, text)))
    }

    /// Where a point put at `to` in place of `from` ends up.
    pub(super) fn lands(&self, from: Option<Point>, to: Point) -> (usize, u16) {
        let points = self.arranged(from, Some(to));
        let first = points.iter().any(|(_, now)| *now != to && now.jumps_at(to));
        let placed = points.iter().find(|(before, now)| {
            *before == from && (now.spot() == to.spot() || (first && now.jumps_at(to)))
        });
        placed.map_or(to.spot(), |(_, now)| now.spot())
    }

    /// Takes `point` out; the first point of its jump goes back onto the beat.
    pub(super) fn take(&self, point: Point) -> Command {
        self.rearrange(Some(point), None)
    }

    /// The commands from the lane's points to [`Self::arranged`].
    fn rearrange(&self, from: Option<Point>, to: Option<(Point, TempoText)>) -> Command {
        let points = self.arranged(from, to.as_ref().map(|(to, _)| *to));
        let stays = |point: &Point| points.iter().any(|(_, now)| now.spot() == point.spot());
        let gone = self.points.iter().filter(|point| !stays(point));
        let mut commands: Vec<Command> = gone.map(|point| self.remove(*point)).collect();
        let start = self.points.first().copied().unwrap_or_default();
        for (_, now) in &points {
            if self.points.contains(now) {
                continue;
            }
            match self.set_start(now.value).filter(|_| now.is_start()) {
                Some(command) => {
                    commands.push(command);
                    if now.gradual != start.gradual {
                        commands.push(self.set(*now));
                    }
                }
                None => commands.push(self.set(*now)),
            }
        }
        if self.open.kind == LaneKind::Tempo {
            for (before, now) in &points {
                let is_new = to.as_ref().is_some_and(|(to, _)| {
                    *before == from && (now.spot() == to.spot() || now.jumps_at(*to))
                });
                let mut text = match (&to, before) {
                    (Some((_, text)), _) if is_new => text.clone(),
                    (_, Some(before)) if before.spot() != now.spot() => {
                        let mut text = self.text(*before);
                        // Its label is written on the beat now, by the other point.
                        if to.as_ref().is_some_and(|(_, new)| new.label == text.label) {
                            text.label.clear();
                        }
                        text.hidden = false;
                        text
                    }
                    _ => continue,
                };
                // The score writes only the tempo it goes on with.
                text.hidden |= points.iter().any(|(_, later)| now.jumps_at(*later));
                if text != self.text(*now) {
                    commands.push(Command::SetTempoLabel {
                        measure: MeasureIndex::new(now.measure),
                        position: now.place,
                        label: text.label,
                        hidden: text.hidden,
                    });
                }
            }
        }
        match <[Command; 1]>::try_from(commands) {
            Ok([command]) => command,
            Err(commands) => Command::Batch { commands },
        }
    }

    fn label(&self, ui: &egui::Ui, response: &egui::Response, row: Option<&TrackRow>) {
        ui.ctx().accesskit_node_builder(response.id, |node| {
            let name = row.map_or("Master", |row| row.name.as_str());
            let heard = if self.synced == Some(Synced::Waits) {
                ", the sync is on and nothing plays along"
            } else if self.synced.is_some() {
                ", not heard: the sync sets the tempo"
            } else if self.muted {
                ", muted"
            } else {
                ""
            };
            node.set_label(format!("{} automation of {name}{heard}", self.name()));
            node.set_role(egui::Role::Group);
        });
    }

    /// The lines between the bars of `area`, `mw` wide, and with `beats` those between their
    /// beats once they are far enough apart to tell.
    fn grid_lines(&self, painter: &egui::Painter, area: Rect, mw: f32, line: Stroke, beats: bool) {
        let shown = painter.clip_rect();
        let first = ((shown.left() - area.left()) / mw).floor().max(0.0) as usize;
        let last = (((shown.right() - area.left()) / mw).ceil() as usize).min(self.beats.len());
        for measure in first..=last {
            let x = area.left() + measure as f32 * mw;
            painter.vline(x, area.y_range(), line);
            let count = self.beats(measure);
            if beats && measure < last && mw / count >= 9.0 {
                for beat in 1..count as usize {
                    let x = x + beat as f32 / count * mw;
                    let line = Stroke::new(0.5, line.color.gamma_multiply(0.6));
                    painter.vline(x, area.y_range(), line);
                }
            }
        }
        if beats && self.open.kind == LaneKind::Pan {
            painter.hline(area.x_range(), area.center().y, line);
        }
        for y in [area.top(), area.bottom()] {
            painter.hline(area.x_range(), y, line);
        }
    }

    pub(super) fn name(&self) -> &'static str {
        self.open.kind.name()
    }

    /// The beat a point is on, 1 for the bar's first.
    pub(super) fn beat_text(&self, point: Point) -> String {
        let beat = f32::from(point.place) / 1000.0 * self.beats(point.measure) + 1.0;
        let beat = format!("{beat:.2}");
        beat.trim_end_matches('0').trim_end_matches('.').to_owned()
    }

    fn describe(&self, point: Point) -> String {
        let jump = self.jumps_to(point);
        let on = jump.unwrap_or(point);
        format!(
            "Bar {}, beat {}{}: {}",
            on.measure.saturating_add(1),
            self.beat_text(on),
            if jump.is_some() {
                ", before the jump"
            } else {
                ""
            },
            self.open.value_text(point.value)
        )
    }

    /// The lane's own menu, on its name and on its line; `at` is where a point is typed, and
    /// `here` the one the unfolded line was clicked at.
    fn menu(
        &self,
        ui: &mut egui::Ui,
        view: GridView,
        at: Point,
        here: Option<Point>,
        actions: &mut Vec<GridAction>,
    ) {
        let what = self.name().to_lowercase();
        if let Some(here) = here {
            let add = egui::Button::new("Add a point here");
            let add = ui
                .add_enabled(!here.is_start(), add)
                .on_disabled_hover_text("The song starts with the value of its point there");
            if add.clicked() {
                actions.push(GridAction::Lane(self.put(None, here)));
                ui.close();
            }
        }
        let mut entry = |ui: &mut egui::Ui, text: &str, action: Option<GridAction>| {
            if let Some(action) = action
                && ui.button(text).clicked()
            {
                actions.push(action);
                ui.close();
            }
        };
        let form = PointForm::new(self, None, at);
        let enter = GridAction::EnterPoint(Box::new(form));
        entry(ui, "Enter a point\u{2026}", Some(enter));
        let table = GridAction::PointTable(self.open);
        entry(ui, "Edit the points in a table\u{2026}", Some(table));
        let fold = if view.unfolded == Some(self.open) {
            "Fold the lane"
        } else {
            "Unfold the lane to edit"
        };
        entry(ui, fold, Some(GridAction::UnfoldLane(self.open)));
        ui.separator();
        let switch = Some(GridAction::Lane(self.switch(self.off)));
        let verb = if self.off { "on" } else { "off" };
        entry(ui, &format!("Switch the {what} automation {verb}"), switch);
        entry(ui, "Hide the lane", Some(GridAction::ToggleLane(self.open)));
        ui.separator();
        all_lanes_menu(ui, view, actions);
        ui.separator();
        if ui.button(format!("Delete the {what} automation")).clicked() {
            self.delete_all(actions);
            ui.close();
        }
    }

    /// Deletes the automation, and its lane goes.
    fn delete_all(&self, actions: &mut Vec<GridAction>) {
        if self.changes() {
            actions.push(GridAction::Lane(self.delete()));
        }
        actions.push(GridAction::ToggleLane(self.open));
    }
}

/// The sync of the song's audio or video is on, so its tempo lane is grey: what that means
/// now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Synced {
    /// The audio or video plays along and sets the tempo.
    PlaysAlong,
    /// Only the open Video window does, silently.
    SilentVideo,
    /// Nothing plays along: the song keeps its own tempo.
    Waits,
}

impl Synced {
    fn note(self) -> &'static str {
        match self {
            Synced::PlaysAlong => {
                "The audio or video plays along, and its sync points set the tempo; the tempo \
                 changes here are heard again without it"
            }
            Synced::SilentVideo => {
                "The open Video window sets the tempo, so its picture stays in time; close it \
                 to hear the tempo changes here"
            }
            Synced::Waits => {
                "The sync is on and sets the tempo once the audio or video plays along. Nothing \
                 does right now, so the song still plays in its own tempo"
            }
        }
    }
}

fn lane_id(ui: &egui::Ui, lane: &LaneData) -> egui::Id {
    ui.scope_id().with(("lane", lane.open))
}

/// The lane's part of the track column: a switch, what it shows, and its buttons.
pub(super) fn header(
    ui: &mut egui::Ui,
    lane: &LaneData,
    row: Option<&TrackRow>,
    view: GridView,
    actions: &mut Vec<GridAction>,
) {
    let size = vec2(view.track_column, view.lane_height(lane.open));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let tokens = style::tokens(ui);
    // The track's color, a little further in than on its own row.
    let swatch = Rect::from_min_size(rect.min + vec2(15.0, 4.0), vec2(5.0, rect.height() - 8.0));
    let color = row.map_or(tokens.accent, |row| color32(row.color));
    let color = mixer::sounding_color(color, !lane.silent());
    painter.rect_filled(swatch, 1.0, color);
    // Lines between the lanes, and to the rows above and below.
    for y in [rect.top(), rect.bottom()] {
        let line = Stroke::new(1.0, tokens.line);
        painter.hline(rect.x_range(), painter.round_to_pixel_center(y), line);
    }
    // Behind the switch.
    painter.text(
        pos2(rect.left() + 48.0, rect.center().y),
        Align2::LEFT_CENTER,
        if lane.synced == Some(Synced::Waits) {
            format!("{} (sync is on)", lane.name())
        } else if lane.synced.is_some() {
            format!("{} (from the sync)", lane.name())
        } else {
            lane.name().to_owned()
        },
        FontId::proportional(12.0),
        if lane.silent() {
            tokens.text_weak
        } else {
            tokens.text
        },
    );
    let response = if let Some(synced) = lane.synced {
        response.on_hover_text(synced.note())
    } else {
        response
    };
    let what = lane.name().to_lowercase();
    let slot = |place: f32| {
        Rect::from_center_size(
            pos2(rect.right() - 20.0 - place * 24.0, rect.center().y),
            vec2(22.0, 20.0),
        )
    };
    let switch_slot =
        Rect::from_center_size(pos2(rect.left() + 33.0, rect.center().y), vec2(22.0, 20.0));
    let unfolded = view.unfolded == Some(lane.open);
    if response.double_clicked() {
        actions.push(GridAction::UnfoldLane(lane.open));
    }
    // Typed from here, a point starts at the cursor's bar.
    let at = lane.point_at(view.cursor_measure as f32, false);
    response.context_menu(|ui| lane.menu(ui, view, at, None, actions));
    let button = |slot: Rect, id: &str, icon: Icon, ink: Option<Color32>, tip: &str| {
        let id = (id, lane.open);
        let response = ui.interact(slot, ui.scope_id().with(id), Sense::click());
        if response.hovered() {
            let fill = ui.visuals().widgets.hovered.weak_bg_fill;
            painter.rect_filled(slot, 3.0, fill);
        }
        let picture = Rect::from_center_size(slot.center(), vec2(15.0, 15.0));
        icons::paint(&painter, picture, ink.unwrap_or(tokens.text), icon);
        response.on_hover_text(tip)
    };
    let ink = if lane.off {
        tokens.text_weak
    } else {
        tokens.accent
    };
    let tip = if lane.off {
        format!("The {what} automation is off: click to hear it")
    } else {
        format!("Switch the {what} automation off; its points stay")
    };
    let power = button(switch_slot, "lane_power", Icon::Power, Some(ink), &tip);
    power.widget_info(|| {
        let label = format!("The {what} automation is heard");
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, !lane.off, label)
    });
    if power.clicked() {
        actions.push(GridAction::Lane(lane.switch(lane.off)));
    }
    let tip = if unfolded {
        "Done: fold the lane".to_owned()
    } else {
        format!("Edit the {what} automation")
    };
    let ink = unfolded.then_some(tokens.accent);
    let edit = button(slot(2.0), "lane_edit", Icon::Rename, ink, &tip);
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
    if edit.clicked() {
        actions.push(GridAction::UnfoldLane(lane.open));
    }
    let tip = format!("Hide the {what} lane; the automation stays");
    let hide = button(slot(1.0), "lane_hide", Icon::EyeOff, None, &tip);
    hide.widget_info(|| {
        let label = format!("Hide the {what} lane");
        egui::WidgetInfo::labeled(egui::Role::Button, true, label)
    });
    if hide.clicked() {
        actions.push(GridAction::ToggleLane(lane.open));
    }
    let tip = format!("Delete the {what} automation");
    let trash = button(slot(0.0), "lane_trash", Icon::Delete, None, &tip);
    trash.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
    if trash.clicked() {
        lane.delete_all(actions);
    }
}

/// The automation of a row whose lane is hidden, as a grey shape over its row.
pub(super) fn draw_hidden(ui: &egui::Ui, row: Rect, lane: &LaneData, view: GridView) {
    let ink = style::tokens(ui).text;
    let ink = if lane.silent() {
        ink.gamma_multiply(0.4)
    } else {
        ink
    };
    let curve = Curve::new(row, lane, view, SHOWN_MARGIN);
    let painter = ui.painter_at(ui.clip_rect().intersect(row));
    curve.paint(&painter, &lane.points, ink.gamma_multiply(0.7), 0.25);
}

/// Where a lane's values are drawn.
struct Curve {
    left: f32,
    right: f32,
    /// Where the lowest and the highest value are.
    bottom: f32,
    top: f32,
    bar: f32,
    /// The values there.
    low: f32,
    high: f32,
    pan: bool,
}

impl Curve {
    fn new(rect: Rect, lane: &LaneData, view: GridView, margin: f32) -> Self {
        let bar = MEASURE_WIDTH * view.zoom;
        let (low, high) = if lane.open.kind == LaneKind::Tempo {
            // Whole twenties, with room to drag a point further.
            let values = || lane.points.iter().map(|point| point.value);
            let low = values().min().unwrap_or(0).saturating_sub(40) / 20 * 20;
            let high = values().max().unwrap_or(0).saturating_add(59) / 20 * 20;
            (f32::from(low), f32::from(high))
        } else {
            (0.0, 127.0)
        };
        Curve {
            low,
            high,
            left: rect.left(),
            right: rect.left() + view.measure_count as f32 * bar,
            bottom: rect.bottom() - margin,
            top: rect.top() + margin,
            bar,
            pan: lane.open.kind == LaneKind::Pan,
        }
    }

    fn x(&self, at: f32) -> f32 {
        self.left + at * self.bar
    }

    fn y(&self, value: u16) -> f32 {
        let share = (f32::from(value) - self.low) / (self.high - self.low);
        egui::lerp(self.bottom..=self.top, share.clamp(0.0, 1.0))
    }

    fn at(&self, point: &Point) -> egui::Pos2 {
        pos2(self.x(point.at()), self.y(point.value))
    }

    /// The value at height `y`.
    fn value(&self, y: f32) -> u16 {
        let share = ((self.bottom - y) / (self.bottom - self.top)).clamp(0.0, 1.0);
        let value = egui::lerp(self.low..=self.high, share)
            .round()
            .max(self.low) as u16;
        // The middle of a pan is easy to hit.
        if self.pan && value.abs_diff(64) <= 4 {
            64
        } else {
            value
        }
    }

    /// The line through `points` (level from a sudden point, a slope from a gradual one) and
    /// the area it bounds, `fill` as strong: a volume's or tempo's down to the bottom, a pan's
    /// to the middle.
    fn paint(&self, painter: &egui::Painter, points: &[Point], ink: Color32, fill: f32) {
        let line = Stroke::new(1.5, ink);
        let fill = ink.gamma_multiply(fill);
        let base = if self.pan { self.y(64) } else { self.bottom };
        for (index, point) in points.iter().enumerate() {
            let from = self.at(point);
            let next = points
                .get(index.saturating_add(1))
                .map(|next| self.at(next));
            let to = next.unwrap_or(pos2(self.right, from.y));
            let end = if point.gradual {
                to
            } else {
                pos2(to.x, from.y)
            };
            area(painter, from, end, base, fill);
            painter.line_segment([from, end], line);
            painter.line_segment([end, to], line);
        }
    }
}

/// Fills between the line `from` to `to` and the height `base`.
fn area(painter: &egui::Painter, from: egui::Pos2, to: egui::Pos2, base: f32, color: Color32) {
    // A line that crosses the base bounds a triangle on either side of it.
    if (from.y - base) * (to.y - base) < 0.0 {
        let share = (base - from.y) / (to.y - from.y);
        let cross = pos2(egui::lerp(from.x..=to.x, share), base);
        area(painter, from, cross, base, color);
        area(painter, cross, to, base, color);
        return;
    }
    let mut mesh = egui::Mesh::default();
    for corner in [from, to, pos2(to.x, base), pos2(from.x, base)] {
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

/// The lane's menu on its line; a point is typed where the right click was.
fn strip_menu(
    ui: &egui::Ui,
    response: &egui::Response,
    lane: &LaneData,
    view: GridView,
    curve: &Curve,
    actions: &mut Vec<GridAction>,
) {
    let id = ui.scope_id().with(("lane_menu_at", lane.open));
    if response.secondary_clicked()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let free = ui.input(|input| input.modifiers.command);
        let point = lane.point_at((pointer.x - curve.left) / curve.bar, free);
        // Beside a point that is there already, the line goes on from the new one as it did.
        let here = Point {
            value: curve.value(pointer.y),
            gradual: lane.known_at(point).is_some_and(|known| known.gradual),
            ..point
        };
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, (point, here)));
    }
    let clicked = ui.ctx().data(|data| data.get_temp::<(Point, Point)>(id));
    let (at, here) = clicked.unwrap_or_default();
    let here = (view.unfolded == Some(lane.open)).then_some(here);
    response.context_menu(|ui| lane.menu(ui, view, at, here, actions));
}

/// A click on the line goes to its bar, as in every row; a track's lane is on its track.
fn go_to(
    response: &egui::Response,
    lane: &LaneData,
    view: GridView,
    curve: &Curve,
    actions: &mut Vec<GridAction>,
) {
    if response.clicked()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let (measure, _) = lane.place((pointer.x - curve.left) / curve.bar, true);
        let track = lane.open.track().unwrap_or(view.cursor_track);
        actions.push(GridAction::Place { track, measure });
    }
}

/// The lane's line and points in `rect`, the matrix's strip below the track's row. Only the
/// unfolded lane takes points; a double click unfolds another.
pub(super) fn draw(
    ui: &egui::Ui,
    rect: Rect,
    lane: &LaneData,
    row: Option<&TrackRow>,
    view: GridView,
    actions: &mut Vec<GridAction>,
) {
    let mw = MEASURE_WIDTH * view.zoom;
    let shown = ui.clip_rect().intersect(rect);
    let painter = ui.painter_at(shown);
    let tokens = style::tokens(ui);
    let width = view.measure_count as f32 * mw;
    let area = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    let unfolded = view.unfolded == Some(lane.open);
    let margin = if unfolded { MARGIN } else { SHOWN_MARGIN };
    let curve = Curve::new(rect, lane, view, margin);
    let color = row.map_or(tokens.accent, |row| color32(row.color));
    let color = if lane.synced.is_some() || lane.muted {
        tokens.text_weak
    } else if lane.off {
        color.gamma_multiply(0.4)
    } else {
        color
    };
    let faint = Stroke::new(1.0, tokens.grid_line);

    // The background, a shade of the track's color, so a lane is no empty track row.
    painter.rect_filled(area, 0.0, tokens.grid);
    painter.rect_filled(area, 0.0, color.gamma_multiply(0.1));

    if !unfolded {
        let back = ui.interact(area, lane_id(ui, lane), Sense::click());
        lane.label(ui, &back, row);
        if back.double_clicked() {
            actions.push(GridAction::UnfoldLane(lane.open));
        }
        go_to(&back, lane, view, &curve, actions);
        strip_menu(ui, &back, lane, view, &curve, actions);
        back.on_hover_text(lane.synced.map_or("Double-click to edit", Synced::note));
        curve.paint(&painter, &lane.points, color, FILL);
        lane.grid_lines(&painter, area, mw, faint, false);
        return;
    }

    // A point being dragged is drawn where it would go; the song changes on release.
    let drag_id = ui.make_persistent_id(("lane_drag", lane.open));
    let mut drag: Option<(Point, Point)> = ui.ctx().data(|data| data.get_temp(drag_id));
    let free = ui.input(|input| input.modifiers.command);

    let back = ui.interact(area, lane_id(ui, lane), Sense::click());
    lane.label(ui, &back, row);
    go_to(&back, lane, view, &curve, actions);
    strip_menu(ui, &back, lane, view, &curve, actions);

    let mut handles = Vec::new();
    for (index, &point) in lane.points.iter().enumerate() {
        let centre = curve.at(&point);
        if centre.x < shown.left() - GRAB || centre.x > shown.right() + GRAB {
            continue;
        }
        let response = ui.interact(
            Rect::from_center_size(centre, vec2(GRAB * 2.0, GRAB * 2.0)),
            ui.scope_id().with(("lane_point", lane.open, index)),
            Sense::click_and_drag(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, lane.describe(point))
        });
        if response.drag_started_by(egui::PointerButton::Primary) {
            drag = Some((point, point));
        }
        if let Some((from, to)) = drag.as_mut()
            && *from == point
        {
            if response.dragged()
                && let Some(pointer) = response.interact_pointer_pos()
            {
                to.value = curve.value(pointer.y);
                if !from.is_start() {
                    (to.measure, to.place) = lane.place((pointer.x - rect.left()) / mw, free);
                }
            }
            if response.drag_stopped() {
                // Dropped on the song's start, it would only change the mixer's value.
                if from != to && (from.is_start() || !to.is_start()) {
                    actions.push(GridAction::Lane(lane.put(Some(*from), *to)));
                }
                drag = None;
            }
        }
        let edit = || GridAction::EnterPoint(Box::new(PointForm::new(lane, Some(point), point)));
        if response.double_clicked() {
            actions.push(edit());
        }
        response.context_menu(|ui| {
            if ui.button("Edit the point\u{2026}").clicked() {
                actions.push(edit());
                ui.close();
            }
            // Only from the point the value goes on from; the song's start has one value.
            if !point.is_start()
                && lane.jumps_to(point).is_none()
                && ui
                    .button("Jump to another value here\u{2026}")
                    .on_hover_text("Adds a second point on this beat")
                    .clicked()
            {
                let form = PointForm::new(lane, None, point);
                actions.push(GridAction::EnterPoint(Box::new(form)));
                ui.close();
            }
            ui.separator();
            for (gradual, name) in [(false, STAYS), (true, MOVES)] {
                if ui.radio(point.gradual == gradual, name).clicked() {
                    if point.gradual != gradual {
                        actions.push(GridAction::Lane(lane.set(Point { gradual, ..point })));
                    }
                    ui.close();
                }
            }
            if !point.is_start() {
                ui.separator();
                if ui.button("Delete the point").clicked() {
                    actions.push(GridAction::Lane(lane.take(point)));
                    ui.close();
                }
            }
        });
        let hovered = response.hovered();
        if hovered && drag.is_none() {
            let _ = response.on_hover_text(lane.describe(point));
        }
        handles.push((point, hovered));
    }
    ui.ctx().data_mut(|data| match drag {
        Some(drag) => {
            data.insert_temp(drag_id, drag);
        }
        None => {
            let _ = data.remove_temp::<(Point, Point)>(drag_id);
        }
    });

    let mut points = lane.points.clone();
    if let Some((from, to)) = drag {
        let moved = lane.arranged(Some(from), Some(to)).into_iter();
        points = moved.map(|(_, now)| now).collect();
    }
    curve.paint(&painter, &points, color, FILL);
    // The bars and beats run through the shape; only the points are over them.
    lane.grid_lines(&painter, area, mw, faint, true);
    for point in &points {
        let centre = curve.at(point);
        let active = drag
            .is_some_and(|(_, to)| to.value == point.value && to.spot() == point.spot())
            || handles
                .iter()
                .any(|(known, hovered)| known == point && *hovered);
        let radius = if active { POINT + 1.5 } else { POINT };
        painter.circle(centre, radius, color, Stroke::new(1.0, tokens.grid));
    }
    if let Some((_, to)) = drag {
        let text = lane.describe(to);
        let galley = painter.layout_no_wrap(text, FontId::proportional(11.0), tokens.text);
        let size = galley.size() + vec2(10.0, 4.0);
        let centre = curve.at(&to);
        let left = (centre.x + 10.0)
            .min(shown.right() - size.x)
            .max(shown.left());
        let label = Rect::from_min_size(
            pos2(
                left,
                (centre.y - size.y / 2.0).clamp(rect.top(), rect.bottom() - size.y),
            ),
            size,
        );
        painter.rect(label, 3.0, tokens.grid, faint, StrokeKind::Inside);
        painter.galley(label.min + vec2(5.0, 2.0), galley, tokens.text);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;

    fn lane(beats: &[u8]) -> LaneData {
        LaneData {
            open: OpenLane {
                owner: LaneOwner::Track(0),
                kind: LaneKind::Volume,
            },
            points: Vec::new(),
            texts: Vec::new(),
            beats: beats.to_vec(),
            off: false,
            synced: None,
            muted: false,
            settings: None,
        }
    }

    /// Two points on a beat are a jump, whichever way the second got there, and one of them
    /// leaving brings the other back onto the beat.
    #[test]
    fn two_points_on_a_beat_are_a_jump() {
        let point = |measure, place, value| Point {
            measure,
            place,
            value,
            gradual: false,
        };
        let with = |points: &[Point]| {
            let mut lane = lane(&[4; 6]);
            lane.points = vec![point(0, 0, 100)];
            lane.points.extend(points);
            lane
        };
        let after = |lane: &LaneData, from: Option<Point>, to: Option<Point>| {
            let points = lane.arranged(from, to).into_iter().skip(1);
            let points = points.map(|(_, now)| (now.measure, now.place, now.value));
            points.collect::<Vec<_>>()
        };
        for (spot, before) in [((3, 0), (2, 998)), ((3, 500), (3, 498))] {
            let on = |value| point(spot.0, spot.1, value);
            let first = |value| (before.0, before.1, value);
            let second = |value| (spot.0, spot.1, value);
            let one = with(&[on(20)]);
            // A new one is where the line goes on; the same value again is no second point.
            assert_eq!(after(&one, None, Some(on(90))), [first(20), second(90)]);
            assert_eq!(after(&one, None, Some(on(20))), [second(20)]);
            // Dragged there from the left and from the right.
            let (left, right) = (point(1, 0, 60), point(5, 0, 70));
            let three = with(&[left, on(20), right]);
            let from_left = after(&three, Some(left), Some(on(61)));
            assert_eq!(from_left, [first(61), second(20), (5, 0, 70)]);
            let from_right = after(&three, Some(right), Some(on(71)));
            assert_eq!(from_right, [(1, 0, 60), first(20), second(71)]);

            let (a, b) = (point(before.0, before.1, 20), on(90));
            let jump = with(&[left, a, b, right]);
            assert_eq!(jump.jumps_to(a), Some(b));
            assert_eq!(jump.jumps_to(b), None);
            // Up and down on their beat, each stays what it is.
            let ups = after(&jump, Some(a), Some(on(30)));
            assert_eq!(ups, [(1, 0, 60), first(30), second(90), (5, 0, 70)]);
            let ups = after(&jump, Some(b), Some(on(95)));
            assert_eq!(ups, [(1, 0, 60), first(20), second(95), (5, 0, 70)]);
            // A third takes the place of the one it stands for.
            let third = after(&jump, Some(left), Some(on(61)));
            assert_eq!(third, [first(61), second(90), (5, 0, 70)]);
            let third = after(&jump, None, Some(on(50)));
            assert_eq!(third, [(1, 0, 60), first(20), second(50), (5, 0, 70)]);
            // One goes, the other is on the beat.
            for (gone, stays) in [(a, 90), (b, 20)] {
                let left = [(1, 0, 60), second(stays), (5, 0, 70)];
                assert_eq!(after(&jump, Some(gone), None), left);
                let moved = after(&jump, Some(gone), Some(point(4, 0, 33)));
                assert_eq!(moved, [(1, 0, 60), second(stays), (4, 0, 33), (5, 0, 70)]);
            }
        }
        // Right after the start there is no room before the beat.
        let near = with(&[point(0, 1, 20)]);
        assert_eq!(after(&near, None, Some(point(0, 1, 90))), [(0, 1, 90)]);
    }

    #[test]
    fn a_place_goes_to_the_nearest_beat_and_into_the_next_bar() {
        let lane = lane(&[4, 3]);
        assert_eq!(lane.place(0.3, false), (0, 250));
        assert_eq!(lane.place(0.95, false), (1, 0));
        assert_eq!(lane.place(1.35, false), (1, 333));
        // Past the last beat, or the song: the last beat.
        assert_eq!(lane.place(1.95, false), (1, 667));
        assert_eq!(lane.place(9.0, false), (1, 667));
        assert_eq!(lane.place(-1.0, false), (0, 0));
        assert_eq!(lane.place(0.3, true), (0, 300));
    }

    /// While the song plays, the row's slider and pan knob stand where the changes are; they
    /// cannot be moved then, and stopped they show the mixer's own values again.
    #[test]
    fn the_sliders_move_with_the_changes_while_the_song_plays() {
        use crate::app::GuitarScoreApp;
        use egui_kittest::kittest::{NodeT as _, Queryable as _};
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/basic/note_lengths.gp");
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(1000.0, 700.0))
            .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
        let started = crate::Instant::now();
        while harness.state().is_busy() {
            assert!(started.elapsed().as_secs() < 30, "timed out");
            harness.step();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        harness.run_steps(4);
        let track = TrackIndex::new(0);
        let bar = MeasureIndex::new(1);
        for (target, value) in [(MixTarget::Volume, 30), (MixTarget::Pan, 100)] {
            harness.state_mut().apply_command(
                Command::SetMixPoint {
                    track,
                    measure: bar,
                    position: 0,
                    target,
                    value,
                    gradual: false,
                },
                false,
            );
        }
        let shown = |harness: &egui_kittest::Harness<'static, GuitarScoreApp>| {
            ["Volume", "Pan"].map(|name| {
                let slider = harness.get_all_by_label(name).next().unwrap();
                slider.accesskit_node().numeric_value().unwrap() as u8
            })
        };
        let app = harness.state_mut();
        let song = app.tabs[app.active].document.song().clone();
        let own = song.track_sound(track).unwrap();
        app.playback.use_test_player();
        app.playback.play_pause(&song, None).unwrap();
        harness.run_steps(3);
        assert_eq!(shown(&harness), [own.volume, own.pan]);

        let at = gscore_model::BeatPosition {
            measure: bar,
            ..harness.state().tabs[0]
                .document
                .editor()
                .cursor()
                .position()
        };
        harness.state_mut().playback.jump_to(&song, at).unwrap();
        harness.run_steps(3);
        assert_eq!(shown(&harness), [30, 100]);

        // Dragged: nothing changes, and the app says why.
        let slider = harness.get_all_by_label("Volume").next().unwrap().rect();
        harness.drag_at(slider.center());
        harness.run_steps(2);
        harness.hover_at(slider.right_center());
        harness.run_steps(2);
        harness.drop_at(slider.right_center());
        harness.run_steps(2);
        let app = harness.state();
        assert_eq!(app.status.as_deref(), Some(super::super::AUTOMATED_NOTICE));
        let song = app.tabs[0].document.song();
        assert_eq!(song.track_sound(track).unwrap(), own);

        harness.state_mut().playback.stop().unwrap();
        harness.run_steps(3);
        assert_eq!(shown(&harness), [own.volume, own.pan]);
    }
}
