//! `gscore-cli merge BASE MINE THEIRS [-o OUT] [--path P]`: three-way merge of two songs
//! that changed from a common base. Writes the merged song to OUT (default MINE) and exits
//! 0 when clean, 1 when conflicts kept mine's side, 2 on an error. `--no-backup` writes no
//! `.bak` (git's merge driver).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use gscore_model::{ConflictKind, MergeConflict, Song};
use gscore_session::{Backup, FileFormat, SaveOptions};
use gscore_sound_state::{MergeChoices, MergedSong, merge_all};

use crate::{CliError, CliOutput};

fn read(path: &Path) -> Result<Song, CliError> {
    gscore_session::open(path)
        .map(|imported| imported.song)
        .map_err(|error| CliError::Diff(format!("cannot read {}: {error}", path.display())))
}

fn describe_conflict(conflict: &MergeConflict) -> String {
    format!(
        "  {} [{}]: {}",
        conflict.location,
        kind_name(conflict.kind),
        conflict.detail
    )
}

fn kind_name(kind: ConflictKind) -> &'static str {
    match kind {
        ConflictKind::SongField => "song",
        ConflictKind::BarHeader => "bar header",
        ConflictKind::BarRhythm => "bar rhythm",
        ConflictKind::Beat => "beat",
        ConflictKind::BarStructure => "bar",
        ConflictKind::TrackStructure => "track",
        ConflictKind::TrackField => "track field",
        ConflictKind::SoundTrack => "sound",
        ConflictKind::Buses => "mixer buses",
        ConflictKind::Master => "master chain",
        ConflictKind::SoundBlock => "sound block",
    }
}

/// Merges two songs against their base and writes `output` (or `mine` when no output is
/// given) with the `backup` rule. With conflicts, mine's side is kept there and the exit
/// code is 1.
pub(crate) fn run(
    base_path: &Path,
    mine_path: &Path,
    theirs_path: &Path,
    output: Option<&Path>,
    display_path: Option<&str>,
    backup: Backup,
) -> Result<CliOutput, CliError> {
    let output = output.map_or_else(|| mine_path.to_path_buf(), Path::to_path_buf);
    let base = read(base_path)?;
    let mine = read(mine_path)?;
    let theirs = read(theirs_path)?;
    let merged = catch_unwind(AssertUnwindSafe(|| {
        merge_all(&base, &mine, &theirs, MergeChoices::default())
    }));
    let Ok(MergedSong { score, sound, song }) = merged else {
        return Err(CliError::Diff(
            "the merge failed unexpectedly; a crash report was written".to_owned(),
        ));
    };
    let conflicts: Vec<&MergeConflict> = score
        .conflicts
        .iter()
        .chain(sound.conflicts.iter())
        .collect();
    let options = SaveOptions {
        format: FileFormat::Gp,
        allow_losses: false,
    };
    let report = gscore_session::save_with_backup(&song, &output, options, backup)
        .map_err(|error| CliError::Diff(format!("cannot write {}: {error}", output.display())))?;
    let mut text = String::new();
    if conflicts.is_empty() {
        text.push_str(&format!("Merged into {}\n", report.path.display()));
        if let Some(backup) = &report.backup {
            text.push_str(&format!("The previous file is in {}\n", backup.display()));
        }
    } else {
        let name = display_path.map_or_else(|| output.display().to_string(), str::to_owned);
        text.push_str(&format!(
            "Conflicts in {name} ({}); mine kept where both sides changed:\n",
            conflicts.len()
        ));
        for conflict in &conflicts {
            text.push_str(&describe_conflict(conflict));
            text.push('\n');
        }
        text.push_str(&format!(
            "Merged with conflicts into {}\n",
            report.path.display()
        ));
        if let Some(backup) = &report.backup {
            text.push_str(&format!("The previous file is in {}\n", backup.display()));
        }
    }
    Ok(CliOutput {
        text,
        exit_code: if conflicts.is_empty() { 0 } else { 1 },
    })
}
