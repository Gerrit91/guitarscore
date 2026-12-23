//! A Send block's External side (M32): a hardware effect outside the computer. What is
//! saved with the song: how it is used, not where. The interface's channels belong to the
//! computer and are kept in its settings under [`ExternalSend::id`], so a song made
//! elsewhere never opens an output here.

use serde::{Deserialize, Serialize};

/// The send and return levels' range in dB.
pub const LEVEL_DB: (f32, f32) = (-60.0, 12.0);
/// The longest id kept (a hand-edited file may hold anything).
const MAX_ID: usize = 64;

/// What the chain goes on with after the block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExternalMode {
    /// The sound itself: the send is a copy.
    SendOnly,
    /// What comes back.
    #[default]
    Insert,
    /// Both, blended by the mix.
    Parallel,
}

impl ExternalMode {
    pub const ALL: [ExternalMode; 3] = [
        ExternalMode::SendOnly,
        ExternalMode::Insert,
        ExternalMode::Parallel,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ExternalMode::SendOnly => "Send only",
            ExternalMode::Insert => "Insert",
            ExternalMode::Parallel => "Parallel",
        }
    }
}

/// The External settings of a Send block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExternalSend {
    /// The block is External; else Internal, and these settings wait.
    pub on: bool,
    /// Finds the channels in this computer's settings. Random, so two songs' loops differ.
    pub id: String,
    pub mode: ExternalMode,
    pub send_db: f32,
    pub return_db: f32,
    /// Parallel: 0 only the dry sound, 1 only the return.
    pub mix: f32,
}

impl Default for ExternalSend {
    fn default() -> Self {
        Self {
            on: false,
            id: String::new(),
            mode: ExternalMode::default(),
            send_db: 0.0,
            return_db: 0.0,
            mix: 0.5,
        }
    }
}

impl ExternalSend {
    /// A new one, chosen, with `id`.
    pub fn new(id: String) -> Self {
        Self {
            on: true,
            id,
            ..Self::default()
        }
    }

    /// Every value in its range.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let level = |db: f32| {
            if db.is_finite() {
                db.clamp(LEVEL_DB.0, LEVEL_DB.1)
            } else {
                0.0
            }
        };
        Self {
            on: self.on,
            id: self.id.chars().take(MAX_ID).collect(),
            mode: self.mode,
            send_db: level(self.send_db),
            return_db: level(self.return_db),
            mix: if self.mix.is_finite() {
                self.mix.clamp(0.0, 1.0)
            } else {
                0.5
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chain_settings::{BlockChoice, BlockSetting};

    #[test]
    fn a_send_saved_before_external_existed_is_internal_and_is_written_as_before() {
        let block = BlockSetting::of(BlockChoice::Sends);
        let text = serde_json::to_string(&block).unwrap();
        assert!(!text.contains("external"), "{text}");
        let back: BlockSetting = serde_json::from_str(&text).unwrap();
        assert_eq!(back, block);
        assert!(!back.is_external());
    }

    #[test]
    fn choosing_internal_keeps_the_external_settings_and_needs_a_new_chain() {
        let mut external = BlockSetting::of(BlockChoice::Sends);
        external.external = Some(Box::new(ExternalSend {
            mode: ExternalMode::Parallel,
            mix: 0.3,
            ..ExternalSend::new("a1".into())
        }));
        assert!(external.is_external());
        let mut internal = external.clone();
        if let Some(send) = &mut internal.external {
            send.on = false;
        }
        assert!(!internal.is_external());
        assert!(!internal.same_structure(&external));
        let text = serde_json::to_string(&internal).unwrap();
        let back: BlockSetting = serde_json::from_str(&text).unwrap();
        assert_eq!(back, internal);
    }

    #[test]
    fn values_out_of_range_come_back_into_it() {
        let send = ExternalSend {
            id: "x".repeat(500),
            send_db: f32::NAN,
            return_db: 90.0,
            mix: -4.0,
            ..ExternalSend::default()
        }
        .sanitized();
        assert_eq!((send.send_db, send.return_db, send.mix), (0.0, 12.0, 0.0));
        assert_eq!(send.id.len(), MAX_ID);
    }
}
