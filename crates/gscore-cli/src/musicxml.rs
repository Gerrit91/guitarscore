//! The `musicxml` command.

use std::path::Path;

use crate::CliError;

/// Writes `input` as a MusicXML file to `output`.
pub(crate) fn export(input: &Path, output: &Path) -> Result<String, CliError> {
    let named = |end: &str| {
        let extension = output.extension();
        extension.is_some_and(|extension| extension.eq_ignore_ascii_case(end))
    };
    if !named("musicxml") && !named("xml") {
        return Err(CliError::Usage(format!(
            "{} must end in .musicxml or .xml\n",
            output.display()
        )));
    }
    let song = crate::input::read_song(input)?.song;
    let bytes = gscore_io::export_musicxml(&song).map_err(|e| CliError::Failed(e.to_string()))?;
    std::fs::write(output, bytes)
        .map_err(|e| CliError::Failed(format!("cannot write {}: {e}", output.display())))?;
    Ok(format!(
        "Wrote {} ({} track(s), {} measure(s)).\n",
        output.display(),
        song.track_count(),
        song.measure_count()
    ))
}
