//! Mirror the monitored track's sends even when song playback is stopped.

use super::GuitarScoreApp;
use crate::chain_settings::BlockSetting;
use gscore_audio::{Bus, tuner_input::MonitorSend};
use gscore_model::TrackIndex;

#[derive(Debug, Default)]
pub(super) struct Sent([Option<(MonitorSend, BlockSetting)>; 3]);

impl GuitarScoreApp {
    pub(super) fn update_monitor_buses(&mut self, track: usize) {
        let Some(monitor) = &self.live_input.monitor else {
            return;
        };
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(sound) = tab.document.song().track_sound(TrackIndex::new(track)) else {
            return;
        };
        let comp = tab.sound().tracks.get(track).map_or(0, |t| t.comp_send);
        let sends = [
            (Bus::Reverb, sound.reverb),
            (Bus::Compressor, comp),
            (Bus::Chorus, sound.chorus),
        ];
        for ((bus, amount), last) in sends.into_iter().zip(&mut self.live_input.buses.0) {
            // Don't instantiate unused plugins. Once active, let a return ring out.
            if amount == 0 && last.is_none() {
                continue;
            }
            let (block, level, muted) = match bus {
                Bus::Reverb => {
                    let b = self.playback.reverb_bus();
                    (b.block, b.level, b.muted)
                }
                Bus::Compressor => {
                    let b = self.playback.compressor_bus();
                    (b.block, b.level, b.muted)
                }
                Bus::Chorus => {
                    let b = self.playback.chorus_bus();
                    (b.block, b.level, b.muted)
                }
            };
            let send = MonitorSend {
                bus,
                amount,
                level,
                muted,
                block: block.knobs(),
            };
            if last
                .as_ref()
                .is_some_and(|(old, effect)| *old == send && *effect == block)
            {
                continue;
            }
            let rebuild = last.as_ref().is_none_or(|(_, effect)| {
                !effect.same_structure(&block) || effect.plugin != block.plugin
            });
            let spec = rebuild.then(|| self.playback.monitor_bus_spec(&block));
            if let Err(error) = monitor.set_bus(send, spec) {
                self.status = Some(error);
                return;
            }
            *last = Some((send, block));
        }
    }
}
