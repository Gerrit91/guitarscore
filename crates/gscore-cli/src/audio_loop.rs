//! `audio-loop`: whether a hardware loop's delay is the same each time the streams open.

use std::fmt::Write as _;

use gscore_audio::loop_probe::{ProbeDevice, ProbeRequest, ProbeStart, probe, probe_devices};

use crate::CliError;

/// Frames two delays may differ by and still count as the same: a click between two samples
/// is found on either.
const SAME: f64 = 2.0;

/// Measures `starts` times, or lists the devices when `request` is `None`.
pub(crate) fn run(request: Option<&ProbeRequest>, starts: u32) -> Result<String, CliError> {
    let failed = |e: gscore_play::PlayError| CliError::Failed(e.to_string());
    let Some(request) = request else {
        let (outputs, inputs) = probe_devices().map_err(failed)?;
        return Ok(list(&outputs, &inputs));
    };
    eprintln!(
        "Clicks at {} dBFS on output {} of {}, listening on input {} of {} ...",
        request.level_db, request.send, request.output, request.back, request.input
    );
    let mut measured = Vec::new();
    for number in 1..=starts {
        let start = probe(request).map_err(failed)?;
        eprintln!("{}", line(number, &start));
        measured.push(start);
    }
    Ok(summary(&measured))
}

fn list(outputs: &[ProbeDevice], inputs: &[ProbeDevice]) -> String {
    let mut out = String::new();
    for (title, devices) in [("Outputs", outputs), ("Inputs", inputs)] {
        let _ = writeln!(out, "{title} (channels, name and ID):");
        for device in devices {
            let _ = writeln!(out, "  {}\t{}\t{}", device.channels, device.name, device.id);
        }
        if devices.is_empty() {
            out.push_str("  none\n");
        }
    }
    out.push_str(
        "\nTo measure, join an output and an input of one interface with a cable, then:\n  \
         gscore-cli audio-loop --output <ID> --input <ID> --send 3 --return 2\n",
    );
    out
}

fn milliseconds(frames: f64, rate: u32) -> f64 {
    frames * 1000.0 / f64::from(rate.max(1))
}

fn line(number: u32, start: &ProbeStart) -> String {
    format!(
        "  start {number}: counted {} frames ({:.2} ms), timed {:.1} frames, moved {}, level {:+.1} dB",
        start.counted,
        milliseconds(start.counted as f64, start.rate),
        start.timed,
        start.moved,
        start.gain_db
    )
}

/// The largest difference between two of `values`.
fn spread(values: impl Iterator<Item = f64> + Clone) -> f64 {
    let most = values.clone().fold(f64::MIN, f64::max);
    let least = values.fold(f64::MAX, f64::min);
    (most - least).max(0.0)
}

fn summary(starts: &[ProbeStart]) -> String {
    let counted = spread(starts.iter().map(|s| s.counted as f64));
    let timed = spread(starts.iter().map(|s| s.timed));
    let moved = starts.iter().map(|s| s.moved.unsigned_abs()).max();
    let mut out = format!(
        "{} start(s): counted delays differ by {counted:.0} frames, timed ones by {timed:.1}.\n",
        starts.len()
    );
    out.push_str(if moved.is_some_and(|moved| moved as f64 > SAME) {
        "The delay moves while the streams run: output and input have different clocks, or \
         sound was dropped. This pair is not usable as a loop.\n"
    } else if starts.len() < 2 {
        "Measure more than one start to see whether the delay stays the same.\n"
    } else if counted <= SAME {
        "The delay is the same at every start: one measurement lasts.\n"
    } else if timed <= SAME {
        "The delay changes from start to start, but the timestamps show by how much: one \
         measurement lasts if the loop corrects for it.\n"
    } else {
        "The delay changes from start to start and the timestamps do not show it: the loop \
         must be measured each time playback opens the device.\n"
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(counted: i64, timed: f64, moved: i64) -> ProbeStart {
        ProbeStart {
            rate: 48_000,
            counted,
            timed,
            moved,
            gain_db: -1.0,
        }
    }

    #[test]
    fn the_summary_says_how_long_a_measurement_lasts() {
        let says = |starts: &[ProbeStart]| summary(starts);
        let same = says(&[start(900, 3.0, 0), start(901, 40.0, 1)]);
        assert!(same.contains("one measurement lasts.\n"), "{same}");
        let corrected = says(&[start(900, 3.0, 0), start(1300, 3.4, 0)]);
        assert!(corrected.contains("if the loop corrects"), "{corrected}");
        let each = says(&[start(900, 3.0, 0), start(1300, 90.0, 0)]);
        assert!(each.contains("each time"), "{each}");
        let clocks = says(&[start(900, 3.0, 30), start(900, 3.0, 28)]);
        assert!(clocks.contains("different clocks"), "{clocks}");
        assert!(says(&[start(900, 3.0, 0)]).contains("more than one start"));
    }

    #[test]
    fn the_list_shows_channels_and_the_way_on() {
        let device = ProbeDevice {
            id: "alsa:front".into(),
            name: "Interface".into(),
            channels: 4,
        };
        let shown = list(&[device], &[]);
        assert!(shown.contains("  4\tInterface\talsa:front\n"), "{shown}");
        assert!(shown.contains("Inputs (channels, name and ID):\n  none\n"));
    }
}
