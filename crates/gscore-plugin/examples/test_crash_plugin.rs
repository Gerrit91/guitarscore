//! GuitarScore's crash-on-scan test library: its factory's descriptor ends the process, as a
//! faulty plugin library does while a host lists it. Used by the blocklist test; built by
//! `cargo test`, never shipped.
//!
//! UNSAFE EXCEPTION (design note `docs/milestones/m24-design-plugin-hosting.md`): a CLAP library
//! must export its unmangled `clap_entry` symbol, which Rust counts as unsafe code.
#![allow(unsafe_code)]

// An example sees all of its package's dependencies; the plugin uses only clack and the
// test side of this crate.
use clack_extensions as _;
use clack_host as _;
use gscore_plugin as _;
use thiserror as _;
// The host side's dependencies (VST3, X11), used by the library, not by this plugin.
#[cfg(all(unix, not(target_os = "macos")))]
use libc as _;
use libloading as _;
use vst3 as _;
#[cfg(all(unix, not(target_os = "macos")))]
use x11rb as _;

use clack_plugin::entry::SinglePluginEntry;
use clack_plugin::prelude::*;

/// A plugin that ends the process as soon as it is described.
struct CrashPlugin;

impl Plugin for CrashPlugin {
    type AudioProcessor<'a> = ();
    type Shared<'a> = ();
    type MainThread<'a> = ();
}

impl DefaultPluginFactory for CrashPlugin {
    fn get_descriptor() -> PluginDescriptor {
        // What a faulty library does while the host reads its plugin list.
        std::process::abort()
    }

    fn new_shared(_host: HostSharedHandle<'_>) -> Result<Self::Shared<'_>, PluginError> {
        Ok(())
    }

    fn new_main_thread<'a>(
        _host: HostMainThreadHandle<'a>,
        _shared: &'a Self::Shared<'a>,
    ) -> Result<Self::MainThread<'a>, PluginError> {
        Ok(())
    }
}

clack_export_entry!(SinglePluginEntry<CrashPlugin>);
