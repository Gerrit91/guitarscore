//! Messages for the player's own MIDI device (an amp, a modeller, a pedalboard), sent while
//! the song plays. GuitarScore's own: no Guitar Pro file has them.

/// One message.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MidiMessage {
    /// The MIDI channel, 1 to 16; [`MidiMessage::ALL`]: every channel.
    pub channel: u8,
    /// What is sent there.
    pub action: MidiAction,
}

/// What a [`MidiMessage`] sets.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MidiAction {
    /// A program change, 0 to 127.
    Program(u8),
    /// A control change: the controller and its value, both 0 to 127.
    Control(u8, u8),
}

/// The messages sent at a point in a bar, whatever the track's sound does there.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct MidiPoint {
    /// Where in the bar it is: a fraction of the bar (`0.0` to `1.0`).
    pub position: f32,
    /// What is sent, in this order.
    pub messages: Vec<MidiMessage>,
}

impl MidiMessage {
    /// The most messages one point or sound has.
    pub const MOST: usize = 16;

    /// The channel of a message that is sent on every one.
    pub const ALL: u8 = 0;

    /// `action` on `channel`.
    pub fn new(channel: u8, action: MidiAction) -> Self {
        MidiMessage { channel, action }
    }

    /// The message on each channel it is sent on.
    pub fn on_channels(self) -> impl Iterator<Item = MidiMessage> {
        let channels = if self.channel == Self::ALL {
            1..=16
        } else {
            self.channel..=self.channel
        };
        channels.map(move |channel| MidiMessage { channel, ..self })
    }

    /// Whether `self` and `other` set the same thing on one channel: both the program, or one
    /// controller.
    pub fn same_target(self, other: Self) -> bool {
        self.channel == other.channel
            && match (self.action, other.action) {
                (MidiAction::Program(_), MidiAction::Program(_)) => true,
                (MidiAction::Control(a, _), MidiAction::Control(b, _)) => a == b,
                _ => false,
            }
    }

    /// Whether its channel and values are MIDI's.
    pub fn is_valid(self) -> bool {
        self.channel <= 16
            && match self.action {
                MidiAction::Program(program) => program <= 127,
                MidiAction::Control(controller, value) => controller <= 127 && value <= 127,
            }
    }

    /// Reads a list as [`MidiMessage::list_text`] writes it ("PC 12 ch 1, CC 69=2 ch
    /// all"; without a channel: 1); `None` when it is not one. An empty text is an empty list.
    pub fn parse_list(text: &str) -> Option<Vec<MidiMessage>> {
        let parts = text.split(',').map(str::trim);
        let messages: Option<Vec<MidiMessage>> = parts
            .filter(|part| !part.is_empty())
            .map(MidiMessage::parse)
            .collect();
        messages.filter(|messages| messages.len() <= Self::MOST)
    }

    fn parse(text: &str) -> Option<MidiMessage> {
        let text = text.to_ascii_lowercase();
        let number = |text: &str| text.trim().parse::<u8>().ok();
        let (action, channel) = match text.split_once("ch") {
            Some((action, channel)) if channel.trim() == "all" => (action, Self::ALL),
            Some((action, channel)) => (action, number(channel).filter(|channel| *channel > 0)?),
            None => (text.as_str(), 1),
        };
        let action = if let Some(program) = action.strip_prefix("pc") {
            MidiAction::Program(number(program)?)
        } else {
            let (controller, value) = action.strip_prefix("cc")?.split_once('=')?;
            MidiAction::Control(number(controller)?, number(value)?)
        };
        let message = MidiMessage { channel, action };
        message.is_valid().then_some(message)
    }

    /// `messages` as text: "PC 12 ch 1, CC 69=2 ch all".
    pub fn list_text(messages: &[MidiMessage]) -> String {
        let messages: Vec<String> = messages.iter().map(ToString::to_string).collect();
        messages.join(", ")
    }
}

impl std::fmt::Display for MidiAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MidiAction::Program(program) => write!(f, "PC {program}"),
            MidiAction::Control(controller, value) => write!(f, "CC {controller}={value}"),
        }
    }
}

impl std::fmt::Display for MidiMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.channel {
            Self::ALL => write!(f, "{} ch all", self.action),
            channel => write!(f, "{} ch {channel}", self.action),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_reads_back_and_nonsense_is_refused() {
        let (program, control) = (MidiAction::Program, MidiAction::Control);
        let list = vec![
            MidiMessage::new(MidiMessage::ALL, control(0, 1)),
            MidiMessage::new(16, program(127)),
        ];
        let text = MidiMessage::list_text(&list);
        assert_eq!(text, "CC 0=1 ch all, PC 127 ch 16");
        assert_eq!(MidiMessage::parse_list(&text), Some(list));
        assert_eq!(MidiMessage::parse_list(""), Some(Vec::new()));
        assert_eq!(
            MidiMessage::parse_list("pc5,cc69 = 2 ch3"),
            Some(vec![
                MidiMessage::new(1, program(5)),
                MidiMessage::new(3, control(69, 2))
            ])
        );
        for wrong in [
            "PC 128",
            "CC 69",
            "CC 1=200",
            "XX 1",
            "é",
            "PC",
            "PC 1 ch 17",
            "PC 1 ch 0",
            "PC 1 ch",
        ] {
            assert_eq!(MidiMessage::parse_list(wrong), None, "{wrong}");
        }
        let many = vec!["PC 1"; MidiMessage::MOST + 1].join(",");
        assert_eq!(MidiMessage::parse_list(&many), None);
    }
}
