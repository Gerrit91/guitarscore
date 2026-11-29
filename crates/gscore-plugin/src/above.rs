//! Keeps a plugin's own floating editor above the app's window on Linux when the app gives
//! no parent window: a native Wayland app has no X11 window id to make the editor a
//! transient of, and the editor (an X11 window through XWayland) then fell behind the app
//! at the first click into it (owner's list, 2026-11-29).
//!
//! The host process looks for its own top-level windows among the window manager's
//! clients (`_NET_CLIENT_LIST`): those whose `_NET_WM_PID` is this process, or, for a
//! window that does not say, whose X client the X-Resource extension says is this process.
//! It asks the window manager to keep each above the others (`_NET_WM_STATE_ABOVE`, which
//! Mutter, KWin and most others honour), as the VST3 editor's own window does.
//! Plain x11rb calls, no `unsafe`.

use x11rb::connection::Connection;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, Window,
};
use x11rb::rust_connection::RustConnection;

/// Asks the window manager to keep every top-level window of this process above others.
/// Returns how many windows it found (0 without an X server, or before the plugin mapped
/// its window: try again a little later).
pub(crate) fn keep_own_windows_above() -> usize {
    let Ok((connection, screen)) = RustConnection::connect(None) else {
        return 0;
    };
    let Some(root) = connection
        .setup()
        .roots
        .get(screen)
        .map(|screen| screen.root)
    else {
        return 0;
    };
    let atom = |name: &[u8]| {
        connection
            .intern_atom(false, name)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|reply| reply.atom)
    };
    let (Some(client_list), Some(pid_atom), Some(state), Some(above)) = (
        atom(b"_NET_CLIENT_LIST"),
        atom(b"_NET_WM_PID"),
        atom(b"_NET_WM_STATE"),
        atom(b"_NET_WM_STATE_ABOVE"),
    ) else {
        return 0;
    };
    let windows: Vec<Window> = connection
        .get_property(false, root, client_list, AtomEnum::WINDOW, 0, 4096)
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .and_then(|reply| reply.value32().map(Iterator::collect))
        .unwrap_or_default();
    let own = std::process::id();
    let mut found = 0;
    for window in windows {
        if pid_of(&connection, window, pid_atom) != Some(own) {
            continue;
        }
        let event = ClientMessageEvent::new(32, window, state, [1, above, 0, 1, 0]);
        let _ = connection.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            event,
        );
        found += 1;
    }
    let _ = connection.flush();
    found
}

/// The process a window belongs to: its `_NET_WM_PID`, else what the X-Resource extension
/// knows of the client that made it.
fn pid_of(connection: &RustConnection, window: Window, pid_atom: u32) -> Option<u32> {
    let said = connection
        .get_property(false, window, pid_atom, AtomEnum::CARDINAL, 0, 1)
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .and_then(|reply| reply.value32().and_then(|mut values| values.next()));
    if said.is_some() {
        return said;
    }
    let spec = ClientIdSpec {
        client: window,
        mask: ClientIdMask::LOCAL_CLIENT_PID,
    };
    connection
        .res_query_client_ids(&[spec])
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .and_then(|reply| {
            reply
                .ids
                .into_iter()
                .find_map(|id| id.value.first().copied())
        })
}
