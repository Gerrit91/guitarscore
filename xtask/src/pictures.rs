//! `cargo xtask pictures`: the pictures of the README and the manual, taken again.
//!
//! The work lives in `gscore-app` (the `pictures` example), which runs the app offscreen.
//! It starts in the tests' sandbox: no sound, and none of this machine's settings in the
//! pictures.

use std::path::Path;

use crate::{TaskResult, cmd, runner};

pub(crate) fn run(root: &Path, names: &[String], check: bool) -> TaskResult {
    let example = ["--package", "gscore-app", "--example", "pictures"];
    let build = [&["build", "--quiet"][..], &example].concat();
    cmd::run_status(&cmd::cargo(), &build, root)?;
    let place = runner::Place::for_pictures(root);
    place.fresh("homes")?;
    let home = place.home("pictures")?;
    let mut command = place.command(&cmd::cargo(), root, &home);
    command.args(["run", "--quiet"]).args(example).arg("--");
    command.args(names);
    if check {
        command.arg("--check");
    }
    let status = command
        .status()
        .map_err(|e| format!("cannot run the pictures example: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("the pictures were not all taken ({status})"))
    }
}
