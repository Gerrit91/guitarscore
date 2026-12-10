//! `gscore-cli update`: the helper that finishes a staged update after the app exits.
//!
//! The app stages and verifies the new files and writes the journal; on Windows it starts
//! this command with a pipe on stdin and exits, because the running `guitarscore.exe` is
//! locked until then. The helper waits for the pipe to close, swaps the files, and starts
//! the new version. `--rollback` restores the previous files from `.old` instead.

use std::path::Path;

use crate::CliError;

/// Runs the helper. Exactly one of `apply` and `rollback` must be set.
pub(crate) fn run(
    apply: bool,
    rollback: bool,
    wait_stdin: bool,
    journal: &Path,
) -> Result<String, CliError> {
    match (apply, rollback) {
        (true, false) => {
            if wait_stdin {
                gscore_update::apply_after_stdin_close(journal)
            } else {
                gscore_update::apply(journal).and_then(|entry| gscore_update::start_new(&entry))
            }
            .map_err(|error| CliError::Failed(format!("the update was not applied: {error}")))?;
            Ok("The update was applied and the new version started.\n".to_owned())
        }
        (false, true) => {
            if wait_stdin {
                gscore_update::rollback_after_stdin_close(journal)
            } else {
                gscore_update::rollback_after_exit(journal)
                    .and_then(|entry| gscore_update::start_new(&entry))
            }
            .map_err(|error| {
                CliError::Failed(format!("the update was not rolled back: {error}"))
            })?;
            Ok("The previous version was restored and started.\n".to_owned())
        }
        _ => Err(CliError::Usage(
            "give exactly one of --apply or --rollback\n".to_owned(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_one_action_is_required() {
        let journal = Path::new("/nonexistent/update-journal.json");
        assert!(matches!(
            run(false, false, false, journal),
            Err(CliError::Usage(_))
        ));
        assert!(matches!(
            run(true, true, false, journal),
            Err(CliError::Usage(_))
        ));
        assert!(matches!(
            run(true, false, false, journal),
            Err(CliError::Failed(_))
        ));
    }
}
