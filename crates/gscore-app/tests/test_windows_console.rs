//! The Windows release app opens no empty terminal beside its window, and a start from a
//! terminal still prints there. The attribute only takes effect in a Windows release build,
//! so this checks that `main.rs` carries it and borrows the terminal before anything prints.

#![allow(clippy::expect_used, unused_crate_dependencies)]

const MAIN: &str = include_str!("../src/main.rs");

#[test]
fn the_windows_release_app_is_a_gui_program() {
    assert!(MAIN.contains(
        "#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = \"windows\")]"
    ));
}

#[test]
fn the_starting_terminal_is_attached_before_the_command_line_is_read() {
    let attach = MAIN
        .find("gscore_win_console::attach_parent_console()")
        .expect("main attaches the starting terminal");
    let logging = MAIN
        .find("startup::install_logging()")
        .expect("main installs the log");
    let arguments = MAIN
        .find("startup::parse_command_line_or_exit")
        .expect("main reads the command line");
    assert!(attach < logging && attach < arguments);
}
