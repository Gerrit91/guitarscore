//! `gscore-cli` binary: thin wrapper around [`gscore_cli::run_cli`].

// The lint checks each target separately; the dependencies are used by the library target.
#![allow(unused_crate_dependencies)]

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    // Started with `--plugin-host`, `gscore-cli` serves plugin requests itself (a host
    // process `gscore-plugin` starts); a release's CLI then needs no second program.
    if std::env::args().nth(1).as_deref() == Some(gscore_plugin::remote::HOST_FLAG) {
        let input = std::io::BufReader::new(std::io::stdin());
        let output = std::io::BufWriter::new(std::io::stdout());
        return ExitCode::from(u8::try_from(gscore_plugin::serve(input, output)).unwrap_or(1));
    }
    gscore_cli::install_crash_reporting();
    let result = gscore_cli::run_cli_status(std::env::args_os().skip(1));
    // The plugin hosts a command started stop together before the CLI ends.
    gscore_plugin::remote::wait_for_stopping_hosts(std::time::Duration::from_secs(4));
    match result {
        Ok(output) => {
            // Ignore write errors (e.g. a closed pipe in `gscore-cli info x | head`).
            let _ = std::io::stdout().write_all(output.text.as_bytes());
            ExitCode::from(output.exit_code)
        }
        Err(err) => {
            let _ = writeln!(std::io::stderr(), "{}", err.to_string().trim_end());
            ExitCode::from(err.exit_code())
        }
    }
}
