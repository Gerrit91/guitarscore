//! CLAP hosting (M24 step 1): the format's library, effect, editor and host callbacks.
//! Everything here goes through clack's safe wrappers except `library.rs`'s one load.

pub(crate) mod editor;
pub(crate) mod effect;
pub(crate) mod host;
pub(crate) mod library;

pub(crate) use effect::{Effect, Processor};
pub(crate) use library::Library;
