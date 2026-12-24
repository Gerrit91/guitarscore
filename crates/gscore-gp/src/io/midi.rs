//! Guitar Pro reading and writing: midi.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use crate::io::*;

pub(crate) trait SongMidiOps {
    fn read_midi_channels(&mut self, data: &[u8], seek: &mut usize) -> GpResult<()>;
    fn read_midi_channel(
        &self,
        data: &[u8],
        seek: &mut usize,
        channel: u8,
    ) -> GpResult<MidiChannel>;
    fn read_channel(&mut self, data: &[u8], seek: &mut usize, port: u8) -> GpResult<usize>;
    fn write_midi_channels(&self, data: &mut Vec<u8>);
}

/// The most a mixer value is in a GP3-5 file's channel table: 0 to 16 (8 the middle of a
/// pan), each step worth 8 of MIDI's 0 to 127.
const MOST_STEPS: i8 = 16;

/// GuitarScore fix: a GP3-5 mixer value as MIDI's 0 to 127. It was taken as it is, so these
/// songs played at an eighth of their volume, far to the left. A value above 16 is none of
/// Guitar Pro's: GuitarScore's exports wrote MIDI's scale until then, so it is kept.
pub(crate) fn from_steps(value: i8) -> i8 {
    if (0..=MOST_STEPS).contains(&value) {
        value.saturating_mul(8)
    } else {
        value
    }
}

/// The nearest step for a MIDI value (see [`from_steps`]).
pub(crate) fn to_steps(value: i8) -> i8 {
    let steps = i16::from(value.max(0)).saturating_add(4) / 8;
    i8::try_from(steps).unwrap_or(MOST_STEPS).min(MOST_STEPS)
}

impl SongMidiOps for Song {
    /// Read all the MIDI channels
    fn read_midi_channels(&mut self, data: &[u8], seek: &mut usize) -> GpResult<()> {
        // GuitarScore fix: an entry's channel is the MIDI channel within its port (0-15),
        // as tracks name it; it was the entry's place in the table (0-63), which wrote
        // channels above 16 for tracks on ports 2-4 and missed their drum channels.
        for i in 0u8..64u8 {
            self.channels
                .push(self.read_midi_channel(data, seek, i % 16)?);
        }
        Ok(())
    }
    /// Read MIDI channels. Guitar Pro format provides 64 channels (4 MIDI ports by 16 hannels), the channels are stored in this order:
    ///`port1/channel1`, `port1/channel2`, ..., `port1/channel16`, `port2/channel1`, ..., `port4/channel16`.
    ///
    /// Each channel has the following form:
    ///
    /// * **Instrument**: `int`
    /// * **Volume**: `byte`
    /// * **Balance**: `byte`
    /// * **Chorus**: `byte`
    /// * **Reverb**: `byte`
    /// * **Phaser**: `byte`
    /// * **Tremolo**: `byte`
    /// * **blank1**: `byte` => Backward compatibility with version 3.0
    /// * **blank2**: `byte` => Backward compatibility with version 3.0
    fn read_midi_channel(
        &self,
        data: &[u8],
        seek: &mut usize,
        channel: u8,
    ) -> GpResult<MidiChannel> {
        let instrument = read_int(data, seek)?;
        let mut c = MidiChannel {
            channel,
            effect_channel: channel,
            ..Default::default()
        };
        c.volume = from_steps(read_signed_byte(data, seek)?);
        c.balance = from_steps(read_signed_byte(data, seek)?);
        c.chorus = from_steps(read_signed_byte(data, seek)?);
        c.reverb = from_steps(read_signed_byte(data, seek)?);
        c.phaser = from_steps(read_signed_byte(data, seek)?);
        c.tremolo = from_steps(read_signed_byte(data, seek)?);
        c.set_instrument(instrument);
        skip(seek, 2); // Backward compatibility with version 3.0
        Ok(c)
    }

    /// Read MIDI channel. MIDI channel in Guitar Pro is represented by two integers. First is zero-based number of channel, second is zero-based number of channel used for effects.
    ///
    /// GuitarScore fix: both count within the track's `port` (0-based), so the track's
    /// entry in the table of 64 is `port * 16 + channel`; port 1 was taken for every port
    /// (real files put tracks on port 3 at channels 1, 3, 5, ...).
    fn read_channel(&mut self, data: &[u8], seek: &mut usize, port: u8) -> GpResult<usize> {
        // The file counts channels from 1.
        let index = read_int(data, seek)?
            .saturating_sub(1)
            .saturating_add(i32::from(port).saturating_mul(16));
        let effect_channel = read_int(data, seek)?.saturating_sub(1);
        let Some(idx) = usize::try_from(index)
            .ok()
            .filter(|&i| i < self.channels.len())
        else {
            // Malformed file: the index is out of range. Use the first channel, which
            // always exists when this is called.
            return Ok(0);
        };
        let channel = item_mut(&mut self.channels, idx, "MIDI channel")?;
        if channel.instrument < 0 {
            channel.instrument = 0;
        }
        if !channel.is_percussion_channel() {
            // Some legacy files store junk in the second int of the channel pair (GP2
            // upgraded to GP3, byte misalignment). Clamp to a byte rather than fail.
            channel.effect_channel = clamp_u8(effect_channel);
        }
        Ok(idx)
    }

    fn write_midi_channels(&self, data: &mut Vec<u8>) {
        for channel in &self.channels {
            if channel.is_percussion_channel() && channel.instrument == 0 {
                write_i32(data, -1);
            } else {
                write_i32(data, channel.instrument);
            }
            for value in [
                channel.volume,
                channel.balance,
                channel.chorus,
                channel.reverb,
                channel.phaser,
                channel.tremolo,
            ] {
                write_signed_byte(data, to_steps(value));
            }
            write_placeholder_default(data, 2); // Backward compatibility with version 3.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{from_steps, to_steps};

    #[test]
    fn mixer_values_are_steps_of_eight_in_the_older_formats() {
        // As Guitar Pro names them: silent, the middle, its default volume, the most.
        for (steps, midi) in [(0, 0), (8, 64), (13, 104), (15, 120), (16, 127)] {
            assert_eq!(from_steps(steps), midi);
            assert_eq!(to_steps(midi), steps);
        }
        for midi in 0..=127 {
            assert!((from_steps(to_steps(midi)) - midi).abs() <= 4, "{midi}");
        }
        // An export GuitarScore made before it knew the steps.
        assert_eq!(from_steps(101), 101);
        assert_eq!(to_steps(-1), 0);
    }
}
