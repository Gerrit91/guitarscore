//! `gscore-cli sync`: where a song's bars lie in a recording of it, as the app's automatic
//! sync finds them (M27), printed one bar a line.

use std::fmt::Write as _;
use std::path::Path;

use gscore_play::Sequence;

use crate::CliError;
use crate::input::read_song;

/// Prints each placed bar: its number (and which time it is played), its time in the
/// recording, and the tempo factor against the bar before it.
pub(crate) fn run(file: &Path, recording: &Path) -> Result<String, CliError> {
    let song = read_song(file)?.song;
    let sequence = Sequence::new(&song, None).map_err(|e| CliError::Failed(e.to_string()))?;
    let decoded = gscore_audio::decode_recording(recording, &|| false)
        .map_err(|e| CliError::Failed(e.to_string()))?;
    let started = std::time::Instant::now();
    let found = gscore_audio::align_recording(
        &sequence,
        decoded.samples(),
        decoded.channels(),
        decoded.sample_rate(),
        &|| false,
    )
    .map_err(|e| CliError::Failed(e.to_string()))?;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} of {} played bars placed, match cost {:.3}, in {:.1} s",
        found.bars.len(),
        sequence.measures.len(),
        found.cost,
        started.elapsed().as_secs_f64()
    );
    let mut previous: Option<(f64, f64)> = None;
    for &(index, micros) in &found.bars {
        let Some(span) = sequence.measures.get(index) else {
            continue;
        };
        let pass = sequence
            .measures
            .iter()
            .take(index)
            .filter(|other| other.measure == span.measure)
            .count();
        let written = sequence.tempo.micros_at(span.start) as f64 / 1e6;
        let heard = micros as f64 / 1e6;
        let factor = previous
            .map(|(w, h)| (heard - h) / (written - w).max(1e-6))
            .map_or_else(String::new, |f| format!("  ×{f:.2}"));
        let repeat = if pass > 0 {
            format!(" ({}×)", pass + 1)
        } else {
            String::new()
        };
        let _ = writeln!(
            out,
            "bar {:>3}{repeat:<5} written {:>7.2} s  recording {:>7.2} s{factor}",
            span.measure.get() + 1,
            written,
            heard
        );
        previous = Some((written, heard));
    }
    Ok(out)
}
