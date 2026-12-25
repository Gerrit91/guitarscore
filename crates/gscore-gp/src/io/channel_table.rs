//! GuitarScore addition: the song's table of MIDI channels, made to fit a file.
//!
//! In a file a track names a port and a channel in it, and its mixer belongs to that pair:
//! two tracks on one pair share one volume. In memory a track names an entry of
//! [`Song::channels`], which edits and merges may number as they like. Before a song is
//! written, its table is put in the files' order.

use crate::io::*;

/// Guitar Pro's MIDI ports.
pub(crate) const MIDI_PORTS: usize = 4;
/// The entries of a GP3-5 file's channel table.
pub(crate) const CHANNEL_TABLE: usize = MIDI_PORTS * CHANNELS_PER_PORT;

/// A table of `size` untouched channels.
fn empty_table(size: usize) -> Vec<MidiChannel> {
    (0..size)
        .map(|entry| MidiChannel::default().at_entry(entry))
        .collect()
}

impl Song {
    /// Gives every track the entry its port and channel name, `ports` ports at most. Tracks
    /// sharing an entry still do. A track whose place another has (two people added one
    /// each, merged) or that lies past the ports (one added to a full table) moves to a free
    /// entry with its sound; with none free it shares the last one.
    pub(crate) fn fit_channels(&mut self, ports: usize) {
        let size = ports.saturating_mul(CHANNELS_PER_PORT);
        let before = std::mem::take(&mut self.channels);
        let mut table = empty_table(size);
        // Entries no track uses are the file's own.
        for (entry, channel) in table.iter_mut().zip(&before) {
            *entry = *channel;
        }
        // For each entry given out: which one of `before` it was.
        let mut given: Vec<Option<usize>> = vec![None; size];
        for track in &mut self.tracks {
            let Some(own) = before.get(track.channel_index) else {
                // A broken file's channel: writing refuses it.
                continue;
            };
            let source = Some(track.channel_index);
            let named = usize::from(track.port)
                .saturating_mul(CHANNELS_PER_PORT)
                .saturating_add(usize::from(own.channel) % CHANNELS_PER_PORT);
            // A track that is no drum kit any more must leave the drum channel: it would
            // be read back as one.
            let fits = |entry: usize| track.percussion_track || !is_drum_entry(entry);
            let is_free = |entry: usize| fits(entry) && given.get(entry) == Some(&None);
            let place = given
                .iter()
                .position(|taken| *taken == source)
                .filter(|&entry| fits(entry))
                .or_else(|| is_free(named).then_some(named))
                .or_else(|| {
                    (0..size).find(|&entry| {
                        is_free(entry) && is_drum_entry(entry) == track.percussion_track
                    })
                })
                // A fifth drum kit: any other channel plays it too.
                .or_else(|| (0..size).find(|&entry| is_free(entry) && track.percussion_track))
                .unwrap_or(size.saturating_sub(1));
            if let (Some(taken @ None), Some(entry)) = (given.get_mut(place), table.get_mut(place))
            {
                *taken = source;
                *entry = if place == named {
                    *own
                } else {
                    own.at_entry(place)
                };
            }
            track.place_on_channel(place);
        }
        self.channels = table;
    }

    /// GuitarScore addition: replaces the channel table with a full one
    /// and assigns one channel per track, skipping channel 10 (index 9), which drum tracks
    /// get. Instruments come from the GP6/GP7 MIDI program where known.
    pub(crate) fn generate_channel_table(&mut self) {
        let mixed = std::mem::take(&mut self.channels);
        self.channels = empty_table(CHANNEL_TABLE);
        let mut next = 0usize;
        let mut drums = false;
        for track in &mut self.tracks {
            let own = mixed.get(track.channel_index).copied();
            let index = if track.percussion_track {
                usize::from(DEFAULT_PERCUSSION_CHANNEL)
            } else {
                if is_drum_entry(next) {
                    next = next.saturating_add(1);
                }
                let index = next.min(CHANNEL_TABLE.saturating_sub(1));
                next = next.saturating_add(1);
                index
            };
            track.place_on_channel(index);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tracks of (port, channel, volume), each with an entry of its own.
    fn song(places: &[(u8, u8, i8)]) -> Song {
        let mut song = Song::default();
        song.channels.clear();
        song.tracks.clear();
        for (index, &(port, channel, volume)) in places.iter().enumerate() {
            song.channels.push(MidiChannel {
                channel,
                volume,
                ..MidiChannel::default()
            });
            song.tracks.push(Track {
                channel_index: index,
                port,
                ..Track::default()
            });
        }
        song
    }

    fn places(song: &Song) -> Vec<(usize, u8, i8)> {
        song.tracks
            .iter()
            .map(|track| {
                let entry = track.channel_index;
                (entry, track.port, song.channels[entry].volume)
            })
            .collect()
    }

    #[test]
    fn each_track_gets_the_entry_it_names_or_a_free_one() {
        let mut song = song(&[(0, 0, 10), (1, 3, 20), (0, 0, 30), (7, 2, 40)]);
        song.fit_channels(MIDI_PORTS);
        // The third's place is taken, the fourth's port does not exist.
        assert_eq!(
            places(&song),
            [(0, 0, 10), (19, 1, 20), (1, 0, 30), (2, 0, 40)]
        );
        assert_eq!(song.channels.len(), CHANNEL_TABLE);
        let once = song.clone();
        song.fit_channels(MIDI_PORTS);
        assert_eq!(places(&song), places(&once), "a fitting table stays");
    }

    #[test]
    fn tracks_sharing_an_entry_still_share_it() {
        let mut song = song(&[(0, 4, 10), (0, 4, 10)]);
        song.tracks[1].channel_index = 0;
        song.fit_channels(MIDI_PORTS);
        assert_eq!(places(&song), [(4, 0, 10), (4, 0, 10)]);
    }

    #[test]
    fn more_tracks_than_channels_share_the_last_one() {
        let mut song = song(&vec![(0, 0, 50); 70]);
        song.fit_channels(MIDI_PORTS);
        // 60 entries are not for drums.
        assert_eq!(places(&song)[59], (63, 3, 50));
        assert_eq!(places(&song)[58], (62, 3, 50));
        assert_eq!(places(&song)[69], (63, 3, 50));
        song.tracks
            .iter()
            .for_each(|track| assert!(!is_drum_entry(track.channel_index)));
    }
}
