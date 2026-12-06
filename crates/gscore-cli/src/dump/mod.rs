//! `dump`: print a song's string tracks as ASCII tablature. The layout itself lives in
//! `gscore_layout::ascii_tab`, shared with the app's File › Export › ASCII tab.

use std::path::Path;

use gscore_model::TrackIndex;

use crate::CliError;

pub(crate) use gscore_layout::ascii_tab::{Annotation, Symbol};

/// Reads the file at `path` and returns its tablature. `track` is 1-based; `None` dumps all
/// tracks. `width` is the maximum line length before wrapping.
pub(crate) fn run(path: &Path, track: Option<usize>, width: usize) -> Result<String, CliError> {
    let imported = crate::input::read_song(path)?;
    let selected = match track {
        None => None,
        Some(number) => {
            let index = number
                .checked_sub(1)
                .map(TrackIndex::new)
                .filter(|&i| imported.song.track(i).is_some())
                .ok_or_else(|| {
                    CliError::Usage(format!(
                        "track {number} does not exist; the song has {} track(s)\n",
                        imported.song.track_count()
                    ))
                })?;
            Some(index)
        }
    };
    gscore_layout::ascii_tab::render(&imported.song, selected, width)
        .map_err(|e| CliError::Failed(format!("cannot dump {}: {e}", path.display())))
}
