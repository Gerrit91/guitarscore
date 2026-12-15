//! Hosting audio plugins (M24, design note `docs/milestones/m24-design-plugin-hosting.md`): CLAP
//! and VST3.
//!
//! A plugin is native code in a library file (`.clap`, or a `.vst3` bundle) that the user
//! installed: GuitarScore opens the library ([`Library`]), lists the plugins in it
//! ([`PluginInfo`]), makes one an effect ([`Effect`]) and runs its sound through it
//! ([`Processor`]).
//!
//! **This crate is the workspace's one exception to `unsafe_code = "forbid"`** (project
//! decision, 2026-11-26; VST3 added 2026-11-29): opening a native library cannot be
//! written in safe Rust, and every VST3 call goes through a COM interface. The `unsafe` is
//! confined to `src/clap/library.rs`, `src/clap/editor.rs`, `src/vst3/` and the test
//! plugins; everything else goes through clack's safe wrappers or the VST3 module's own
//! checked helpers.
//!
//! Native builds only: there are no plugins in the browser. A plugin's code can crash or
//! hang in ways Rust cannot catch, so the app runs each plugin in a host process of its
//! own ([`remote`], [`serve`]): a crash takes only that process down.

// `clack-plugin` is a dev dependency for the test plugin (`examples/test_plugin.rs`), which
// every test target of this package links. This crate's own lib test target never names it,
// so mark it used here; without this the pinned toolchain's `unused_crate_dependencies`
// lint fails CI (`-D warnings`).
#[cfg(test)]
use clack_plugin as _;

#[cfg(all(unix, not(target_os = "macos")))]
mod above;
mod clap;
mod editor;
mod effect;
mod error;
mod library;
pub mod log;
mod note;
mod pump;
pub mod remote;
mod scan;
mod serve;
mod vst3;
mod wire;

pub use effect::{AudioConfig, Description, Effect, Param, Processor, Requests};
pub use error::PluginError;
pub use library::{Format, Library, PluginInfo};
pub use note::{MAX_NOTES, Note, NoteKind, Transport};
pub use scan::{bundles_in, default_dirs};
pub use serve::serve;

/// How the host introduces itself to plugins.
const HOST_NAME: &str = "GuitarScore";
