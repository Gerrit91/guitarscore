//! A plugin library file opened (CLAP `.clap`, VST3 `.vst3`), and the plugins it offers.
//!
//! The format is chosen by the file's name; [`Library`] hides which one it is from the rest
//! of the crate (the host process, the wire and the app speak only of plugins).

use std::fmt;
use std::path::{Path, PathBuf};

use crate::PluginError;

/// A plugin format GuitarScore hosts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Format {
    Clap,
    Vst3,
}

impl Format {
    /// Its name, as the settings and the found-plugins table show it.
    pub fn label(self) -> &'static str {
        match self {
            Format::Clap => "CLAP",
            Format::Vst3 => "VST3",
        }
    }
}

/// One plugin a library offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginInfo {
    pub format: Format,
    /// Unique and stable within the library: a reverse domain name for CLAP
    /// ("com.example.reverb"), the class id in hex for VST3.
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    /// Feature words, lowercase: CLAP's own ("audio-effect", "instrument", "reverb", ...),
    /// or VST3's sub-categories turned into the same words ("fx|reverb").
    pub features: Vec<String>,
}

impl PluginInfo {
    /// Whether the plugin makes sound from notes.
    pub fn is_instrument(&self) -> bool {
        self.features.iter().any(|f| f == "instrument")
    }

    /// Whether the plugin changes sound it is given.
    pub fn is_effect(&self) -> bool {
        self.features.iter().any(|f| f == "audio-effect")
    }
}

/// An opened plugin library. Cheap to clone; the library stays loaded while a clone or an
/// effect made from it lives.
#[derive(Clone)]
pub struct Library {
    path: PathBuf,
    kind: Kind,
}

#[derive(Clone)]
enum Kind {
    Clap(crate::clap::Library),
    Vst3(crate::vst3::Module),
}

impl fmt::Debug for Library {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Library")
            .field("path", &self.path)
            .field("format", &self.format())
            .finish()
    }
}

impl Library {
    /// Opens the plugin library at `path`: a `.clap` file or bundle, or a `.vst3` bundle
    /// (or a single `.vst3` file on Windows).
    ///
    /// This runs the library's own code. A library that crashes while it loads takes the
    /// process with it; that is why scanning moves into the separate host process.
    pub fn open(path: &Path) -> Result<Self, PluginError> {
        let format = format_of(path).ok_or_else(|| PluginError::Open {
            path: path.to_owned(),
            reason: "it is neither a CLAP (.clap) nor a VST3 (.vst3) plugin".into(),
        })?;
        let kind = match format {
            Format::Clap => Kind::Clap(crate::clap::Library::open(path)?),
            Format::Vst3 => Kind::Vst3(crate::vst3::Module::open(path)?),
        };
        Ok(Self {
            path: path.to_owned(),
            kind,
        })
    }

    /// Where the library was opened from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Its format.
    pub fn format(&self) -> Format {
        match self.kind {
            Kind::Clap(_) => Format::Clap,
            Kind::Vst3(_) => Format::Vst3,
        }
    }

    /// The plugins in the library (none if it offers no plugin factory). Descriptors with
    /// no id are skipped: they cannot be made.
    pub fn plugins(&self) -> Vec<PluginInfo> {
        match &self.kind {
            Kind::Clap(library) => library.plugins(),
            Kind::Vst3(module) => module.plugins(),
        }
    }

    pub(crate) fn clap(&self) -> Result<&crate::clap::Library, PluginError> {
        match &self.kind {
            Kind::Clap(library) => Ok(library),
            Kind::Vst3(_) => Err(PluginError::Unsupported {
                id: self.path.display().to_string(),
                reason: "it is not a CLAP library".into(),
            }),
        }
    }

    pub(crate) fn vst3(&self) -> Result<&crate::vst3::Module, PluginError> {
        match &self.kind {
            Kind::Vst3(module) => Ok(module),
            Kind::Clap(_) => Err(PluginError::Unsupported {
                id: self.path.display().to_string(),
                reason: "it is not a VST3 library".into(),
            }),
        }
    }
}

/// The format a library path names, by its extension. A bare shared library (what the test
/// plugin builds, and what `gscore-cli plugins <file>` may be given) is a CLAP library: the
/// CLAP entry point is what decides.
fn format_of(path: &Path) -> Option<Format> {
    let extension = path.extension()?.to_str()?;
    if extension.eq_ignore_ascii_case("vst3") {
        Some(Format::Vst3)
    } else if ["clap", "so", "dylib", "dll"]
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
    {
        Some(Format::Clap)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_format_follows_the_extension() {
        assert_eq!(format_of(Path::new("/x/y.clap")), Some(Format::Clap));
        assert_eq!(format_of(Path::new("/x/Y.VST3")), Some(Format::Vst3));
        assert_eq!(format_of(Path::new("/x/y.so")), Some(Format::Clap));
        assert_eq!(format_of(Path::new("/x/y")), None);
    }
}
