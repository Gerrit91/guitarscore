//! `guitarscore-plugin-host`: runs one CLAP plugin for GuitarScore, apart from the app, so a
//! plugin that crashes or hangs takes only this process down (M24, design note
//! `docs/milestones/m24-design-plugin-hosting.md`). Started by the app, which talks to it on stdin
//! and stdout; not meant to be run by hand. (The app itself serves the same with `--plugin-host`.)

// A binary target sees all of its package's dependencies (and, built as a test target, its
// dev dependencies); this thin wrapper uses only the library. Without these the pinned
// toolchain's `unused_crate_dependencies` lint fails CI (`-D warnings`).
use clack_extensions as _;
use clack_host as _;
#[cfg(test)]
use clack_plugin as _;
use thiserror as _;

use std::io::{BufReader, BufWriter, Write as _};

fn main() {
    if std::env::args().nth(1).as_deref() == Some(gscore_plugin::remote::WIRE_ID_FLAG) {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "{}", gscore_plugin::remote::wire_id());
        return;
    }
    let input = BufReader::new(std::io::stdin());
    let output = BufWriter::new(std::io::stdout());
    let code = gscore_plugin::serve(input, output);
    std::process::exit(code);
}
