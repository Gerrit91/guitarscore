//! GuitarScore addition: how the user set beams and stems. GP5 has flags on each beat (its
//! join to the beat before) and four beam groups in a time signature; Guitar Pro 7 has
//! layout properties on the beat (its join to the next) and on the master bar, and a mark
//! for a stem direction the user chose. The model has Guitar Pro 7's; a GP5 song's flags
//! are moved there when it is read, and back when one is written.

use crate::model::{
    BEAM_GROUPS, BeamJoin, Beat, BeatDisplay, MeasureHeader, Song, TimeSignature, VoiceDirection,
    beam_groups, set_beam_groups,
};

/// The groups of eighths GP5 gives a time signature on its own, as far as four can say it.
fn usual_groups(signature: &TimeSignature) -> [u8; BEAM_GROUPS] {
    let numerator = signature.numerator.unsigned_abs();
    let compound = signature.denominator.value == 8 && numerator > 3 && numerator.is_multiple_of(3);
    let mut groups = [2; BEAM_GROUPS];
    if compound {
        let beats = usize::from(numerator / 3);
        for (index, group) in groups.iter_mut().enumerate() {
            *group = if index < beats { 3 } else { 0 };
        }
    }
    groups
}

/// GP5's own flags, taken off `beat`: how it joins the beat before.
fn take_join(beat: &mut Beat) -> Option<BeamJoin> {
    let BeatDisplay {
        break_beam,
        force_beam,
        break_secondary,
        ..
    } = beat.display;
    beat.display.break_beam = false;
    beat.display.force_beam = false;
    beat.display.break_secondary = 0;
    if break_beam {
        Some(BeamJoin::Split)
    } else if break_secondary != 0 {
        Some(BeamJoin::SplitSecondary)
    } else {
        force_beam.then_some(BeamJoin::Join)
    }
}

fn read_header(header: &mut MeasureHeader) {
    let usual = usual_groups(&header.time_signature);
    let beams = &mut header.time_signature.beams;
    let own = std::mem::replace(beams, vec![2; BEAM_GROUPS]);
    // Four pairs are also what a song without groups of its own has.
    if own != usual && own != [2; BEAM_GROUPS] && beam_groups(&header.x_properties).is_empty() {
        set_beam_groups(&mut header.x_properties, &own);
    }
}

impl Song {
    /// Moves GP5's beam flags to where the model has them.
    pub(crate) fn import_beams(&mut self) {
        self.measure_headers.iter_mut().for_each(read_header);
        for track in &mut self.tracks {
            for measure in &mut track.measures {
                // A bar has its own copy of its header's time signature.
                measure.time_signature.beams = vec![2; BEAM_GROUPS];
                for voice in &mut measure.voices {
                    let mut before: Option<&mut Beat> = None;
                    for beat in &mut voice.beats {
                        let join = take_join(beat);
                        if let (Some(before), Some(join)) = (before, join) {
                            before.set_beam_join(join);
                        }
                        let direction = match beat.display.beam_direction {
                            VoiceDirection::Up => Some("Upward"),
                            VoiceDirection::Down => Some("Downward"),
                            VoiceDirection::None => None,
                        };
                        beat.display.beam_direction = VoiceDirection::None;
                        if let Some(direction) = direction {
                            beat.kept.stem_orientation = Some(direction.to_owned());
                            beat.kept.stem_orientation_user_defined = true;
                        }
                        before = Some(beat);
                    }
                }
            }
        }
    }

    /// Sets GP5's beam flags from what the model has.
    pub(crate) fn export_beams(&mut self) {
        for header in &mut self.measure_headers {
            let own: Vec<u8> = beam_groups(&header.x_properties);
            let mut groups = usual_groups(&header.time_signature);
            if !own.is_empty() {
                for (index, group) in groups.iter_mut().enumerate() {
                    *group = own.get(index).copied().unwrap_or(0);
                }
            }
            header.time_signature.beams = groups.to_vec();
        }
        let measures = self.tracks.iter_mut().flat_map(|track| &mut track.measures);
        for voice in measures.flat_map(|measure| &mut measure.voices) {
            let mut before = BeamJoin::Auto;
            for beat in &mut voice.beats {
                let display = &mut beat.display;
                display.break_beam = before == BeamJoin::Split;
                display.force_beam = before == BeamJoin::Join;
                display.break_secondary = u8::from(before == BeamJoin::SplitSecondary);
                display.beam_direction = match beat.kept.user_stem_up() {
                    Some(true) => VoiceDirection::Up,
                    Some(false) => VoiceDirection::Down,
                    None => VoiceDirection::None,
                };
                before = beat.beam_join();
            }
        }
    }
}

#[cfg(test)]
#[path = "beams_tests.rs"]
mod tests;
