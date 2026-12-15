//! A VST3 library (a `.vst3` bundle, or a single file on Windows) opened, and the plugins
//! it offers.
//!
//! UNSAFE EXCEPTION (docs/milestones/m24-design-plugin-hosting.md): opening the dynamic library,
//! calling its entry points and reading the factory's COM classes cannot be written in safe Rust.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::fmt;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use vst3::ComPtr;
use vst3::Steinberg::{
    IPluginFactory, IPluginFactory2, IPluginFactory2Trait, IPluginFactory3, IPluginFactory3Trait,
    IPluginFactoryTrait, PClassInfo, PClassInfo2, PClassInfoW, TUID,
};
use vst3::com_scrape_types::Guid;

use crate::{Format, PluginError, PluginInfo};

use super::{c_string, ok, w_string, zeroed};

/// The category every VST3 audio effect and instrument is filed under.
const AUDIO_MODULE_CLASS: &str = "Audio Module Class";
/// A hostile or broken factory cannot make us list endlessly.
const MAX_CLASSES: i32 = 10_000;
/// The entry points a VST3 library may export.
type GetPluginFactory = unsafe extern "C" fn() -> *mut IPluginFactory;
#[cfg(any(target_os = "linux", target_os = "android"))]
type ModuleEntry = unsafe extern "C" fn(*mut c_void) -> bool;
#[cfg(any(target_os = "linux", target_os = "android"))]
type ModuleExit = unsafe extern "C" fn() -> bool;

/// An opened VST3 library. Cheap to clone; the library stays loaded while a clone or an
/// effect made from it lives.
#[derive(Clone)]
pub(crate) struct Module {
    inner: Arc<Inner>,
}

struct Inner {
    path: PathBuf,
    /// The classes of this library, read once when first needed.
    classes: OnceLock<Vec<Class>>,
    /// The factory, dropped before the library is unloaded (see `Drop`).
    factory: Option<ComPtr<IPluginFactory>>,
    /// The module's exit function, called before the library is unloaded.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    exit: Option<ModuleExit>,
    #[cfg(windows)]
    exit: Option<unsafe extern "C" fn() -> bool>,
    /// Kept loaded last: every plugin object's code lives in it.
    _library: libloading::Library,
}

impl fmt::Debug for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Module")
            .field("path", &self.inner.path)
            .finish()
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // The plugin objects (and the factory) must go before the code is unloaded.
        self.factory.take();
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if let Some(exit) = self.exit {
            // SAFETY: `ModuleExit` was exported by this library, which is still loaded.
            let _ = unsafe { exit() };
        }
        #[cfg(windows)]
        if let Some(exit) = self.exit {
            // SAFETY: `ExitDll` was exported by this library, which is still loaded.
            let _ = unsafe { exit() };
        }
    }
}

/// One plugin class of a library, with the id its factory creates it by.
#[derive(Debug, Clone)]
pub(crate) struct Class {
    pub(crate) info: PluginInfo,
    cid: TUID,
}

impl Module {
    /// Opens the VST3 bundle (or single library file) at `path`.
    pub(crate) fn open(path: &Path) -> Result<Self, PluginError> {
        let fail = |reason: String| PluginError::Open {
            path: path.to_owned(),
            reason,
        };
        let binary = binary_in(path).map_err(fail)?;
        crate::log::plog!("vst3 module: loading {}", binary.display());
        // SAFETY: this runs the library's initializers. A VST3 library is native code the
        // user installed; nothing Rust can check stands between its code and this process.
        // The separate host process contains a crash
        // (docs/milestones/m24-design-plugin-hosting.md).
        let library = unsafe { libloading::Library::new(&binary) }
            .map_err(|e| fail(format!("{}: {e}", binary.display())))?;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            // SAFETY: the symbol, if exported, is the library's own module entry point.
            if let Ok(entry) = unsafe { library.get::<ModuleEntry>(b"ModuleEntry\0") } {
                // SAFETY: VST3's Linux entry point takes the library handle and only sets
                // the module up; our `library` is that handle's loader and stays alive.
                let _ = unsafe { entry(std::ptr::null_mut()) };
            }
        }
        #[cfg(windows)]
        {
            // SAFETY: the symbol, if exported, is the library's own init function.
            if let Ok(init) = unsafe { library.get::<unsafe extern "C" fn() -> bool>(b"InitDll\0") }
            {
                // SAFETY: VST3's Windows init function has no arguments.
                let initialized = unsafe { init() };
                crate::log::plog!("vst3 module: InitDll -> {initialized}");
            }
        }
        // macOS `bundleEntry`/`bundleExit` take a CFBundleRef; the factory entry point below
        // is what every VST3 library exports, and the one hosts use when there is no bundle
        // handle in reach. (Loading through `libloading` is the bundle load.)
        let factory = {
            // SAFETY: the symbol, if exported, is the library's own factory entry point.
            let get = unsafe { library.get::<GetPluginFactory>(b"GetPluginFactory\0") }
                .map_err(|e| fail(format!("it has no GetPluginFactory: {e}")))?;
            // SAFETY: calling the library's entry point returns a factory it owns a
            // reference of; a broken plugin is contained by the host process.
            let raw = unsafe { get() };
            // SAFETY: the factory is a VST3 COM object whose first use is a non-null pointer.
            unsafe { ComPtr::from_raw(raw) }
                .ok_or_else(|| fail("it has no plugin factory".into()))?
        };
        crate::log::plog!("vst3 module: loaded, factory made");
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let exit = {
            // SAFETY: the symbol, if exported, is the library's own exit function.
            unsafe { library.get::<ModuleExit>(b"ModuleExit\0") }
                .ok()
                .map(|symbol| *symbol)
        };
        #[cfg(windows)]
        let exit = {
            // SAFETY: the symbol, if exported, is the library's own exit function.
            unsafe { library.get::<unsafe extern "C" fn() -> bool>(b"ExitDll\0") }
                .ok()
                .map(|symbol| *symbol)
        };
        Ok(Self {
            inner: Arc::new(Inner {
                path: path.to_owned(),
                classes: OnceLock::new(),
                factory: Some(factory),
                #[cfg(any(target_os = "linux", target_os = "android"))]
                exit,
                #[cfg(windows)]
                exit,
                _library: library,
            }),
        })
    }

    /// Gives the factory the host application (VST3 3.6's `setHostContext`), so a plugin
    /// that wants it before creating components has it.
    pub(crate) fn set_host_context(&self, context: *mut vst3::Steinberg::FUnknown) {
        let Some(factory) = &self.inner.factory else {
            return;
        };
        if let Some(factory3) = factory.cast::<IPluginFactory3>() {
            // SAFETY: `context` is the live host application object, and the factory is
            // live; the plugin may keep a reference.
            unsafe {
                let _ = factory3.setHostContext(context);
            }
        }
    }

    /// The plugins in the library.
    pub(crate) fn plugins(&self) -> Vec<PluginInfo> {
        self.classes()
            .iter()
            .map(|class| class.info.clone())
            .collect()
    }

    /// The class with id `id` (hex), if the library offers it.
    pub(crate) fn class(&self, id: &str) -> Option<Class> {
        self.classes()
            .iter()
            .find(|class| class.info.id == id)
            .cloned()
    }

    fn classes(&self) -> &[Class] {
        self.inner
            .classes
            .get_or_init(|| self.inner.factory.as_ref().map(classes).unwrap_or_default())
    }

    /// Makes a plugin object of `class` as interface `iid` (one reference for the caller).
    pub(crate) fn create(&self, class: &Class, iid: &Guid) -> Result<*mut c_void, String> {
        self.create_by_cid(&class.cid, iid)
    }

    /// Makes a plugin object of class id `cid` as interface `iid` (one reference).
    pub(crate) fn create_by_cid(&self, cid: &TUID, iid: &Guid) -> Result<*mut c_void, String> {
        let Some(factory) = &self.inner.factory else {
            return Err("the library's factory is gone".into());
        };
        let mut object: *mut c_void = std::ptr::null_mut();
        // SAFETY: `cid` is a 16-byte TUID, `iid` a 16-byte interface id, and `object` is a
        // writable out pointer; the factory is a library object that outlives this call.
        let result =
            unsafe { factory.createInstance(cid.as_ptr(), iid.as_ptr() as *const i8, &mut object) };
        if !ok(result) || object.is_null() {
            return Err("its factory could not make the plugin".into());
        }
        Ok(object)
    }
}

/// The classes of a factory that are audio modules (effects and instruments).
fn classes(factory: &ComPtr<IPluginFactory>) -> Vec<Class> {
    let factory3 = factory.cast::<IPluginFactory3>();
    let factory2 = factory.cast::<IPluginFactory2>();
    // SAFETY: `countClasses` only reads the factory.
    let count = unsafe { factory.countClasses() }.clamp(0, MAX_CLASSES);
    let mut classes = Vec::new();
    for index in 0..count {
        let mut base: PClassInfo = zeroed();
        // SAFETY: `base` is a writable `PClassInfo`, as the interface requires.
        if !ok(unsafe { factory.getClassInfo(index, &mut base) }) {
            continue;
        }
        if c_string(&base.category) != AUDIO_MODULE_CLASS {
            continue;
        }
        let mut vendor = String::new();
        let mut version = String::new();
        let mut name = c_string(&base.name);
        let mut sub_categories = String::new();
        if let Some(factory3) = &factory3 {
            let mut info: PClassInfoW = zeroed();
            // SAFETY: `info` is a writable `PClassInfoW`.
            if ok(unsafe { factory3.getClassInfoUnicode(index, &mut info) }) {
                let unicode_name = w_string(&info.name);
                if !unicode_name.trim().is_empty() {
                    name = unicode_name;
                }
                vendor = w_string(&info.vendor);
                version = w_string(&info.version);
                sub_categories = c_string(&info.subCategories);
            }
        }
        if let Some(factory2) = &factory2
            && sub_categories.is_empty()
            && vendor.is_empty()
            && version.is_empty()
        {
            let mut info: PClassInfo2 = zeroed();
            // SAFETY: `info` is a writable `PClassInfo2`.
            if ok(unsafe { factory2.getClassInfo2(index, &mut info) }) {
                sub_categories = c_string(&info.subCategories);
                vendor = c_string(&info.vendor);
                version = c_string(&info.version);
            }
        }
        let features = features(&sub_categories);
        classes.push(Class {
            info: PluginInfo {
                format: Format::Vst3,
                id: hex(&base.cid),
                name,
                vendor,
                version,
                features,
            },
            cid: base.cid,
        });
    }
    classes
}

/// The feature words of a VST3 sub-category list ("Fx|Reverb"): the format markers
/// GuitarScore already knows, then the words themselves, lowercase.
fn features(sub_categories: &str) -> Vec<String> {
    let mut features = Vec::new();
    let words: Vec<String> = sub_categories
        .split('|')
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .map(|word| word.to_ascii_lowercase().replace(' ', "-"))
        .collect();
    match words.first().map(String::as_str) {
        Some("fx") => features.push("audio-effect".into()),
        Some("instrument") => features.push("instrument".into()),
        _ => {}
    }
    // Each word once ("Instrument|Synth" gave "instrument" twice).
    for word in words {
        if !features.contains(&word) {
            features.push(word);
        }
    }
    features
}

/// A class id as 32 hex digits (the form `PluginInfo::id` and the settings keep).
fn hex(cid: &TUID) -> String {
    let mut text = String::with_capacity(32);
    for byte in cid {
        let _ = write!(text, "{:02x}", *byte as u8);
    }
    text
}

/// The plugin binary inside a `.vst3` bundle (or the file itself when it is one).
fn binary_in(path: &Path) -> Result<PathBuf, String> {
    if path.is_file() {
        return Ok(path.to_owned());
    }
    let contents = path.join("Contents");
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    #[cfg(target_os = "macos")]
    {
        let binary = contents.join("MacOS").join(&stem);
        if binary.is_file() {
            return Ok(binary);
        }
        Err(format!("{} has no Contents/MacOS/{stem}", path.display()))
    }
    #[cfg(windows)]
    {
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x86_64-win",
            "x86" => "x86-win",
            "aarch64" => "arm64-win",
            other => other,
        };
        let binary = contents.join(arch).join(format!("{stem}.vst3"));
        if binary.is_file() {
            return Ok(binary);
        }
        Err(format!(
            "{} has no Contents/{arch}/{stem}.vst3",
            path.display()
        ))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x86_64-linux",
            "x86" => "i386-linux",
            "aarch64" => "aarch64-linux",
            "arm" => "armv7l-linux",
            other => other,
        };
        let binary = contents.join(arch).join(format!("{stem}.so"));
        if binary.is_file() {
            return Ok(binary);
        }
        // A bundle with a suffix on its binary, or another architecture folder: take the
        // first Linux `.so` in it.
        let Ok(entries) = std::fs::read_dir(&contents) else {
            return Err(format!("{} has no Contents folder", path.display()));
        };
        let mut candidates: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|dir| {
                dir.file_name()
                    .is_some_and(|name| name.to_string_lossy().ends_with("-linux"))
            })
            .filter_map(|dir| std::fs::read_dir(dir).ok())
            .flat_map(|entries| entries.flatten().map(|entry| entry.path()))
            .filter(|file| file.extension().is_some_and(|e| e == "so"))
            .collect();
        candidates.sort();
        if let Some(binary) = candidates.into_iter().next() {
            return Ok(binary);
        }
        Err(format!(
            "{} has no Contents/{arch}/{stem}.so",
            path.display()
        ))
    }
}
