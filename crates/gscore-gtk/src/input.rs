//! GTK input → egui events: the key table, modifiers, clipboard and the controllers.
//!
//! The mapping is a template from `gtk-egui-area` 0.3.0 (MIT, ilya-zlobintsev; see
//! `THIRD_PARTY.md`), extended with the physical key map, numpad keys, key repeat, IME,
//! clipboard, file drops and pointer gestures for this app. The pure tables at the
//! bottom have unit tests and do not need GTK initialised.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::glib::translate::IntoGlib;
use gtk4::prelude::*;
use gtk4::{gdk, glib};

use crate::app::Input;
use crate::coast;

/// Installs the key controller and the GTK input method context.
///
/// The IM context is fed from a capture-phase legacy controller, not from
/// `EventControllerKey::set_im_context`: GTK lets the IM filter a key **before** the
/// `key-pressed` signal and then suppresses the signal entirely (`gtk_event_controller_key_handle_event`).
/// That silently swallowed Space, letters and digits (the app never saw them), while arrows
/// passed. Here the key controller sees every key; the IM's commit text is carried to the
/// key handler, which emits it right after the `Key` event.
pub(crate) fn install_keys(
    area: &gtk4::GLArea,
    input: &Rc<RefCell<Input>>,
    im: &gtk4::IMMulticontext,
    im_commit: &Rc<RefCell<Option<String>>>,
) {
    // Capture phase: the IM sees the key first and may emit `commit`/`preedit`, but it
    // cannot stop the key controller below from reporting the key.
    let im_keys = gtk4::EventControllerLegacy::new();
    im_keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    im_keys.connect_event({
        let im = gtk4::IMMulticontext::clone(im);
        let input = Rc::clone(input);
        move |_controller, event| {
            if matches!(
                event.event_type(),
                gdk::EventType::KeyPress | gdk::EventType::KeyRelease
            ) {
                im.filter_keypress(event);
            }
            sync_event_modifiers(&input, event);
            glib::Propagation::Proceed
        }
    });
    area.add_controller(im_keys);

    let controller = gtk4::EventControllerKey::new();

    controller.connect_key_pressed({
        let input = Rc::clone(input);
        let im = gtk4::IMMulticontext::clone(im);
        let im_commit = Rc::clone(im_commit);
        move |_controller, key, keycode, state| {
            let modifiers = key_modifiers(state, key, true, &input.borrow().held);
            let physical = physical_key(keycode);
            // A non-Latin logical key falls back to its physical position, as egui asks
            // (the keyboard-first shortcuts keep working on every layout).
            let logical = logical_key(key.into_glib()).or(physical);
            // Modifiers and key repeat change even for keys egui has no name for (Ctrl,
            // dead keys), so update them before deciding what to send.
            let pressed_already = {
                let mut held = input.borrow_mut();
                if held.modifiers != modifiers {
                    held.modifiers = modifiers;
                    held.push(egui::Event::ModifiersChanged(modifiers));
                }
                !held.held.insert(key.into_glib())
            };
            if std::env::var_os("GSCORE_GTK_KEYTEST").is_some() {
                log::info!(
                    "key self-test handler: key={:#x} keycode={keycode} logical={logical:?} \
                     modifiers={modifiers:?}",
                    key.into_glib()
                );
            }
            if let Some(logical) = logical {
                if is_cut_command(modifiers, logical) {
                    input.borrow_mut().push(egui::Event::Cut);
                    return glib::Propagation::Stop;
                }
                if is_copy_command(modifiers, logical) {
                    input.borrow_mut().push(egui::Event::Copy);
                    return glib::Propagation::Stop;
                }
                if is_paste_command(modifiers, logical) {
                    input.borrow_mut().push_paste();
                    return glib::Propagation::Stop;
                }
            }
            // Typed text: not for Ctrl/Alt combinations (AltGr, Ctrl+Alt, still types).
            // The IM context above us has already committed composing text.
            let typed = if wants_text(modifiers) && im.preedit_string().0.is_empty() {
                key.to_unicode()
                    .filter(|character| is_printable(*character))
            } else {
                None
            };
            // The IM may have committed a character (or a composed sequence) for this key;
            // it belongs right after the Key event, which the keymap reads as the typed
            // text. Without a commit, the key's own character is the text (a layout that
            // types without an IM, or a key the IM leaves alone).
            let committed = im_commit.borrow_mut().take();
            let mut input = input.borrow_mut();
            if let Some(logical) = logical {
                input.push(egui::Event::Key {
                    key: logical,
                    physical_key: physical,
                    pressed: true,
                    repeat: pressed_already,
                    modifiers,
                });
            }
            if let Some(text) = committed {
                input.push(egui::Event::Text(text));
            } else if let Some(character) = typed {
                input.push(egui::Event::Text(character.to_string()));
            }
            // The app has the key. GTK must not act on it as well: its window moves its own
            // focus on Tab, to the web view of a linked video (parked outside the window
            // while hidden), and every later key and paste would go there.
            if logical.is_some() {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }
    });

    controller.connect_key_released({
        let input = Rc::clone(input);
        let im_commit = Rc::clone(im_commit);
        move |_controller, key, _keycode, state| {
            // A release cannot carry text; drop any commit the IM produced for it.
            let _ = im_commit.borrow_mut().take();
            let mut input = input.borrow_mut();
            input.held.remove(&key.into_glib());
            let modifiers = key_modifiers(state, key, false, &input.held);
            if input.modifiers != modifiers {
                input.modifiers = modifiers;
                input.push(egui::Event::ModifiersChanged(modifiers));
            }
            // A released key keeps the logical key it was pressed with where the layout
            // lets us; without one, egui only needs the matching release for keys it saw.
            let logical = logical_key(key.into_glib());
            let Some(logical) = logical else {
                return;
            };
            input.push(egui::Event::Key {
                key: logical,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            });
        }
    });

    area.add_controller(controller.clone());

    // A deterministic check for the GTK key path: emit the same signal a real Space (and
    // Tab) press produces and log that the handler ran, and kept the key from GTK. `GSCORE_GTK_KEYTEST=1 cargo gui` makes a
    // live check possible; the headless run exercises it without a keyboard.
    if std::env::var_os("GSCORE_GTK_KEYTEST").is_some() {
        glib::timeout_add_local_once(std::time::Duration::from_millis(1200), move || {
            for (name, keyval) in [("Space", u32::from(b' ')), ("Tab", GDK_TAB)] {
                let handled: bool = controller.emit_by_name(
                    "key-pressed",
                    &[&keyval, &u32::from(b' '), &gdk::ModifierType::empty()],
                );
                log::info!("key self-test: emitted {name}, handled={handled}");
            }
        });
    }
}

/// How long the keys after a paste wait for the clipboard's text. Its owner is another
/// program, which may never answer.
const PASTE_PATIENCE: std::time::Duration = std::time::Duration::from_millis(500);

/// Reads the clipboard for the paste the input queue has come to, if there is one.
pub(crate) fn read_paste(area: &gtk4::GLArea, input: &Rc<RefCell<Input>>) {
    let Some(number) = input.borrow_mut().paste_to_read() else {
        return;
    };
    area.clipboard()
        .read_text_async(gdk::gio::Cancellable::NONE, {
            let input = Rc::clone(input);
            move |text| {
                let text = text.ok().flatten();
                let text = text.map(|text| text.replace("\r\n", "\n"));
                let text = text.filter(|text| !text.is_empty());
                input.borrow_mut().finish_paste(number, text);
            }
        });
    let input = Rc::clone(input);
    glib::timeout_add_local_once(PASTE_PATIENCE, move || {
        input.borrow_mut().finish_paste(number, None);
    });
}

/// Installs the pointer, scrolling and pinch controllers.
pub(crate) fn install_pointer(area: &gtk4::GLArea, input: &Rc<RefCell<Input>>) {
    let motion = gtk4::EventControllerMotion::new();
    // Capture: `GestureClick` handles motion itself and stops the event once the pointer
    // passes the drag threshold, so a bubble-phase motion controller never sees a drag.
    // Markers, sliders and panel borders moved only on clicks before this.
    motion.set_propagation_phase(gtk4::PropagationPhase::Capture);
    motion.connect_motion({
        let input = Rc::clone(input);
        move |_motion, x, y| {
            let mut input = input.borrow_mut();
            let position = egui::pos2(x as f32, y as f32);
            if std::env::var_os("GSCORE_DEBUG_POINTER").is_some() {
                log::info!("pointer move {position:?}");
            }
            input.pointer = Some(position);
            input.coast.pointer_at(position);
            input.push(egui::Event::PointerMoved(position));
        }
    });
    motion.connect_leave({
        let input = Rc::clone(input);
        move |_motion| {
            let mut input = input.borrow_mut();
            input.pointer = None;
            input.coast.stop();
            input.push(egui::Event::PointerGone);
        }
    });
    area.add_controller(motion);

    let click = gtk4::GestureClick::new();
    click.set_button(0);
    click.connect_pressed({
        let input = Rc::clone(input);
        move |gesture, _count, x, y| {
            if std::env::var_os("GSCORE_DEBUG_POINTER").is_some() {
                log::info!("pointer press {x},{y} button={}", gesture.current_button());
            }
            if let Some(widget) = gesture.widget() {
                widget.grab_focus();
            }
            push_button(&input, gesture, x, y, true);
        }
    });
    click.connect_released({
        let input = Rc::clone(input);
        move |gesture, _count, x, y| {
            if std::env::var_os("GSCORE_DEBUG_POINTER").is_some() {
                log::info!(
                    "pointer release {x},{y} button={}",
                    gesture.current_button()
                );
            }
            push_button(&input, gesture, x, y, false)
        }
    });
    area.add_controller(click);

    let scroll = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::BOTH_AXES);
    scroll.connect_scroll({
        let input = Rc::clone(input);
        move |controller, dx, dy| {
            let mut input = input.borrow_mut();
            // The event's own modifier state, not the last key event's: a stuck Ctrl from a
            // pinch would turn every later scroll into a zoom.
            let modifiers = gdk_modifiers(controller.current_event_state());
            input.modifiers = modifiers;
            if std::env::var_os("GSCORE_DEBUG_POINTER").is_some() {
                log::info!("scroll dx={dx} dy={dy} modifiers={modifiers:?}");
            }
            let delta = egui::vec2(-dx as f32, -dy as f32);
            if controller.unit() == gdk::ScrollUnit::Surface {
                let delta = coast::finger_way(delta, modifiers);
                input.coast.moved(controller.current_event_time(), delta);
                for event in coast::smooth(delta, egui::MouseWheelSource::Unknown, modifiers) {
                    input.push(event);
                }
            } else {
                input.coast.stop();
                input.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers,
                });
            }
            glib::Propagation::Stop
        }
    });
    scroll.connect_scroll_end({
        let input = Rc::clone(input);
        move |controller| {
            let mut input = input.borrow_mut();
            let (pointer, modifiers) = (input.pointer, input.modifiers);
            let time = controller.current_event_time();
            input
                .coast
                .lifted(time, std::time::Instant::now(), pointer, modifiers);
            input.wake();
        }
    });
    area.add_controller(scroll);

    // Trackpad pinch: the strip and the score view zoom with it. GTK reports the
    // gesture's *cumulative* scale, while egui expects the factor since the last frame;
    // sending the cumulative value multiplied the zoom on every update and could leave the
    // view stuck. Send the ratio and reset it when the gesture starts or ends.
    let zoom = gtk4::GestureZoom::new();
    let previous = Rc::new(Cell::new(1.0_f64));
    zoom.connect_begin({
        let previous = Rc::clone(&previous);
        move |_gesture, _sequence| {
            previous.set(1.0);
            if std::env::var_os("GSCORE_DEBUG_POINTER").is_some() {
                log::info!("pinch begin");
            }
        }
    });
    zoom.connect_scale_changed({
        let input = Rc::clone(input);
        let previous = Rc::clone(&previous);
        move |gesture, scale| {
            // GTK can deliver a stray update after the gesture ended; it must not keep
            // zooming while the user scrolls.
            if !gesture.is_active() {
                if std::env::var_os("GSCORE_DEBUG_POINTER").is_some() {
                    log::info!("pinch scale={scale} ignored (inactive)");
                }
                return;
            }
            if let Some(delta) = pinch_delta(&previous, scale) {
                if std::env::var_os("GSCORE_DEBUG_POINTER").is_some() {
                    log::info!("pinch scale={scale} delta={delta}");
                }
                input.borrow_mut().push(egui::Event::Zoom(delta));
            }
        }
    });
    zoom.connect_end({
        let previous = Rc::clone(&previous);
        move |_gesture, _sequence| {
            previous.set(1.0);
            if std::env::var_os("GSCORE_DEBUG_POINTER").is_some() {
                log::info!("pinch end");
            }
        }
    });
    area.add_controller(zoom);
}

/// Installs the file-drop target: a dropped file opens like File › Open.
pub(crate) fn install_drops(area: &gtk4::GLArea, input: &Rc<RefCell<Input>>) {
    let input = Rc::clone(input);
    let target = gtk4::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    target.connect_drop(move |_target, value, _x, _y| {
        let Ok(files) = value.get::<gdk::FileList>() else {
            return false;
        };
        let mut any = false;
        for file in files.files() {
            if let Some(path) = file.path() {
                input.borrow_mut().push_dropped(path);
                any = true;
            }
        }
        any
    });
    area.add_controller(target);
}

/// Installs the window focus signal: egui receives `WindowFocused` and releases keys.
pub(crate) fn install_focus(window: &gtk4::ApplicationWindow, input: &Rc<RefCell<Input>>) {
    window.connect_notify_local(Some("is-active"), {
        let input = Rc::clone(input);
        move |window, _property| {
            let focused = window.is_active();
            let mut input = input.borrow_mut();
            if input.focused != focused {
                input.focused = focused;
                input.push(egui::Event::WindowFocused(focused));
            }
        }
    });
}

fn push_button(
    input: &Rc<RefCell<Input>>,
    gesture: &gtk4::GestureClick,
    x: f64,
    y: f64,
    pressed: bool,
) {
    let button = match gesture.current_button() {
        2 => egui::PointerButton::Middle,
        3 => egui::PointerButton::Secondary,
        8 => egui::PointerButton::Extra1,
        9 => egui::PointerButton::Extra2,
        _ => egui::PointerButton::Primary,
    };
    let mut input = input.borrow_mut();
    let position = egui::pos2(x as f32, y as f32);
    input.pointer = Some(position);
    let modifiers = event_modifiers(gesture, input.modifiers);
    // The press's own modifier state, not the last key event's: on X11 a Shift press
    // carries the state from before the Shift (its release carries it afterwards), so
    // the tracked state is stale until another key arrives and a Shift-click saw none.
    if input.modifiers != modifiers {
        input.modifiers = modifiers;
        input.push(egui::Event::ModifiersChanged(modifiers));
    }
    if std::env::var_os("GSCORE_DEBUG_POINTER").is_some() {
        log::info!(
            "pointer {} x={x} y={y} button={} modifiers={modifiers:?}",
            if pressed { "press" } else { "release" },
            gesture.current_button()
        );
    }
    input.push(egui::Event::PointerButton {
        pos: position,
        button,
        pressed,
        modifiers,
    });
}

/// The modifier state carried by the gesture's event, or `fallback` when the gesture has
/// none (a signal emitted by hand).
fn event_modifiers(gesture: &gtk4::GestureClick, fallback: egui::Modifiers) -> egui::Modifiers {
    gesture
        .last_updated_sequence()
        .and_then(|sequence| gesture.last_event(Some(&sequence)))
        .map_or(fallback, |event| gdk_modifiers(event.modifier_state()))
}

/// Keeps the tracked modifier state current from the events that carry one: the pointer's have
/// the state as it is now, a key's the state before it (see [`key_modifiers`]).
fn sync_event_modifiers(input: &Rc<RefCell<Input>>, event: &gdk::Event) {
    // A key, a click or fingers put on the trackpad stop a view that is still going.
    if matches!(
        event.event_type(),
        gdk::EventType::KeyPress
            | gdk::EventType::ButtonPress
            | gdk::EventType::TouchBegin
            | gdk::EventType::TouchpadHold
            | gdk::EventType::TouchpadPinch
    ) {
        input.borrow_mut().coast.stop();
    }
    if !matches!(
        event.event_type(),
        gdk::EventType::KeyPress
            | gdk::EventType::KeyRelease
            | gdk::EventType::ButtonPress
            | gdk::EventType::ButtonRelease
            | gdk::EventType::MotionNotify
            | gdk::EventType::Scroll
            | gdk::EventType::TouchBegin
            | gdk::EventType::TouchUpdate
            | gdk::EventType::TouchEnd
            | gdk::EventType::TouchCancel
    ) {
        return;
    }
    let state = event.modifier_state();
    let mut input = input.borrow_mut();
    let modifiers = event.downcast_ref::<gdk::KeyEvent>().map_or_else(
        || gdk_modifiers(state),
        |key| {
            let pressed = event.event_type() == gdk::EventType::KeyPress;
            key_modifiers(state, key.keyval(), pressed, &input.held)
        },
    );
    if input.modifiers != modifiers {
        input.modifiers = modifiers;
        input.push(egui::Event::ModifiersChanged(modifiers));
    }
}

/// The modifiers held once `key` is pressed or released. A key event's `state` is the one
/// before it: a Shift press came without Shift and its release still with it, so what Shift
/// changes on the screen waited for the pointer to move. `held` are the keys that are down.
fn key_modifiers(
    state: gdk::ModifierType,
    key: gdk::Key,
    pressed: bool,
    held: &std::collections::HashSet<u32>,
) -> egui::Modifiers {
    use gdk::Key;
    /// The keys of each modifier, left and right (Alt is Meta while Shift is held).
    const KEYS: [(gdk::ModifierType, &[Key]); 3] = [
        (gdk::ModifierType::SHIFT_MASK, &[Key::Shift_L, Key::Shift_R]),
        (
            gdk::ModifierType::CONTROL_MASK,
            &[Key::Control_L, Key::Control_R],
        ),
        (
            gdk::ModifierType::ALT_MASK,
            &[Key::Alt_L, Key::Alt_R, Key::Meta_L, Key::Meta_R],
        ),
    ];
    let mut state = state;
    for (mask, keys) in KEYS {
        if keys.contains(&key) {
            // Released, it still counts while the one on the other side is down.
            let other = |other: &Key| *other != key && held.contains(&other.into_glib());
            state.set(mask, pressed || keys.iter().any(other));
        }
    }
    gdk_modifiers(state)
}

/// GDK modifiers to egui's. On Linux the command key is Ctrl (there is no mac_cmd).
pub(crate) fn gdk_modifiers(state: gdk::ModifierType) -> egui::Modifiers {
    egui::Modifiers {
        alt: state.contains(gdk::ModifierType::ALT_MASK),
        ctrl: state.contains(gdk::ModifierType::CONTROL_MASK),
        shift: state.contains(gdk::ModifierType::SHIFT_MASK),
        mac_cmd: false,
        command: state.contains(gdk::ModifierType::CONTROL_MASK),
    }
}

/// Whether this key press types text: not Ctrl/Alt, but AltGr (Ctrl+Alt) does.
pub(crate) fn wants_text(modifiers: egui::Modifiers) -> bool {
    !modifiers.ctrl && !modifiers.alt || (modifiers.ctrl && modifiers.alt)
}

fn is_printable(character: char) -> bool {
    let private = ('\u{100000}'..='\u{10fffd}').contains(&character);
    !private && !character.is_control()
}

pub(crate) fn is_cut_command(modifiers: egui::Modifiers, key: egui::Key) -> bool {
    key == egui::Key::Cut
        || (modifiers.command_only() && key == egui::Key::X)
        || (cfg!(target_os = "windows") && modifiers.shift && key == egui::Key::Delete)
}

pub(crate) fn is_copy_command(modifiers: egui::Modifiers, key: egui::Key) -> bool {
    key == egui::Key::Copy
        || (modifiers.command_only() && key == egui::Key::C)
        || (cfg!(target_os = "windows") && modifiers.ctrl && key == egui::Key::Insert)
}

pub(crate) fn is_paste_command(modifiers: egui::Modifiers, key: egui::Key) -> bool {
    key == egui::Key::Paste
        || (modifiers.command_only() && key == egui::Key::V)
        || (cfg!(target_os = "windows") && modifiers.shift && key == egui::Key::Insert)
}

/// The CSS cursor name GTK uses for an egui cursor.
pub(crate) fn cursor_name(icon: egui::CursorIcon) -> &'static str {
    match icon {
        egui::CursorIcon::Default => "default",
        egui::CursorIcon::None => "none",
        egui::CursorIcon::ContextMenu => "context-menu",
        egui::CursorIcon::Help => "help",
        egui::CursorIcon::PointingHand => "pointer",
        egui::CursorIcon::Progress => "progress",
        egui::CursorIcon::Wait => "wait",
        egui::CursorIcon::Cell => "cell",
        egui::CursorIcon::Crosshair => "crosshair",
        egui::CursorIcon::Text => "text",
        egui::CursorIcon::VerticalText => "vertical-text",
        egui::CursorIcon::Alias => "alias",
        egui::CursorIcon::Copy => "copy",
        egui::CursorIcon::Move => "move",
        egui::CursorIcon::NoDrop => "no-drop",
        egui::CursorIcon::NotAllowed => "not-allowed",
        egui::CursorIcon::Grab => "grab",
        egui::CursorIcon::Grabbing => "grabbing",
        egui::CursorIcon::AllScroll => "all-scroll",
        egui::CursorIcon::ResizeHorizontal => "ew-resize",
        egui::CursorIcon::ResizeNeSw => "nesw-resize",
        egui::CursorIcon::ResizeNwSe => "nwse-resize",
        egui::CursorIcon::ResizeVertical => "ns-resize",
        egui::CursorIcon::ResizeEast => "e-resize",
        egui::CursorIcon::ResizeSouthEast => "se-resize",
        egui::CursorIcon::ResizeSouth => "s-resize",
        egui::CursorIcon::ResizeSouthWest => "sw-resize",
        egui::CursorIcon::ResizeWest => "w-resize",
        egui::CursorIcon::ResizeNorthWest => "nw-resize",
        egui::CursorIcon::ResizeNorth => "n-resize",
        egui::CursorIcon::ResizeNorthEast => "ne-resize",
        egui::CursorIcon::ResizeColumn => "col-resize",
        egui::CursorIcon::ResizeRow => "row-resize",
        egui::CursorIcon::ZoomIn => "zoom-in",
        egui::CursorIcon::ZoomOut => "zoom-out",
    }
}

// X11 keyval constants (gdkkeysyms.h) used below.
const GDK_BACKSPACE: u32 = 0xff08;
const GDK_TAB: u32 = 0xff09;
const GDK_RETURN: u32 = 0xff0d;
const GDK_ESCAPE: u32 = 0xff1b;
const GDK_DELETE: u32 = 0xffff;
const GDK_INSERT: u32 = 0xff63;
const GDK_HOME: u32 = 0xff50;
const GDK_END: u32 = 0xff57;
const GDK_PAGE_UP: u32 = 0xff55;
const GDK_PAGE_DOWN: u32 = 0xff56;
const GDK_LEFT: u32 = 0xff51;
const GDK_UP: u32 = 0xff52;
const GDK_RIGHT: u32 = 0xff53;
const GDK_DOWN: u32 = 0xff54;
const GDK_KP_ENTER: u32 = 0xff8d;
const GDK_KP_SPACE: u32 = 0xff80;
const GDK_KP_ADD: u32 = 0xffab;
const GDK_KP_SUBTRACT: u32 = 0xffad;
const GDK_KP_DECIMAL: u32 = 0xffae;
const GDK_KP_DIVIDE: u32 = 0xffaf;
const GDK_KP_0: u32 = 0xffb0;
/// The zoom factor since the previous pinch update, from GTK's cumulative scale.
fn pinch_delta(previous: &Cell<f64>, scale: f64) -> Option<f32> {
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let delta = scale / previous.get().max(f64::EPSILON);
    previous.set(scale);
    ((delta - 1.0).abs() > f64::EPSILON).then_some(delta as f32)
}

#[cfg(test)]
const GDK_KP_7: u32 = 0xffb7;
const GDK_KP_9: u32 = 0xffb9;
const GDK_KP_EQUAL: u32 = 0xffbd;
const GDK_F1: u32 = 0xffbe;
const GDK_F24: u32 = 0xffd5;

/// The logical egui key of a GDK keyval (layout-aware), or `None` for a key egui has no
/// name for (a dead key, a modifier, a media key).
pub(crate) fn logical_key(keyval: u32) -> Option<egui::Key> {
    use egui::Key;
    let key = match keyval {
        GDK_BACKSPACE => Key::Backspace,
        GDK_TAB => Key::Tab,
        GDK_RETURN | GDK_KP_ENTER => Key::Enter,
        GDK_ESCAPE => Key::Escape,
        GDK_DELETE => Key::Delete,
        GDK_INSERT => Key::Insert,
        GDK_HOME => Key::Home,
        GDK_END => Key::End,
        GDK_PAGE_UP => Key::PageUp,
        GDK_PAGE_DOWN => Key::PageDown,
        GDK_LEFT => Key::ArrowLeft,
        GDK_UP => Key::ArrowUp,
        GDK_RIGHT => Key::ArrowRight,
        GDK_DOWN => Key::ArrowDown,
        GDK_KP_SPACE => Key::Space,
        GDK_KP_ADD => Key::Plus,
        GDK_KP_SUBTRACT => Key::Minus,
        GDK_KP_DIVIDE => Key::Slash,
        GDK_KP_DECIMAL => Key::Period,
        GDK_KP_EQUAL => Key::Equals,
        GDK_KP_0..=GDK_KP_9 => num_key(keyval.saturating_sub(GDK_KP_0))?,
        GDK_F1..=GDK_F24 => f_key(keyval.saturating_sub(GDK_F1))?,
        0x20 => Key::Space,
        0x2c => Key::Comma,
        0x2d => Key::Minus,
        0x2e => Key::Period,
        0x2f => Key::Slash,
        0x3a => Key::Colon,
        0x3b => Key::Semicolon,
        0x3d => Key::Equals,
        0x3f => Key::Questionmark,
        0x5b => Key::OpenBracket,
        0x5c => Key::Backslash,
        0x5d => Key::CloseBracket,
        0x60 => Key::Backtick,
        0x7b => Key::OpenCurlyBracket,
        0x7c => Key::Pipe,
        0x7d => Key::CloseCurlyBracket,
        // `!`/`+`/`'` are shifted variants of other keyvals; they only arrive as their own
        // keyval with a layout that has them unshifted.
        0x21 => Key::Exclamationmark,
        0x27 => Key::Quote,
        0x2b => Key::Plus,
        0x30..=0x39 => num_key(keyval.saturating_sub(0x30))?,
        0x41..=0x5a => letter_key(keyval.saturating_sub(0x41))?,
        0x61..=0x7a => letter_key(keyval.saturating_sub(0x61))?,
        _ => return None,
    };
    Some(key)
}

fn num_key(index: u32) -> Option<egui::Key> {
    use egui::Key;
    Some(match index {
        0 => Key::Num0,
        1 => Key::Num1,
        2 => Key::Num2,
        3 => Key::Num3,
        4 => Key::Num4,
        5 => Key::Num5,
        6 => Key::Num6,
        7 => Key::Num7,
        8 => Key::Num8,
        9 => Key::Num9,
        _ => return None,
    })
}

fn letter_key(index: u32) -> Option<egui::Key> {
    use egui::Key;
    Some(match index {
        0 => Key::A,
        1 => Key::B,
        2 => Key::C,
        3 => Key::D,
        4 => Key::E,
        5 => Key::F,
        6 => Key::G,
        7 => Key::H,
        8 => Key::I,
        9 => Key::J,
        10 => Key::K,
        11 => Key::L,
        12 => Key::M,
        13 => Key::N,
        14 => Key::O,
        15 => Key::P,
        16 => Key::Q,
        17 => Key::R,
        18 => Key::S,
        19 => Key::T,
        20 => Key::U,
        21 => Key::V,
        22 => Key::W,
        23 => Key::X,
        24 => Key::Y,
        25 => Key::Z,
        _ => return None,
    })
}

fn f_key(index: u32) -> Option<egui::Key> {
    use egui::Key;
    Some(match index {
        0 => Key::F1,
        1 => Key::F2,
        2 => Key::F3,
        3 => Key::F4,
        4 => Key::F5,
        5 => Key::F6,
        6 => Key::F7,
        7 => Key::F8,
        8 => Key::F9,
        9 => Key::F10,
        10 => Key::F11,
        11 => Key::F12,
        12 => Key::F13,
        13 => Key::F14,
        14 => Key::F15,
        15 => Key::F16,
        16 => Key::F17,
        17 => Key::F18,
        18 => Key::F19,
        19 => Key::F20,
        20 => Key::F21,
        21 => Key::F22,
        22 => Key::F23,
        23 => Key::F24,
        _ => return None,
    })
}

/// The egui key at a US QWERTY position, from a GDK hardware keycode.
///
/// GDK's keycode is an XKB keycode (the evdev code + 8) on X11 and on Wayland alike: GDK
/// adds the 8 on Wayland too. (Reading Wayland's as bare evdev codes put every position 8
/// codes off, so Ctrl+Shift with + and - found no key on a layout whose Shift types `*`.)
pub(crate) fn physical_key(keycode: u32) -> Option<egui::Key> {
    let evdev = keycode.checked_sub(8)?;
    use egui::Key;
    let key = match evdev {
        1 => Key::Escape,
        2 => Key::Num1,
        3 => Key::Num2,
        4 => Key::Num3,
        5 => Key::Num4,
        6 => Key::Num5,
        7 => Key::Num6,
        8 => Key::Num7,
        9 => Key::Num8,
        10 => Key::Num9,
        11 => Key::Num0,
        12 => Key::Minus,
        13 => Key::Equals,
        14 => Key::Backspace,
        15 => Key::Tab,
        16 => Key::Q,
        17 => Key::W,
        18 => Key::E,
        19 => Key::R,
        20 => Key::T,
        21 => Key::Y,
        22 => Key::U,
        23 => Key::I,
        24 => Key::O,
        25 => Key::P,
        26 => Key::OpenBracket,
        27 => Key::CloseBracket,
        28 => Key::Enter,
        30 => Key::A,
        31 => Key::S,
        32 => Key::D,
        33 => Key::F,
        34 => Key::G,
        35 => Key::H,
        36 => Key::J,
        37 => Key::K,
        38 => Key::L,
        39 => Key::Semicolon,
        40 => Key::Quote,
        41 => Key::Backtick,
        43 => Key::Backslash,
        44 => Key::Z,
        45 => Key::X,
        46 => Key::C,
        47 => Key::V,
        48 => Key::B,
        49 => Key::N,
        50 => Key::M,
        51 => Key::Comma,
        52 => Key::Period,
        53 => Key::Slash,
        57 => Key::Space,
        59 => Key::F1,
        60 => Key::F2,
        61 => Key::F3,
        62 => Key::F4,
        63 => Key::F5,
        64 => Key::F6,
        65 => Key::F7,
        66 => Key::F8,
        67 => Key::F9,
        68 => Key::F10,
        71 => Key::Num7,
        72 => Key::Num8,
        73 => Key::Num9,
        74 => Key::Minus,
        75 => Key::Num4,
        76 => Key::Num5,
        77 => Key::Num6,
        78 => Key::Plus,
        79 => Key::Num1,
        80 => Key::Num2,
        81 => Key::Num3,
        82 => Key::Num0,
        83 => Key::Period,
        87 => Key::F11,
        88 => Key::F12,
        96 => Key::Enter,
        98 => Key::Slash,
        102 => Key::Home,
        103 => Key::ArrowUp,
        104 => Key::PageUp,
        105 => Key::ArrowLeft,
        106 => Key::ArrowRight,
        107 => Key::End,
        108 => Key::ArrowDown,
        109 => Key::PageDown,
        110 => Key::Insert,
        111 => Key::Delete,
        117 => Key::Equals,
        _ => return None,
    };
    Some(key)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// GTK reports a modifier's press with the state before it and its release with the state
    /// it still had; the app sees the one after, at once.
    #[test]
    fn a_modifier_counts_from_its_own_press_to_its_release() {
        use gdk::{Key, ModifierType};
        let (none, shift) = (ModifierType::empty(), ModifierType::SHIFT_MASK);
        let control = ModifierType::CONTROL_MASK;
        let mut held = std::collections::HashSet::new();
        let seen = |state, key, pressed, held: &_| {
            let now = key_modifiers(state, key, pressed, held);
            (now.ctrl, now.shift, now.alt)
        };
        assert_eq!(
            seen(control, Key::Shift_L, true, &held),
            (true, true, false)
        );
        assert_eq!(
            seen(control | shift, Key::Shift_L, false, &held),
            (true, false, false)
        );
        assert_eq!(
            seen(none, Key::Control_R, true, &held),
            (true, false, false)
        );
        assert_eq!(seen(none, Key::Alt_L, true, &held), (false, false, true));
        assert_eq!(seen(shift, Key::a, true, &held), (false, true, false));
        // The other Shift is still down.
        let _ = held.insert(Key::Shift_R.into_glib());
        assert_eq!(
            seen(shift, Key::Shift_L, false, &held),
            (false, true, false)
        );
    }

    /// Ctrl+C, Ctrl+V, Tab and a letter pressed during one slow frame: the clipboard is read
    /// after the copy was handled, and Tab waits for the paste.
    #[test]
    fn keys_after_a_paste_wait_for_its_text() {
        let text = |text: &str| egui::Event::Text(text.to_owned());
        let paste = |text: &str| egui::Event::Paste(text.to_owned());
        let mut input = Input::default();
        input.push(egui::Event::Copy);
        input.push_paste();
        input.push(text("x"));
        input.push_paste();
        assert_eq!(input.take_events(), [egui::Event::Copy]);
        let first = input.paste_to_read().unwrap();
        assert_eq!(input.paste_to_read(), None, "read once");
        assert_eq!(input.take_events(), []);
        input.finish_paste(first, Some("a".to_owned()));
        assert_eq!(input.take_events(), [paste("a"), text("x")]);
        // The timeout of a paste that was answered changes nothing.
        input.finish_paste(first, None);
        // A clipboard that does not answer holds the keys only so long; its text still
        // counts when it comes late.
        let second = input.paste_to_read().unwrap();
        input.push(text("y"));
        input.finish_paste(second, None);
        assert_eq!(input.take_events(), [text("y")]);
        input.finish_paste(second, Some("b".to_owned()));
        assert_eq!(input.take_events(), [paste("b")]);
    }

    /// Input arrives between frames: every event must ask the window to draw, or egui
    /// would only see the key when some other repaint happens (a key press did nothing
    /// until the pointer moved).
    #[test]
    fn an_event_asks_for_a_frame() {
        let frames = Rc::new(Cell::new(0_u32));
        let counter = Rc::clone(&frames);
        let mut input = Input::default();
        input.set_wake(Rc::new(move || {
            counter.set(counter.get().saturating_add(1));
        }));
        input.push(egui::Event::PointerGone);
        assert_eq!(frames.get(), 1);
        input.push_dropped(std::path::PathBuf::from("/tmp/song.gp"));
        assert_eq!(frames.get(), 2);
    }

    #[test]
    fn pinch_scale_becomes_a_per_frame_factor() {
        let previous = Cell::new(1.0_f64);
        assert_eq!(pinch_delta(&previous, 1.2), Some(1.2));
        let next = pinch_delta(&previous, 1.4).expect("1.4 / 1.2 is a change");
        assert!((next - 1.4 / 1.2).abs() < 1e-6, "{next}");
        // The same cumulative scale again is not another zoom step.
        assert_eq!(pinch_delta(&previous, 1.4), None);
        assert_eq!(pinch_delta(&previous, 0.0), None);
    }

    #[test]
    fn letters_and_digits_are_logical_keys() {
        assert_eq!(logical_key(u32::from(b'a')), Some(egui::Key::A));
        assert_eq!(logical_key(u32::from(b'Z')), Some(egui::Key::Z));
        assert_eq!(logical_key(u32::from(b'5')), Some(egui::Key::Num5));
        assert_eq!(logical_key(GDK_LEFT), Some(egui::Key::ArrowLeft));
        assert_eq!(logical_key(GDK_F1), Some(egui::Key::F1));
        assert_eq!(logical_key(GDK_F24), Some(egui::Key::F24));
        assert_eq!(logical_key(GDK_KP_7), Some(egui::Key::Num7));
        assert_eq!(logical_key(GDK_KP_ADD), Some(egui::Key::Plus));
        assert_eq!(logical_key(GDK_KP_ENTER), Some(egui::Key::Enter));
        // A dead key and a modifier are not keys egui runs commands for.
        assert_eq!(logical_key(0xfe51), None);
        assert_eq!(logical_key(0xffe1), None);
    }

    #[test]
    fn punctuation_is_mapped() {
        assert_eq!(logical_key(u32::from(b'-')), Some(egui::Key::Minus));
        assert_eq!(logical_key(u32::from(b'+')), Some(egui::Key::Plus));
        assert_eq!(logical_key(u32::from(b'/')), Some(egui::Key::Slash));
        assert_eq!(logical_key(u32::from(b'[')), Some(egui::Key::OpenBracket));
        assert_eq!(logical_key(u32::from(b'`')), Some(egui::Key::Backtick));
    }

    #[test]
    fn physical_keys_follow_qwerty_on_x11_and_wayland() {
        // XKB keycodes (evdev + 8) on both.
        assert_eq!(physical_key(38), Some(egui::Key::A));
        assert_eq!(physical_key(24), Some(egui::Key::Q));
        assert_eq!(physical_key(67), Some(egui::Key::F1));
        assert_eq!(physical_key(113), Some(egui::Key::ArrowLeft));
        assert_eq!(physical_key(87), Some(egui::Key::Num1));
        // A German layout's + and - keys (the US `]` and `/`), and the 0.
        assert_eq!(physical_key(35), Some(egui::Key::CloseBracket));
        assert_eq!(physical_key(61), Some(egui::Key::Slash));
        assert_eq!(physical_key(19), Some(egui::Key::Num0));
        assert_eq!(physical_key(3), None);
        assert_eq!(physical_key(999), None);
    }

    #[test]
    fn modifiers_and_text_follow_the_layout() {
        let ctrl = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        assert!(!wants_text(ctrl));
        assert!(wants_text(egui::Modifiers::default()));
        assert!(wants_text(egui::Modifiers {
            ctrl: true,
            alt: true,
            ..Default::default()
        }));
    }

    #[test]
    fn clipboard_shortcuts_need_command_only() {
        let ctrl = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        assert!(is_copy_command(ctrl, egui::Key::C));
        assert!(is_cut_command(ctrl, egui::Key::X));
        assert!(is_paste_command(ctrl, egui::Key::V));
        // Ctrl+Shift+C is `copy_all_tracks` in the app, not a clipboard copy.
        let ctrl_shift = egui::Modifiers {
            shift: true,
            ..ctrl
        };
        assert!(!is_copy_command(ctrl_shift, egui::Key::C));
    }
}
