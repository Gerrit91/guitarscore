//! Shared by the plugin tests: where `cargo test` built the test plugin.

use std::path::PathBuf;

/// The test plugin's id.
pub(crate) const ID: &str = "org.guitarscore.test.gain";
/// Its gain parameter.
pub(crate) const GAIN: u32 = 1;

/// The test plugin's library: `cargo test` builds the examples into the target folder's
/// `examples`, a few folders above the test binary (how many depends on cargo's layout).
pub(crate) fn library_path() -> PathBuf {
    let name = format!(
        "{}test_plugin{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let exe = std::env::current_exe().unwrap();
    exe.ancestors()
        .skip(1)
        .take(6)
        .map(|dir| dir.join("examples").join(&name))
        .find(|path| path.exists())
        .unwrap_or_else(|| exe.with_file_name(&name))
}

/// The test VST3 plugin (`examples/test_vst3.rs`) in a bundle, as an installed plugin is.
/// Made once; tests that open it keep one at a time (a bundle's module entry points are not
/// re-entrant in every plugin).
#[allow(dead_code)] // used by test_vst3 and test_remote, not by every target's `mod common`.
pub(crate) fn vst3_bundle() -> PathBuf {
    static ONCE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| {
        let name = format!(
            "{}test_vst3{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        );
        let exe = std::env::current_exe().unwrap();
        let library = exe
            .ancestors()
            .skip(1)
            .take(6)
            .map(|dir| dir.join("examples").join(&name))
            .find(|path| path.exists())
            .unwrap_or_else(|| exe.with_file_name(&name));
        let bundle = std::env::temp_dir()
            .join(format!("gscore-vst3-plugin-{}", std::process::id()))
            .join("Test Gain.vst3");
        let contents = bundle.join("Contents");
        #[cfg(all(unix, not(target_os = "macos")))]
        let (directory, binary) = {
            let arch = match std::env::consts::ARCH {
                "x86_64" => "x86_64-linux",
                "aarch64" => "aarch64-linux",
                other => other,
            };
            (contents.join(arch), "Test Gain.so")
        };
        #[cfg(windows)]
        let (directory, binary) = {
            let arch = match std::env::consts::ARCH {
                "x86_64" => "x86_64-win",
                "x86" => "x86-win",
                other => other,
            };
            (contents.join(arch), "Test Gain.vst3")
        };
        #[cfg(target_os = "macos")]
        let (directory, binary) = (contents.join("MacOS"), "Test Gain");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::copy(&library, directory.join(binary)).unwrap();
        bundle
    })
    .clone()
}

/// The library that ends its process while it is described (`examples/test_crash_plugin.rs`),
/// for the blocklist test.
#[allow(dead_code)] // used by test_remote only.
pub(crate) fn crash_library_path() -> PathBuf {
    let name = format!(
        "{}test_crash_plugin{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let exe = std::env::current_exe().unwrap();
    exe.ancestors()
        .skip(1)
        .take(6)
        .map(|dir| dir.join("examples").join(&name))
        .find(|path| path.exists())
        .unwrap_or_else(|| exe.with_file_name(&name))
}

/// The library `cargo test` built from the example `name` (a cdylib).
#[allow(dead_code)] // used by test_instrument only.
pub(crate) fn example_path(name: &str) -> PathBuf {
    let name = format!(
        "{}{name}{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let exe = std::env::current_exe().unwrap();
    exe.ancestors()
        .skip(1)
        .take(6)
        .map(|dir| dir.join("examples").join(&name))
        .find(|path| path.exists())
        .unwrap_or_else(|| exe.with_file_name(&name))
}
