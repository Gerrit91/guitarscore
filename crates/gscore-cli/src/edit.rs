//! `edit`: apply command-line edits and save the result safely.

use std::io::Read;
use std::path::Path;

use gscore_edit::{Editor, parse_line};
use gscore_io::FileFormat;
use gscore_session::{SaveOptions, save};
use gscore_sound_state::state::{for_editing, for_saving};

use crate::CliError;
use crate::format_arg::FormatArg;
use crate::report;

/// Largest script file accepted. A script is a batch of short command lines.
const MAX_SCRIPT_BYTES: u64 = 1024 * 1024;

/// Reads `input`, applies `commands` and then the script (if any), and saves to `output`.
pub(crate) fn run(
    input: &Path,
    output: &Path,
    commands: &[String],
    script: Option<&Path>,
    allow_losses: bool,
) -> Result<String, CliError> {
    let imported = crate::input::read_song(input)?;
    let mut editor = Editor::new(for_editing(imported.song));
    let mut applied = 0_usize;

    for (index, text) in commands.iter().enumerate() {
        let at = format!("-c #{}", index.saturating_add(1));
        applied = applied.saturating_add(apply_line(&mut editor, &at, text)?);
    }
    if let Some(path) = script {
        let text = read_script(path)?;
        for (index, line) in text.lines().enumerate() {
            let at = format!("{}:{}", path.display(), index.saturating_add(1));
            applied = applied.saturating_add(apply_line(&mut editor, &at, line)?);
        }
    }
    if applied == 0 {
        return Err(CliError::Usage(
            "nothing to do: pass -c <command> or --script <file>\n".to_owned(),
        ));
    }

    let format: FileFormat = FormatArg::from_path(output)
        .ok_or_else(|| {
            CliError::Usage(format!(
                "cannot tell the format from {}; name the output .gp\n",
                output.display()
            ))
        })?
        .into();
    let (song, state_dropped) = for_saving(editor.song().clone());
    if state_dropped && !allow_losses {
        return Err(CliError::Failed(
            "GuitarScore's own settings of the song are too large for the file; \
             --allow-losses saves without them"
                .to_owned(),
        ));
    }
    let report = save(
        &song,
        output,
        SaveOptions {
            format,
            allow_losses,
        },
    )
    .map_err(|error| report::save_error(output, format, error))?;

    let mut out = format!(
        "Applied {applied} command(s) to {} and saved {} as {format}.\n",
        input.display(),
        report.path.display()
    );
    report::push_save_details(&mut out, &report);
    Ok(out)
}

/// Parses and applies one line; returns 1 when an edit was applied, 0 for a blank/comment
/// line.
fn apply_line(editor: &mut Editor, at: &str, line: &str) -> Result<usize, CliError> {
    match parse_line(line) {
        Ok(Some(command)) => {
            let command = gscore_session::with_sound_settings(editor.song(), command);
            editor
                .execute(command)
                .map_err(|error| CliError::Failed(format!("{at}: {error}")))?;
            Ok(1)
        }
        Ok(None) => Ok(0),
        Err(error) => Err(CliError::Failed(format!("{at}: {error}"))),
    }
}

/// Reads a script file, refusing files larger than [`MAX_SCRIPT_BYTES`]. The read itself is
/// capped too, so a file that grows after the size check cannot make the CLI allocate without
/// bound.
fn read_script(path: &Path) -> Result<String, CliError> {
    let fail = |error: std::io::Error| {
        CliError::Failed(format!("cannot read {}: {error}", path.display()))
    };
    let size = std::fs::metadata(path).map_err(fail)?.len();
    if size > MAX_SCRIPT_BYTES {
        return Err(CliError::Failed(format!(
            "{} is {size} bytes; script files may be at most {MAX_SCRIPT_BYTES}",
            path.display()
        )));
    }
    let file = std::fs::File::open(path).map_err(fail)?;
    let mut text = String::new();
    file.take(MAX_SCRIPT_BYTES.saturating_add(1))
        .read_to_string(&mut text)
        .map_err(fail)?;
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_SCRIPT_BYTES {
        return Err(CliError::Failed(format!(
            "{} grew past the {MAX_SCRIPT_BYTES}-byte script limit while being read",
            path.display()
        )));
    }
    Ok(text)
}
