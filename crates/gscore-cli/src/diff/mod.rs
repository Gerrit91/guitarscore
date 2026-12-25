//! `diff`: compare two songs (or text files), for people and for version control.
//!
//! Arguments come from [`args`]; songs are compared with `gscore-model` and
//! `gscore-sound-state` and rendered by [`crate::diff_text`]. Anything that is not a song
//! falls back to a unified line diff with `diffy`; a file detected as a Guitar Pro song
//! that fails to read is an error (never a text diff of zip bytes). Exit codes follow
//! GNU diff: 0 equal, 1 different, 2 error. Git's external-diff form exits 0 when files
//! differ unless `GIT_EXTERNAL_DIFF_TRUST_EXIT_CODE` is set, as git expects.

pub(crate) mod args;

use std::ffi::OsString;
use std::io::{IsTerminal, Read};
use std::path::Path;

use gscore_io::{MAX_INPUT_BYTES, detect_format, import_guitar_pro_from_bytes};
use gscore_model::Song;
use gscore_sound_state::state::with_state_applied;

use crate::diff_text::{self, ColorChoice, Paint, RenderOptions};
use crate::{CliError, CliOutput};

use args::{Request, Side};

/// Runs the `diff` command. `direct` is true for Subversion's bare `diff-cmd` invocation
/// (no `diff` subcommand).
pub(crate) fn run(arguments: &[OsString], direct: bool) -> Result<CliOutput, CliError> {
    let request = args::parse(arguments, direct)
        .map_err(|message| CliError::Diff(format!("gscore-cli diff: {message}\n")))?;
    match request {
        Request::Unmerged { path, .. } => Ok(CliOutput {
            text: format!("Unmerged path: {}\n", path.display()),
            exit_code: 0,
        }),
        Request::Compare {
            old,
            new,
            old_label,
            new_label,
            width,
            color,
            git_form,
            tab_only,
        } => compare(
            &old, &new, &old_label, &new_label, width, color, git_form, tab_only,
        ),
    }
}

struct SideData {
    bytes: Vec<u8>,
    present: bool,
}

#[allow(clippy::too_many_arguments)]
fn compare(
    old_side: &Side,
    new_side: &Side,
    old_label: &str,
    new_label: &str,
    width: usize,
    color: ColorChoice,
    git_form: bool,
    tab_only: bool,
) -> Result<CliOutput, CliError> {
    let old = read_side(old_side)?;
    let new = read_side(new_side)?;
    let enabled = color.enabled(std::io::stdout().is_terminal());
    let paint = Paint::new(enabled);

    let old_kind = old.present.then(|| classify(&old.bytes));
    let new_kind = new.present.then(|| classify(&new.bytes));
    if let Some(Classified::Broken(error)) = &old_kind {
        return Err(CliError::Diff(format!(
            "gscore-cli diff: {old_label}: {error}\n"
        )));
    }
    if let Some(Classified::Broken(error)) = &new_kind {
        return Err(CliError::Diff(format!(
            "gscore-cli diff: {new_label}: {error}\n"
        )));
    }
    let old_song = song_of(old_kind, !old.present);
    let new_song = song_of(new_kind, !new.present);
    match (old_song, new_song) {
        (Some(old_song), Some(new_song)) => {
            let song_diff = gscore_model::diff(&old_song, &new_song);
            let pairings = song_diff.track_pairings();
            let sound_diff = gscore_sound_state::sound_diff(&old_song, &new_song, &pairings);
            let options = RenderOptions {
                old_label: old_label.to_owned(),
                new_label: new_label.to_owned(),
                width,
                paint,
                tab_only,
            };
            let text =
                diff_text::render_diff(&old_song, &new_song, &song_diff, &sound_diff, &options);
            let different = !song_diff.is_empty() || !diff_text::sound::is_empty(&sound_diff);
            Ok(CliOutput {
                text,
                exit_code: exit_code(different, git_form),
            })
        }
        _ => Ok(compare_text(
            &old, &new, old_label, new_label, &paint, git_form,
        )),
    }
}

fn song_of(kind: Option<Classified>, missing: bool) -> Option<Song> {
    match kind {
        Some(Classified::Song(song)) => Some(*song),
        Some(Classified::Other) | Some(Classified::Broken(_)) => None,
        None if missing => Some(Song::default()),
        None => None,
    }
}

enum Classified {
    Song(Box<Song>),
    Broken(String),
    Other,
}

fn classify(bytes: &[u8]) -> Classified {
    if detect_format(bytes).is_err() {
        return Classified::Other;
    }
    match import_guitar_pro_from_bytes(bytes) {
        // With GuitarScore's own state (linked media, score views) read from its notes, as
        // the app compares songs.
        Ok(imported) => Classified::Song(Box::new(with_state_applied(imported.song))),
        Err(error) => Classified::Broken(error.to_string()),
    }
}

fn read_side(side: &Side) -> Result<SideData, CliError> {
    match side {
        Side::Missing => Ok(SideData {
            bytes: Vec::new(),
            present: false,
        }),
        Side::File(path) => match read_bounded(path) {
            Ok(bytes) => Ok(SideData {
                bytes,
                present: true,
            }),
            Err(error) => Err(CliError::Diff(format!(
                "gscore-cli diff: cannot read {}: {error}\n",
                path.display()
            ))),
        },
    }
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let limit = u64::try_from(MAX_INPUT_BYTES).unwrap_or(u64::MAX);
    let size = std::fs::metadata(path)
        .map_err(|error| error.to_string())?
        .len();
    if size > limit {
        return Err(format!("{size} bytes; the limit is {MAX_INPUT_BYTES}"));
    }
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(format!("file grew past the {MAX_INPUT_BYTES}-byte limit"));
    }
    Ok(bytes)
}

fn compare_text(
    old: &SideData,
    new: &SideData,
    old_label: &str,
    new_label: &str,
    paint: &Paint,
    git_form: bool,
) -> CliOutput {
    if old.bytes == new.bytes {
        return CliOutput {
            text: String::new(),
            exit_code: 0,
        };
    }
    let text = if is_binary(&old.bytes) || is_binary(&new.bytes) {
        format!("Binary files {old_label} and {new_label} differ\n")
    } else {
        let old_text = String::from_utf8_lossy(&old.bytes);
        let new_text = String::from_utf8_lossy(&new.bytes);
        let mut options = diffy::DiffOptions::new();
        options
            .set_original_filename(old_label.to_owned())
            .set_modified_filename(new_label.to_owned());
        let patch = options.create_patch(&old_text, &new_text).to_string();
        colorize_patch(&patch, paint)
    };
    CliOutput {
        text,
        exit_code: exit_code(true, git_form),
    }
}

/// A file is binary when a NUL byte occurs in its first 8 kB (GNU diff's rule).
fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8192).any(|&byte| byte == 0)
}

fn colorize_patch(patch: &str, paint: &Paint) -> String {
    let mut out = String::new();
    for line in patch.split_inclusive('\n') {
        let (content, newline) = match line.strip_suffix('\n') {
            Some(content) => (content, "\n"),
            None => (line, ""),
        };
        let colored = if content.starts_with('+') && !content.starts_with("+++") {
            paint.green(content)
        } else if content.starts_with('-') && !content.starts_with("---") {
            paint.red(content)
        } else {
            content.to_owned()
        };
        out.push_str(&colored);
        out.push_str(newline);
    }
    out
}

/// GNU diff's exit code; git's external-diff form defaults to 0 because git treats a
/// non-zero exit as a fatal error unless `diff.<driver>.trustExitCode` is set.
fn exit_code(different: bool, git_form: bool) -> u8 {
    if different && (!git_form || git_trusts_exit_code()) {
        1
    } else {
        0
    }
}

fn git_trusts_exit_code() -> bool {
    std::env::var("GIT_EXTERNAL_DIFF_TRUST_EXIT_CODE")
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}
