//! The sound block's playback-facing types: where a track's MIDI output goes and one drum
//! part's own tone in a song. Moved out of `gscore-app` with the serialized sound state.

/// Where a track's MIDI output goes: the port and channel of a hardware synthesizer.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct MidiOutRoute {
    /// The port's name (or a part of it), or `None` for the first port that makes sound.
    pub port: Option<String>,
    /// The MIDI channel (0-15), or `None` for the sequence's own.
    pub channel: Option<u8>,
}

impl MidiOutRoute {
    /// The route with values a MIDI port can take (a broken settings file may hold
    /// anything).
    pub fn sanitized(mut self) -> Self {
        self.channel = self.channel.filter(|channel| *channel < 16);
        self
    }

    /// A short name for the Sound chain window and the board.
    pub fn label(&self) -> String {
        let port = self.port.as_deref().unwrap_or("Automatic");
        match self.channel {
            Some(channel) => format!("{port} · {}", channel.saturating_add(1)),
            None => format!("{port} · auto"),
        }
    }
}

/// One drum part's own tone in a song: its effect chain and its mixing level inside the
/// drum track.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackDrumPart {
    /// Which part of the kit.
    pub part: crate::chain_settings::DrumPart,
    /// Its blocks and knobs.
    pub chain: crate::chain_settings::ChainSetting,
    /// Its mixing level (0-127, 127 unity).
    pub level: u8,
    /// Its pan inside the kit (0 left, 64 centre, 127 right).
    pub pan: u8,
    /// Whether the part is muted inside the kit.
    pub muted: bool,
    /// Whether the part is soloed inside the kit (silencing the others).
    pub soloed: bool,
    /// Its send into the kit's one short room (0-127, 0: dry).
    pub room: u8,
}
