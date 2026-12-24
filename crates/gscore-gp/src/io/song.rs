//! Guitar Pro reading and writing: song.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use crate::io::*;

/// GP3-5 files store 64 MIDI channels: 4 ports of 16.
const MIDI_CHANNEL_COUNT: usize = 64;

/// Parse a GPIF `<GPVersion>` string like `"8.1.3"` into a `(major, minor,
/// patch)` tuple. Falls back to `(7, 0, 0)` for unparseable values (the `.gp`
/// container format starts at GP7).
fn parse_gpif_version(s: &str) -> (u8, u8, u8) {
    let parts: Vec<&str> = s.split('.').collect();
    let num = |i: usize| parts.get(i).and_then(|p| p.parse().ok()).unwrap_or(0);
    (num(0).max(7), num(1), num(2))
}

/// The most measures or tracks a binary file may declare: a corrupt count is clamped to
/// this generous ceiling instead of allocating absurd amounts.
const MAX_COUNT: i32 = 100_000;

impl Song {
    /// Read the song. A song consists of score information, triplet feel, tempo, song key, MIDI channels, measure and track count, measure headers, tracks, measures.
    /// - Version: `byte-size-string` of size 30.
    /// - Score information. See `readInfo`.
    /// - Triplet feel: `bool`. If value is true, then triplet feel is set to eigth.
    /// - Tempo: `int`.
    /// - Key: `int`. Key signature of the song.
    /// - MIDI channels. See `readMidiChannels`.
    /// - Number of measures: `int`.
    /// - Number of tracks: `int`.
    /// - Measure headers. See `readMeasureHeaders`.
    /// - Tracks. See `read_tracks()`.
    /// - Measures. See `read_measures()`.
    pub fn read_gp3(&mut self, data: &[u8]) -> GpResult<()> {
        let mut seek: usize = 0;
        self.version = read_version_string(data, &mut seek)?;
        self.read_info(data, &mut seek)?;
        self.triplet_feel = if read_bool(data, &mut seek)? {
            TripletFeel::Eighth
        } else {
            TripletFeel::None
        };
        // Tempo is written as `int` but semantically fits `i16` (real BPM).
        // Garbage in this slot (e.g. GP2 files loaded via the GP3 reader) is
        // truncated rather than rejected.
        self.tempo = clamp_i16(read_int(data, &mut seek)?);
        // Key signature is `-7..=7`; garbage values mean the file was written
        // with an unusual editor. Truncate rather than fail.
        self.key.key = low_i8(read_int(data, &mut seek)?);
        self.read_midi_channels(data, &mut seek)?;
        // Guard against negative counts in malformed files. Cap at a very
        // generous ceiling (100k) so we don't try to allocate absurd amounts
        // for a garbage-in-garbage-out header.
        let measure_count = clamp_count(read_int(data, &mut seek)?, MAX_COUNT);
        let track_count = clamp_count(read_int(data, &mut seek)?, MAX_COUNT);
        // Read measure headers. The *measures* are written one after another, their number have been specified previously.
        self.read_measure_headers(data, &mut seek, measure_count)?;
        self.current_measure_number = Some(0);
        self.read_tracks(data, &mut seek, track_count)?;
        self.read_measures(data, &mut seek)?;
        self.import_mix_sounds();
        Ok(())
    }
    /// Read the song. A song consists of score information, triplet feel, tempo, song key, MIDI channels, measure and track count, measure headers, tracks, measures.
    /// - Version: `byte-size-string` of size 30.
    /// - Score information. See `readInfo`.
    /// - Triplet feel: `bool`. If value is true, then triplet feel is set to eigth.
    /// - Lyrics. See `read_lyrics()`.
    /// - Tempo: `int`.
    /// - Key: `int`. Key signature of the song.
    /// - Octave: `signed-byte`. Reserved for future uses.
    /// - MIDI channels. See `readMidiChannels`.
    /// - Number of measures: `int`.
    /// - Number of tracks: `int`.
    /// - Measure headers. See `readMeasureHeaders`.
    /// - Tracks. See `read_tracks()`.
    /// - Measures. See `read_measures()`.
    pub fn read_gp4(&mut self, data: &[u8]) -> GpResult<()> {
        let mut seek: usize = 0;
        self.version = read_version_string(data, &mut seek)?;
        self.read_clipboard(data, &mut seek)?;
        self.read_info(data, &mut seek)?;
        self.triplet_feel = if read_bool(data, &mut seek)? {
            TripletFeel::Eighth
        } else {
            TripletFeel::None
        };
        self.lyrics = self.read_lyrics(data, &mut seek)?; //read lyrics
        // Tempo is written as `int` but semantically fits `i16` (real BPM).
        // Garbage in this slot (e.g. GP2 files loaded via the GP3 reader) is
        // truncated rather than rejected.
        self.tempo = clamp_i16(read_int(data, &mut seek)?);
        // Key signature is `-7..=7`; garbage values mean the file was written
        // with an unusual editor. Truncate rather than fail.
        self.key.key = low_i8(read_int(data, &mut seek)?);
        read_signed_byte(data, &mut seek)?; //octave
        self.read_midi_channels(data, &mut seek)?;
        // Guard against negative counts in malformed files. Cap at a very
        // generous ceiling (100k) so we don't try to allocate absurd amounts
        // for a garbage-in-garbage-out header.
        let measure_count = clamp_count(read_int(data, &mut seek)?, MAX_COUNT);
        let track_count = clamp_count(read_int(data, &mut seek)?, MAX_COUNT);
        // Read measure headers. The *measures* are written one after another, their number have been specified previously.
        self.read_measure_headers(data, &mut seek, measure_count)?;
        self.read_tracks(data, &mut seek, track_count)?;
        self.read_measures(data, &mut seek)?;
        self.import_mix_sounds();
        Ok(())
    }
    pub fn read_gp5(&mut self, data: &[u8]) -> GpResult<()> {
        let mut seek: usize = 0;
        self.version = read_version_string(data, &mut seek)?;
        self.read_clipboard(data, &mut seek)?;
        self.read_info(data, &mut seek)?;
        self.lyrics = self.read_lyrics(data, &mut seek)?; //read lyrics
        self.master_effect = self.read_rse_master_effect(data, &mut seek)?;
        self.read_page_setup(data, &mut seek)?;
        // GuitarScore fix: like the page texts, a length byte follows the size (it was
        // read as part of the name, and written without it, which Guitar Pro 5 misread).
        self.tempo_name = read_int_byte_size_string(data, &mut seek)?;
        // Tempo is written as `int` but semantically fits `i16` (real BPM).
        // Garbage in this slot (e.g. GP2 files loaded via the GP3 reader) is
        // truncated rather than rejected.
        self.tempo = clamp_i16(read_int(data, &mut seek)?);
        self.hide_tempo = if self.version.number > (5, 0, 0) {
            read_bool(data, &mut seek)?
        } else {
            false
        };
        self.key.key = read_signed_byte(data, &mut seek)?;
        read_int(data, &mut seek)?; //octave
        self.read_midi_channels(data, &mut seek)?;
        let directions = self.read_directions(data, &mut seek)?;
        self.master_effect.reverb = read_int(data, &mut seek)?.to_f32_gp("reverb")?;
        // Guard against negative counts in malformed files. Cap at a very
        // generous ceiling (100k) so we don't try to allocate absurd amounts
        // for a garbage-in-garbage-out header.
        let measure_count = clamp_count(read_int(data, &mut seek)?, MAX_COUNT);
        let track_count = clamp_count(read_int(data, &mut seek)?, MAX_COUNT);
        self.read_measure_headers_v5(data, &mut seek, measure_count, &directions)?;
        self.read_tracks_v5(data, &mut seek, track_count)?;
        self.read_measures(data, &mut seek)?;
        self.import_mix_sounds();
        Ok(())
    }
    /// Read Guitar Pro 7+ file (.gp)
    pub fn read_gp(&mut self, data: &[u8]) -> GpResult<()> {
        use crate::io::gpx::read_gp_with_audio;
        let (gpif, audio) = read_gp_with_audio(data)?;
        if let Some((path, bytes)) = audio {
            self.backing_track_audio = Some(bytes);
            self.backing_track_audio_path = Some(path);
        }
        // The ZIP `VERSION` marker stays "7.0" for both GP7 and GP8; the GPIF
        // declares the true format version (e.g. "8.1.3" for GP8).
        self.version = match gpif.version.as_deref().map(parse_gpif_version) {
            Some(n) => Version {
                data: gpif.version.clone().unwrap_or_default(),
                number: n,
                clipboard: false,
            },
            None => Version {
                data: String::from("7.0"),
                number: (7, 0, 0),
                clipboard: false,
            },
        };
        self.read_gpif(&gpif);
        // GuitarScore addition: which staves each track shows.
        if let Some(flags) = gpx::read_gp_track_flags(data) {
            for (track, flags) in self.tracks.iter_mut().zip(flags) {
                gpx::part_configuration::apply_flags(track, flags);
            }
        }
        // GuitarScore addition: which tracks are shown when all are shown together.
        if let Some(bytes) = gpx::read_gp_layout_configuration(data)
            && let Some((config, per_track)) =
                gpx::layout_configuration::read(&bytes, self.tracks.len())
        {
            for (track, (visible, second)) in self.tracks.iter_mut().zip(per_track) {
                track.visible = visible;
                track.layout_second = second;
            }
            self.layout_configuration = Some(config);
        }
        // GuitarScore addition: the page setup from the style sheet, which is kept for
        // saving.
        if let Some(sheet) = gpx::read_gp_stylesheet(data) {
            gpx::stylesheet::apply_page_setup(&sheet, &mut self.page_setup);
            self.stylesheet = Some(sheet);
        }
        Ok(())
    }
    /// Read Guitar Pro 6 file (.gpx)
    pub fn read_gpx(&mut self, data: &[u8]) -> GpResult<()> {
        use crate::io::gpx::read_gpx;
        let gpif = read_gpx(data)?;
        self.version.number = (6, 0, 0);
        self.read_gpif(&gpif);
        Ok(())
    }
    /// Write this song as a Guitar Pro 6 (.gpx) binary.
    ///
    /// GuitarScore: attached grace notes are written as GPIF grace beats.
    pub fn write_gpx(&self) -> GpResult<Vec<u8>> {
        match self.with_grace_beats() {
            Some(song) => gpx::write_gpx_bytes(&song),
            None => gpx::write_gpx_bytes(self),
        }
    }
    /// Write this song as GPIF XML: the `Content/score.gpif` text of a Guitar Pro 7+ file,
    /// without its zip container or the extra files beside it. Used by share links.
    pub fn write_gpif(&self) -> GpResult<String> {
        match self.with_grace_beats() {
            Some(song) => gpif_export::SongGpifExportOps::write_gpif_xml(&song),
            None => gpif_export::SongGpifExportOps::write_gpif_xml(self),
        }
    }

    /// Read GPIF XML on its own (the `Content/score.gpif` text of a Guitar Pro 7+ file).
    /// The version in the document decides what the song reports.
    pub fn read_gpif_xml(&mut self, xml: &str) -> GpResult<()> {
        let gpif: gpif::Gpif = quick_xml::de::from_str(xml).map_err(|error| error.to_string())?;
        self.version = match gpif.version.as_deref().map(parse_gpif_version) {
            Some(number) => Version {
                data: gpif.version.clone().unwrap_or_default(),
                number,
                clipboard: false,
            },
            None => Version {
                data: String::from("7.0"),
                number: (7, 0, 0),
                clipboard: false,
            },
        };
        self.read_gpif(&gpif);
        Ok(())
    }

    /// Write this song as a Guitar Pro 7+ (.gp) binary.
    ///
    /// GuitarScore: attached grace notes are written as GPIF grace beats.
    pub fn write_gp(&self) -> GpResult<Vec<u8>> {
        match self.with_grace_beats() {
            Some(song) => gpx::write_gp_bytes(&song),
            None => gpx::write_gp_bytes(self),
        }
    }
    /// Read information (name, artist, ...)
    pub(crate) fn read_info(&mut self, data: &[u8], seek: &mut usize) -> GpResult<()> {
        self.name = read_int_byte_size_string(data, seek)?; //.replace("\r", " ").replace("\n", " ").trim().to_owned();
        self.subtitle = read_int_byte_size_string(data, seek)?;
        self.artist = read_int_byte_size_string(data, seek)?;
        self.album = read_int_byte_size_string(data, seek)?;
        self.words = read_int_byte_size_string(data, seek)?; //music
        self.author = if self.version.number.0 < 5 {
            self.words.clone()
        } else {
            read_int_byte_size_string(data, seek)?
        };
        self.copyright = read_int_byte_size_string(data, seek)?;
        self.writer = read_int_byte_size_string(data, seek)?; //tabbed by
        self.instructions = read_int_byte_size_string(data, seek)?; //instructions
        //notices
        // Guard against negative / absurd counts in malformed files. Cap to a
        // sensible upper bound so a corrupt count doesn't allocate wildly or
        // panic.
        let nc = clamp_count(read_int(data, seek)?, 10_000);
        for _ in 0..nc {
            self.notice.push(read_int_byte_size_string(data, seek)?);
        }
        Ok(())
    }

    /// Write data to a Vec<u8>, you are free to use the encoded data to write it in a file or in a database or do something else.
    ///
    /// GuitarScore fix: GP3-5 files need a table of 64 MIDI channels, which songs read from
    /// GP6/GP7 do not have (writing used to panic, or would have produced an unreadable
    /// file). Such songs are written from a copy with a generated table.
    ///
    /// GuitarScore: GP3-5 have no grace beats; they are folded into their main notes (or
    /// left out) on a copy, see [`Song::with_attached_graces`].
    pub fn write(&self, version: (u8, u8, u8), clipboard: Option<bool>) -> GpResult<Vec<u8>> {
        if let Some(song) = self.with_attached_graces() {
            return song.write(version, clipboard);
        }
        let mut song = self.clone();
        // GuitarScore addition: a sound switch is a mix-table instrument change on the
        // nearest beat in GP3-5 (the only place those formats keep one).
        song.apply_sound_switches_to_mix();
        if self.channels.len() >= MIDI_CHANNEL_COUNT {
            song.fit_channel_table();
            // The file holds exactly 64: more would shift everything after the table. With
            // no entry free, tracks share the last one.
            let last = MIDI_CHANNEL_COUNT.saturating_sub(1);
            for track in &mut song.tracks {
                track.channel_index = track.channel_index.min(last);
                track.port = u8::try_from(track.channel_index / 16).unwrap_or(0);
            }
            song.channels.truncate(MIDI_CHANNEL_COUNT);
            return song.write_with_channel_table(version, clipboard);
        }
        song.generate_channel_table();
        song.write_with_channel_table(version, clipboard)
    }

    /// Puts the track's sound switches into the beats' mix tables, as GP3-5 write an
    /// instrument change: on the beat nearest the switch's place in its bar.
    #[allow(clippy::cast_possible_truncation)]
    fn apply_sound_switches_to_mix(&mut self) {
        use crate::model::MixTableItem;
        for track in &mut self.tracks {
            let programs: Vec<Option<u16>> = track
                .sound_entries
                .iter()
                .map(|entry| {
                    entry
                        .program
                        .and_then(|program| u16::try_from(program.clamp(0, 127)).ok())
                        .or_else(|| {
                            track
                                .midi_program_gpif
                                .and_then(|program| u16::try_from(program.clamp(0, 127)).ok())
                        })
                })
                .collect();
            // Every instrument change a file had was read as a switch: drop them first, so
            // a switch deleted in the app is not written back from the beat it came from.
            if !programs.is_empty() {
                for measure in &mut track.measures {
                    for beat in measure.voices.iter_mut().flat_map(|voice| &mut voice.beats) {
                        if let Some(change) = &mut beat.effect.mix_table_change {
                            change.instrument = None;
                            if *change == MixTableChange::default() {
                                beat.effect.mix_table_change = None;
                            }
                        }
                    }
                }
            }
            for measure in &mut track.measures {
                let start = measure.start;
                let length = measure_ticks(measure);
                if length <= 0 {
                    continue;
                }
                for switch in &measure.sound_switches {
                    let Some(program) = programs.get(switch.sound).copied().flatten() else {
                        continue;
                    };
                    let target = start.saturating_add(
                        (f64::from(switch.position.clamp(0.0, 1.0)) * length as f64)
                            .round()
                            .clamp(0.0, length as f64) as i64,
                    );
                    let mut nearest: Option<(u64, &mut Beat)> = None;
                    for voice in &mut measure.voices {
                        for beat in &mut voice.beats {
                            let Some(beat_start) = beat.start else {
                                continue;
                            };
                            let distance = beat_start.abs_diff(target);
                            if nearest.as_ref().is_none_or(|(best, _)| distance < *best) {
                                nearest = Some((distance, beat));
                            }
                        }
                    }
                    if let Some((_, beat)) = nearest {
                        let change = beat
                            .effect
                            .mix_table_change
                            .get_or_insert_with(Default::default);
                        change.instrument = Some(MixTableItem {
                            value: program,
                            duration: 0,
                            all_tracks: false,
                        });
                    }
                }
            }
        }
    }

    /// GuitarScore addition: replaces the channel table with 64 channels (4 ports of 16)
    /// and assigns one channel per track, skipping channel 10 (index 9), which drum tracks
    /// get. Instruments come from the GP6/GP7 MIDI program where known.
    pub(crate) fn generate_channel_table(&mut self) {
        let mixed = std::mem::take(&mut self.channels);
        self.channels = (0..MIDI_CHANNEL_COUNT)
            .map(|i| {
                let channel =
                    u8::try_from(i.checked_rem(16).unwrap_or_default()).unwrap_or_default();
                MidiChannel {
                    channel,
                    effect_channel: channel,
                    ..MidiChannel::default()
                }
            })
            .collect();
        let mut next = 0usize;
        let mut drums = false;
        for track in &mut self.tracks {
            let own = mixed.get(track.channel_index).copied();
            let percussion = usize::from(DEFAULT_PERCUSSION_CHANNEL);
            let index = if track.percussion_track {
                percussion
            } else {
                if next.checked_rem(16) == Some(percussion) {
                    next = next.saturating_add(1);
                }
                let index = next.min(MIDI_CHANNEL_COUNT.saturating_sub(1));
                next = next.saturating_add(1);
                index
            };
            track.channel_index = index;
            // Channels count within a port: the 16th track on goes to the next port.
            track.port = u8::try_from(index / 16).unwrap_or(0);
            if let Some(channel) = self.channels.get_mut(index) {
                // The track's mixer goes with it (drum tracks share a channel: the first's).
                let first = !(track.percussion_track && std::mem::replace(&mut drums, true));
                if let Some(own) = own.filter(|_| first) {
                    channel.volume = own.volume;
                    channel.balance = own.balance;
                    channel.chorus = own.chorus;
                    channel.reverb = own.reverb;
                }
                if track.percussion_track {
                    channel.instrument = 0;
                } else if let Some(program) = track.midi_program_gpif {
                    channel.instrument = program;
                }
            }
        }
    }

    /// GuitarScore fix: moves the tracks past the four ports Guitar Pro has (one added to a
    /// song that came with a full table) onto entries no other track uses,
    /// with their sound. (A `.gp` save lost their volume and pan, a GP5 one their whole
    /// entry.) A track finding none stays where it is.
    pub(crate) fn fit_channel_table(&mut self) {
        let drums = usize::from(DEFAULT_PERCUSSION_CHANNEL);
        let mut used: Vec<usize> = self.tracks.iter().map(|t| t.channel_index).collect();
        for track in &mut self.tracks {
            if track.channel_index < MIDI_CHANNEL_COUNT {
                continue;
            }
            let free = (0..MIDI_CHANNEL_COUNT.min(self.channels.len())).find(|index| {
                !used.contains(index) && (index % 16 == drums) == track.percussion_track
            });
            let (Some(free), Some(own)) = (free, self.channels.get(track.channel_index).copied())
            else {
                continue;
            };
            let Some(entry) = self.channels.get_mut(free) else {
                continue;
            };
            let channel = u8::try_from(free % 16).unwrap_or(0);
            *entry = MidiChannel {
                channel,
                effect_channel: channel,
                ..own
            };
            used.push(free);
            track.channel_index = free;
            track.port = u8::try_from(free / 16).unwrap_or(0);
        }
    }

    fn write_with_channel_table(
        &self,
        version: (u8, u8, u8),
        clipboard: Option<bool>,
    ) -> GpResult<Vec<u8>> {
        let mut data: Vec<u8> = Vec::with_capacity(8388608); //capacity of 8MB, should be sufficient
        write_version(&mut data, version);
        if clipboard.is_some_and(|c| c) && version.0 >= 4 {
            self.write_clipboard(&mut data, &version)?;
        }
        self.write_info(&mut data, version)?;
        if version.0 < 5 {
            // GuitarScore: GP3/4 know only the eighth-note triplet feel.
            write_bool(&mut data, self.triplet_feel == TripletFeel::Eighth);
        }
        if version.0 >= 4 {
            self.write_lyrics(&mut data)?;
        }
        if version > (5, 0, 0) {
            self.write_rse_master_effect(&mut data);
        }
        if version.0 >= 5 {
            self.write_page_setup(&mut data)?;
            write_int_byte_size_string(&mut data, &self.tempo_name);
        }
        write_i32(&mut data, self.tempo.to_i32_gp("tempo")?);
        if version > (5, 0, 0) {
            write_bool(&mut data, self.hide_tempo);
        }
        write_i32(&mut data, self.key.key.to_i32_gp("key signature")?);

        if version.0 >= 4 {
            write_signed_byte(&mut data, 0);
        } //octave
        self.write_midi_channels(&mut data);

        if version.0 == 5 {
            self.write_directions(&mut data)?;
            self.write_master_reverb(&mut data);
        }

        let measures = self.tracks.first().map_or(0, |track| track.measures.len());
        write_i32(&mut data, measures.to_i32_gp("measures count")?);
        write_i32(&mut data, self.tracks.len().to_i32_gp("tracks count")?);
        self.write_measure_headers(&mut data, &version)?;
        self.write_tracks(&mut data, &version)?;
        self.write_measures(&mut data, &version)?;
        write_i32(&mut data, 0);
        Ok(data)
    }
    pub(crate) fn write_info(&self, data: &mut Vec<u8>, version: (u8, u8, u8)) -> GpResult<()> {
        write_int_byte_size_string(data, &self.name);
        write_int_byte_size_string(data, &self.subtitle);
        write_int_byte_size_string(data, &self.artist);
        write_int_byte_size_string(data, &self.album);
        if version.0 < 5 {
            write_int_byte_size_string(data, &self.pack_author());
        } else {
            write_int_byte_size_string(data, &self.words);
            write_int_byte_size_string(data, &self.author);
        }
        write_int_byte_size_string(data, &self.copyright);
        write_int_byte_size_string(data, &self.writer);
        write_int_byte_size_string(data, &self.instructions);
        write_i32(data, self.notice.len().to_i32_gp("notice count")?);
        for notice in &self.notice {
            write_int_byte_size_string(data, notice);
        }
        Ok(())
    }
    pub(crate) fn pack_author(&self) -> String {
        if !self.words.is_empty() && !self.author.is_empty() {
            if self.words != self.author {
                let mut s = self.words.clone();
                s.push_str(", ");
                s.push_str(&self.author);
                s
            } else {
                self.words.clone()
            }
        } else {
            let mut s = self.words.clone();
            s.push_str(&self.author);
            s
        }
    }

    /// GuitarScore addition: GP3-5 change a track's instrument in a beat's mix table. Each
    /// such change becomes a sound named after its program and a switch on its bar, so the
    /// song keeps the change as one of the track's sounds.
    fn import_mix_sounds(&mut self) {
        use crate::model::{SoundEntry, SoundSwitch};
        let programs: Vec<Option<u16>> = self
            .tracks
            .iter()
            .map(|track| {
                self.channels
                    .get(track.channel_index)
                    .map(|channel| u16::try_from(channel.instrument.clamp(0, 127)).unwrap_or(25))
            })
            .collect();
        let mut changes: Vec<Vec<(usize, f32, u16)>> = vec![Vec::new(); self.tracks.len()];
        for (index, track) in self.tracks.iter().enumerate() {
            for (measure_index, measure) in track.measures.iter().enumerate() {
                let start = measure.start;
                let length = measure_ticks(measure);
                for voice in &measure.voices {
                    for beat in &voice.beats {
                        let Some(item) = beat
                            .effect
                            .mix_table_change
                            .as_ref()
                            .and_then(|change| change.instrument.as_ref())
                        else {
                            continue;
                        };
                        let Some(beat_start) = beat.start else {
                            continue;
                        };
                        let program = item.value.min(127);
                        let position = if length > 0 {
                            (beat_start.saturating_sub(start) as f32 / length as f32)
                                .clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        if let Some(slot) = changes.get_mut(index) {
                            slot.push((measure_index, position, program));
                        }
                    }
                }
            }
        }
        for (index, list) in changes.into_iter().enumerate() {
            if list.is_empty() {
                continue;
            }
            let Some(track) = self.tracks.get_mut(index) else {
                continue;
            };
            if track.sound_entries.is_empty() {
                let program = track
                    .midi_program_gpif
                    .and_then(|program| u16::try_from(program).ok())
                    .or(programs.get(index).copied().flatten())
                    .unwrap_or(25);
                track.sound_entries.push(SoundEntry {
                    name: gpif_export::program_name(i32::from(program)).to_owned(),
                    path: String::new(),
                    role: None,
                    program: Some(i32::from(program)),
                });
            }
            for (measure_index, position, program) in list {
                let program = i32::from(program);
                let sound = track
                    .sound_entries
                    .iter()
                    .position(|entry| entry.program == Some(program))
                    .unwrap_or_else(|| {
                        track.sound_entries.push(SoundEntry {
                            name: gpif_export::program_name(program).to_owned(),
                            path: String::new(),
                            role: None,
                            program: Some(program),
                        });
                        track.sound_entries.len().saturating_sub(1)
                    });
                if let Some(measure) = track.measures.get_mut(measure_index)
                    && !measure.sound_switches.iter().any(|switch| {
                        switch.sound == sound && (switch.position - position).abs() < 1e-4
                    })
                {
                    measure.sound_switches.push(SoundSwitch {
                        position,
                        sound,
                        value: None,
                    });
                    measure
                        .sound_switches
                        .sort_by(|a, b| a.position.total_cmp(&b.position));
                }
            }
        }
    }
}

/// The length of `measure` in ticks, from its time signature (GP3-5 headers do not carry
/// a usable start, so the bars' lengths cannot be read from them).
fn measure_ticks(measure: &Measure) -> i64 {
    let numerator = i64::from(measure.time_signature.numerator.max(1));
    let denominator = i64::from(measure.time_signature.denominator.value.max(1));
    numerator
        .saturating_mul(4_i64.saturating_mul(DURATION_QUARTER_TIME))
        .checked_div(denominator)
        .unwrap_or(0)
        .max(0)
}
