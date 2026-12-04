//! `cargo xtask cef-files DEST [--target TRIPLE]`: copies the Chromium files the desktop
//! app's video window needs at run time (`gscore-web`) into `DEST`, the folder the release
//! puts `guitarscore` in (Linux and Windows; the program looks for them beside itself).
//!
//! The `cef` crate downloads CEF's "minimal" distribution while building. Of it only the
//! run-time files are taken, and of those only what the app uses, to keep the download
//! small:
//!
//! - no headers, build files or import libraries, and no sandbox helper (the app runs
//!   Chromium without its sandbox: it shows only YouTube's player page);
//! - one language, `locales/en-US.pak` (the app sets the locale; the other 219 are ~50 MB);
//! - `libcef.so` without its debug symbols (1.5 GB down to under 300 MB);
//! - `CREDITS.html`, Chromium's licence notices, as `chromium-credits.html`.

use std::path::{Path, PathBuf};

use crate::TaskResult;
use crate::cmd;

/// Files of the distribution's top folder that are not needed at run time.
const SKIPPED: &[&str] = &[
    "CMakeLists.txt",
    "archive.json",
    "README.txt",
    "LICENSE.txt",
    "chrome-sandbox",
    "bootstrap.exe",
    "bootstrapc.exe",
    "libcef.lib",
    "cef_sandbox.lib",
];

/// The one locale shipped.
const LOCALE: &str = "en-US.pak";

pub(crate) fn run(root: &Path, args: &[String]) -> TaskResult {
    let (dest, target) = parse(args)?;
    let source = cef_dir(root, target.as_deref())?;
    println!("cef-files: from {}", source.display());
    copy_runtime(&source, &dest)?;
    let bytes = folder_bytes(&dest);
    println!(
        "cef-files: {} ({} MB)",
        dest.display(),
        bytes / (1024 * 1024)
    );
    Ok(())
}

fn parse(args: &[String]) -> Result<(PathBuf, Option<String>), String> {
    let mut dest = None;
    let mut target = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--target" => {
                target = Some(args.next().ok_or("--target needs a target triple")?.clone());
            }
            other if other.starts_with('-') => {
                return Err(format!("cef-files: unknown option {other:?}"));
            }
            other if dest.is_none() => dest = Some(PathBuf::from(other)),
            other => return Err(format!("cef-files: unexpected argument {other:?}")),
        }
    }
    let dest = dest.ok_or("usage: cargo xtask cef-files DEST [--target TRIPLE]")?;
    Ok((dest, target))
}

/// The folder the `cef` crate's build put the distribution in, from the release build of
/// `gscore-web` (built here if it is not yet; `CEF_PATH` when that is set).
pub(crate) fn cef_dir(root: &Path, target: Option<&str>) -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("CEF_PATH").filter(|path| !path.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    let mut args = vec![
        "build",
        "--release",
        "--package",
        "gscore-web",
        "--message-format=json",
    ];
    if let Some(target) = target {
        args.extend(["--target", target]);
    }
    let output = cmd::run_capture(&cmd::cargo(), &args, root)?;
    for line in output.lines() {
        let field = |key: &str| crate::cdp::json_string_field(line, key);
        let is_cef_build = field("\"reason\":").as_deref() == Some("build-script-executed")
            && field("\"package_id\":").is_some_and(|id| id.contains("cef-dll-sys"));
        if !is_cef_build {
            continue;
        }
        let Some(out) = field("\"out_dir\":") else {
            continue;
        };
        if let Some(dir) = distribution_in(Path::new(&out)) {
            return Ok(dir);
        }
    }
    Err("cef-files: the cef crate's build did not say where CEF is".to_owned())
}

/// The distribution's folder in the build's output folder (`cef_<os>_<arch>`).
fn distribution_in(out: &Path) -> Option<PathBuf> {
    std::fs::read_dir(out)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.is_dir()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("cef_"))
        })
}

/// Whether a file of the distribution's top folder is shipped.
fn shipped(name: &str) -> bool {
    !SKIPPED.contains(&name) && !name.ends_with(".h") && !name.ends_with(".pdb")
}

fn copy_runtime(source: &Path, dest: &Path) -> TaskResult {
    let io = |what: &str, path: &Path, e: std::io::Error| format!("{what} {}: {e}", path.display());
    std::fs::create_dir_all(dest.join("locales")).map_err(|e| io("cannot create", dest, e))?;
    let entries = std::fs::read_dir(source).map_err(|e| io("cannot read", source, e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !path.is_file() || !shipped(name) {
            continue;
        }
        let to = if name == "CREDITS.html" {
            dest.join("chromium-credits.html")
        } else {
            dest.join(name)
        };
        std::fs::copy(&path, &to).map_err(|e| io("cannot copy", &path, e))?;
        if name == "libcef.so" {
            strip(&to)?;
        }
    }
    let locale = source.join("locales").join(LOCALE);
    std::fs::copy(&locale, dest.join("locales").join(LOCALE))
        .map_err(|e| io("cannot copy", &locale, e))?;
    Ok(())
}

/// Takes the debug symbols out of a Linux library.
fn strip(path: &Path) -> TaskResult {
    let status = std::process::Command::new("strip")
        .arg("--strip-unneeded")
        .arg(path)
        .status()
        .map_err(|e| format!("cannot run strip: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("strip failed on {}", path.display()))
    }
}

fn folder_bytes(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    };
    entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                folder_bytes(&path)
            } else {
                entry.metadata().map(|m| m.len()).unwrap_or(0)
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_run_time_files_are_shipped() {
        for name in [
            "libcef.so",
            "libcef.dll",
            "icudtl.dat",
            "resources.pak",
            "CREDITS.html",
        ] {
            assert!(shipped(name), "{name}");
        }
        for name in [
            "chrome-sandbox",
            "libcef.lib",
            "CMakeLists.txt",
            "cef.pdb",
            "x.h",
        ] {
            assert!(!shipped(name), "{name}");
        }
    }

    #[test]
    fn the_destination_is_required() {
        assert!(parse(&[]).is_err());
        let (dest, target) = parse(&["out".into(), "--target".into(), "t".into()]).unwrap();
        assert_eq!((dest, target.as_deref()), (PathBuf::from("out"), Some("t")));
    }
}
