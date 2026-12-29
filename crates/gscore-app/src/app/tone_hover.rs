//! A tone in a list, heard while the pointer rests on it and the song plays.
//!
//! Resting on a row builds a second copy of the song with that row chosen, by the same code
//! a click runs, and only playback is given it. The document, its undo steps and everything
//! on the screen stay as they are, and when the pointer leaves the list playback gets the
//! document's sound back. So a modelled tone, a General MIDI program and a drum kit are all
//! heard this way.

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

/// What the app keeps between frames.
#[derive(Debug, Default)]
pub(super) struct ToneHover {
    /// Noted since the last look.
    noted: Option<Target>,
    /// The row the pointer is on, and since when.
    on: Option<(Target, f64)>,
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

/// Notes the row of `choice` as the one under the pointer when `response` is hovered (a
/// finger scrolling the list does not count). `sound` when the list is for one sound.
pub(super) fn note(
    ui: &egui::Ui,
    response: &egui::Response,
    choice: &PickerChoice,
    sound: Option<usize>,
) {
    if response.hovered() && !ui.input(|input| input.pointer.any_down()) {
        let noted = Noted {
            choice: choice.clone(),
            sound,
        };
        ui.data_mut(|data| data.insert_temp(slot(), Some(noted)));
    }
}

/// As a list does for the row under the pointer.
#[cfg(test)]
pub(super) fn note_choice(ctx: &egui::Context, choice: &PickerChoice, sound: Option<usize>) {
    let choice = choice.clone();
    ctx.data_mut(|data| data.insert_temp(slot(), Some(Noted { choice, sound })));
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

    /// Lets playback have the tone the pointer rests on, or the song's own again. Called once
    /// a frame, after everything is drawn.
    pub(super) fn step_tone_hover(&mut self, ctx: &egui::Context) {
        let noted = self.tone_hover.noted.take();
        let playing = self.playback.state() == PlayState::Playing;
        // While A/B compares two tones, that is what is heard.
        let target = noted.filter(|target| {
            playing
                && self.compare_tone.is_none()
                && self.tabs.get(self.active).is_some_and(|tab| {
                    tab.id == target.tab && !tab.is_diff() && !tab.document.is_read_only()
                })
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
            Some((on, since)) if same(on) => {
                let since = *since;
                // Heard already, or chosen: nothing more until the pointer is elsewhere.
                if on.revision != target.revision || since == f64::INFINITY {
                    return;
                }
                if now - since < REST {
                    ctx.request_repaint_after_secs((REST - (now - since)) as f32);
                    return;
                }
                self.hear_tone(&target);
                self.tone_hover.on = Some((target, f64::INFINITY));
            }
            // The row before is heard until this one is.
            _ => {
                self.tone_hover.on = Some((target, now));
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
