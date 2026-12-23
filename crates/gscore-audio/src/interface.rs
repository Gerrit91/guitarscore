//! The audio interface a hardware loop runs through (M32): how many channels it shows, and
//! which input belongs to the output playback uses. Send and return need one device, as two
//! have two clocks.

use gscore_play::PlayError;

use crate::loop_probe::{ProbeDevice, probe_devices};

/// An audio interface as the system shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interface {
    /// The output's id and name.
    pub id: String,
    pub name: String,
    pub outputs: u16,
    /// The input of the same device: its id and channels.
    pub input: Option<(String, u16)>,
}

/// The interface of the output `id`. Asks every device, which can take a while: call it off
/// the UI thread.
pub fn interface(id: &str) -> Result<Interface, PlayError> {
    let (outputs, inputs) = probe_devices()?;
    let output = outputs
        .into_iter()
        .find(|output| output.id == id)
        .ok_or_else(|| PlayError::Device("The chosen output is not connected.".into()))?;
    let input = inputs
        .into_iter()
        .find(|input| same_device(&output, input))
        .map(|input| (input.id, input.channels));
    Ok(Interface {
        id: output.id,
        name: output.name,
        outputs: output.channels,
        input,
    })
}

/// Whether an output and an input are one device: by one id (macOS, ALSA), by the sound
/// server's name of the card, or by the name Windows puts in brackets.
fn same_device(output: &ProbeDevice, input: &ProbeDevice) -> bool {
    if output.id == input.id {
        return true;
    }
    let card = |id: &str, direction: &str| -> Option<String> {
        let name = id.strip_prefix("pulseaudio:")?.strip_prefix(direction)?;
        // The part after the last dot is the profile ("analog-stereo", "pro-output-0").
        Some(
            name.rsplit_once('.')
                .map_or(name, |(card, _)| card)
                .to_owned(),
        )
    };
    if let (Some(out), Some(into)) = (
        card(&output.id, "alsa_output."),
        card(&input.id, "alsa_input."),
    ) {
        return out == into;
    }
    let bracketed = |device: &ProbeDevice| -> Option<String> {
        let (_, rest) = device
            .id
            .starts_with("wasapi:")
            .then(|| device.name.split_once('('))??;
        Some(rest.strip_suffix(')')?.to_owned())
    };
    matches!((bracketed(output), bracketed(input)), (Some(a), Some(b)) if a == b)
}

/// How many channels a stream on `id`, which shows `channels`, must have so that the
/// stream's channel numbers are the interface's.
///
/// A sound server puts channels together by name. PipeWire's Pro Audio profile numbers them
/// (AUX0, AUX1, ...), but cpal names those of a stream like loudspeakers, and what the
/// server does not find is mixed into the first two: a send would play on the main outputs.
/// From 13 channels on cpal numbers them too, and the server leaves out those the interface
/// has not. `None`: the names do not say which socket a channel is.
pub(crate) fn stream_width(id: &str, channels: u16) -> Option<u16> {
    /// The fewest channels cpal numbers instead of naming (it does for 9 and 11 as well).
    const NUMBERED: u16 = 13;
    let Some(name) = id.strip_prefix("pulseaudio:") else {
        return Some(channels);
    };
    if channels <= 2 {
        return Some(channels);
    }
    if name.contains(".pro-output-") || name.contains(".pro-input-") {
        return Some(channels.max(NUMBERED));
    }
    // Front and rear pairs are in the order of the sockets; more than that is not.
    (channels == 4).then_some(channels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_channels_ask_for_a_stream_that_numbers_them_too() {
        let pro = "pulseaudio:alsa_output.usb-Maker_Box-00.pro-output-0";
        assert_eq!(stream_width(pro, 2), Some(2));
        assert_eq!(stream_width(pro, 4), Some(13));
        assert_eq!(stream_width(pro, 18), Some(18));
        let input = "pulseaudio:alsa_input.usb-Maker_Box-00.pro-input-0";
        assert_eq!(stream_width(input, 6), Some(13));
        let named = "pulseaudio:alsa_output.usb-Maker_Box-00.analog-surround-51";
        assert_eq!(stream_width(named, 4), Some(4));
        assert_eq!(stream_width(named, 6), None);
        assert_eq!(stream_width("coreaudio:X", 8), Some(8));
    }

    fn device(id: &str, name: &str) -> ProbeDevice {
        ProbeDevice {
            id: id.into(),
            name: name.into(),
            channels: 4,
        }
    }

    #[test]
    fn an_output_finds_the_input_of_its_own_device_only() {
        let same = |out: (&str, &str), into: (&str, &str)| {
            same_device(&device(out.0, out.1), &device(into.0, into.1))
        };
        assert!(same(("coreaudio:X", "X"), ("coreaudio:X", "X")));
        assert!(same(
            (
                "pulseaudio:alsa_output.usb-Maker_Box-00.pro-output-0",
                "Box"
            ),
            ("pulseaudio:alsa_input.usb-Maker_Box-00.pro-input-0", "Box"),
        ));
        assert!(!same(
            (
                "pulseaudio:alsa_output.usb-Maker_Box-00.analog-stereo",
                "Box"
            ),
            (
                "pulseaudio:alsa_input.pci-0000_00_1f.3.analog-stereo",
                "Mic"
            ),
        ));
        // What the output itself plays is not an input of the device.
        assert!(!same(
            (
                "pulseaudio:alsa_output.usb-Maker_Box-00.pro-output-0",
                "Box"
            ),
            (
                "pulseaudio:alsa_output.usb-Maker_Box-00.pro-output-0.monitor",
                "Box"
            ),
        ));
        assert!(same(
            ("wasapi:{a}", "Line (Maker Box)"),
            ("wasapi:{b}", "Microphone (Maker Box)"),
        ));
        assert!(!same(
            ("wasapi:{a}", "Speakers (Laptop)"),
            ("wasapi:{b}", "Microphone (Maker Box)"),
        ));
        assert!(!same(("wasapi:{a}", "Out"), ("wasapi:{b}", "In")));
    }

    #[test]
    fn an_output_that_is_not_there_is_an_error() {
        assert!(interface("pulseaudio:no-such-sink").is_err());
    }
}
