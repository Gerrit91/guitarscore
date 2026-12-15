//! Finds and loads the GTK host (`libgscore_gtk.so`) beside the running app.
//!
//! The desktop binary asks this crate before it builds eframe's window (Linux only). The
//! GTK host draws the same app into a GTK 4 window and is the future home of the video;
//! when it is absent, or `GSCORE_NO_GTK=1` asks for it, the app keeps today's eframe
//! window. A missing GTK 4 or WebKitGTK makes `dlopen` fail, which is the same fallback.
//!
//! This is the workspace's small unsafe exception (approved 2026-12-05,
//! `docs/milestones/m27-plan-gtk-video.md`): `libloading` is unsafe, and everything else here is
//! safe Rust. Nothing in this crate panics when the library is missing or broken.

#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The shared library's name, as a release tarball and a development build place it.
#[cfg(target_os = "linux")]
const LIBRARY_NAME: &str = "libgscore_gtk.so";
#[cfg(target_os = "macos")]
const LIBRARY_NAME: &str = "libgscore_gtk.dylib";
#[cfg(windows)]
const LIBRARY_NAME: &str = "gscore_gtk.dll";

/// The entry point the GTK library exports.
const ENTRY_POINT: &[u8] = b"gscore_gtk_run\0";
/// The build version the GTK library was compiled from.
const VERSION_POINT: &[u8] = b"gscore_gtk_version\0";

/// What asking the GTK host to run produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// No usable library, or it was switched off: start the eframe window.
    Unavailable,
    /// The GTK host ran the whole app; the process exits with this code. `0` is a clean
    /// quit, `1` a real failure.
    Ran(i32),
}

/// The type of the GTK library's C entry point.
type RunFn = unsafe extern "C" fn(argc: c_int, argv: *const *const c_char) -> c_int;
/// The type of the library's build-version entry point.
type VersionFn = unsafe extern "C" fn() -> *const c_char;

/// Why the last [`try_run`] did not use the GTK host, for the eframe path's log line.
static REASON: OnceLock<String> = OnceLock::new();

/// Tries to run the app in the GTK host.
///
/// Finds the library (`GSCORE_GTK_LIB`, else beside [`std::env::current_exe`]), loads it
/// and calls its C entry point with the process arguments. Returns [`Outcome::Unavailable`]
/// when the library is switched off, missing or cannot be loaded; the caller then starts
/// eframe exactly as before.
pub fn try_run() -> Outcome {
    if disabled() {
        note("GSCORE_NO_GTK=1 asks for the eframe window");
        return Outcome::Unavailable;
    }
    let Some(path) = chosen_path() else {
        note(
            "no libgscore_gtk.so found beside the app (or at GSCORE_GTK_LIB); build it with \
             `cargo build -p gscore-gtk` or run `cargo xtask gtk` (`cargo gui` does both)",
        );
        return Outcome::Unavailable;
    };
    // SAFETY: loading a shared library runs its initializers. They are ours (the GTK
    // host), and the whole path is optional: an error is the eframe fallback.
    let library = match unsafe { libloading::Library::new(&path) } {
        Ok(library) => library,
        Err(error) => {
            note(&format!("cannot load {}: {error}", path.display()));
            return Outcome::Unavailable;
        }
    };
    // A `cdylib` built before the app's current commit embeds an older copy of the whole
    // app: running it silently undoes recent fixes (keys, input, the strip). Ask the
    // library which build it is and refuse a mismatch; `cargo gui` builds both together.
    // SAFETY: the symbol, when present, is our `extern "C" fn() -> *const c_char`
    // (the GTK crate's `gscore_gtk_version`).
    let version: libloading::Symbol<'_, VersionFn> = match unsafe { library.get(VERSION_POINT) } {
        Ok(version) => version,
        Err(_) => {
            note(&format!(
                "{} is too old to say which build it is; rebuild it with `cargo gui`",
                path.display()
            ));
            return Outcome::Unavailable;
        }
    };
    // SAFETY: the symbol returns a NUL-terminated static string, as `gscore_gtk_version`
    // documents; a null pointer means the library has no usable version.
    let built = unsafe {
        let pointer = version();
        (!pointer.is_null()).then(|| CStr::from_ptr(pointer).to_string_lossy().into_owned())
    };
    if let Err(why) = check_version(built.as_deref(), gscore_version::VERSION) {
        note(&format!(
            "{}: {why}; rebuild it with `cargo gui`",
            path.display()
        ));
        return Outcome::Unavailable;
    }
    // SAFETY: the symbol, when present, is our `extern "C" fn(c_int, *const *const
    // c_char) -> c_int` (the GTK crate's `gscore_gtk_run`).
    let run: libloading::Symbol<'_, RunFn> = match unsafe { library.get(ENTRY_POINT) } {
        Ok(run) => run,
        Err(error) => {
            note(&format!(
                "{} has no gscore_gtk_run: {error}",
                path.display()
            ));
            return Outcome::Unavailable;
        }
    };
    // The library's entry point parses the same arguments the binary would. Passing them
    // on keeps `guitarscore --help`, `--control` and a file name working in GTK too.
    let arguments = match Arguments::from_env() {
        Ok(arguments) => arguments,
        Err(error) => {
            note(&format!("cannot pass the command line to GTK: {error}"));
            return Outcome::Unavailable;
        }
    };
    let pointer = arguments.pointer();
    let argc = arguments.len();
    // A panic must not unwind into the C boundary. The GTK crate catches its own panics
    // too; this is the outer guard for a broken library.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: the signature matches the entry point; the pointers stay valid for the
        // call (the `Arguments` above is alive and owns them).
        unsafe { run(argc, pointer) }
    }));
    // Keep the library loaded for the rest of the process: GTK and GLib keep threads and
    // destructors that refer to it after `run` returns, and unloading now could crash the
    // exit. Leaking one library is the safe choice.
    std::mem::forget(library);
    match result {
        Ok(code) => Outcome::Ran(code),
        Err(_) => {
            note("the GTK host panicked; reporting a failure");
            Outcome::Ran(1)
        }
    }
}

/// Whether `GSCORE_NO_GTK=1` asks for the eframe window.
pub fn disabled() -> bool {
    std::env::var_os("GSCORE_NO_GTK").is_some_and(|value| value == "1")
}

/// Why the last [`try_run`] left the eframe path to run, when there is a reason.
pub fn last_reason() -> Option<&'static str> {
    REASON.get().map(String::as_str)
}

fn note(reason: &str) {
    // The logger is not installed yet (the GTK host installs it itself); standard error
    // is the one channel that always works here. The eframe path repeats it in the log.
    eprintln!("guitarscore: GTK host not used: {reason}");
    let _ = REASON.set(reason.to_owned());
}

fn chosen_path() -> Option<PathBuf> {
    let explicit = std::env::var_os("GSCORE_GTK_LIB").map(PathBuf::from);
    let exe = std::env::current_exe().ok();
    resolve(explicit, exe.as_deref(), disabled())
}

/// Whether the host's build version matches this app's. A library without one is refused:
/// it predates the check and may be from any commit.
fn check_version(built: Option<&str>, app: &str) -> Result<(), String> {
    let Some(built) = built else {
        return Err("it does not report a build version".to_owned());
    };
    if built == app {
        Ok(())
    } else {
        Err(format!("it was built for {built}, but this app is {app}"))
    }
}

/// The pure part of [`chosen_path`], for tests: the explicit path (even when it is wrong,
/// so the error names it), else the library beside the executable, if it exists.
fn resolve(explicit: Option<PathBuf>, exe: Option<&Path>, disabled: bool) -> Option<PathBuf> {
    if disabled {
        return None;
    }
    if let Some(path) = explicit {
        return Some(path);
    }
    let beside = exe?.parent()?.join(LIBRARY_NAME);
    beside.is_file().then_some(beside)
}

/// The process arguments as NUL-terminated strings, for the C entry point.
struct Arguments {
    /// Owns the bytes the pointers point into; kept alive for the call.
    _strings: Vec<CString>,
    pointers: Vec<*const c_char>,
}

impl Arguments {
    fn from_env() -> Result<Self, String> {
        let mut strings = Vec::new();
        for argument in std::env::args_os() {
            let text = argument
                .into_string()
                .map_err(|_| "an argument is not valid UTF-8".to_owned())?;
            let string =
                CString::new(text).map_err(|_| "an argument contains a NUL byte".to_owned())?;
            strings.push(string);
        }
        Ok(Self::from_strings(strings))
    }

    fn from_strings(strings: Vec<CString>) -> Self {
        let pointers = strings.iter().map(|string| string.as_ptr()).collect();
        Self {
            _strings: strings,
            pointers,
        }
    }

    fn len(&self) -> c_int {
        c_int::try_from(self.pointers.len()).unwrap_or(0)
    }

    fn pointer(&self) -> *const *const c_char {
        if self.pointers.is_empty() {
            std::ptr::null()
        } else {
            self.pointers.as_ptr()
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn the_explicit_library_wins() {
        let explicit = PathBuf::from("/opt/guitarscore/libgscore_gtk.so");
        assert_eq!(
            resolve(
                Some(explicit.clone()),
                Some(Path::new("/usr/bin/guitarscore")),
                false
            ),
            Some(explicit)
        );
    }

    #[test]
    fn the_library_beside_the_app_is_found_when_it_exists() {
        let exe = std::env::current_exe().unwrap();
        let beside = exe.parent().unwrap().join(LIBRARY_NAME);
        assert_eq!(
            resolve(None, Some(&exe), false),
            beside.is_file().then_some(beside)
        );
    }

    #[test]
    fn switching_it_off_and_a_missing_library_are_not_an_error() {
        assert_eq!(
            resolve(None, Some(Path::new("/usr/bin/guitarscore")), true),
            None
        );
        assert_eq!(
            resolve(None, Some(Path::new("/nonexistent/guitarscore")), false),
            None
        );
        assert_eq!(resolve(None, None, false), None);
    }

    #[test]
    fn a_host_library_from_another_build_is_refused() {
        assert!(check_version(Some("v0.4.1-146-gabc"), "v0.4.1-146-gabc").is_ok());
        let stale = check_version(Some("v0.4.1-140-gdef"), "v0.4.1-146-gabc").unwrap_err();
        assert!(stale.contains("v0.4.1-140-gdef"), "{stale}");
        assert!(stale.contains("v0.4.1-146-gabc"), "{stale}");
        assert!(check_version(None, "v0.4.1-146-gabc").is_err());
    }

    #[test]
    fn arguments_are_passed_as_nul_terminated_pointers() {
        let arguments = Arguments::from_strings(vec![
            CString::new("guitarscore").unwrap(),
            CString::new("song.gp").unwrap(),
        ]);
        assert_eq!(arguments.len(), 2);
        assert!(!arguments.pointer().is_null());
        let empty = Arguments::from_strings(Vec::new());
        assert_eq!(empty.len(), 0);
        assert!(empty.pointer().is_null());
    }
}
