//! Parsing `gscore-cli diff` arguments: plain `OLD NEW`, Subversion's `diff-cmd` form
//! (GNU diff flags and `-L` labels), and git's external-diff forms (seven arguments, or
//! one unmerged path).

use std::ffi::OsString;
use std::path::PathBuf;

use crate::diff_text::ColorChoice;

/// Default maximum width for side-by-side tablature.
pub(crate) const DEFAULT_WIDTH: usize = 100;

/// One side of a comparison: a file to read, or a side git marked as missing (`/dev/null`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Side {
    /// A file on disk.
    File(PathBuf),
    /// `/dev/null` (an added or removed file).
    Missing,
}

/// What `gscore-cli diff` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Request {
    /// Compare two song (or text) sides.
    Compare {
        /// Old side.
        old: Side,
        /// New side.
        new: Side,
        /// Header label for the old side.
        old_label: String,
        /// Header label for the new side.
        new_label: String,
        /// Maximum line width for side-by-side ASCII tab.
        width: usize,
        /// Colour mode (the git/svn forms default to `never`).
        color: ColorChoice,
        /// True for git's seven-argument external-diff form.
        git_form: bool,
        /// Show only the header, summary, bar labels and old/new ASCII tab.
        tab_only: bool,
    },
    /// Git calls external diff with one path for an unmerged file.
    Unmerged {
        /// The conflicted path.
        path: PathBuf,
        /// Colour mode.
        color: ColorChoice,
    },
}

/// True when the top-level arguments look like Subversion calling the binary as its
/// `diff-cmd` (no `diff` subcommand): a GNU diff option such as `-u`, `-L` or `-x`.
pub(crate) fn looks_like_gnu_diff(args: &[OsString]) -> bool {
    let Some(first) = args.first() else {
        return false;
    };
    let text = first.to_string_lossy();
    let name = text.split('=').next().unwrap_or(&text);
    matches!(
        name,
        "-u" | "--unified"
            | "-U"
            | "-L"
            | "--label"
            | "-x"
            | "--extensions"
            | "-w"
            | "--ignore-all-space"
            | "-b"
            | "--ignore-space-change"
            | "-B"
            | "--ignore-blank-lines"
            | "-N"
            | "--new-file"
            | "-a"
            | "--text"
            | "-p"
            | "--show-c-function"
            | "-q"
            | "--brief"
            | "-r"
            | "--recursive"
            | "-E"
            | "--ignore-tab-expansion"
            | "-Z"
            | "--ignore-trailing-space"
            | "-I"
            | "--ignore-matching-lines"
            | "-F"
            | "--show-function-line"
            | "-d"
            | "--minimal"
            | "--tab-only"
            | "--width"
            | "--color"
    )
}

/// Parses the arguments after `diff` (or the whole top-level argument list when
/// `direct` is true, i.e. Subversion's bare `diff-cmd` invocation).
pub(crate) fn parse(args: &[OsString], direct: bool) -> Result<Request, String> {
    let mut positionals: Vec<OsString> = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    let mut width = DEFAULT_WIDTH;
    let mut color: Option<ColorChoice> = None;
    let mut tab_only = false;
    let mut after_double_dash = false;
    let mut index = 0_usize;
    while let Some(arg) = args.get(index) {
        index = index.saturating_add(1);
        let text = arg.to_string_lossy();
        if after_double_dash {
            positionals.push(arg.clone());
            continue;
        }
        if text == "--" {
            after_double_dash = true;
            continue;
        }
        if text == "--tab-only" {
            tab_only = true;
            continue;
        }
        if let Some(value) = text.strip_prefix("--width=") {
            width = parse_width(value)?;
            continue;
        }
        if text == "--width" {
            let value = args
                .get(index)
                .ok_or_else(|| "--width needs a number".to_owned())?;
            index = index.saturating_add(1);
            width = parse_width(&value.to_string_lossy())?;
            continue;
        }
        if let Some(value) = text.strip_prefix("--color=") {
            color = Some(parse_color(value)?);
            continue;
        }
        if text == "--color" {
            let value = args
                .get(index)
                .ok_or_else(|| "--color needs auto, always or never".to_owned())?;
            index = index.saturating_add(1);
            color = Some(parse_color(&value.to_string_lossy())?);
            continue;
        }
        if let Some(value) = text.strip_prefix("--label=") {
            labels.push(value.to_owned());
            continue;
        }
        if let Some(value) = text.strip_prefix("-L")
            && !text.starts_with("--")
            && !value.is_empty()
        {
            labels.push(value.to_owned());
            continue;
        }
        if text == "-L" || text == "--label" {
            let Some(value) = args.get(index) else {
                return Err(format!("{text} needs a label"));
            };
            index = index.saturating_add(1);
            labels.push(value.to_string_lossy().into_owned());
            continue;
        }
        if text == "-x"
            || text == "--extensions"
            || text == "-I"
            || text == "--ignore-matching-lines"
            || text == "-F"
            || text == "--show-function-line"
        {
            // GNU options with an argument; Subversion may pass `-x` or extension flags.
            // Their values are accepted and ignored.
            if args.get(index).is_some() {
                index = index.saturating_add(1);
            }
            continue;
        }
        if text.starts_with('-') && text != "-" {
            // Other GNU diff flags (`-u`, `--unified`, `-w`, `-N`, ...) are accepted and
            // ignored.
            continue;
        }
        positionals.push(arg.clone());
    }

    if positionals.len() == 7 && is_git_form(&positionals) {
        return Ok(parse_git_form(&positionals, labels, width, color, tab_only));
    }
    match positionals.len() {
        1 if !direct => {
            let Some(path) = positionals.first() else {
                return Err("expected a path".to_owned());
            };
            Ok(Request::Unmerged {
                path: PathBuf::from(path),
                color: color.unwrap_or(ColorChoice::Never),
            })
        }
        2 => {
            let mut iter = positionals.into_iter();
            let Some(old_arg) = iter.next() else {
                return Err("expected two files".to_owned());
            };
            let Some(new_arg) = iter.next() else {
                return Err("expected two files".to_owned());
            };
            let old_path = PathBuf::from(old_arg);
            let new_path = PathBuf::from(new_arg);
            let default_color = if direct {
                ColorChoice::Never
            } else {
                ColorChoice::Auto
            };
            let old_label = labels
                .first()
                .cloned()
                .unwrap_or_else(|| old_path.display().to_string());
            let new_label = labels
                .get(1)
                .cloned()
                .unwrap_or_else(|| new_path.display().to_string());
            Ok(Request::Compare {
                old: Side::File(old_path),
                new: Side::File(new_path),
                old_label,
                new_label,
                width,
                color: color.unwrap_or(default_color),
                git_form: false,
                tab_only,
            })
        }
        _ => Err("expected two files, or git's seven external-diff arguments".to_owned()),
    }
}

fn parse_width(text: &str) -> Result<usize, String> {
    let width: usize = text
        .parse()
        .map_err(|_| format!("invalid width \"{text}\""))?;
    if width == 0 {
        return Err("width must be at least 1".to_owned());
    }
    Ok(width)
}

fn parse_color(text: &str) -> Result<ColorChoice, String> {
    ColorChoice::parse(text)
        .ok_or_else(|| format!("invalid --color \"{text}\" (expected auto, always or never)"))
}

/// Git's seven arguments: `path old-file old-hex old-mode new-file new-hex new-mode`.
fn is_git_form(args: &[OsString]) -> bool {
    let Some(path) = args.first() else {
        return false;
    };
    if path.is_empty() {
        return false;
    }
    let get = |index: usize| -> Option<String> {
        args.get(index)
            .map(|arg| arg.to_string_lossy().into_owned())
    };
    let (Some(old_hex), Some(old_mode), Some(new_hex), Some(new_mode)) =
        (get(2), get(3), get(5), get(6))
    else {
        return false;
    };
    is_hex_shape(&old_hex)
        && is_mode_shape(&old_mode)
        && is_hex_shape(&new_hex)
        && is_mode_shape(&new_mode)
}

fn is_hex_shape(text: &str) -> bool {
    if text == "." {
        return true;
    }
    if text.len() != 40 && text.len() != 64 {
        return false;
    }
    text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_mode_shape(text: &str) -> bool {
    if text == "." {
        return true;
    }
    text.len() == 6 && text.bytes().all(|byte| matches!(byte, b'0'..=b'7'))
}

/// Git's empty blob (the content hash of an empty file), accepted as an added/removed
/// side when git passes it in place of a content letter.
const GIT_EMPTY_BLOB: &str = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";

fn git_side(path: &OsString, hex: Option<String>) -> Side {
    let path_text = path.to_string_lossy();
    if path_text == "/dev/null" || path_text.is_empty() {
        return Side::Missing;
    }
    // Git passes the empty blob's hash for an added or removed empty file; when the helper
    // file is not there, the side is the missing (empty) side.
    if !PathBuf::from(path).exists() && hex.as_deref() == Some(GIT_EMPTY_BLOB) {
        return Side::Missing;
    }
    Side::File(PathBuf::from(path))
}

fn parse_git_form(
    args: &[OsString],
    labels: Vec<String>,
    width: usize,
    color: Option<ColorChoice>,
    tab_only: bool,
) -> Request {
    let get = |index: usize| -> Option<&OsString> { args.get(index) };
    let path_text = get(0)
        .map(|arg| arg.to_string_lossy().into_owned())
        .unwrap_or_default();
    let old_file = get(1).cloned().unwrap_or_default();
    let old_hex = get(2).map(|arg| arg.to_string_lossy().into_owned());
    let new_file = get(4).cloned().unwrap_or_default();
    let new_hex = get(5).map(|arg| arg.to_string_lossy().into_owned());
    let old = git_side(&old_file, old_hex);
    let new = git_side(&new_file, new_hex);
    let old_label = labels
        .first()
        .cloned()
        .unwrap_or_else(|| format!("{path_text} (old)"));
    let new_label = labels
        .get(1)
        .cloned()
        .unwrap_or_else(|| format!("{path_text} (new)"));
    Request::Compare {
        old,
        new,
        old_label,
        new_label,
        width,
        color: color.unwrap_or(ColorChoice::Never),
        git_form: true,
        tab_only,
    }
}

#[cfg(test)]
mod tests;
