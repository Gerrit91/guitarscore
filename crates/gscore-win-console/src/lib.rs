//! Lets the Windows GUI app print to the terminal it was started from.
//!
//! The release app is a Windows GUI program (`windows_subsystem = "windows"`), so a start
//! from Explorer or the Start menu opens no empty terminal beside the window. Such a program
//! has no terminal of its own, though: started from `cmd` or PowerShell, `--help`,
//! `--version`, a bad argument and the log lines would vanish. [`attach_parent_console`]
//! borrows the starting terminal back for standard output and standard error. The terminal
//! does not wait for a GUI program, so its prompt comes back first and the text follows it.
//!
//! This is the workspace's small unsafe exception (approved 2026-12-10): `AttachConsole`,
//! `GetStdHandle`, `SetStdHandle` and `CreateFileW` are unsafe Win32 calls; everything else
//! is safe Rust. On other systems the function does nothing.

#![allow(unsafe_code)]

/// Sends standard output and standard error to the terminal that started this process,
/// when there is one and they go nowhere else; returns whether it did.
///
/// Call it first in `main`, before anything prints. A stream that already goes somewhere
/// (a pipe, a file, the plugin host's channel) is left alone, and a start from Explorer
/// (no starting terminal) leaves the app as it was.
pub fn attach_parent_console() -> bool {
    imp::attach_parent_console()
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{
        GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE,
        STD_OUTPUT_HANDLE, SetStdHandle,
    };

    /// Whether the standard handle goes nowhere (a GUI program started without redirection).
    fn is_unset(which: STD_HANDLE) -> bool {
        // SAFETY: GetStdHandle takes a constant and only reads the process's handle table.
        let handle = unsafe { GetStdHandle(which) };
        handle.is_null() || handle == INVALID_HANDLE_VALUE
    }

    pub(super) fn attach_parent_console() -> bool {
        let out = is_unset(STD_OUTPUT_HANDLE);
        let err = is_unset(STD_ERROR_HANDLE);
        if !out && !err {
            return false;
        }
        // SAFETY: AttachConsole takes a process id constant and fails harmlessly (returns 0)
        // when the parent has no console or this process already has one.
        if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } == 0 {
            return false;
        }
        let name: Vec<u16> = "CONOUT$".encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `name` is a NUL-terminated UTF-16 string that outlives the call; the
        // security attributes and the template handle may be null.
        let console: HANDLE = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if console.is_null() || console == INVALID_HANDLE_VALUE {
            return false;
        }
        // The handle stays open for the life of the process: it is the process's standard
        // output from here on. Rust's standard streams ask for the handle on every write,
        // so they pick it up.
        for (which, unset) in [(STD_OUTPUT_HANDLE, out), (STD_ERROR_HANDLE, err)] {
            if unset {
                // SAFETY: `console` is a valid, open console handle owned by this process.
                unsafe { SetStdHandle(which, console) };
            }
        }
        true
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn attach_parent_console() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_whose_output_already_goes_somewhere_is_left_alone() {
        // The test runner's output is a terminal or a pipe on every system: nothing to do.
        assert!(!attach_parent_console());
        println!("standard output still works");
    }
}
