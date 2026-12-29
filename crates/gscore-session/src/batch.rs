//! Converting a folder of songs: finding the readable files, choosing each output name,
//! never overwriting an output, and reporting what was converted, skipped or failed. Shared
//! by `gscore-cli convert-all` and the app's batch converter.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use gscore_io::FileFormat;

use crate::export::{ExportReport, export, export_bytes};
use crate::open::{OpenError, open};
use crate::save::{SAVE_FORMATS, SaveError, SaveOptions, SaveReport, save};

/// The extensions of the files a conversion can read.
pub const READ_EXTENSIONS: &[&str] = &[
    "gp", "gp3", "gp4", "gp5", "gpx", "tg", "mid", "midi", "musicxml", "xml", "mxl",
];

/// How a batch of files is converted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchOptions {
    /// The format every converted file is written in.
    pub format: FileFormat,
    /// Search subfolders too, keeping their names under the output folder.
    pub recursive: bool,
    /// Convert even when the format cannot keep everything the song has.
    pub allow_losses: bool,
}

/// What converting one file did: enough for either caller to report it.
#[derive(Debug, Clone)]
pub enum Conversion {
    /// Saved in a format Save writes (Guitar Pro 7+).
    Saved {
        /// The save's report.
        report: SaveReport,
        /// The format the input file was in.
        original_format: FileFormat,
        /// What the input loses as a Guitar Pro 7+ file, when it came from another format.
        not_kept: Vec<String>,
    },
    /// Exported in a format Save does not write (GP3-5, GPX).
    Exported {
        /// The export's report.
        report: ExportReport,
        /// The format the input file was in.
        original_format: FileFormat,
    },
}

/// Why converting one file failed.
#[derive(Debug)]
pub enum ConvertError {
    /// The input could not be read or imported.
    Open(OpenError),
    /// The output could not be written (including losses refused).
    Save {
        /// The output file.
        output: PathBuf,
        /// The format it should have been written in.
        format: FileFormat,
        /// Why it was not written.
        error: SaveError,
    },
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConvertError::Open(error) => error.fmt(f),
            ConvertError::Save {
                output,
                format,
                error,
            } => match error {
                SaveError::Losses(diffs) => write!(
                    f,
                    "{} as {format} would change the song ({} difference(s)); nothing was \
                     written",
                    output.display(),
                    diffs.len()
                ),
                SaveError::ReadBackDifferences(diffs) => write!(
                    f,
                    "{} as {format} would read back differently from the song ({} \
                     difference(s)); nothing was written",
                    output.display(),
                    diffs.len()
                ),
                other => write!(f, "cannot write {}: {other}", output.display()),
            },
        }
    }
}

impl std::error::Error for ConvertError {}

/// What happened to one input of a batch.
#[derive(Debug)]
pub enum BatchOutcome<T> {
    /// The file was written.
    Converted {
        /// The input file.
        input: PathBuf,
        /// The output file written.
        output: PathBuf,
        /// What converting it produced.
        result: T,
    },
    /// The file was left alone (an existing output or a name already made from another
    /// input).
    Skipped {
        /// The input file.
        input: PathBuf,
        /// The output file that was not written.
        output: PathBuf,
        /// Why it was skipped.
        reason: String,
    },
    /// The file (or a subfolder, or a link) could not be converted.
    Failed {
        /// The input file or folder.
        input: PathBuf,
        /// Why it failed.
        reason: String,
    },
}

impl<T> BatchOutcome<T> {
    /// The input path this outcome is about.
    pub fn input(&self) -> &Path {
        match self {
            BatchOutcome::Converted { input, .. }
            | BatchOutcome::Skipped { input, .. }
            | BatchOutcome::Failed { input, .. } => input,
        }
    }
}

/// The result of converting a folder.
#[derive(Debug)]
pub struct BatchSummary<T> {
    /// Files written.
    pub converted: usize,
    /// Files left alone.
    pub skipped: usize,
    /// Files or paths that failed.
    pub failed: usize,
    /// Every path found, including those not reached after a cancel.
    pub total: usize,
    /// Whether a cancel stopped the run early (after the file being written finished).
    pub cancelled: bool,
    /// What happened to each path reached, in order.
    pub entries: Vec<BatchOutcome<T>>,
}

/// Why a batch could not start.
#[derive(Debug)]
pub enum BatchError {
    /// The input folder itself could not be read.
    Unreadable {
        /// The folder.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
}

impl fmt::Display for BatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BatchError::Unreadable { path, source } => {
                write!(f, "cannot read {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for BatchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            BatchError::Unreadable { source, .. } => Some(source),
        }
    }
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

/// Whether `path` has the extension of a file a conversion can read.
fn is_readable(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            READ_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// Every readable file in `folder`, sorted by relative path; subfolders only with
/// `recursive`. Links to folders are not followed; links to files are converted, and
/// links that lead nowhere are failures. The input folder itself being unreadable is an
/// error; an unreadable subfolder is one failure among the files.
fn find_inputs(
    folder: &Path,
    output: &Path,
    recursive: bool,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<Found>, (PathBuf, std::io::Error)> {
    let mut found = Vec::new();
    let mut pending = vec![PathBuf::new()];
    // There is nothing to exclude on the first run if the destination
    // doesn't exist. Resolve aliases when comparing existing directories.
    let destination = output.canonicalize().ok();
    while let Some(relative) = pending.pop() {
        if cancelled() {
            break;
        }
        let folder = folder.join(&relative);
        let top = relative.as_os_str().is_empty();
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if top => {
                return Err((folder.to_path_buf(), error));
            }
            Err(error) => {
                found.push(Found::Failure {
                    path: folder.to_path_buf(),
                    relative: relative.to_path_buf(),
                    reason: format!("cannot read {}: {error}", folder.display()),
                });
                continue;
            }
        };
        for entry in entries {
            if cancelled() {
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    found.push(Found::Failure {
                        path: folder.clone(),
                        relative: relative.clone(),
                        reason: format!("cannot read {}: {error}", folder.display()),
                    });
                    continue;
                }
            };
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
                if recursive
                    && !destination
                        .as_ref()
                        .is_some_and(|dest| path.canonicalize().as_ref().ok() == Some(dest))
                {
                    pending.push(next);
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
    }
    found.sort_by(|a, b| a.relative().cmp(b.relative()));
    Ok(found)
}

/// Reads `input` and writes it to `output` in `format`. A format Save does not write is
/// exported instead, refusing losses unless `allow_losses`.
pub fn convert_file(
    input: &Path,
    output: &Path,
    format: FileFormat,
    allow_losses: bool,
) -> Result<Conversion, ConvertError> {
    let original = open(input).map_err(ConvertError::Open)?;
    let save_failed = |error| ConvertError::Save {
        output: output.to_path_buf(),
        format,
        error,
    };
    if !SAVE_FORMATS.contains(&format) {
        let (_, losses) = export_bytes(&original.song, format).map_err(save_failed)?;
        if !losses.is_empty() && !allow_losses {
            return Err(save_failed(SaveError::Losses(losses)));
        }
        let report = export(&original.song, output, format).map_err(save_failed)?;
        return Ok(Conversion::Exported {
            report,
            original_format: original.format,
        });
    }
    let report = save(
        &original.song,
        output,
        SaveOptions {
            format,
            allow_losses,
        },
    )
    .map_err(save_failed)?;
    let not_kept = if original.format != format {
        original
            .song
            .lost_in_gp7()
            .into_iter()
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    Ok(Conversion::Saved {
        report,
        original_format: original.format,
        not_kept,
    })
}

/// Converts every file `convert_file` can read in `folder` into `output_folder`, with
/// `convert` writing each file. Never overwrites an output. Calls `finished` with each
/// outcome as it finishes (and how many of `total` are done), and checks `cancelled`
/// between files: a file being written is finished first.
pub fn run_batch<T, F, P, C>(
    folder: &Path,
    output_folder: &Path,
    options: BatchOptions,
    mut convert: F,
    mut finished: P,
    cancelled: C,
) -> Result<BatchSummary<T>, BatchError>
where
    F: FnMut(&Path, &Path) -> Result<T, String>,
    P: FnMut(&BatchOutcome<T>, usize, usize),
    C: Fn() -> bool,
{
    let found = find_inputs(folder, output_folder, options.recursive, &cancelled)
        .map_err(|(path, source)| BatchError::Unreadable { path, source })?;
    let total = found.len();
    let mut summary = BatchSummary {
        converted: 0,
        skipped: 0,
        failed: 0,
        total,
        cancelled: cancelled(),
        entries: Vec::new(),
    };
    let mut reserved: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    for (index, found) in found.into_iter().enumerate() {
        if cancelled() {
            summary.cancelled = true;
            break;
        }
        let outcome = match found {
            Found::Failure { path, reason, .. } => {
                summary.failed = summary.failed.saturating_add(1);
                BatchOutcome::Failed {
                    input: path,
                    reason,
                }
            }
            Found::File(input) => {
                let source = input.path;
                let mut relative = input.relative;
                relative.set_extension(options.format.extension());
                let output = output_folder.join(&relative);
                let target = output.display().to_string();
                // A dangling link also occupies the name. Following it would
                // write to a different file, possibly outside this folder.
                let existing = output.symlink_metadata();
                if let Some(first) = reserved.get(&output) {
                    summary.skipped = summary.skipped.saturating_add(1);
                    BatchOutcome::Skipped {
                        input: source,
                        output,
                        reason: format!("{target} is already made from {}", first.display()),
                    }
                } else if let Err(error) = &existing
                    && error.kind() != std::io::ErrorKind::NotFound
                {
                    summary.failed = summary.failed.saturating_add(1);
                    BatchOutcome::Failed {
                        input: source,
                        reason: format!("cannot check {target}: {error}"),
                    }
                } else if existing.is_ok() {
                    summary.skipped = summary.skipped.saturating_add(1);
                    BatchOutcome::Skipped {
                        input: source,
                        output,
                        reason: format!("{target} already exists"),
                    }
                } else if let Some(parent) = output.parent()
                    && let Err(error) = std::fs::create_dir_all(parent)
                {
                    summary.failed = summary.failed.saturating_add(1);
                    BatchOutcome::Failed {
                        input: source,
                        reason: format!("cannot make {}: {error}", parent.display()),
                    }
                } else {
                    match convert(&source, &output) {
                        Ok(result) => {
                            summary.converted = summary.converted.saturating_add(1);
                            // Only a file that was written takes the name: after a broken
                            // `a.gp4`, `a.gp5` still gets its turn.
                            reserved.insert(output.clone(), source.clone());
                            BatchOutcome::Converted {
                                input: source,
                                output,
                                result,
                            }
                        }
                        Err(reason) => {
                            summary.failed = summary.failed.saturating_add(1);
                            BatchOutcome::Failed {
                                input: source,
                                reason,
                            }
                        }
                    }
                }
            }
        };
        let done = index.saturating_add(1);
        finished(&outcome, done, total);
        summary.entries.push(outcome);
    }
    Ok(summary)
}

/// Converts every readable file in `folder` with [`convert_file`], calling `finished` for
/// each finished path and stopping between files when `cancelled` says so.
pub fn convert_all<P, C>(
    folder: &Path,
    output_folder: &Path,
    options: BatchOptions,
    finished: P,
    cancelled: C,
) -> Result<BatchSummary<Conversion>, BatchError>
where
    P: FnMut(&BatchOutcome<Conversion>, usize, usize),
    C: Fn() -> bool,
{
    run_batch(
        folder,
        output_folder,
        options,
        |input, output| {
            convert_file(input, output, options.format, options.allow_losses)
                .map_err(|error| error.to_string())
        },
        finished,
        cancelled,
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn testdata(relative: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata")
            .join(relative)
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gscore-batch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_recursive_rerun_ignores_its_own_output() {
        let dir = temp_dir("nested");
        let output = dir.join("out");
        std::fs::copy(testdata("basic/note_lengths.gp5"), dir.join("a.gp5")).unwrap();
        let options = BatchOptions {
            format: FileFormat::Gp,
            recursive: true,
            allow_losses: false,
        };
        let run = || convert_all(&dir, &output, options, |_, _, _| {}, || false).unwrap();
        assert_eq!(run().converted, 1);
        let again = run();
        assert_eq!((again.total, again.converted, again.skipped), (1, 0, 1));
        assert!(!output.join("out").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_cancel_while_files_are_searched_for_stops_the_search() {
        let dir = temp_dir("cancel-search");
        for index in 0..20 {
            std::fs::write(dir.join(format!("{index}.gp5")), b"never read").unwrap();
        }
        let options = BatchOptions {
            format: FileFormat::Gp,
            recursive: true,
            allow_losses: false,
        };
        let asked = std::cell::Cell::new(0);
        let cancelled = || {
            asked.set(asked.get() + 1);
            asked.get() > 5
        };
        let output = dir.join("out");
        let summary = convert_all(&dir, &output, options, |_, _, _| {}, cancelled).unwrap();
        assert!(summary.cancelled);
        assert!(summary.total < 20, "searched on: {}", summary.total);
        assert_eq!((summary.converted, summary.failed), (0, 0));
        assert!(!output.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_output_link_is_occupied() {
        let dir = temp_dir("dangling");
        let output = dir.join("out");
        std::fs::create_dir(&output).unwrap();
        std::fs::copy(testdata("basic/note_lengths.gp5"), dir.join("a.gp5")).unwrap();
        let other = dir.join("other.gp");
        std::os::unix::fs::symlink(&other, output.join("a.gp")).unwrap();
        let options = BatchOptions {
            format: FileFormat::Gp,
            recursive: false,
            allow_losses: false,
        };
        let summary = convert_all(&dir, &output, options, |_, _, _| {}, || false).unwrap();
        assert_eq!(summary.skipped, 1);
        assert!(!other.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_cancel_after_the_first_file_finishes_it_and_stops_before_the_next() {
        let dir = temp_dir("cancel");
        let input = dir.join("in");
        let output = dir.join("out");
        std::fs::create_dir_all(&input).unwrap();
        std::fs::copy(testdata("basic/note_lengths.gp5"), input.join("a.gp5")).unwrap();
        std::fs::copy(testdata("basic/ornaments.gp5"), input.join("b.gp5")).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let mut seen = Vec::new();
        let summary = convert_all(
            &input,
            &output,
            BatchOptions {
                format: FileFormat::Gp,
                recursive: false,
                allow_losses: false,
            },
            |outcome, done, total| {
                seen.push((done, total));
                if matches!(outcome, BatchOutcome::Converted { .. }) {
                    flag.store(true, Ordering::Relaxed);
                }
            },
            || cancel.load(Ordering::Relaxed),
        )
        .unwrap();
        assert_eq!(summary.converted, 1);
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.skipped, 0);
        assert_eq!(summary.total, 2);
        assert!(summary.cancelled);
        assert_eq!(summary.entries.len(), 1);
        assert_eq!(seen, [(1, 2)]);
        assert!(output.join("a.gp").is_file());
        assert!(!output.join("b.gp").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
