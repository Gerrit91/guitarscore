//! A tone in a list, heard while the pointer rests on its loudspeaker and the song plays.
//!
//! Resting there builds a second copy of the song with that row chosen, by the same code
//! a click runs, and only playback is given it. The document, its undo steps and everything
//! on the screen stay as they are, and when the pointer leaves the list playback gets the
//! document's sound back. So a modelled tone, a General MIDI program and a drum kit are all
//! heard this way. The pointer is a loudspeaker for as long as such a sound is heard.

use gscore_edit::Command;
use gscore_model::Song;
use gscore_play::PlayState;

use super::GuitarScoreApp;
use super::editing::EditEffect;
use super::tab::TabId;
use super::tone_picker::PickerChoice;

/// How long the pointer rests on a row before it is heard, in seconds: moving across the
/// list is silent.
const REST: f64 = 0.3;

/// How wide the loudspeaker's place at the right of a row is, in points.
const SPOT: f32 = 24.0;

/// The row under the pointer, as its list noted it in this frame.
#[derive(Debug, Clone, PartialEq)]
struct Noted {
    choice: PickerChoice,
    /// The sound of the track it is for, when it is not the one being edited.
    sound: Option<usize>,
}

/// A row the pointer is on.
#[derive(Debug, Clone, PartialEq)]
struct Target {
    tab: TabId,
    /// The song when the pointer came: after an edit (the click) the document is heard.
    revision: u64,
    track: usize,
    sound: usize,
    choice: PickerChoice,
}

/// How far the pointer is with the row it is on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Rest {
    /// The list was scrolled under it: silent until the pointer moves.
    Scrolled,
    /// There since this time.
    Since(f64),
    /// Heard.
    Heard,
}

/// What the app keeps between frames.
#[derive(Debug, Default)]
pub(super) struct ToneHover {
    /// Noted since the last look.
    noted: Option<Target>,
    /// The row the pointer is on.
    on: Option<(Target, Rest)>,
    /// Where the pointer was in the last frame.
    at: Option<egui::Pos2>,
    /// The tab playback was given another tone for, and at which revision of its song.
    heard: Option<(TabId, u64)>,
}

/// The song with the row chosen, which only playback gets.
#[derive(Debug)]
pub(super) struct TriedSong {
    pub song: Song,
    /// What the commands change besides the sound state, handed over again at the end.
    effects: Vec<EditEffect>,
}

impl ToneHover {
    /// Whether playback has another tone than the document now.
    pub(super) fn is_heard(&self) -> bool {
        self.heard.is_some()
    }
}

fn slot() -> egui::Id {
    egui::Id::unique("tone under the pointer")
}

/// Whether rows have a loudspeaker now, as [`GuitarScoreApp::step_tone_hover`] left it.
fn spots_shown(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp(shown_slot()))
        .unwrap_or(false)
}

fn shown_slot() -> egui::Id {
    egui::Id::unique("loudspeakers in the tone lists")
}

/// How much room the loudspeaker takes at the right of a row now: none while no tone can be
/// heard this way.
pub(super) fn spot_width(ctx: &egui::Context) -> f32 {
    if spots_shown(ctx) { SPOT } else { 0.0 }
}

/// Draws the loudspeaker at the right of the row `response`, and notes `choice` as the one to
/// be heard when the pointer is on it. The rest of the row is silent, so a list can be read
/// and scrolled while the song plays. A click on it is a click on the row. `sound` when the
/// list is for one sound.
pub(super) fn spot(
    ui: &egui::Ui,
    response: &egui::Response,
    choice: &PickerChoice,
    sound: Option<usize>,
) {
    if !spots_shown(ui.ctx()) {
        return;
    }
    let row = response.rect;
    let spot = egui::Rect::from_min_max(egui::pos2(row.right() - SPOT, row.top()), row.max);
    let on = response.hovered()
        && ui.input(|input| {
            let at = input.pointer.latest_pos();
            at.is_some_and(|at| spot.contains(at)) && !input.pointer.any_down()
        });
    let tokens = super::style::tokens(ui);
    let color = if on { tokens.text } else { tokens.text_weak };
    let place = egui::Rect::from_center_size(spot.center(), egui::Vec2::splat(16.0));
    super::icons::paint(ui.painter(), place, color, super::icons::Icon::Speaker);
    if on {
        let noted = Noted {
            choice: choice.clone(),
            sound,
        };
        ui.data_mut(|data| data.insert_temp(slot(), Some(noted)));
    }
}

/// A row of a menu of tones, with its loudspeaker.
pub(super) fn menu_row(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    choice: &PickerChoice,
    sound: Option<usize>,
) -> egui::Response {
    let mut button = egui::Button::selectable(selected, label);
    let width = spot_width(ui.ctx());
    if width > 0.0 {
        let room = egui::Atom::custom(egui::IdSalt::new("loudspeaker"), egui::vec2(width, 1.0));
        button = button.right_text(room);
    }
    let response = ui.add(button);
    spot(ui, &response, choice, sound);
    response
}

/// As a list does for the row under the pointer.
#[cfg(test)]
pub(super) fn note_choice(ctx: &egui::Context, choice: &PickerChoice, sound: Option<usize>) {
    let choice = choice.clone();
    ctx.data_mut(|data| data.insert_temp(slot(), Some(Noted { choice, sound })));
}

/// How large the loudspeaker is, in points.
const POINTER_SIZE: f32 = 24.0;

/// Draws a loudspeaker in the pointer's place, over everything: no system has such a pointer.
/// White with a dark edge, so it is seen on any ground.
fn loudspeaker_pointer(ctx: &egui::Context) {
    let Some(center) = ctx.pointer_latest_pos() else {
        return;
    };
    ctx.set_cursor_icon(egui::CursorIcon::None);
    let layer = egui::LayerId::new(egui::Order::Debug, egui::Id::unique("loudspeaker pointer"));
    let painter = ctx.layer_painter(layer);
    let at = |x: f32, y: f32| center + egui::vec2(x, y) * POINTER_SIZE;
    // The box and the cone, each convex, and two waves from the cone's mouth.
    let solid = [
        vec![
            at(-0.42, -0.15),
            at(-0.2, -0.15),
            at(-0.2, 0.15),
            at(-0.42, 0.15),
        ],
        vec![
            at(-0.24, -0.15),
            at(0.0, -0.36),
            at(0.0, 0.36),
            at(-0.24, 0.15),
        ],
    ];
    let waves = [(0.17, 0.8), (0.34, 0.9)].map(|(radius, span): (f32, f32)| -> Vec<_> {
        (0..=12)
            .map(|step| {
                let angle = span * (step as f32 / 6.0 - 1.0);
                at(0.02 + radius * angle.cos(), radius * angle.sin())
            })
            .collect()
    });
    let (ink, edge) = (egui::Color32::WHITE, egui::Color32::from_gray(20));
    for (color, wider) in [(edge, 3.0), (ink, 0.0)] {
        for shape in &solid {
            let stroke = egui::Stroke::new(wider, color);
            painter.add(egui::Shape::convex_polygon(shape.clone(), color, stroke));
        }
        for wave in &waves {
            let stroke = egui::Stroke::new(2.0 + wider, color);
            painter.add(egui::Shape::line(wave.clone(), stroke));
        }
    }
}

impl GuitarScoreApp {
    /// Takes the row a list of tones for `track` noted. Called right after the list is drawn,
    /// which alone knows no track.
    pub(super) fn take_hovered_tone(&mut self, ctx: &egui::Context, track: usize) {
        let Some(noted) = ctx.data_mut(|data| data.remove_temp::<Option<Noted>>(slot()).flatten())
        else {
            return;
        };
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        self.tone_hover.noted = Some(Target {
            tab: tab.id,
            revision: tab.document.editor().revision(),
            track,
            sound: noted.sound.unwrap_or_else(|| tab.selected_sound(track)),
            choice: noted.choice,
        });
    }

    /// Lets playback have the tone the pointer rests on, or the song's own again, and shows
    /// by the pointer which it is. Called once a frame, after everything is drawn.
    pub(super) fn step_tone_hover(&mut self, ctx: &egui::Context) {
        self.follow_tone_hover(ctx);
        if self.tone_hover.is_heard() {
            loudspeaker_pointer(ctx);
        }
    }

    fn follow_tone_hover(&mut self, ctx: &egui::Context) {
        let noted = self.tone_hover.noted.take();
        let at = ctx.pointer_latest_pos();
        let moved = at != self.tone_hover.at;
        self.tone_hover.at = at;
        // While A/B compares two tones, that is what is heard.
        let possible = self.playback.state() == PlayState::Playing
            && self.compare_tone.is_none()
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| !tab.is_diff() && !tab.document.is_read_only());
        // A finger rests on nothing.
        let shown = possible && at.is_some() && !ctx.input(egui::InputState::any_touches);
        if shown != spots_shown(ctx) {
            ctx.data_mut(|data| data.insert_temp(shown_slot(), shown));
            ctx.request_repaint();
        }
        let target = noted.filter(|target| {
            possible
                && self
                    .tabs
                    .get(self.active)
                    .is_some_and(|tab| tab.id == target.tab)
        });
        let revision = self
            .tabs
            .get(self.active)
            .map(|tab| (tab.id, tab.document.editor().revision()));
        if self.tone_hover.heard.is_some()
            && (target.is_none() || self.tone_hover.heard != revision)
        {
            self.end_tone_hover();
        }
        let Some(target) = target else {
            self.tone_hover.on = None;
            return;
        };
        let now = ctx.input(|input| input.time);
        let same = |on: &Target| {
            (on.tab, on.track, on.sound, &on.choice)
                == (target.tab, target.track, target.sound, &target.choice)
        };
        match &self.tone_hover.on {
            Some((on, rest)) if same(on) => {
                // Chosen: nothing more until the pointer is elsewhere.
                if on.revision != target.revision {
                    return;
                }
                let since = match *rest {
                    Rest::Since(since) => since,
                    Rest::Scrolled if moved => {
                        self.tone_hover.on = Some((target, Rest::Since(now)));
                        ctx.request_repaint_after_secs(REST as f32);
                        return;
                    }
                    Rest::Scrolled | Rest::Heard => return,
                };
                if now - since < REST {
                    ctx.request_repaint_after_secs((REST - (now - since)) as f32);
                    return;
                }
                self.hear_tone(&target);
                self.tone_hover.on = Some((target, Rest::Heard));
            }
            // Another row came under a pointer that stands still.
            _ if !moved => {
                self.end_tone_hover();
                self.tone_hover.on = Some((target, Rest::Scrolled));
            }
            // The row before is heard until this one is.
            _ => {
                self.tone_hover.on = Some((target, Rest::Since(now)));
                ctx.request_repaint_after_secs(REST as f32);
            }
        }
    }

    /// Gives playback the song as it would be with `target` chosen.
    fn hear_tone(&mut self, target: &Target) {
        self.end_tone_hover();
        let active = self.active;
        let Some(tab) = self.tabs.get_mut(active) else {
            return;
        };
        // What choosing notes beside its commands is put back afterwards.
        let kept = (
            tab.tone_choice.clone(),
            tab.tone_basis.clone(),
            tab.sound_selection.clone(),
        );
        tab.tried = Some(Box::new(TriedSong {
            song: tab.document.song().clone(),
            effects: Vec::new(),
        }));
        tab.set_selected_sound(target.track, target.sound);
        tab.trying = true;
        self.choose_sound(target.track, target.choice.clone());
        if let Some(tab) = self.tabs.get_mut(active) {
            tab.trying = false;
            (tab.tone_choice, tab.tone_basis, tab.sound_selection) = kept;
            tab.forget_sound();
        }
        self.tone_hover.heard = Some((target.tab, target.revision));
        if let Some(tab) = self.tabs.get(active)
            && let Some(tried) = &tab.tried
        {
            for effect in &tried.effects {
                if let Err(error) = effect.tell(&mut self.playback, &tried.song) {
                    self.notice = Some(error);
                }
            }
        }
        self.sync_song_sound();
    }

    /// Gives playback the document's sound back.
    fn end_tone_hover(&mut self) {
        let Some((id, _)) = self.tone_hover.heard.take() else {
            return;
        };
        let active = self.active;
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        let tried = tab.tried.take();
        tab.forget_sound();
        // Another tab's song was given to playback as a whole when it was opened.
        if index != active {
            return;
        }
        for effect in tried.map(|tried| tried.effects).unwrap_or_default() {
            if let Err(error) = effect.tell(&mut self.playback, tab.document.song()) {
                self.notice = Some(error);
            }
        }
        self.sync_song_sound();
    }

    /// While a row is tried, runs `command` on the copy of the song instead of the document.
    /// False when none is, and the command is an edit.
    pub(super) fn try_command(&mut self, command: &Command) -> bool {
        let Some(tab) = self.tabs.get_mut(self.active).filter(|tab| tab.trying) else {
            return false;
        };
        if let Some(tried) = tab.tried.as_deref_mut()
            && command.apply(&mut tried.song).is_ok()
        {
            tried.effects.push(EditEffect::of(command));
        }
        tab.forget_sound();
        true
    }

    /// Runs `with` with the open tab's sound read from the song playback is to have: the one
    /// with the tone under the pointer, while there is one.
    pub(super) fn with_heard_song<R>(&mut self, with: impl FnOnce(&mut Self) -> R) -> R {
        let active = self.active;
        let before = self.tabs.get_mut(active).map(|tab| {
            let trying = tab.tried.is_some();
            std::mem::replace(&mut tab.trying, trying)
        });
        let result = with(self);
        if let (Some(tab), Some(before)) = (self.tabs.get_mut(active), before) {
            tab.trying = before;
        }
        result
    }
}
