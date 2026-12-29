//! GuitarScore addition: what a GP3-5 song has that a `.gp` file has no place for.

use crate::model::{
    LineBreak, MixTableChange, RseEqualizer, RseInstrument, Song, Track, TupletBracket,
};

fn is_set(equalizer: &RseEqualizer) -> bool {
    let mut values = equalizer.knobs.iter().chain([&equalizer.gain]);
    values.any(|value| value.abs() > 0.05)
}

/// Whether the user chose an effect of Guitar Pro 5's sound engine. Every track names one,
/// its instrument's own by default, so it shows only where two tracks with one instrument
/// have different effects, or where the effect changes and the instrument does not.
fn has_chosen_effect(song: &Song) -> bool {
    let sounds = || song.tracks.iter().filter(|track| track.use_rse);
    let sounds = || sounds().map(|track| &track.rse.instrument);
    let differs = |a: &RseInstrument, b: &RseInstrument| {
        a.instrument == b.instrument && a.effect != b.effect && !b.effect.is_empty()
    };
    let beats = song.tracks.iter().flat_map(|track| &track.measures);
    let beats = beats.flat_map(|measure| &measure.voices);
    let mut changes = beats
        .flat_map(|voice| &voice.beats)
        .filter_map(|beat| beat.effect.mix_table_change.as_ref());
    sounds().any(|a| sounds().any(|b| differs(a, b)))
        || changes.any(|change| change.instrument.is_none() && !change.rse.effect.is_empty())
}

fn changes_effects(change: &MixTableChange) -> bool {
    let items = [
        &change.chorus,
        &change.reverb,
        &change.phaser,
        &change.tremolo,
    ];
    items.into_iter().any(Option::is_some) || change.wah.as_ref().is_some_and(|wah| wah.value > 0)
}

impl Song {
    /// What saving this song as a `.gp` file leaves out for want of a place, in a few words
    /// each. Only what differs from Guitar Pro's defaults; empty for most songs.
    pub fn lost_in_gp7(&self) -> Vec<&'static str> {
        let tracks = || self.tracks.iter();
        let measures = || tracks().flat_map(|track| &track.measures);
        let beats = || {
            let voices = measures().flat_map(|measure| &measure.voices);
            voices.flat_map(|voice| &voice.beats)
        };
        let changes = || beats().filter_map(|beat| beat.effect.mix_table_change.as_ref());
        let channel = |track: &Track| self.channels.get(track.channel_index);
        let levels = |track: &Track| {
            channel(track).is_some_and(|channel| channel.phaser != 0 || channel.tremolo != 0)
        };
        let found = [
            ("old RSE sounds", has_chosen_effect(self)),
            (
                "equalizers",
                is_set(&self.master_effect.equalizer)
                    || tracks().any(|track| is_set(&track.rse.equalizer)),
            ),
            ("master reverb", self.master_effect.reverb > 0.0),
            ("humanize", tracks().any(|track| track.rse.humanize > 0)),
            ("phaser and tremolo levels", tracks().any(levels)),
            (
                "effect level changes within the song",
                changes().any(changes_effects),
            ),
            (
                "note lengths in percent",
                beats()
                    .flat_map(|beat| &beat.notes)
                    .any(|note| (note.duration_percent - 1.0).abs() > 1e-3),
            ),
            (
                "automatic let ring and brush",
                tracks().any(|track| track.settings.auto_let_ring || track.settings.auto_brush),
            ),
            (
                "12-string and banjo marks",
                tracks().any(|track| track.twelve_stringed_guitar_track || track.banjo_track),
            ),
            (
                "tuplet brackets",
                beats().any(|beat| {
                    beat.display.force_bracket
                        || beat.display.break_secondary_tuplet
                        || beat.display.tuplet_bracket != TupletBracket::None
                }),
            ),
            (
                "bars kept on one line",
                measures().any(|measure| measure.line_break == LineBreak::Protect),
            ),
        ];
        let lost = found.into_iter().filter(|(_, lost)| *lost);
        lost.map(|(what, _)| what).collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::model::{LineBreak, Song};

    fn read(bytes: &[u8]) -> Song {
        let mut song = Song::default();
        song.read_gp5(bytes).expect("reads");
        song
    }

    #[test]
    fn a_plain_gp5_song_loses_nothing() {
        for bytes in [
            &include_bytes!("../../../../testdata/basic/note_lengths.gp5")[..],
            include_bytes!("../../../../testdata/basic/ornaments.gp5"),
            include_bytes!("../../../../testdata/basic/advanced_ornaments.gp5"),
            include_bytes!("../../../../testdata/basic/staff.gp5"),
            include_bytes!("../../../../testdata/basic/steel_guitar_dadgad.gp5"),
        ] {
            assert_eq!(read(bytes).lost_in_gp7(), Vec::<&str>::new());
        }
    }

    #[test]
    #[allow(clippy::indexing_slicing)]
    fn an_old_sound_is_named_where_it_was_chosen() {
        let mut song = read(include_bytes!(
            "../../../../testdata/basic/note_lengths.gp5"
        ));
        song.tracks.push(song.tracks[0].clone());
        assert_eq!(song.lost_in_gp7(), Vec::<&str>::new());
        song.tracks[1].rse.instrument.effect = "Lead".to_owned();
        assert_eq!(song.lost_in_gp7(), ["old RSE sounds"]);
    }

    /// Everything it names is gone after a save as `.gp`, so it is not named again.
    #[test]
    #[allow(clippy::indexing_slicing)]
    fn what_the_user_set_is_named_until_it_is_gone() {
        let mut song = read(include_bytes!(
            "../../../../testdata/basic/note_lengths.gp5"
        ));
        let track = &mut song.tracks[0];
        track.rse.equalizer.knobs = vec![0.0, 0.0, 0.0, 2.0];
        track.rse.humanize = 3;
        track.measures[1].line_break = LineBreak::Protect;
        track.measures[1].voices[0].beats[0].notes[0].duration_percent = 0.5;
        let channel = track.channel_index;
        song.channels[channel].phaser = 40;
        let lost = [
            "equalizers",
            "humanize",
            "phaser and tremolo levels",
            "note lengths in percent",
            "bars kept on one line",
        ];
        assert_eq!(song.lost_in_gp7(), lost);
        let old = read(&song.write((5, 1, 0), None).expect("written"));
        assert_eq!(old.lost_in_gp7(), lost, "from a GP5 file");
        let mut saved = Song::default();
        saved
            .read_gp(&old.write_gp().expect("written"))
            .expect("reads");
        assert_eq!(saved.lost_in_gp7(), Vec::<&str>::new());
    }
}
