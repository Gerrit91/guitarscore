//! `cargo xtask mac-app OUT [--version V]` (on macOS): builds the app for Apple Silicon and
//! Intel and puts it together as `OUT/GuitarScore.app`, one bundle for both.
//!
//! Chromium (the video window, `gscore-web`) runs on macOS only from a bundle:
//!
//! ```text
//! GuitarScore.app/Contents/
//!   Info.plist
//!   MacOS/guitarscore, gscore-cli, FluidR3_GM.sf2 (when given)
//!   Resources/guitarscore.icns
//!   Frameworks/Chromium Embedded Framework.framework
//!   Frameworks/GuitarScore Helper.app, … Helper (GPU).app, (Renderer), (Plugin), (Alerts)
//! ```
//!
//! The helpers' program is `gscore-web-helper`. CEF comes as one download per
//! architecture: the framework of both is joined with `lipo` like the programs. Of its
//! languages only English is kept. The bundle is signed ad hoc at the end (joining and
//! trimming the framework breaks its own signature, which Apple Silicon requires).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::TaskResult;
use crate::cmd;

const TARGETS: [&str; 2] = ["aarch64-apple-darwin", "x86_64-apple-darwin"];
const APP: &str = "GuitarScore";
const IDENTIFIER: &str = "org.guitarscore.app";
const FRAMEWORK: &str = "Chromium Embedded Framework.framework";
/// The helpers Chromium looks for, by the suffix after "GuitarScore Helper".
const HELPERS: [&str; 5] = ["", " (GPU)", " (Renderer)", " (Plugin)", " (Alerts)"];
/// The framework's languages kept (`Resources/<name>.lproj`).
const KEPT_LANGUAGES: &[&str] = &["en.lproj", "en_GB.lproj", "Base.lproj"];

pub(crate) fn run(root: &Path, args: &[String]) -> TaskResult {
    let options = parse(args)?;
    for target in TARGETS {
        for (package, bin) in [
            ("gscore-app", "guitarscore"),
            ("gscore-cli", "gscore-cli"),
            ("gscore-web", "gscore-web-helper"),
        ] {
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
    for dir in ["MacOS", "Resources", "Frameworks"] {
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
        copy(soundfont, &contents.join("MacOS").join("FluidR3_GM.sf2"))?;
    }
    write(
        &contents.join("Info.plist"),
        &info_plist("guitarscore", IDENTIFIER, APP, &options.version, false),
    )?;
    icon(root, &contents.join("Resources"))?;

    // The framework: Apple Silicon's, with Intel's code joined in.
    let cef = [
        crate::cef::cef_dir(root, Some(TARGETS[0]))?,
        crate::cef::cef_dir(root, Some(TARGETS[1]))?,
    ];
    let framework = contents.join("Frameworks").join(FRAMEWORK);
    tool(
        "ditto",
        &[cef[0].join(FRAMEWORK).as_os_str(), framework.as_os_str()],
    )?;
    join_architectures(&cef[1].join(FRAMEWORK), &framework)?;
    trim_languages(&framework.join("Resources"))?;

    // The helpers.
    let helper_bins = [
        built(TARGETS[0], "gscore-web-helper"),
        built(TARGETS[1], "gscore-web-helper"),
    ];
    for suffix in HELPERS {
        let name = format!("{APP} Helper{suffix}");
        let helper = contents
            .join("Frameworks")
            .join(format!("{name}.app"))
            .join("Contents");
        mkdir(&helper.join("MacOS"))?;
        lipo(&helper_bins, &helper.join("MacOS").join(&name))?;
        let id_suffix: String = suffix
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        let identifier = if id_suffix.is_empty() {
            format!("{IDENTIFIER}.helper")
        } else {
            format!("{IDENTIFIER}.helper.{id_suffix}")
        };
        write(
            &helper.join("Info.plist"),
            &info_plist(&name, &identifier, &name, &options.version, true),
        )?;
    }

    let os = OsStr::new;
    tool(
        "codesign",
        &[
            os("--force"),
            os("--deep"),
            os("--sign"),
            os("-"),
            app.as_os_str(),
        ],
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

/// An `Info.plist`; a helper is no app of its own in the Dock (`LSUIElement`).
fn info_plist(
    executable: &str,
    identifier: &str,
    name: &str,
    version: &str,
    helper: bool,
) -> String {
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut entries = vec![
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
    ];
    if helper {
        entries.push(("LSUIElement", "<string>1</string>".to_owned()));
    } else {
        entries.push((
            "CFBundleIconFile",
            "<string>guitarscore</string>".to_owned(),
        ));
        entries.push((
            "NSMicrophoneUsageDescription",
            "<string>GuitarScore records and tunes from the audio input you choose.</string>"
                .to_owned(),
        ));
    }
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

/// Joins `other`'s code into `into` file by file: a program or library in both becomes
/// one for both architectures; a file only `other` has (its own V8 snapshot) is copied.
fn join_architectures(other: &Path, into: &Path) -> TaskResult {
    let entries =
        std::fs::read_dir(other).map_err(|e| format!("cannot read {}: {e}", other.display()))?;
    for entry in entries.flatten() {
        let from = entry.path();
        let to = into.join(entry.file_name());
        let kind =
            std::fs::symlink_metadata(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        if kind.file_type().is_symlink() {
            continue;
        }
        if kind.is_dir() {
            mkdir(&to)?;
            join_architectures(&from, &to)?;
        } else if !to.exists() {
            copy(&from, &to)?;
        } else if is_mach_o(&from) && is_mach_o(&to) {
            let joined = to.with_extension("joined");
            lipo(&[to.clone(), from.clone()], &joined)?;
            std::fs::rename(&joined, &to)
                .map_err(|e| format!("cannot replace {}: {e}", to.display()))?;
        }
    }
    Ok(())
}

/// Whether `path` is a single-architecture Mach-O file (64-bit).
fn is_mach_o(path: &Path) -> bool {
    let mut magic = [0_u8; 4];
    std::fs::File::open(path)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut magic))
        .is_ok()
        && magic == [0xcf, 0xfa, 0xed, 0xfe]
}

/// Removes the framework's languages but English.
fn trim_languages(resources: &Path) -> TaskResult {
    let entries = std::fs::read_dir(resources)
        .map_err(|e| format!("cannot read {}: {e}", resources.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".lproj") && !KEPT_LANGUAGES.contains(&name.as_str()) {
            std::fs::remove_dir_all(entry.path())
                .map_err(|e| format!("cannot remove {name}: {e}"))?;
        }
    }
    Ok(())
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
    fn a_helper_is_no_app_in_the_dock() {
        let helper = info_plist(
            "GuitarScore Helper (GPU)",
            "org.guitarscore.app.helper.gpu",
            "GuitarScore Helper (GPU)",
            "0.5.0",
            true,
        );
        assert!(helper.contains("<key>LSUIElement</key>"));
        assert!(helper.contains("<string>GuitarScore Helper (GPU)</string>"));
        let app = info_plist("guitarscore", IDENTIFIER, APP, "0.5.0", false);
        assert!(!app.contains("LSUIElement"));
        assert!(app.contains("<key>CFBundleIconFile</key>"));
    }

    #[test]
    fn the_version_loses_its_v() {
        let options = parse(&["out".into(), "--version".into(), "v0.5.0".into()]).unwrap();
        assert_eq!(options.version, "0.5.0");
        assert!(parse(&[]).is_err());
    }
}
