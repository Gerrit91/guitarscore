//! The editor of a Send block: the **Internal** tab with the mixer's buses, the **External**
//! tab for a hardware effect (M32). The tab chosen is the one that runs.

use eframe::egui::{self, RichText};

use super::amp_knobs::send_knobs;
use super::string_sound::round_knob;
use super::tiles;
use crate::chain_settings::{BlockSetting, ExternalMode, ExternalSend};
use crate::hardware_loops::{LoopChannelSettings, LoopState, LoopView, MAX_DELAY_MS};

/// The interface playback uses, as far as it is known.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum InterfaceView {
    /// Playback uses the system's default output, which does not say what device it is.
    #[default]
    NotChosen,
    Searching,
    Failed(String),
    Found {
        id: String,
        name: String,
        outputs: u16,
        inputs: u16,
    },
}

/// Looks the interface up in the background when a Send block turns external.
#[derive(Debug, Default)]
pub(super) struct InterfaceScan {
    /// The output looked up last.
    asked: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    pending: Option<std::sync::mpsc::Receiver<InterfaceView>>,
    view: InterfaceView,
}

impl InterfaceScan {
    /// What is known about the output `chosen`; starts looking when it is a new one.
    pub(super) fn poll(&mut self, chosen: Option<&str>, ctx: &egui::Context) -> &InterfaceView {
        if self.asked.as_deref() != chosen {
            self.asked = chosen.map(str::to_owned);
            self.search(ctx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(receiver) = &self.pending {
            use std::sync::mpsc::TryRecvError;
            match receiver.try_recv() {
                Ok(view) => {
                    self.view = view;
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.view = InterfaceView::Failed("The search was interrupted.".to_owned());
                    self.pending = None;
                }
            }
        }
        &self.view
    }

    /// Looks again (the interface was connected meanwhile).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn search(&mut self, ctx: &egui::Context) {
        self.pending = None;
        let Some(id) = self.asked.clone() else {
            self.view = InterfaceView::NotChosen;
            return;
        };
        self.view = InterfaceView::Searching;
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("gscore-interface-search".to_owned())
            .spawn(move || {
                let view = match std::panic::catch_unwind(|| gscore_audio::interface(&id)) {
                    Ok(Ok(found)) => InterfaceView::Found {
                        id: found.id,
                        name: found.name,
                        outputs: found.outputs,
                        inputs: found.input.map_or(0, |(_, channels)| channels),
                    },
                    Ok(Err(gscore_play::PlayError::Device(reason))) => {
                        InterfaceView::Failed(reason)
                    }
                    Ok(Err(error)) => InterfaceView::Failed(error.to_string()),
                    Err(_) => InterfaceView::Failed("The search failed.".to_owned()),
                };
                let _ = sender.send(view);
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => self.pending = Some(receiver),
            Err(error) => self.view = InterfaceView::Failed(error.to_string()),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn search(&mut self, _ctx: &egui::Context) {}

    /// Shows `view` for the output `chosen` without asking a device (tests).
    pub(super) fn pretend(&mut self, chosen: Option<String>, view: InterfaceView) {
        self.asked = chosen;
        self.view = view;
    }
}

impl super::GuitarScoreApp {
    /// Takes a finished measurement's delay into this computer's settings.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn poll_loop_delay(&mut self, ctx: &egui::Context) {
        match self.playback.poll_loop_delay() {
            Some((id, Ok((ms, rate)))) => {
                let entry = self.settings.hardware_loops.entry(id).or_default();
                entry.delay_ms = ms.clamp(0.0, MAX_DELAY_MS);
                entry.delay_rate = Some(rate);
                self.playback
                    .set_hardware_loops(&self.settings.hardware_loops);
            }
            Some((id, Err(reason))) => self.playback.loop_failed(id, reason),
            None => {}
        }
        if self.playback.is_measuring_loop() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    /// Shows the open Sound chain window an interface that is not there (tests).
    #[doc(hidden)]
    pub fn pretend_interface(&mut self, view: InterfaceView) {
        let chosen = self.settings.output_device.clone();
        if let Some(window) = &mut self.sound_chain {
            window.interface.pretend(chosen, view);
        }
    }
}

/// What the editor knows beside the block.
#[derive(Debug, Clone, Copy)]
pub(super) struct SendContext<'a> {
    /// The track's own sends (reverb, compressor, chorus).
    pub(super) track: [u8; 3],
    pub(super) interface: &'a InterfaceView,
    /// The loop's channels on this computer.
    pub(super) channels: Option<&'a LoopChannelSettings>,
    pub(super) view: &'a LoopView,
    /// The name of the track that has the loop's channels, if another one does.
    pub(super) taken_by: &'a str,
    /// The chain is a track's, whose wah signs a wah can follow.
    pub(super) wah_signs: bool,
}

/// What the user did.
#[derive(Debug, Default)]
pub(super) struct SendEdit {
    /// The block changed: an edit of the song.
    pub(super) changed: bool,
    /// Other channels for the loop with this id: a setting of this computer.
    pub(super) channels: Option<(String, LoopChannelSettings)>,
    pub(super) search: bool,
    /// Measure the delay of the loop with this id.
    pub(super) measure: Option<String>,
}

const TABS: [(&str, &str, &str); 2] = [
    (
        "Internal",
        "Internal",
        "Send to the mixer's reverb, compressor and chorus",
    ),
    (
        "External",
        "External",
        "Send to a hardware effect on your audio interface",
    ),
];

/// A random id for a new loop; `None` in a browser, whose External tab is disabled.
fn new_loop_id() -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    return Some(gscore_automation::token::generate());
    #[cfg(target_arch = "wasm32")]
    None
}

pub(super) fn show(
    ui: &mut egui::Ui,
    block: &mut BlockSetting,
    context: SendContext<'_>,
) -> SendEdit {
    let mut edit = SendEdit::default();
    let external = block.is_external();
    let desktop = !cfg!(target_arch = "wasm32");
    let [(a, a_label, a_tip), (b, b_label, b_tip)] = TABS;
    let b_tip = if desktop {
        b_tip
    } else {
        "A hardware effect needs the desktop app"
    };
    let tabs = [(a, a_label, a_tip, true), (b, b_label, b_tip, desktop)];
    if let Some(chosen) = tiles::segments_with_tips_enabled(ui, &tabs, usize::from(external)) {
        let on = chosen == 1;
        if on != external {
            match &mut block.external {
                Some(send) => send.on = on,
                None => block.external = new_loop_id().map(|id| Box::new(ExternalSend::new(id))),
            }
            edit.changed = true;
        }
    }
    ui.add_space(6.0);
    match block.external.as_deref_mut().filter(|send| send.on) {
        Some(send) => external_side(ui, send, context, &mut edit),
        None => edit.changed |= send_knobs(ui, block, context.track),
    }
    edit
}

fn external_side(
    ui: &mut egui::Ui,
    send: &mut ExternalSend,
    context: SendContext<'_>,
    edit: &mut SendEdit,
) {
    let tips = [
        "A copy goes out. The chain goes on with the sound itself",
        "The sound goes out, and the chain goes on with what comes back",
        "The chain goes on with a mix of the sound and what comes back",
    ];
    let modes: Vec<(&str, &str, &str)> = ExternalMode::ALL
        .iter()
        .zip(tips)
        .map(|(mode, tip)| (mode.label(), mode.label(), tip))
        .collect();
    let current = ExternalMode::ALL
        .iter()
        .position(|mode| *mode == send.mode)
        .unwrap_or(0);
    if let Some(mode) = tiles::segments_with_tips(ui, &modes, current)
        .and_then(|index| ExternalMode::ALL.get(index))
        && *mode != send.mode
    {
        send.mode = *mode;
        edit.changed = true;
    }
    ui.add_space(8.0);
    let returns = send.mode != ExternalMode::SendOnly;
    channels(ui, &send.id, returns, context, edit);
    state(ui, context);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 28.0;
        if returns {
            delay(ui, &send.id, context, edit);
        }
        let range = crate::chain_settings::EXTERNAL_LEVEL_DB;
        edit.changed |= round_knob(
            ui,
            &mut send.send_db,
            range,
            "Send",
            " dB",
            0.0,
            false,
            "How loud the sound goes out.",
        )
        .changed;
        if returns {
            edit.changed |= round_knob(
                ui,
                &mut send.return_db,
                range,
                "Return",
                " dB",
                0.0,
                false,
                "How loud the effect comes back.",
            )
            .changed;
        }
        if send.mode == ExternalMode::Parallel {
            let mut percent = send.mix * 100.0;
            if round_knob(
                ui,
                &mut percent,
                (0.0, 100.0),
                "Mix",
                "%",
                50.0,
                false,
                "0 % is only the dry sound, 100 % only the return. The send stays the same.",
            )
            .changed
            {
                send.mix = (percent / 100.0).clamp(0.0, 1.0);
                edit.changed = true;
            }
        }
    });
    if !(returns && delay_note(ui, context)) {
        ui.label(RichText::new("An export plays without the effect.").weak());
    }
}

/// Why the effect is not heard, if it is not.
fn state(ui: &mut egui::Ui, context: SendContext<'_>) {
    let passes = "The sound passes unchanged.";
    let text = if cfg!(target_arch = "wasm32") {
        format!("A hardware effect needs the desktop app. {passes}")
    } else {
        match &context.view.state {
            LoopState::Running => return,
            LoopState::Waiting => "The effect is heard from the next playback on.".to_owned(),
            LoopState::Incomplete => format!("Choose the effect's channels. {passes}"),
            LoopState::Taken(_) => {
                let track = context.taken_by;
                format!("The track “{track}” uses these channels. {passes}")
            }
            LoopState::Full(most) => format!("{most} effects play already. {passes}"),
            LoopState::NothingBack => format!("Nothing comes back from the input. {passes}"),
            LoopState::Problem(reason) => format!("{reason} {passes}"),
        }
    };
    ui.add_space(6.0);
    let text = RichText::new(text);
    ui.label(if context.view.state == LoopState::Waiting {
        text.weak()
    } else {
        text.color(ui.visuals().warn_fg_color)
    });
}

/// The Delay knob, and the button that measures it.
fn delay(ui: &mut egui::Ui, id: &str, context: SendContext<'_>, edit: &mut SendEdit) {
    let mut chosen = context.channels.cloned().unwrap_or_default();
    if round_knob(
        ui,
        &mut chosen.delay_ms,
        (0.0, MAX_DELAY_MS),
        "Delay",
        " ms",
        0.0,
        false,
        "How long the sound takes through the effect and back. The other tracks wait for it. \
         Kept on this computer.",
    )
    .changed
    {
        chosen.delay_rate = context.view.rate;
        edit.channels = Some((id.to_owned(), chosen.clone()));
    }
    let ready = !chosen.send.is_empty() && !chosen.back.is_empty() && !context.view.measuring;
    let text = if context.view.measuring {
        "Measuring…"
    } else {
        "Measure"
    };
    if ui
        .add_enabled(ready, egui::Button::new(text))
        .on_hover_text(
            "Stops playback, sends three quiet clicks through the effect and sets the delay",
        )
        .on_disabled_hover_text(if context.view.measuring {
            "Listening for the clicks"
        } else {
            "Choose the output and the input first"
        })
        .clicked()
    {
        edit.measure = Some(id.to_owned());
    }
}

/// What is wrong with the delay, if anything is; whether something was said.
fn delay_note(ui: &mut egui::Ui, context: SendContext<'_>) -> bool {
    let chosen = context.channels.cloned().unwrap_or_default();
    let khz = |rate: u32| f64::from(rate) / 1000.0;
    let text = if let Some(reason) = &context.view.failed {
        reason.clone()
    } else if context.view.measuring || chosen.send.is_empty() || chosen.back.is_empty() {
        return false;
    } else if chosen.delay_ms <= 0.0 {
        "Not compensated: the effect is heard late. Press Measure.".to_owned()
    } else {
        match (chosen.delay_rate, context.view.rate) {
            (Some(then), Some(now)) if then != now => format!(
                "The delay was set at {} kHz, the interface runs at {} kHz. Measure again.",
                khz(then),
                khz(now)
            ),
            _ => return false,
        }
    };
    ui.label(RichText::new(text).color(ui.visuals().warn_fg_color));
    true
}

/// The interface and the two channel lists.
fn channels(
    ui: &mut egui::Ui,
    id: &str,
    returns: bool,
    context: SendContext<'_>,
    edit: &mut SendEdit,
) {
    let mut chosen = context.channels.cloned().unwrap_or_default();
    let (device, outputs, inputs) = match context.interface {
        InterfaceView::Found {
            id,
            name,
            outputs,
            inputs,
        } => {
            ui.horizontal(|ui| {
                ui.label(format!("{name}: {outputs} outputs, {inputs} inputs"));
                edit.search |= look_again(ui);
            });
            (Some(id.clone()), *outputs, *inputs)
        }
        InterfaceView::NotChosen => {
            ui.label("Choose your interface as the output device in Settings › Audio I/O first.");
            (None, 0, 0)
        }
        InterfaceView::Searching => {
            ui.label("Looking for the interface's channels…");
            (None, 0, 0)
        }
        InterfaceView::Failed(reason) => {
            ui.horizontal(|ui| {
                ui.label(reason);
                edit.search |= look_again(ui);
            });
            (None, 0, 0)
        }
    };
    if device.is_some() && outputs < 3 {
        ui.label(
            "It shows only the outputs of the main mix, so nothing can be sent. Some interfaces \
             show more in another profile of the system's sound settings.",
        );
    } else if device.is_some() && returns && inputs == 0 {
        ui.label("No input of this interface was found, so nothing can come back.");
    }
    // Channels chosen on another interface mean other sockets here.
    let elsewhere = device.is_some() && chosen.device.is_some() && chosen.device != device;
    let mut picked = false;
    ui.horizontal(|ui| {
        picked |= picker(ui, "Output", &mut chosen.send, 3, outputs, elsewhere);
        if returns {
            ui.add_space(12.0);
            picked |= picker(ui, "Input", &mut chosen.back, 1, inputs, elsewhere);
        }
    })
    .response
    .on_hover_text("The channels are kept on this computer, not in the song");
    if picked {
        // Another interface has another delay.
        if elsewhere {
            chosen.delay_ms = 0.0;
            chosen.delay_rate = None;
            // Only what was picked here holds here.
            let before = context.channels.cloned().unwrap_or_default();
            if chosen.send == before.send {
                chosen.send.clear();
            }
            if chosen.back == before.back {
                chosen.back.clear();
            }
        }
        chosen.device = device;
        edit.channels = Some((id.to_owned(), chosen));
    }
}

fn look_again(ui: &mut egui::Ui) -> bool {
    ui.button("Look again")
        .on_hover_text("Connected or changed the interface? Read its channels again")
        .clicked()
}

/// "3" or "3–4".
fn channels_text(channels: &[u16]) -> String {
    channels
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join("–")
}

/// Every channel from `first` to `last` alone, then the pairs.
fn offers(first: u16, last: u16) -> Vec<Vec<u16>> {
    let last = last.min(64);
    let singles = (first..=last).map(|channel| vec![channel]);
    let pairs = (first..last)
        .step_by(2)
        .map(|left| vec![left, left.saturating_add(1)]);
    singles.chain(pairs).collect()
}

fn picker(
    ui: &mut egui::Ui,
    label: &str,
    channels: &mut Vec<u16>,
    first: u16,
    last: u16,
    elsewhere: bool,
) -> bool {
    let mut changed = false;
    let there = !elsewhere && channels.iter().all(|channel| *channel <= last);
    let text = match channels.as_slice() {
        [] => "Choose…".to_owned(),
        some if there => channels_text(some),
        some => format!("{} (not available)", channels_text(some)),
    };
    ui.label(label);
    let response = egui::ComboBox::from_id_salt(("send channels", label))
        .selected_text(text)
        .width(110.0)
        .show_ui(ui, |ui| {
            let offers = offers(first, last);
            if offers.is_empty() {
                ui.label("None available");
            }
            for offer in offers {
                let text = match offer.as_slice() {
                    [_, _] => format!("{} stereo", channels_text(&offer)),
                    _ => channels_text(&offer),
                };
                if ui
                    .selectable_label(there && *channels == offer, text)
                    .clicked()
                {
                    *channels = offer;
                    changed = true;
                }
            }
        });
    ui.ctx()
        .accesskit_node_builder(response.response.id, |node| {
            node.set_label(format!("{label} channels"));
        });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_outputs_are_never_offered() {
        assert!(offers(3, 2).is_empty());
        assert_eq!(offers(3, 4), [vec![3], vec![4], vec![3, 4]]);
        assert_eq!(offers(3, 5).last(), Some(&vec![3, 4]));
        assert_eq!(offers(1, 2), [vec![1], vec![2], vec![1, 2]]);
        assert_eq!(channels_text(&[3, 4]), "3–4");
    }
}
