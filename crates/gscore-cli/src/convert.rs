//! `convert`: save a Guitar Pro file in another (or the same) format, safely.

use std::path::Path;

use gscore_io::FileFormat;
use gscore_session::{SAVE_FORMATS, SaveError, SaveOptions, export, save};

use crate::CliError;
use crate::format_arg::FormatArg;
use crate::midi_import::MidiArgs;
use crate::report;

/// Reads `input` and saves it to `output` as `to` (default: from `output`'s extension).
pub(crate) fn run(
    input: &Path,
    output: &Path,
    to: Option<FormatArg>,
    allow_losses: bool,
    midi: &MidiArgs,
) -> Result<String, CliError> {
    let format: FileFormat = to
        .or_else(|| FormatArg::from_path(output))
        .ok_or_else(|| {
            CliError::Usage(format!(
                "cannot tell the format from {}; name it with --to\n",
                output.display()
            ))
        })?
        .into();
    let original = if midi.is_empty() {
        crate::input::read_song(input)?
    } else {
        midi.read_song(input)?
    };
    if !SAVE_FORMATS.contains(&format) {
        return export_to(input, output, format, &original, allow_losses);
    }
    let options = SaveOptions {
        format,
        allow_losses,
    };
    let report = save(&original.song, output, options)
        .map_err(|error| report::save_error(output, format, error))?;

    let mut out = format!(
        "Saved {} as {format}, read from {} as {}.\n",
        report.path.display(),
        input.display(),
        original.format
    );
    report::push_save_details(&mut out, &report);
    let lost = original.song.lost_in_gp7();
    if original.format != format && !lost.is_empty() {
        out.push_str(&format!("Not kept: {}.\n", lost.join(", ")));
    }
    Ok(out)
}

/// Writes `original` to `output` in a format Save does not write (GP3-5, GPX), as File ›
/// Export does: what the format cannot keep is listed, by kind and then the first ones,
/// and without `allow_losses` nothing is written when something would be lost.
fn export_to(
    input: &Path,
    output: &Path,
    format: FileFormat,
    original: &gscore_io::Imported,
    allow_losses: bool,
) -> Result<String, CliError> {
    let (_, losses) = gscore_session::export_bytes(&original.song, format)
        .map_err(|error| report::save_error(output, format, error))?;
    if !losses.is_empty() && !allow_losses {
        return Err(report::save_error(
            output,
            format,
            SaveError::Losses(losses),
        ));
    }
    let report = export(&original.song, output, format)
        .map_err(|error| report::save_error(output, format, error))?;
    let mut out = format!(
        "Exported {} as {format}, read from {} as {}.\n",
        report.path.display(),
        input.display(),
        original.format
    );
    if !report.losses.is_empty() {
        let mut kinds = std::collections::BTreeMap::<&str, usize>::new();
        for loss in &report.losses {
            *kinds.entry(loss.what.as_str()).or_default() += 1;
        }
        let kinds: Vec<String> = kinds
            .iter()
            .map(|(what, count)| format!("{what} {count}"))
            .collect();
        out.push_str(&format!(
            "{format} could not keep {} detail(s) of the song ({}):\n",
            report.losses.len(),
            kinds.join(", ")
        ));
        report::push_differences(&mut out, &report.losses);
    }
    Ok(out)
}
