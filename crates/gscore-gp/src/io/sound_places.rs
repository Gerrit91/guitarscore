//! GuitarScore addition: where in its bar a track changes its sound. Guitar Pro 7 writes a
//! `Sound` automation's position in quarter notes from the start of the bar (`3.5`: halfway
//! through beat 4), unlike its tempo and mixer automations, whose positions are a fraction
//! of the bar. The model keeps a fraction for all of them. (Seen in files Guitar Pro 7 saved,
//! all in 4/4: that other time signatures count quarter notes too is an assumption.)

use crate::io::gpif::Gpif;
use crate::io::gpif_import::tempo::bar_length;
use crate::model::MeasureHeader;

/// The length of a quarter note in the units of [`bar_length`].
const QUARTER: f64 = 960.0;

/// The quarter notes in the bar of `header` (4 when it has no length).
fn quarters_in(header: Option<&MeasureHeader>) -> f64 {
    let length = header.map_or(0, bar_length);
    if length == 0 {
        4.0
    } else {
        f64::from(length) / QUARTER
    }
}

/// The place `quarters` into the bar of `header`, as a fraction of the bar.
#[allow(clippy::cast_possible_truncation)] // 0 to 1
pub(crate) fn fraction(quarters: f32, header: Option<&MeasureHeader>) -> f32 {
    (f64::from(quarters) / quarters_in(header)).clamp(0.0, 1.0) as f32
}

/// The place at `fraction` of the bar of `header`, in quarter notes.
pub(crate) fn quarters(fraction: f32, header: Option<&MeasureHeader>) -> f64 {
    let place = f64::from(fraction.clamp(0.0, 1.0)) * quarters_in(header);
    (place * 1e5).round() / 1e5
}

/// Turns the sound changes of a file that wrote them as fractions into quarter notes.
pub(crate) fn fractions_to_quarters(gpif: &mut Gpif) {
    let bars: Vec<f32> = gpif
        .master_bars
        .master_bars
        .iter()
        .map(|bar| {
            let time = bar.time.split_once('/');
            let number = |text: &str| text.trim().parse::<f32>().ok().filter(|n| *n > 0.0);
            time.and_then(|(beats, note)| Some(number(beats)? * 4.0 / number(note)?))
                .unwrap_or(4.0)
        })
        .collect();
    let tracks = gpif.tracks.tracks.iter_mut();
    for automation in tracks
        .flat_map(|track| &mut track.automations)
        .flat_map(|wrapper| &mut wrapper.automations)
        .filter(|automation| automation.automation_type == "Sound")
    {
        let bar = usize::try_from(automation.bar).ok();
        let quarters = bar.and_then(|bar| bars.get(bar)).copied().unwrap_or(4.0);
        automation.position = automation.position.clamp(0.0, 1.0) * quarters;
    }
}

#[cfg(test)]
#[path = "sound_places_tests.rs"]
mod tests;
