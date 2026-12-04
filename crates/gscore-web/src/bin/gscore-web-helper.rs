//! `gscore-web-helper`: Chromium's helper processes on macOS (renderer, GPU, network …).
//! There each helper is an app of its own inside `GuitarScore.app/Contents/Frameworks/`,
//! and this small program is their executable (on Linux and Windows the app's own
//! program is started again instead). Run by hand it does nothing.

// The lint checks each target separately; the dependencies are used by the library.
#![allow(unused_crate_dependencies)]

fn main() -> std::process::ExitCode {
    match gscore_web::run_helper_process() {
        Some(code) => std::process::ExitCode::from(u8::try_from(code).unwrap_or(1)),
        None => {
            eprintln!("gscore-web-helper: started by GuitarScore's video window only");
            std::process::ExitCode::from(2)
        }
    }
}
