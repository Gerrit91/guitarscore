//! What a share link carries, chosen in the Share Link window: which tracks, whether the
//! linked video and its sync points come along, and whether GuitarScore's sound settings
//! do.
//!
//! The song itself is never changed: the window asks for a reduced copy of it. Tracks that
//! are left out are deleted from the copy (the model's own track deletion), their state
//! entries and score views are dropped, and the remaining entries are renumbered so the
//! block still finds its tracks when the link opens.

use gscore_model::{Song, TrackIndex};

use super::media;
use super::song_state::{Buses, SongState, TrackSound};
use gscore_sound_state::highlights::HighlightState;
use gscore_sound_state::midi::MidiState;
use gscore_sound_state::moved::MovedState;

/// What one link carries, as the Share Link window has it set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShareOptions {
    /// One flag per track of the song, in its order: `true` when the track is in the link.
    pub(crate) tracks: Vec<bool>,
    /// One flag per YouTube video the song links, in its order: `true` when the video is in
    /// the link. The sync points come along when any video does.
    pub(crate) videos: Vec<bool>,
    /// Carry GuitarScore's own sound settings (tones, effects, mixer).
    pub(crate) sound: bool,
    /// Carry Guitar Pro's own sound data (RSE sounds, channel strips, playback settings,
    /// articulation tables): see [`gscore_model::Song::without_guitar_pro_sound`].
    pub(crate) gp_sound: bool,
}

impl ShareOptions {
    /// Every track, every video and the sound settings.
    pub(crate) fn all(track_count: usize, video_count: usize) -> Self {
        ShareOptions {
            tracks: vec![true; track_count],
            videos: vec![true; video_count],
            sound: true,
            gp_sound: true,
        }
    }

    /// Whether any track is in the link (a link without one has no song to open).
    pub(crate) fn any_track(&self) -> bool {
        self.tracks.iter().any(|keep| *keep)
    }

    /// Whether any video (and so the sync points) is in the link.
    pub(crate) fn any_video(&self) -> bool {
        self.videos.iter().any(|keep| *keep)
    }

    /// How many tracks are in the link.
    pub(crate) fn track_count(&self) -> usize {
        self.tracks.iter().filter(|keep| **keep).count()
    }
}

/// A track as the window lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShareTrack {
    /// Its name in the song.
    pub(crate) name: String,
    /// Whether it is a drum kit (General MIDI percussion).
    pub(crate) drums: bool,
}

/// The tracks of `song`, in their order, as the Share Link window lists them.
pub(crate) fn tracks_of(song: &Song) -> Vec<ShareTrack> {
    (0..song.track_count())
        .map(|index| {
            let at = TrackIndex::new(index);
            let name = song
                .track(at)
                .map(|track| track.name().to_owned())
                .unwrap_or_else(|| format!("Track {}", index.saturating_add(1)));
            let drums = song.track_sound(at).is_some_and(|sound| sound.percussion);
            ShareTrack { name, drums }
        })
        .collect()
}

/// `song` as a link made with `options` carries it, with `state` renumbered to the tracks
/// it keeps. `Err` when no track would be left.
pub(crate) fn reduce(
    mut song: Song,
    state: Option<SongState>,
    options: &ShareOptions,
) -> Result<(Song, Option<SongState>), String> {
    let count = song.track_count();
    let keep: Vec<bool> = (0..count)
        .map(|index| options.tracks.get(index).copied().unwrap_or(true))
        .collect();
    if !keep.iter().any(|kept| *kept) {
        return Err("a link needs at least one track".to_owned());
    }
    // The old track's new place in the reduced song, or `None` when it is left out.
    let mut moved: Vec<Option<usize>> = vec![None; count];
    let mut next = 0_usize;
    for (index, kept) in keep.iter().enumerate() {
        if *kept {
            if let Some(slot) = moved.get_mut(index) {
                *slot = Some(next);
            }
            next = next.saturating_add(1);
        }
    }
    // From the end, so every index still names the track it did when the loop began.
    for index in (0..count).rev() {
        if keep.get(index).copied().unwrap_or(true) {
            continue;
        }
        let _ = song
            .delete_track(TrackIndex::new(index))
            .map_err(|error| format!("the track could not be left out: {error}"))?;
    }
    if !options.gp_sound {
        song = song.without_guitar_pro_sound();
    }
    if !options.any_video() {
        // The model's own media state is not written to a GPIF; clearing it keeps every
        // reader of this copy from finding a video the link does not carry.
        let _ = song.set_media_state(None);
    }

    let Some(mut state) = state else {
        return Ok((song, None));
    };
    state.moved.clear();
    // Like the moved marks, they go along once, in the block.
    let midi = if options.sound {
        MidiState::for_link(&song)
    } else {
        Vec::new()
    };
    song.clear_midi_points();
    let highlights = HighlightState::for_link(&song);
    remap_state(&mut state, &moved);
    // The song's own copy: leaving tracks out may have moved sync points to other beats.
    if let Some(media) = song.media_state() {
        state.media = Some(media.to_owned());
    }
    if options.sound {
        for entry in &mut state.tracks {
            strip_local_sound(&mut entry.sound);
        }
        strip_local_buses(&mut state.buses);
    } else {
        for entry in &mut state.tracks {
            // The transposition is how the track sounds against the recording, not a
            // tone: it stays.
            entry.sound = TrackSound {
                transpose: entry.sound.transpose,
                ..TrackSound::default()
            };
        }
        state.buses = Buses::default();
    }
    state.media = if options.any_video() {
        let media = state
            .media
            .take()
            .map(|json| media::with_videos(&json, &options.videos).unwrap_or(json));
        media::shareable(media, &song)
    } else {
        None
    };
    // The state may have nothing left (every track unset, no views, no media): then the
    // link needs no block at all.
    let state = SongState::new(state.tracks, state.buses, state.views, state.media);
    // Read from the song that is sent, so every mark is on the right track.
    let moved = MovedState::for_link(&song);
    let state = SongState::with_moved(state, moved);
    let lines = gscore_sound_state::lines::LinesState::of_song(&song);
    let state = SongState::with_lines(state, lines);
    let state = SongState::with_midi(state, midi);
    Ok((song, SongState::with_highlights(state, highlights)))
}

/// Takes out of `sound` what only this computer can use: plugin instruments and Plugin
/// blocks (a library path and the plugin's own settings, often hundreds of KB), impulse
/// response files (a path on this disk; a Cab or Room block then plays its built-in
/// response) and the MIDI output port's name. A track played by a plugin or a MIDI
/// device plays the General MIDI sound instead. Paths would tell the recipient the
/// sender's folders, and neither the browser nor another computer could load them.
fn strip_local_sound(sound: &mut TrackSound) {
    use super::song_state::SoundEngine;
    sound.instrument = None;
    sound.midi_out = None;
    if matches!(
        sound.engine,
        Some(SoundEngine::Plugin | SoundEngine::MidiOut)
    ) {
        sound.engine = Some(SoundEngine::SoundFont);
    }
    if let Some(tone) = &mut sound.tone {
        strip_local_chain(&mut tone.chain);
    }
    for part in &mut sound.drum_parts {
        strip_local_chain(&mut part.chain);
    }
    if let Some(room) = &mut sound.drum_room {
        strip_local_block(room);
    }
    for extra in &mut sound.sounds {
        strip_local_sound_settings(extra);
    }
}

/// [`strip_local_sound`] for one of a track's further sounds.
fn strip_local_sound_settings(sound: &mut super::song_state::SoundSettings) {
    use super::song_state::SoundEngine;
    sound.instrument = None;
    sound.midi_out = None;
    if matches!(
        sound.engine,
        Some(SoundEngine::Plugin | SoundEngine::MidiOut)
    ) {
        sound.engine = Some(SoundEngine::SoundFont);
    }
    if let Some(tone) = &mut sound.tone {
        strip_local_chain(&mut tone.chain);
    }
    for part in &mut sound.drum_parts {
        strip_local_chain(&mut part.chain);
    }
    if let Some(room) = &mut sound.drum_room {
        strip_local_block(room);
    }
}

/// [`strip_local_sound`] for the mixer's buses.
fn strip_local_buses(buses: &mut Buses) {
    if let Some(reverb) = &mut buses.reverb {
        strip_local_block(&mut reverb.block);
    }
    if let Some(compressor) = &mut buses.compressor {
        strip_local_block(&mut compressor.block);
    }
    if let Some(chorus) = &mut buses.chorus {
        strip_local_block(&mut chorus.block);
    }
    if let Some(master) = &mut buses.master {
        strip_local_chain(master);
    }
}

fn strip_local_chain(chain: &mut crate::chain_settings::ChainSetting) {
    for block in &mut chain.blocks {
        strip_local_block(block);
    }
}

fn strip_local_block(block: &mut crate::chain_settings::BlockSetting) {
    block.file = None;
    if block.is_external() {
        // A hardware effect is on this computer's interface: the sound passes elsewhere.
        *block = crate::chain_settings::BlockSetting::default();
    }
    block.external = None;
    if block.plugin.take().is_some() || block.choice == crate::chain_settings::BlockChoice::Plugin {
        *block = crate::chain_settings::BlockSetting::default();
    }
}

/// Drops the state's entries for tracks that are not in the reduced song and points the
/// rest at their new places.
fn remap_state(state: &mut SongState, moved: &[Option<usize>]) {
    state.tracks.retain_mut(|entry| {
        let Some(at) = moved.get(entry.track).copied().flatten() else {
            return false;
        };
        entry.track = at;
        true
    });
    for view in &mut state.views {
        view.tracks.retain_mut(|entry| {
            let Some(at) = moved.get(entry.track).copied().flatten() else {
                return false;
            };
            entry.track = at;
            true
        });
    }
    state.views.retain(|view| !view.tracks.is_empty());
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::app::media::{MediaPoint, MediaState, VideoLink};
    use crate::app::song_state::{TrackIdentity, TrackState, ViewState, ViewTrackState};

    /// A song of `tracks` six-string guitar tracks, `measures` empty bars each.
    fn song(tracks: usize, measures: usize) -> Song {
        let tunings = vec![gscore_model::testing::GUITAR_6; tracks];
        gscore_model::testing::song(&tunings, measures).expect("a song")
    }

    /// Each track's sound (compressor send `track + 1`) and one view with every track.
    fn state_of(song: &Song) -> SongState {
        let tracks = (0..song.track_count())
            .map(|index| TrackState {
                track: index,
                identity: TrackIdentity::of(song, index),
                sound: TrackSound {
                    comp_send: u8::try_from(index).unwrap_or(0).saturating_add(1),
                    ..TrackSound::default()
                },
            })
            .collect();
        let view = ViewState {
            name: "Full score".to_owned(),
            hide_empty: false,
            tracks: (0..song.track_count())
                .map(|index| ViewTrackState {
                    track: index,
                    identity: TrackIdentity::of(song, index),
                    staves: "both".to_owned(),
                })
                .collect(),
        };
        SongState::new(tracks, Buses::default(), vec![view], None).expect("a state")
    }

    fn video_state() -> MediaState {
        MediaState {
            videos: vec![VideoLink {
                video: "aB3_dE5-gH7".to_owned(),
                title: String::new(),
                offset_micros: 0,
            }],
            ..MediaState::default()
        }
    }

    /// They go with the sound, on the track's new place, and only once.
    #[test]
    fn midi_messages_go_along_with_the_sound() {
        let mut song = song(2, 2);
        let (track, bar) = (TrackIndex::new(1), gscore_model::MeasureIndex::new(1));
        let messages = [gscore_model::MidiMessage::new(
            1,
            gscore_model::MidiAction::Control(69, 2),
        )];
        let _ = song
            .set_midi_point(track, bar, 0.5, Some(&messages))
            .unwrap();
        let state = state_of(&song);
        for sound in [true, false] {
            let options = ShareOptions {
                tracks: vec![false, true],
                videos: Vec::new(),
                sound,
                gp_sound: true,
            };
            let (sent, state) = reduce(song.clone(), Some(state.clone()), &options).unwrap();
            assert!(!sent.has_midi_points());
            let midi = state.map(|state| state.midi).unwrap_or_default();
            let places: Vec<_> = midi
                .iter()
                .map(|one| (one.track, one.points.len()))
                .collect();
            assert_eq!(places, if sound { vec![(0, 1)] } else { vec![] });
        }
    }

    #[test]
    fn highlights_go_along_on_the_tracks_new_place() {
        let mut song = song(2, 2);
        let at = gscore_model::BeatPosition {
            track: TrackIndex::new(1),
            staff: gscore_model::StaffIndex::new(0),
            measure: gscore_model::MeasureIndex::new(1),
            voice: gscore_model::VoiceIndex::new(0),
            beat: gscore_model::BeatIndex::new(0),
        };
        let blue = gscore_model::BeatEffect::Highlight(Some(gscore_model::Highlight::Blue));
        let _ = song.set_beat_effect(at, blue).unwrap();
        let options = ShareOptions {
            tracks: vec![false, true],
            videos: Vec::new(),
            sound: false,
            gp_sound: true,
        };
        let (_, state) = reduce(song.clone(), Some(state_of(&song)), &options).unwrap();
        let highlights = state.unwrap().highlights;
        assert_eq!(highlights.len(), 1);
        assert_eq!((highlights[0].track, highlights[0].places[0].bar), (0, 1));
        assert!(
            highlights[0].bars.is_empty(),
            "nobody changes it on the way"
        );
    }

    #[test]
    fn leaving_tracks_out_renumbers_their_sound_and_the_views() {
        let song = song(3, 2);
        let mut state = state_of(&song);
        state.media = Some(video_state().to_json());
        let options = ShareOptions {
            tracks: vec![true, false, true],
            videos: vec![true],
            sound: true,
            gp_sound: true,
        };
        let (reduced, state) = reduce(song, Some(state), &options).expect("reduced");
        let state = state.expect("a state");

        assert_eq!(reduced.track_count(), 2);
        // The kept tracks are the first and the third, in that order, with their own
        // settings (1 and 3, never shifted).
        assert_eq!(
            state
                .tracks
                .iter()
                .map(|entry| entry.track)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
        assert_eq!(
            state
                .tracks
                .iter()
                .map(|entry| entry.sound.comp_send)
                .collect::<Vec<_>>(),
            vec![1, 3]
        );
        let view = state.views.first().expect("the view stays");
        assert_eq!(
            view.tracks
                .iter()
                .map(|entry| entry.track)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
        // A drum-free song keeps its video.
        assert!(state.media.is_some());
    }

    #[test]
    fn the_video_and_the_sound_settings_can_stay_out() {
        let song = song(2, 1);
        let mut state = state_of(&song);
        state.media = Some(video_state().to_json());
        let options = ShareOptions {
            tracks: vec![true, true],
            videos: vec![false],
            sound: false,
            gp_sound: true,
        };
        let (_, state) = reduce(song, Some(state), &options).expect("reduced");
        let state = state.expect("the layout view stays");
        assert!(state.media.is_none());
        // No sound settings: the entries are gone, and the mixer follows the program.
        assert!(state.tracks.is_empty());
        assert!(state.buses.is_default());
        // The view is layout, not sound: it stays.
        assert_eq!(state.views.len(), 1);
    }

    #[test]
    fn a_link_carries_only_the_videos_chosen() {
        let second = VideoLink {
            video: "zY9_xW8-vU6".to_owned(),
            title: String::new(),
            offset_micros: 2_000_000,
        };
        let third = VideoLink {
            video: "qR7_sT6-uV5".to_owned(),
            title: String::new(),
            offset_micros: -1_000_000,
        };
        let media = |active_video| MediaState {
            videos: vec![
                video_state().videos[0].clone(),
                second.clone(),
                third.clone(),
            ],
            active_video,
            ..MediaState::default()
        };
        let shared = |active, videos: Vec<bool>| {
            let song = song(1, 1);
            let mut state = state_of(&song);
            state.media = Some(media(active).to_json());
            let options = ShareOptions {
                tracks: vec![true],
                videos,
                sound: true,
                gp_sound: true,
            };
            let (_, state) = reduce(song, Some(state), &options).expect("reduced");
            state
                .and_then(|state| state.media)
                .and_then(|json| MediaState::from_json(&json))
        };

        // The video played now is kept and stays the one played.
        let read = shared(2, vec![false, true, true]).expect("videos");
        assert_eq!(read.videos, [second.clone(), third.clone()]);
        assert_eq!(read.active_video, 1);
        // Left out: the first one chosen plays.
        let read = shared(0, vec![false, true, true]).expect("videos");
        assert_eq!(read.active_video, 0);
        assert_eq!(read.videos, [second.clone(), third.clone()]);
        // None chosen: no video at all.
        assert!(shared(0, vec![false, false, false]).is_none());
    }

    #[test]
    fn a_link_never_carries_plugins_files_or_midi_ports() {
        use crate::app::song_state::{DrumPartSound, SoundEngine};
        use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting, PluginBlock};
        use crate::playback::MidiOutRoute;

        let song = song(2, 1);
        let mut state = state_of(&song);
        let plugin = || PluginBlock {
            library: "/home/someone/.clap/Secret.clap".into(),
            id: "com.example.secret".to_owned(),
            state: "c2VjcmV0".repeat(64),
            ..PluginBlock::default()
        };
        let mut chain = ChainSetting::default();
        chain.blocks[0] = BlockSetting {
            choice: BlockChoice::Cabinet,
            file: Some("/home/someone/IRs/cab.wav".into()),
            ..BlockSetting::default()
        };
        chain.blocks[1] = BlockSetting {
            choice: BlockChoice::Plugin,
            plugin: Some(Box::new(plugin())),
            ..BlockSetting::default()
        };
        let first = state.tracks.first_mut().expect("a track");
        first.sound.engine = Some(SoundEngine::Plugin);
        first.sound.instrument = Some(Box::new(plugin()));
        first.sound.transpose = -2;
        first.sound.drum_parts = vec![DrumPartSound {
            part: "kick".to_owned(),
            chain: chain.clone(),
            level: 127,
            pan: 64,
            muted: false,
            room: 0,
            soloed: false,
        }];
        let second = state.tracks.get_mut(1).expect("a track");
        second.sound.engine = Some(SoundEngine::MidiOut);
        second.sound.midi_out = Some(MidiOutRoute {
            port: Some("Someone's synth".to_owned()),
            channel: Some(3),
        });
        state.buses.master = Some(chain);

        for sound in [true, false] {
            let options = ShareOptions {
                tracks: vec![true, true],
                videos: Vec::new(),
                sound,
                gp_sound: true,
            };
            let (reduced, state) =
                reduce(song.clone(), Some(state.clone()), &options).expect("reduced");
            let text =
                crate::app::song_state::encode(reduced.notes().map(str::to_owned), state.as_ref())
                    .join("\n");
            for secret in [
                "someone",
                "Someone",
                "Secret",
                "c2VjcmV0",
                ".wav",
                "\"plugin\"",
            ] {
                assert!(!text.contains(secret), "sound {sound}: {secret} in {text}");
            }
            let state = state.expect("a state");
            let first = state.tracks.first().expect("the first track");
            // The pitch the recipient hears stays, sound settings or not.
            assert_eq!(first.sound.transpose, -2);
            if sound {
                // The built-in parts stay: the Cab block plays its built-in response.
                assert_eq!(first.sound.engine, Some(SoundEngine::SoundFont));
                let kick = first.sound.drum_parts.first().expect("the kick");
                assert_eq!(kick.chain.blocks[0].choice, BlockChoice::Cabinet);
                assert_eq!(kick.chain.blocks[1].choice, BlockChoice::Empty);
                let second = state.tracks.get(1).expect("the second track");
                assert_eq!(second.sound.engine, Some(SoundEngine::SoundFont));
            }
        }
    }

    #[test]
    fn a_link_needs_a_track() {
        let song = song(2, 1);
        let options = ShareOptions {
            tracks: vec![false, false],
            videos: Vec::new(),
            sound: true,
            gp_sound: true,
        };
        assert!(reduce(song, None, &options).is_err());
    }

    #[test]
    fn tracks_are_listed_with_their_drum_flag() {
        let mut song = gscore_model::testing::song(
            &[
                gscore_model::testing::GUITAR_6,
                gscore_model::testing::GUITAR_6,
            ],
            1,
        )
        .expect("a song");
        let _ = song
            .set_track_drums(TrackIndex::new(1), true)
            .expect("marked as drums");
        let tracks = tracks_of(&song);
        assert_eq!(tracks.len(), 2);
        assert!(!tracks.first().expect("a track").drums);
        assert!(tracks.get(1).expect("a track").drums);
    }

    #[test]
    fn a_reduced_song_round_trips_through_a_link() {
        let song = song(3, 4);
        let state = state_of(&song);
        let options = ShareOptions {
            tracks: vec![false, true, true],
            videos: Vec::new(),
            sound: true,
            gp_sound: true,
        };
        let (reduced, state) = reduce(song, Some(state), &options).expect("reduced");
        let notes =
            crate::app::song_state::encode(reduced.notes().map(str::to_owned), state.as_ref());
        let shared = reduced.with_notes(notes);
        let payload = gscore_io::share_bytes(&shared).expect("shared");
        let read = gscore_io::import_shared_bytes(&payload).expect("read").song;
        let mut opened = read;
        if let Some(state) = state {
            state.apply_to_song(&mut opened);
        }
        assert_eq!(opened.track_count(), 2);
        // The two kept tracks carry the settings they had before the reduction.
        assert_eq!(
            TrackSound::of_song(&opened, 0).comp_send,
            2,
            "the first kept track was the second"
        );
        assert_eq!(TrackSound::of_song(&opened, 1).comp_send, 3);
    }

    /// `song` with only `track`, sent through a link.
    fn shared_alone(song: &Song, track: usize) -> Song {
        let mut options = ShareOptions::all(song.track_count(), 0);
        for (index, keep) in options.tracks.iter_mut().enumerate() {
            *keep = index == track;
        }
        let (reduced, _) = reduce(song.clone(), None, &options).expect("reduced");
        let payload = gscore_io::share_bytes(&reduced).expect("shared");
        gscore_io::import_shared_bytes(&payload).expect("read").song
    }

    /// What `track` of `song` plays, as text: when each bar, note and change comes.
    fn plays(song: &Song, track: usize) -> Vec<String> {
        let at = TrackIndex::new(track);
        let played = gscore_play::Performance::new(song, Some(&[at])).expect("a performance");
        let own = played.tracks.first().expect("it plays");
        let mut lines = vec![
            format!("{:?}", played.tempo),
            format!("{:?}", played.measures),
            format!("{:?} {:?}", own.sound, own.mix_changes),
        ];
        let switches = own.sound_changes.iter();
        lines.extend(switches.map(|change| format!("{} {:?}", change.tick, change.sound)));
        lines.extend(played.notes.iter().map(|note| {
            let note = gscore_play::PlayedNote { track: 0, ..*note };
            format!("{note:?}")
        }));
        lines
    }

    /// A link with one track, and the song with every other track deleted, play it as the
    /// whole song does: tempo changes on another track's beats are the song's.
    #[test]
    fn a_track_alone_plays_as_in_the_song() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
        let mut tracks = 0_usize;
        for name in [
            "multi_staff.gp",
            "ornaments.gp",
            "advanced_ornaments.gp5",
            "steel_guitar_dadgad.gp",
        ] {
            let plain = gscore_session::open(&folder.join(name))
                .expect("opens")
                .song;
            // Inside bars, on different tracks; the last on a beat few tracks have.
            let last = plain.track_count().saturating_sub(1);
            let changes = [(0, 1, 1, 90, 0), (last, 2, 1, 150, 3), (last, 3, 2, 70, 0)];
            let changing = gscore_model::testing::with_tempo_changes(&plain, &changes);
            for (what, song) in [("as it is", &plain), ("with tempo changes", &changing)] {
                for track in 0..song.track_count() {
                    let alone = shared_alone(song, track);
                    let same = plays(&alone, 0) == plays(song, track);
                    assert!(same, "{name} {what}: track {track}");
                    tracks = tracks.saturating_add(1);
                }
            }
        }
        assert!(tracks > 10, "{tracks}");
    }

    /// When the recording plays each bar and each quarter of `song`, in microseconds.
    fn heard_at(song: &Song) -> Vec<u64> {
        let sequence = gscore_play::Sequence::new(song, None).expect("a sequence");
        let media = MediaState::of_song(song).expect("linked media");
        let sync =
            gscore_play::MediaSync::new(song, &sequence, &media.sync_points()).expect("synced");
        let quarters = sequence.measures.iter().flat_map(|bar| {
            (bar.start..bar.end)
                .step_by(960)
                .map(|tick| sync.media_micros_at(tick))
        });
        quarters.collect()
    }

    /// The whole way of a synced song with a video: Share Link, the link, and Open. Every
    /// track alone, and all together, sound as before and stay in time with the video,
    /// also with points on beats only the first track has.
    #[test]
    fn a_synced_song_arrives_through_a_link_as_it_was_sent() {
        use crate::app::files::{with_link_sync_points, with_song_state};
        use gscore_model::testing;
        use gscore_model::{MixPoint, MixTarget};

        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
        let song = gscore_session::open(&folder.join("multi_staff.gp"))
            .expect("opens")
            .song;
        let last = song.track_count().saturating_sub(1);
        let point = |position, target, value, gradual| MixPoint {
            position,
            target,
            value,
            gradual,
        };
        let song = testing::with_tempo_changes(&song, &[(0, 1, 1, 90, 0)]);
        let song = testing::with_mix_points(
            &song,
            &[
                (0, 1, point(0.5, MixTarget::Volume, 40, false)),
                (last, 2, point(0.0, MixTarget::Pan, 10, true)),
                (last, 3, point(0.0, MixTarget::Pan, 100, false)),
            ],
        );
        let mut song = testing::with_master_points(
            &song,
            &[
                (0, point(0.0, MixTarget::Volume, 100, false)),
                (2, point(0.0, MixTarget::Volume, 20, false)),
            ],
            None,
        );
        // The recording is a little slower than written, with the beat after each bar's
        // first pinned too.
        let sequence = gscore_play::Sequence::new(&song, None).expect("a sequence");
        let mut points = Vec::new();
        for bar in 0..song.measure_count().min(4) {
            for beat in 0..2 {
                let mut point = MediaPoint {
                    measure: bar,
                    beat,
                    occurrence: 0,
                    media_micros: 0,
                    auto: false,
                };
                let at = gscore_play::SyncPoint {
                    measure: gscore_model::MeasureIndex::new(bar),
                    beat: gscore_model::BeatIndex::new(beat),
                    occurrence: 0,
                    media_micros: 0,
                };
                if let Ok(tick) = gscore_play::resolve_point(&song, &sequence, &at) {
                    let written = i64::try_from(sequence.tempo.micros_at(tick)).expect("fits");
                    point.media_micros = 700_000 + written * 103 / 100;
                    points.push(point);
                }
            }
        }
        assert!(points.iter().any(|point| point.beat > 0), "{points:?}");
        let media = MediaState {
            videos: vec![VideoLink {
                video: "aB3_dE5-gH7".to_owned(),
                title: String::new(),
                offset_micros: 1_500_000,
            }],
            points,
            ..MediaState::default()
        };
        let _ = song.set_media_state(Some(media.to_json())).expect("set");
        let state = SongState {
            media: song.media_state().map(str::to_owned),
            ..state_of(&song)
        };

        let heard = heard_at(&song);
        let count = song.track_count();
        let every = (0..count).map(|track| (vec![track], ShareOptions::all(count, 1)));
        for (kept, mut options) in
            every.chain([((0..count).collect(), ShareOptions::all(count, 1))])
        {
            for (index, keep) in options.tracks.iter_mut().enumerate() {
                *keep = kept.contains(&index);
            }
            let (reduced, state) =
                reduce(song.clone(), Some(state.clone()), &options).expect("reduced");
            let notes = crate::app::song_state::encode_for_link(
                reduced.notes().map(str::to_owned),
                state.as_ref(),
            );
            let payload = gscore_io::share_bytes(&reduced.with_notes(notes)).expect("shared");
            let read = gscore_io::import_shared_bytes(&payload).expect("read").song;
            let opened = with_song_state(with_link_sync_points(read));
            for (now, before) in kept.iter().enumerate() {
                assert!(
                    plays(&opened, now) == plays(&song, *before),
                    "track {before} of {kept:?}"
                );
            }
            for target in [MixTarget::Volume, MixTarget::Pan] {
                assert_eq!(
                    opened.master_points(target),
                    song.master_points(target),
                    "{kept:?}"
                );
            }
            let videos = MediaState::of_song(&opened).expect("media").videos;
            assert_eq!(videos, media.videos, "{kept:?}");
            let now = heard_at(&opened);
            assert_eq!(now.len(), heard.len(), "{kept:?}");
            let off = now.iter().zip(&heard).map(|(a, b)| a.abs_diff(*b)).max();
            // Less than anyone hears: a point moved to another beat goes there at the
            // written tempo.
            assert!(off < Some(30_000), "{kept:?}: {off:?} microseconds off");
        }
    }
}
