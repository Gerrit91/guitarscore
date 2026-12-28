//! `convert`: save a Guitar Pro file in another (or the same) format, safely; and
//! `convert-all`, the same over a folder without ever overwriting an output.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use gscore_io::FileFormat;
use gscore_session::{SAVE_FORMATS, SaveError, SaveOptions, export, save};

use crate::CliError;
use crate::format_arg::FormatArg;
use crate::midi_import::MidiArgs;
use crate::report;

/// The extensions of the files `convert` can read.
const READ_EXTENSIONS: &[&str] = &[
    "gp", "gp3", "gp4", "gp5", "gpx", "tg", "mid", "midi", "musicxml", "xml", "mxl",
];

/// Whether `path` has the extension of a file `convert` can read.
fn is_readable(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            READ_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// A file found under the input folder, and its path relative to that folder.
struct Input {
    path: PathBuf,
    relative: PathBuf,
}

/// Something found while scanning the input folder: a file to convert, or a path that
/// could not be read (an unreadable subfolder, a link that leads nowhere).
enum Found {
    File(Input),
    Failure {
        path: PathBuf,
        relative: PathBuf,
        reason: String,
    },
}

impl Found {
    fn relative(&self) -> &Path {
        match self {
            Self::File(input) => &input.relative,
            Self::Failure { relative, .. } => relative,
        }
    }
}

fn read_entries(folder: &Path) -> std::io::Result<Vec<std::fs::DirEntry>> {
    let mut entries = std::fs::read_dir(folder)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    Ok(entries)
}

/// Every readable file in `folder`, sorted by relative path; subfolders only with
/// `recursive`. Links to folders are not followed; links to files are converted, and
/// links that lead nowhere are failures. The input folder itself being unreadable is an
/// error; an unreadable subfolder is one failure among the files.
fn find_inputs(folder: &Path, recursive: bool) -> Result<Vec<Found>, CliError> {
    fn scan(
        folder: &Path,
        relative: &Path,
        recursive: bool,
        top: bool,
        found: &mut Vec<Found>,
    ) -> Result<(), CliError> {
        let entries = match read_entries(folder) {
            Ok(entries) => entries,
            Err(error) if top => {
                return Err(CliError::Failed(format!(
                    "cannot read {}: {error}",
                    folder.display()
                )));
            }
            Err(error) => {
                found.push(Found::Failure {
                    path: folder.to_path_buf(),
                    relative: relative.to_path_buf(),
                    reason: format!("cannot read {}: {error}", folder.display()),
                });
                return Ok(());
            }
        };
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name();
            let next = relative.join(&name);
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(error) => {
                    let reason = format!("cannot read {}: {error}", path.display());
                    found.push(Found::Failure {
                        path,
                        relative: next,
                        reason,
                    });
                    continue;
                }
            };
            if file_type.is_dir() {
                if recursive {
                    scan(&path, &next, recursive, false, found)?;
                }
            } else if file_type.is_symlink() {
                match std::fs::metadata(&path) {
                    Ok(target) if target.is_dir() => {}
                    Ok(target) if target.is_file() && is_readable(&path) => {
                        found.push(Found::File(Input {
                            path,
                            relative: next,
                        }));
                    }
                    Ok(_) => {}
                    Err(error) => {
                        let reason = format!("cannot read {}: {error}", path.display());
                        found.push(Found::Failure {
                            path,
                            relative: next,
                            reason,
                        });
                    }
                }
            } else if file_type.is_file() && is_readable(&path) {
                found.push(Found::File(Input {
                    path,
                    relative: next,
                }));
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    scan(folder, Path::new(""), recursive, true, &mut found)?;
    found.sort_by(|a, b| a.relative().cmp(b.relative()));
    Ok(found)
}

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
    let inputs = find_inputs(folder, recursive)?;
    let extension = FileFormat::from(to).extension();
    let mut reserved: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    let mut converted = 0_usize;
    let mut skipped = 0_usize;
    let mut failed = 0_usize;
    let mut details = String::new();
    for input in inputs {
        let input = match input {
            Found::File(input) => input,
            Found::Failure { path, reason, .. } => {
                failed = failed.saturating_add(1);
                push_result(&mut details, &format!("Failed {}", path.display()), &reason);
                continue;
            }
        };
        let source = input.path.display().to_string();
        let mut relative = input.relative;
        relative.set_extension(extension);
        let output = output_folder.join(&relative);
        let target = output.display().to_string();
        if let Some(first) = reserved.get(&output) {
            skipped = skipped.saturating_add(1);
            push_result(
                &mut details,
                &format!("Skipped {source}"),
                &format!("{target} is already made from {}", first.display()),
            );
            continue;
        }
        if output.exists() {
            skipped = skipped.saturating_add(1);
            push_result(
                &mut details,
                &format!("Skipped {source}"),
                &format!("{target} already exists"),
            );
            continue;
        }
        if let Some(parent) = output.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            failed = failed.saturating_add(1);
            push_result(
                &mut details,
                &format!("Failed {source}"),
                &format!("cannot make {}: {error}", parent.display()),
            );
            continue;
        }
        match run(&input.path, &output, Some(to), allow_losses, midi) {
            Ok(report) => {
                converted = converted.saturating_add(1);
                // After its first line, `convert` lists what the format did not keep.
                let mut text = format!("wrote {target}\n");
                for line in report.lines().skip(1) {
                    let _ = writeln!(text, "{line}");
                }
                push_result(&mut details, &format!("Converted {source}"), &text);
                // Only a file that was written takes the name: after a broken `a.gp4`, `a.gp5`
                // still gets its turn.
                reserved.insert(output, input.path);
            }
            Err(error) => {
                failed = failed.saturating_add(1);
                let text = error.to_string();
                let reason = text.strip_prefix("Error: ").unwrap_or(&text);
                push_result(&mut details, &format!("Failed {source}"), reason);
            }
        }
    }
    let summary = format!("Converted {converted}, skipped {skipped}, failed {failed}.\n");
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
