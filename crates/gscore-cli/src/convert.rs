//! `convert`: save a Guitar Pro file in another (or the same) format, safely; and
//! `convert-all`, the same over a folder without ever overwriting an output.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use gscore_io::FileFormat;
use gscore_session::{SAVE_FORMATS, SaveError, SaveOptions, export, save};

use crate::CliError;
use crate::format_arg::FormatArg;
use crate::midi_import::MidiArgs;
use crate::report;

/// Appends a line per item, indenting the extra lines of a multi-line reason.
fn push_result(out: &mut String, label: &str, reason: &str) {
    let mut lines = reason.trim_end().lines();
    let first = lines.next().unwrap_or("").trim();
    let _ = writeln!(out, "{label}: {first}");
    for line in lines {
        let _ = writeln!(out, "  {}", line.trim_end());
    }
}

/// Converts every file `convert` can read in `folder` to `to` in `output_folder`, with
/// the same code as [`run`]. Never overwrites an output: an existing file or a second
/// input with the same output name is skipped. One bad file does not stop the others.
pub(crate) fn run_all(
    folder: &Path,
    output_folder: &Path,
    to: FormatArg,
    recursive: bool,
    allow_losses: bool,
    midi: &MidiArgs,
) -> Result<String, CliError> {
    let format = FileFormat::from(to);
    let options = gscore_session::BatchOptions {
        format,
        recursive,
        allow_losses,
    };
    let mut details = String::new();
    let summary = gscore_session::run_batch(
        folder,
        output_folder,
        options,
        |input, output| {
            run(input, output, Some(to), allow_losses, midi).map_err(|error| {
                let text = error.to_string();
                text.strip_prefix("Error: ").unwrap_or(&text).to_owned()
            })
        },
        |outcome, _done, _total| match outcome {
            gscore_session::BatchOutcome::Converted {
                input,
                output,
                result,
            } => {
                // After its first line, `convert` lists what the format did not keep.
                let mut text = format!("wrote {}\n", output.display());
                for line in result.lines().skip(1) {
                    let _ = writeln!(text, "{line}");
                }
                push_result(
                    &mut details,
                    &format!("Converted {}", input.display()),
                    &text,
                );
            }
            gscore_session::BatchOutcome::Skipped { input, reason, .. } => {
                push_result(
                    &mut details,
                    &format!("Skipped {}", input.display()),
                    reason,
                );
            }
            gscore_session::BatchOutcome::Failed { input, reason } => {
                push_result(&mut details, &format!("Failed {}", input.display()), reason);
            }
        },
        || false,
    )
    .map_err(|error| CliError::Failed(error.to_string()))?;
    let failed = summary.failed;
    let summary = format!(
        "Converted {}, skipped {}, failed {}.\n",
        summary.converted, summary.skipped, failed
    );
    let text = format!("{details}{summary}");
    if failed > 0 {
        Err(CliError::Failed(text))
    } else {
        Ok(text)
    }
}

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
        let mut kinds = BTreeMap::<&str, usize>::new();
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
