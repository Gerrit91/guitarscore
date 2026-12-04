//! Tells the crate where the `cef` crate put the CEF files it downloaded, so a development
//! build finds them when they are not beside the program, and passes the folder on to the
//! app's build script.

fn main() {
    let dir = std::env::var("DEP_CEF_DLL_WRAPPER_CEF_DIR").unwrap_or_default();
    println!("cargo::rustc-env=GSCORE_CEF_DIR={dir}");
    // For the app's build script, which makes its programs find `libcef` there.
    println!("cargo::metadata=CEF_DIR={dir}");
    // This crate's own programs (its example, its tests) find `libcef.so` there too.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") && !dir.is_empty() {
        println!("cargo::rustc-link-arg=-Wl,-rpath,{dir}");
    }
    println!("cargo::rerun-if-env-changed=DEP_CEF_DLL_WRAPPER_CEF_DIR");
}
