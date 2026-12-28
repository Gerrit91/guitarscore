//! `cargo xtask mac-app OUT [--version V]` (on macOS): builds the app for Apple Silicon and
//! Intel and puts it together as `OUT/GuitarScore.app`, one bundle for both.
//!
//! ```text
//! GuitarScore.app/Contents/
//!   Info.plist
//!   MacOS/guitarscore, gscore-cli
//!   Resources/guitarscore.icns, FluidR3_GM.sf2 (when given)
//! ```
//!
//! Its programs and then the bundle are signed ad hoc at the end (Apple Silicon runs only
//! signed code).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::TaskResult;
use crate::cmd;

const TARGETS: [&str; 2] = ["aarch64-apple-darwin", "x86_64-apple-darwin"];
const APP: &str = "GuitarScore";
const IDENTIFIER: &str = "org.guitarscore.app";
pub(crate) fn run(root: &Path, args: &[String]) -> TaskResult {
    let options = parse(args)?;
    for target in TARGETS {
        for (package, bin) in [("gscore-app", "guitarscore"), ("gscore-cli", "gscore-cli")] {
            cmd::run_status(
                &cmd::cargo(),
                &[
                    "build",
                    "--release",
                    "--target",
                    target,
                    "--package",
                    package,
                    "--bin",
                    bin,
                ],
                root,
            )?;
        }
    }
    let app = options.out.join(format!("{APP}.app"));
    if app.exists() {
        std::fs::remove_dir_all(&app)
            .map_err(|e| format!("cannot remove {}: {e}", app.display()))?;
    }
    let contents = app.join("Contents");
    for dir in ["MacOS", "Resources"] {
        mkdir(&contents.join(dir))?;
    }
    let built =
        |target: &str, bin: &str| root.join("target").join(target).join("release").join(bin);
    for bin in ["guitarscore", "gscore-cli"] {
        lipo(
            &[built(TARGETS[0], bin), built(TARGETS[1], bin)],
            &contents.join("MacOS").join(bin),
        )?;
    }
    if let Some(soundfont) = &options.soundfont {
        // In Resources, not MacOS: everything in MacOS must be signed code.
        copy(
            soundfont,
            &contents.join("Resources").join("FluidR3_GM.sf2"),
        )?;
    }
    // The recorded drum kits, each with its license.
    let kits = contents.join("Resources").join("drum-kits");
    mkdir(&kits)?;
    for file in std::fs::read_dir(root.join("assets/drum-kits"))
        .map_err(|e| format!("cannot read the drum kits: {e}"))?
        .filter_map(Result::ok)
    {
        copy(&file.path(), &kits.join(file.file_name()))?;
    }
    write(
        &contents.join("Info.plist"),
        &info_plist("guitarscore", IDENTIFIER, APP, &options.version),
    )?;
    icon(root, &contents.join("Resources"))?;

    let os = OsStr::new;
    // Signing the bundle seals only its main executable: any other program in
    // `Contents/MacOS` (the command-line tool) must be signed first, or the bundle's
    // signature fails with "code object is not signed at all".
    for bin in ["gscore-cli", "guitarscore"] {
        let path = contents.join("MacOS").join(bin);
        tool(
            "codesign",
            &[os("--force"), os("--sign"), os("-"), path.as_os_str()],
        )?;
    }
    tool(
        "codesign",
        &[os("--force"), os("--sign"), os("-"), app.as_os_str()],
    )?;
    println!("mac-app: {}", app.display());
    Ok(())
}

#[derive(Debug)]
struct Options {
    out: PathBuf,
    version: String,
    soundfont: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let usage = "usage: cargo xtask mac-app OUT [--version V] [--soundfont FILE]";
    let mut out = None;
    let mut version = "0.0.0".to_owned();
    let mut soundfont = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" => version = args.next().ok_or(usage)?.trim_start_matches('v').to_owned(),
            "--soundfont" => soundfont = Some(PathBuf::from(args.next().ok_or(usage)?)),
            other if other.starts_with('-') => {
                return Err(format!("{usage}\nunknown option {other:?}"));
            }
            other if out.is_none() => out = Some(PathBuf::from(other)),
            other => return Err(format!("{usage}\nunexpected argument {other:?}")),
        }
    }
    Ok(Options {
        out: out.ok_or(usage)?,
        version,
        soundfont,
    })
}

/// The app's `Info.plist`.
fn info_plist(executable: &str, identifier: &str, name: &str, version: &str) -> String {
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let entries = [
        (
            "CFBundleDevelopmentRegion",
            "<string>en</string>".to_owned(),
        ),
        (
            "CFBundleExecutable",
            format!("<string>{}</string>", escape(executable)),
        ),
        (
            "CFBundleIdentifier",
            format!("<string>{}</string>", escape(identifier)),
        ),
        (
            "CFBundleInfoDictionaryVersion",
            "<string>6.0</string>".to_owned(),
        ),
        ("CFBundleName", format!("<string>{}</string>", escape(name))),
        (
            "CFBundleDisplayName",
            format!("<string>{}</string>", escape(name)),
        ),
        ("CFBundlePackageType", "<string>APPL</string>".to_owned()),
        (
            "CFBundleShortVersionString",
            format!("<string>{}</string>", escape(version)),
        ),
        (
            "CFBundleVersion",
            format!("<string>{}</string>", escape(version)),
        ),
        ("LSMinimumSystemVersion", "<string>12.0</string>".to_owned()),
        ("NSHighResolutionCapable", "<true/>".to_owned()),
        ("NSSupportsAutomaticGraphicsSwitching", "<true/>".to_owned()),
        (
            "CFBundleIconFile",
            "<string>guitarscore</string>".to_owned(),
        ),
        (
            "NSMicrophoneUsageDescription",
            "<string>GuitarScore uses the audio input you choose to tune your instrument and, when you unmute the monitor, to let you hear it. Nothing is recorded.</string>"
                .to_owned(),
        ),
    ];
    let body: String = entries
        .iter()
        .map(|(key, value)| format!("\t<key>{key}</key>\n\t{value}\n"))
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n{body}</dict>\n</plist>\n"
    )
}

/// `guitarscore.icns` from the PNG icon (macOS's `sips` and `iconutil`).
fn icon(root: &Path, resources: &Path) -> TaskResult {
    let png = root.join("packaging").join("guitarscore.png");
    let set = resources.join("guitarscore.iconset");
    mkdir(&set)?;
    for size in [16_u32, 32, 64, 128, 256] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let pixels = (size * scale).to_string();
            let name = format!("icon_{size}x{size}{suffix}.png");
            let out = set.join(name);
            let os = OsStr::new;
            tool(
                "sips",
                &[
                    os("-z"),
                    os(&pixels),
                    os(&pixels),
                    png.as_os_str(),
                    os("--out"),
                    out.as_os_str(),
                ],
            )?;
        }
    }
    let icns = resources.join("guitarscore.icns");
    let os = OsStr::new;
    tool(
        "iconutil",
        &[
            os("-c"),
            os("icns"),
            set.as_os_str(),
            os("-o"),
            icns.as_os_str(),
        ],
    )?;
    std::fs::remove_dir_all(&set).map_err(|e| format!("cannot remove {}: {e}", set.display()))
}

fn lipo(inputs: &[PathBuf], output: &Path) -> TaskResult {
    let mut args = vec![OsStr::new("-create")];
    args.extend(inputs.iter().map(|input| input.as_os_str()));
    args.extend([OsStr::new("-output"), output.as_os_str()]);
    tool("lipo", &args)
}

fn tool(program: &str, args: &[&OsStr]) -> TaskResult {
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} failed ({status})"))
    }
}

fn mkdir(path: &Path) -> TaskResult {
    std::fs::create_dir_all(path).map_err(|e| format!("cannot create {}: {e}", path.display()))
}

fn copy(from: &Path, to: &Path) -> TaskResult {
    std::fs::copy(from, to)
        .map(|_| ())
        .map_err(|e| format!("cannot copy {} to {}: {e}", from.display(), to.display()))
}

fn write(path: &Path, text: &str) -> TaskResult {
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plist_names_the_program_and_its_icon() {
        let app = info_plist("guitarscore", IDENTIFIER, APP, "0.5.0");
        assert!(app.contains("<string>guitarscore</string>"));
        assert!(app.contains("<key>CFBundleIconFile</key>"));
        assert!(!app.contains("LSUIElement"));
    }

    #[test]
    fn the_version_loses_its_v() {
        let options = parse(&["out".into(), "--version".into(), "v0.5.0".into()]).unwrap();
        assert_eq!(options.version, "0.5.0");
        assert!(parse(&[]).is_err());
    }
}
