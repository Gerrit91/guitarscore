//! Guitar Pro song data: mix table.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

/// A mix table item describes a mix parameter, e.g. volume or reverb
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct MixTableItem {
    /// The value: 0-127 for volume, balance and effects; beats per minute for tempo (which
    /// can exceed 255, hence `u16`).
    pub value: u16,
    pub duration: u8,
    pub all_tracks: bool,
}

#[allow(dead_code)]
pub const WAH_EFFECT_OFF: i8 = -2;

pub const WAH_EFFECT_NONE: i8 = -1;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WahEffect {
    pub value: i8,
    pub display: bool,
}

impl Default for WahEffect {
    fn default() -> Self {
        WahEffect {
            value: WAH_EFFECT_NONE,
            display: false,
        }
    }
}

/// A MixTableChange describes a change in mix parameters
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct MixTableChange {
    pub instrument: Option<MixTableItem>,
    pub rse: crate::model::RseInstrument,
    pub volume: Option<MixTableItem>,
    pub balance: Option<MixTableItem>,
    pub chorus: Option<MixTableItem>,
    pub reverb: Option<MixTableItem>,
    pub phaser: Option<MixTableItem>,
    pub tremolo: Option<MixTableItem>,
    pub tempo_name: String,
    pub tempo: Option<MixTableItem>,
    pub hide_tempo: bool,
    pub wah: Option<WahEffect>,
    pub use_rse: bool,
}

impl Default for MixTableChange {
    fn default() -> Self {
        MixTableChange {
            instrument: None,
            rse: crate::model::RseInstrument::default(),
            volume: None,
            balance: None,
            chorus: None,
            reverb: None,
            phaser: None,
            tremolo: None,
            tempo_name: String::new(),
            tempo: None,
            hide_tempo: true,
            wah: None,
            use_rse: false,
        }
    }
}

impl MixTableChange {
    /// Whether it changes something GP3 and GP4 know: GP5 has more (the wah, RSE sounds).
    ///
    /// GuitarScore fix: this was the other way round, so a GP3 or GP4 export left out every
    /// change with something in it.
    pub fn changes_before_gp5(&self) -> bool {
        self.instrument.is_some()
            || self.volume.is_some()
            || self.balance.is_some()
            || self.chorus.is_some()
            || self.reverb.is_some()
            || self.phaser.is_some()
            || self.tremolo.is_some()
            || self.tempo.is_some()
    }
}
