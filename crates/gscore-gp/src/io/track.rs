//! Guitar Pro reading and writing: track.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use crate::io::*;

/// The bytes of a track name's field in GP3-5.
pub(crate) const TRACK_NAME_BYTES: u8 = 40;

/// A track's `name` as GP3-5 read it back after writing it: Windows-1252, cut to its
/// field.
pub fn track_name_as_stored(name: &str) -> String {
    fixed_string_as_stored(name, TRACK_NAME_BYTES)
}

pub(crate) trait SongTrackOps {
    fn read_tracks(&mut self, data: &[u8], seek: &mut usize, track_count: usize) -> GpResult<()>;
    fn read_tracks_v5(&mut self, data: &[u8], seek: &mut usize, track_count: usize)
    -> GpResult<()>;
    fn read_track(&mut self, data: &[u8], seek: &mut usize, number: usize) -> GpResult<()>;
    fn read_track_v5(&mut self, data: &[u8], seek: &mut usize, number: usize) -> GpResult<()>;
    fn write_tracks(&self, data: &mut Vec<u8>, version: &(u8, u8, u8)) -> GpResult<()>;
    fn write_track(&self, data: &mut Vec<u8>, number: usize) -> GpResult<()>;
    fn write_track_v5(
        &self,
        data: &mut Vec<u8>,
        number: usize,
        version: &(u8, u8, u8),
    ) -> GpResult<()>;
}

impl SongTrackOps for Song {
    /// Read tracks. The tracks are written one after another, their number having been specified previously in :meth:`GP3File.readSong`.
    /// - `track_count`: number of tracks to expect.
    fn read_tracks(&mut self, data: &[u8], seek: &mut usize, track_count: usize) -> GpResult<()> {
        for i in 0..track_count {
            self.read_track(data, seek, i)?;
        }
        Ok(())
    }

    fn read_tracks_v5(
        &mut self,
        data: &[u8],
        seek: &mut usize,
        track_count: usize,
    ) -> GpResult<()> {
        for i in 0..track_count {
            self.read_track_v5(data, seek, i)?;
        }
        skip(
            seek,
            if self.version.number == (5, 0, 0) {
                2
            } else {
                1
            },
        );
        Ok(())
    }

    /// Read a  track. The first byte is the track's flags. It presides the track's attributes:
    ///
    /// | **bit 7 to 3** | **bit 2**   | **bit 1**                | **bit 0**   |
    /// |----------------|-------------|--------------------------|-------------|
    /// | Blank bits     | Banjo track | 12 stringed guitar track | Drums track |
    ///
    /// Flags are followed by:
    ///
    /// * **Name**: `string`. A 40 characters long string containing the track's name.
    /// * **Number of strings**: `integer`. An integer equal to the number of strings of the track.
    /// * **Tuning of the strings**: Table of integers. The tuning of the strings is stored as a 7-integers table, the "Number of strings" first integers being really used. The strings are stored from the highest to the lowest.
    /// * **Port**: `integer`. The number of the MIDI port used.
    /// * **Channel**: `integer`. The number of the MIDI channel used. The channel 10 is the drums channel.
    /// * **ChannelE**: `integer`. The number of the MIDI channel used for effects.
    /// * **Number of frets**: `integer`. The number of frets of the instrument.
    /// * **Height of the capo**: `integer`. The number of the fret on which a capo is present. If no capo is used, the value is `0x00000000`.
    /// * **Track's color**: `color`. The track's displayed color in Guitar Pro.
    fn read_track(&mut self, data: &[u8], seek: &mut usize, number: usize) -> GpResult<()> {
        let mut track = Track {
            number: number.to_i32_gp("track number")?,
            ..Default::default()
        };
        //read the flag
        let flags = read_byte(data, seek)?;
        track.percussion_track = (flags & 0x01) == 0x01; //Drums track
        track.twelve_stringed_guitar_track = (flags & 0x02) == 0x02; //12 stringed guitar track
        track.banjo_track = (flags & 0x04) == 0x04; //Banjo track

        track.name = read_byte_size_string(data, seek, usize::from(TRACK_NAME_BYTES))?;
        // Clamp string_count: valid range is 0..=7 (Guitar Pro caps at 7),
        // but malformed files may store larger ints.
        let string_count = i8::try_from(read_int(data, seek)?.clamp(0, 7)).unwrap_or_default();
        track.strings.clear();
        for i in 0..7i8 {
            // Truncate rather than fail: MIDI note pitches fit in i8; garbage
            // slots (0x00_00_7F_00, etc.) just mean an unused string.
            let i_tuning = low_i8(read_int(data, seek)?);
            if string_count > i {
                track.strings.push((i.saturating_add(1), i_tuning));
            }
        }
        // GuitarScore fix: GP3-5 count ports from 1; the model from 0, as GP7 does.
        track.port = clamp_u8(read_int(data, seek)?.saturating_sub(1));
        let index = self.read_channel(data, seek, track.port)?;
        // GuitarScore fix: the track plays on the channel the file names (every track was
        // read onto the first channel, with its program).
        track.channel_index = index;
        if item(&self.channels, index, "MIDI channel")?.is_percussion_channel() {
            track.percussion_track = true;
        }
        track.fret_count = clamp_u8(read_int(data, seek)?);
        track.offset = read_int(data, seek)?;
        track.color = read_color(data, seek)?;
        self.tracks.push(track);
        Ok(())
    }

    /// Read track. If it's Guitar Pro 5.0 format and track is first then one blank byte is read. Then go track's flags. It presides the track's attributes:
    /// - *0x01*: drums track
    /// - *0x02*: 12 stringed guitar track
    /// - *0x04*: banjo track
    /// - *0x08*: track visibility
    /// - *0x10*: track is soloed
    /// - *0x20*: track is muted
    /// - *0x40*: RSE is enabled
    /// - *0x80*: show tuning in the header of the sheet.
    ///
    /// Flags are followed by:
    /// - Name: `String`. A 40 characters long string containing the track's name.
    /// - Number of strings: :ref:`int`. An integer equal to the number of strings of the track.
    /// - Tuning of the strings: `Table of integers`. The tuning of the strings is stored as a 7-integers table, the "Number of strings" first integers being really used. The strings are stored from the highest to the lowest.
    /// - Port: :ref:`int`. The number of the MIDI port used.
    /// - Channel. See `GP3File.readChannel`.
    /// - Number of frets: :ref:`int`. The number of frets of the instrument.
    /// - Height of the capo: :ref:`int`. The number of the fret on which a capo is set. If no capo is used, the value is 0.
    /// - Track's color. The track's displayed color in Guitar Pro.
    ///
    /// The properties are followed by second set of flags stored in a :ref:`short`:
    /// - *0x0001*: show tablature
    /// - *0x0002*: show standard notation
    /// - *0x0004*: chord diagrams are below standard notation
    /// - *0x0008*: show rhythm with tab
    /// - *0x0010*: force horizontal beams
    /// - *0x0020*: force channels 11 to 16
    /// - *0x0040*: diagram list on top of the score
    /// - *0x0080*: diagrams in the score
    /// - *0x0200*: auto let-ring
    /// - *0x0400*: auto brush
    /// - *0x0800*: extend rhythmic inside the tab
    ///
    /// Then follow:
    /// - Auto accentuation: :ref:`byte`. See :class:`guitarpro.models.Accentuation`.
    /// - MIDI bank: :ref:`byte`.
    /// - Track RSE. See `readTrackRSE`.
    fn read_track_v5(&mut self, data: &[u8], seek: &mut usize, number: usize) -> GpResult<()> {
        let mut track = Track {
            number: number.to_i32_gp("track number")?,
            ..Default::default()
        };
        if number == 0 || self.version.number == (5, 0, 0) {
            skip(seek, 1); // always 0
        }
        let flags1 = read_byte(data, seek)?;
        track.percussion_track = (flags1 & 0x01) == 0x01;
        // GuitarScore fix: the bits as documented above (12-string 0x02, banjo 0x04,
        // visible 0x08); every track read as invisible and its banjo flag came from the
        // 12-string bit.
        track.twelve_stringed_guitar_track = (flags1 & 0x02) == 0x02;
        track.banjo_track = (flags1 & 0x04) == 0x04;
        track.visible = (flags1 & 0x08) == 0x08;
        track.solo = (flags1 & 0x10) == 0x10;
        // GuitarScore: a track is one or the other, as in the newer files; solo wins there.
        track.mute = (flags1 & 0x20) == 0x20 && !track.solo;
        track.use_rse = (flags1 & 0x40) == 0x40;
        track.indicate_tuning = (flags1 & 0x80) == 0x80;
        track.name = read_byte_size_string(data, seek, usize::from(TRACK_NAME_BYTES))?;
        let sc = read_int(data, seek)?;
        let string_count = sc.to_u8_gp("string count")?;
        let string_count = string_count.to_i8_gp("string count")?;
        track.strings.clear();
        // Seven tuning slots are written whatever the string count; the unused ones can
        // hold anything (a damaged file has 393216 there), so only the used strings are
        // converted.
        for i in 0i8..7i8 {
            let tuning = read_int(data, seek)?;
            if string_count > i {
                track
                    .strings
                    .push((i.saturating_add(1), tuning.to_i8_gp("string tuning")?));
            }
        }
        // GuitarScore fix: GP3-5 count ports from 1; the model from 0, as GP7 does.
        track.port = clamp_u8(read_int(data, seek)?.saturating_sub(1));
        // GuitarScore fix: the track plays on the channel the file names, and is a drum
        // track by that channel (the track's number was taken for the channel).
        let index = self.read_channel(data, seek, track.port)?;
        track.channel_index = index;
        if item(&self.channels, index, "MIDI channel")?.is_percussion_channel() {
            track.percussion_track = true;
        }
        track.fret_count = clamp_u8(read_int(data, seek)?);
        track.offset = read_int(data, seek)?;
        track.color = read_color(data, seek)?;

        let flags2 = read_short(data, seek)?;
        track.settings.tablature = (flags2 & 0x0001) == 0x0001;
        track.settings.notation = (flags2 & 0x0002) == 0x0002;
        track.settings.diagram_are_below = (flags2 & 0x0004) == 0x0004;
        track.settings.show_rhythm = (flags2 & 0x0008) == 0x0008;
        track.settings.force_horizontal = (flags2 & 0x0010) == 0x0010;
        track.settings.force_channels = (flags2 & 0x0020) == 0x0020;
        track.settings.diagram_list = (flags2 & 0x0040) == 0x0040;
        track.settings.diagram_in_score = (flags2 & 0x0080) == 0x0080;
        //0x0100 ???
        track.settings.auto_let_ring = (flags2 & 0x0200) == 0x0200;
        track.settings.auto_brush = (flags2 & 0x0400) == 0x0400;
        track.settings.extend_rhythmic = (flags2 & 0x0800) == 0x0800;

        track.rse.auto_accentuation = get_accentuation(read_byte(data, seek)?)?;
        item_mut(&mut self.channels, number, "MIDI channel")?.bank = read_byte(data, seek)?;
        self.read_track_rse(data, seek, &mut track)?;
        self.tracks.push(track);
        Ok(())
    }

    fn write_tracks(&self, data: &mut Vec<u8>, version: &(u8, u8, u8)) -> GpResult<()> {
        for i in 0..self.tracks.len() {
            if version.0 < 5 {
                self.write_track(data, i)?;
            } else {
                self.write_track_v5(data, i, version)?;
            }
        }
        if version.0 == 5 {
            write_placeholder_default(data, if version == &(5, 0, 0) { 2 } else { 1 });
        }
        Ok(())
    }
    fn write_track(&self, data: &mut Vec<u8>, number: usize) -> GpResult<()> {
        let track = item(&self.tracks, number, "track")?;
        let mut flags = 0x00;
        if track.percussion_track {
            flags |= 0x01;
        }
        if track.twelve_stringed_guitar_track {
            flags |= 0x02;
        }
        if track.banjo_track {
            flags |= 0x04;
        }
        write_byte(data, flags);
        self.write_track_common(data, track)
    }

    fn write_track_v5(
        &self,
        data: &mut Vec<u8>,
        number: usize,
        version: &(u8, u8, u8),
    ) -> GpResult<()> {
        let track = item(&self.tracks, number, "track")?;
        if number == 0 || version == &(5, 0, 0) {
            write_placeholder_default(data, 1);
        }
        let flags1 = [
            track.percussion_track,
            track.twelve_stringed_guitar_track,
            track.banjo_track,
            track.visible,
            track.solo,
            track.mute,
            track.use_rse,
            track.indicate_tuning,
        ];
        write_byte(data, bits_u8(&flags1));
        self.write_track_common(data, track)?;

        let settings = &track.settings;
        let mut flags2 = 0i16;
        for (on, bit) in [
            (settings.tablature, 0x0001),
            (settings.notation, 0x0002),
            (settings.diagram_are_below, 0x0004),
            (settings.show_rhythm, 0x0008),
            (settings.force_horizontal, 0x0010),
            (settings.force_channels, 0x0020),
            (settings.diagram_list, 0x0040),
            (settings.diagram_in_score, 0x0080),
            (settings.auto_let_ring, 0x0200),
            (settings.auto_brush, 0x0400),
            (settings.extend_rhythmic, 0x0800),
        ] {
            if on {
                flags2 |= bit;
            }
        }
        write_i16(data, flags2);

        write_byte(data, from_accentuation(&track.rse.auto_accentuation));
        write_byte(
            data,
            item(&self.channels, track.channel_index, "MIDI channel")?.bank,
        );
        self.write_track_rse(data, &track.rse, version);
        Ok(())
    }
}

impl Song {
    /// What GP3-5 store alike for a track after its flags: name, strings, port, channel,
    /// frets, capo and color.
    fn write_track_common(&self, data: &mut Vec<u8>, track: &Track) -> GpResult<()> {
        write_fixed_string(data, &track.name, TRACK_NAME_BYTES);
        write_i32(data, track.strings.len().to_i32_gp("strings len")?);
        for i in 0..7usize {
            let tuning = track.strings.get(i).map_or(0, |string| string.1);
            write_i32(data, i32::from(tuning));
        }
        write_i32(data, i32::from(track.port).saturating_add(1));
        let channel = item(&self.channels, track.channel_index, "MIDI channel")?;
        write_i32(data, i32::from(channel.channel).saturating_add(1));
        write_i32(data, i32::from(channel.effect_channel).saturating_add(1));
        write_i32(data, i32::from(track.fret_count));
        write_i32(data, track.offset);
        write_color(data, track.color);
        Ok(())
    }
}

/// Flags as a byte: the first is bit 0.
fn bits_u8(flags: &[bool; 8]) -> u8 {
    flags
        .iter()
        .rev()
        .fold(0_u8, |byte, &on| (byte << 1) | u8::from(on))
}

#[cfg(test)]
mod tests {
    use crate::model::{Measure, MeasureHeader, MidiChannel, Song, Track};

    fn song_of(tracks: usize, drums: &[usize]) -> Song {
        let mut song = Song::default();
        song.measure_headers.push(MeasureHeader {
            number: 1,
            ..MeasureHeader::default()
        });
        for k in 0..tracks {
            song.tracks.push(Track {
                number: i32::try_from(k.saturating_add(1)).expect("small"),
                percussion_track: drums.contains(&k),
                measures: vec![Measure::default()],
                ..Track::default()
            });
        }
        song
    }

    /// A track's channels count within its port: Guitar Pro refuses a GP5 file whose
    /// track on port 2 names channel 17, and reads a track on port 3 channel 1 from the
    /// third port's entry, not the first's.
    #[test]
    fn tracks_on_every_port_keep_their_channels() {
        // 20 tracks: the 16th melodic track on goes to port 2; track 18 is a drum track.
        let song = song_of(20, &[17]);
        let bytes = song.write((5, 1, 0), None).expect("written");
        let mut reread = Song::default();
        reread.read_gp5(&bytes).expect("read back");
        let mut written = song.clone();
        written.generate_channel_table();
        for (k, (track, expected)) in reread.tracks.iter().zip(&written.tracks).enumerate() {
            assert_eq!(track.channel_index, expected.channel_index, "track {k}");
            assert_eq!(
                usize::from(track.port),
                track.channel_index / 16,
                "track {k}"
            );
            let channel = reread.channels[track.channel_index];
            assert_eq!(
                usize::from(channel.channel),
                track.channel_index % 16,
                "track {k}"
            );
            assert_eq!(track.percussion_track, k == 17, "track {k}");
        }
        assert!(reread.tracks.iter().any(|track| track.port == 1));

        // And again as written back from what was read (the channel table kept).
        let again = reread.write((5, 1, 0), None).expect("written again");
        let mut third = Song::default();
        third.read_gp5(&again).expect("read again");
        let places = |song: &Song| {
            song.tracks
                .iter()
                .map(|track| (track.port, track.channel_index, track.percussion_track))
                .collect::<Vec<_>>()
        };
        assert_eq!(places(&third), places(&reread));
    }

    /// GP7 names a port and two channels within it; both channels come back, and a
    /// track on port 2 does not share the first port's entry.
    #[test]
    fn gp7_tracks_keep_their_port_and_both_channels() {
        let mut song = song_of(3, &[2]);
        song.channels = vec![MidiChannel::default(); 64];
        for (k, (port, primary, secondary)) in [(0u8, 0u8, 1u8), (1, 3, 5), (0, 9, 9)]
            .into_iter()
            .enumerate()
        {
            let index = usize::from(port) * 16 + usize::from(primary);
            song.tracks[k].port = port;
            song.tracks[k].channel_index = index;
            song.channels[index].channel = primary;
            song.channels[index].effect_channel = secondary;
        }
        let xml = song.write_gpif().expect("written");
        assert!(xml.contains("<Port>1</Port><PrimaryChannel>3</PrimaryChannel><SecondaryChannel>5</SecondaryChannel>"), "{xml}");
        assert!(
            xml.contains(
                "<PrimaryChannel>9</PrimaryChannel><SecondaryChannel>9</SecondaryChannel>"
            ),
            "{xml}"
        );
        let mut reread = Song::default();
        reread
            .read_gp(&song.write_gp().expect("saved"))
            .expect("read back");
        let places: Vec<_> = reread
            .tracks
            .iter()
            .map(|track| {
                let channel = reread.channels[track.channel_index];
                (
                    track.port,
                    track.channel_index,
                    channel.channel,
                    channel.effect_channel,
                )
            })
            .collect();
        assert_eq!(places, [(0, 0, 0, 1), (1, 19, 3, 5), (0, 9, 9, 9)]);
    }

    /// GP5's track flags: 12-string 0x02, banjo 0x04, visible 0x08. The reader took banjo
    /// from 0x02 and visibility from 0x04, so every track came back invisible.
    #[test]
    fn gp5_track_flags_are_read_as_written() {
        for (twelve, banjo, visible) in [
            (false, false, true),
            (true, false, true),
            (false, true, false),
            (false, false, false),
        ] {
            let mut song = Song::default();
            song.measure_headers.push(MeasureHeader {
                number: 1,
                ..MeasureHeader::default()
            });
            song.tracks.push(Track {
                twelve_stringed_guitar_track: twelve,
                banjo_track: banjo,
                visible,
                measures: vec![Measure::default()],
                ..Track::default()
            });
            let bytes = song.write((5, 1, 0), None).expect("written");
            let mut reread = Song::default();
            reread.read_gp5(&bytes).expect("read back");
            let track = &reread.tracks[0];
            assert_eq!(
                (
                    track.twelve_stringed_guitar_track,
                    track.banjo_track,
                    track.visible
                ),
                (twelve, banjo, visible)
            );
        }
    }
}
