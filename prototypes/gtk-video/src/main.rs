//! Prototype: egui inside a GTK 4 window, WebKitGTK's view over egui's "Video" window.
//!
//! `cargo run --release -- [VIDEO_ID]` (Big Buck Bunny, CC BY, without an id).
//!
//! - egui is drawn into a `GtkGLArea` with egui's OpenGL renderer (`egui_glow`).
//! - A WebKit view sits in a `GtkOverlay` above it, moved and sized every frame to the
//!   inside of egui's floating "Video" window: one window, so Wayland needs no positioning.
//! - The page is YouTube's official embedded player (IFrame API).
//! - The egui panel shows what YouTube reports: quality, time, state.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gtk4::prelude::*;
use gtk4::{gdk, glib};
use webkit6::prelude::*;

const DEFAULT_VIDEO: &str = "aqz-KE-bpKQ";
/// The page's address as YouTube sees it (it refuses embeds without one).
const BASE: &str = "http://localhost/";

fn page(video: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8">
<meta name="referrer" content="strict-origin-when-cross-origin">
<style>html,body{{margin:0;height:100%;background:#000;overflow:hidden}}#p{{width:100%;height:100%}}</style>
</head><body><div id="p"></div>
<script>
var player = null;
function onYouTubeIframeAPIReady() {{
  player = new YT.Player("p", {{
    width: "100%", height: "100%", videoId: "{video}",
    playerVars: {{ playsinline: 1, rel: 0 }},
  }});
}}
function report() {{
  if (!player || !player.getPlaybackQuality) return "loading";
  return player.getPlaybackQuality() + " · " + player.getCurrentTime().toFixed(1) + " s · state "
    + player.getPlayerState() + " · offered " + player.getAvailableQualityLevels().join(",");
}}
</script>
<script src="https://www.youtube.com/iframe_api"></script>
</body></html>"#
    )
}

/// What the egui side keeps between frames.
struct State {
    ctx: egui::Context,
    painter: Option<egui_glow::Painter>,
    events: Vec<egui::Event>,
    pointer: Option<egui::Pos2>,
    modifiers: egui::Modifiers,
    start: Instant,
    /// Where egui's Video window wants the web view (points), set by the last frame.
    video_rect: Option<egui::Rect>,
    report: String,
    command: Option<&'static str>,
    frames: u64,
    fps_since: Instant,
    fps: f64,
}

fn main() -> glib::ExitCode {
    let video = std::env::args()
        .nth(1)
        .filter(|id| id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        .unwrap_or_else(|| DEFAULT_VIDEO.to_owned());
    let app = gtk4::Application::builder()
        .application_id("org.guitarscore.GtkVideoPrototype")
        .build();
    app.connect_activate(move |app| build(app, &video));
    app.run_with_args::<&str>(&[])
}

fn build(app: &gtk4::Application, video: &str) {
    let window = gtk4::ApplicationWindow::builder()
        .application(app)
        .title("GuitarScore · GTK video prototype")
        .default_width(1200)
        .default_height(800)
        .build();
    let overlay = gtk4::Overlay::new();
    let area = gtk4::GLArea::new();
    area.set_hexpand(true);
    area.set_vexpand(true);
    area.set_focusable(true);
    area.set_can_focus(true);
    overlay.set_child(Some(&area));

    let web = webkit6::WebView::new();
    web.set_halign(gtk4::Align::Start);
    web.set_valign(gtk4::Align::Start);
    web.set_visible(false);
    if let Some(settings) = webkit6::prelude::WebViewExt::settings(&web) {
        settings.set_media_playback_requires_user_gesture(false);
        settings.set_hardware_acceleration_policy(webkit6::HardwareAccelerationPolicy::Always);
    }
    web.load_html(&page(video), Some(BASE));
    overlay.add_overlay(&web);
    window.set_child(Some(&overlay));

    let state = Rc::new(RefCell::new(State {
        ctx: egui::Context::default(),
        painter: None,
        events: Vec::new(),
        pointer: None,
        modifiers: egui::Modifiers::NONE,
        start: Instant::now(),
        video_rect: None,
        report: "loading".to_owned(),
        command: None,
        frames: 0,
        fps_since: Instant::now(),
        fps: 0.0,
    }));

    // OpenGL for egui: function pointers through libepoxy, as GTK itself uses.
    area.connect_realize({
        let state = state.clone();
        move |area| {
            area.make_current();
            if let Some(error) = area.error() {
                eprintln!("GL: {error}");
                return;
            }
            // GTK 4 makes its GL contexts with EGL (Wayland and X11): EGL hands out the GL
            // functions of the current context.
            // SAFETY: loading the system's EGL library runs no code of ours.
            let library = match unsafe { libloading::Library::new("libEGL.so.1") } {
                Ok(library) => library,
                Err(error) => {
                    eprintln!("EGL: {error}");
                    return;
                }
            };
            type GetProcAddress =
                unsafe extern "C" fn(*const std::ffi::c_char) -> *const std::ffi::c_void;
            // SAFETY: eglGetProcAddress has this signature (EGL 1.0 on).
            let get: libloading::Symbol<GetProcAddress> =
                match unsafe { library.get(b"eglGetProcAddress\0") } {
                    Ok(get) => get,
                    Err(error) => {
                        eprintln!("eglGetProcAddress: {error}");
                        return;
                    }
                };
            // SAFETY: the loader returns GL functions of the area's current context.
            let gl = unsafe {
                egui_glow::glow::Context::from_loader_function(|name| {
                    let name = std::ffi::CString::new(name).unwrap_or_default();
                    get(name.as_ptr())
                })
            };
            // The library stays loaded for the program's life.
            std::mem::forget(library);
            match egui_glow::Painter::new(Arc::new(gl), "", None, false) {
                Ok(painter) => state.borrow_mut().painter = Some(painter),
                Err(error) => eprintln!("egui painter: {error}"),
            }
        }
    });

    area.connect_render({
        let state = state.clone();
        let web = web.clone();
        move |area, _| {
            render(area, &web, &state);
            glib::Propagation::Stop
        }
    });

    // Redraw every frame of the display (a prototype: simple, and shows the frame rate).
    area.add_tick_callback(|area, _| {
        area.queue_render();
        glib::ControlFlow::Continue
    });

    // The YouTube player's report, twice a second.
    glib::timeout_add_local(std::time::Duration::from_millis(500), {
        let state = state.clone();
        let web = web.clone();
        move || {
            let state = state.clone();
            web.evaluate_javascript(
                "report()",
                None,
                None,
                gtk4::gio::Cancellable::NONE,
                move |result| {
                    if let Ok(value) = result {
                        state.borrow_mut().report = value.to_str().to_string();
                    }
                },
            );
            glib::ControlFlow::Continue
        }
    });

    input(&area, &state);
    window.present();
    area.grab_focus();
    shot_mode(&window, &web, &state);
}

/// `GSCORE_PROTO_SHOT=OUT.png:SECONDS` (a check without a screen): the video starts muted,
/// and after SECONDS the window is saved as OUT.png, the report printed, and the app quits.
fn shot_mode(window: &gtk4::ApplicationWindow, web: &webkit6::WebView, state: &Rc<RefCell<State>>) {
    let Ok(spec) = std::env::var("GSCORE_PROTO_SHOT") else {
        return;
    };
    let (out, seconds) = spec.rsplit_once(':').unwrap_or((spec.as_str(), "20"));
    let out = out.to_owned();
    let seconds: u64 = seconds.parse().unwrap_or(20);
    // Muted, playing, as soon as the player is there.
    glib::timeout_add_local(std::time::Duration::from_millis(500), {
        let web = web.clone();
        move || {
            web.evaluate_javascript(
                "if (player && player.mute) { player.mute(); player.playVideo(); }",
                None,
                None,
                gtk4::gio::Cancellable::NONE,
                |_| {},
            );
            glib::ControlFlow::Continue
        }
    });
    let tries = Rc::new(RefCell::new(0_u32));
    glib::timeout_add_local(std::time::Duration::from_millis(500), {
        let window = window.clone();
        let state = state.clone();
        let started = Instant::now();
        move || {
            if started.elapsed().as_secs() < seconds {
                return glib::ControlFlow::Continue;
            }
            *tries.borrow_mut() += 1;
            let paintable = gtk4::WidgetPaintable::new(Some(&window));
            let (w, h) = (window.width(), window.height());
            let snapshot = gtk4::Snapshot::new();
            paintable.snapshot(&snapshot, w as f64, h as f64);
            let saved = match (snapshot.to_node(), window.renderer()) {
                (Some(node), Some(renderer)) => {
                    let texture = renderer.render_texture(&node, None);
                    texture.save_to_png(&out).is_ok()
                }
                _ => false,
            };
            if !saved && *tries.borrow() < 20 {
                return glib::ControlFlow::Continue;
            }
            println!("shot: {} after {} tries", if saved { out.as_str() } else { "failed" }, tries.borrow());
            let s = state.borrow();
            println!("egui frames: {:.0} a second", s.fps);
            println!("youtube: {}", s.report);
            window.close();
            glib::ControlFlow::Break
        }
    });
}

/// One egui frame into the GL area, then the web view moved to the Video window.
fn render(area: &gtk4::GLArea, web: &webkit6::WebView, state: &Rc<RefCell<State>>) {
    let scale = area.scale_factor() as f32;
    let size = egui::vec2(area.width() as f32, area.height() as f32);
    let mut command = None;
    {
        let mut s = state.borrow_mut();
        let events = std::mem::take(&mut s.events);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(s.start.elapsed().as_secs_f64()),
            events,
            ..Default::default()
        };
        s.frames += 1;
        let since = s.fps_since.elapsed().as_secs_f64();
        if since >= 1.0 {
            s.fps = s.frames as f64 / since;
            s.frames = 0;
            s.fps_since = Instant::now();
        }
        let report = s.report.clone();
        let fps = s.fps;
        let ctx = s.ctx.clone();
        ctx.set_pixels_per_point(scale);
        let mut video_rect = None;
        let mut output = ctx.run_ui(raw, |root| {
            let ctx = root.ctx().clone();
            egui::Panel::left("panel").show(root, |ui| {
                ui.heading("GuitarScore");
                ui.label("egui inside GTK 4, WebKitGTK over the Video window.");
                ui.separator();
                ui.label(format!("egui frames: {fps:.0} a second"));
                ui.label(format!("YouTube: {report}"));
                ui.separator();
                if ui.button("Play").clicked() {
                    command = Some("player.playVideo()");
                }
                if ui.button("Pause").clicked() {
                    command = Some("player.pauseVideo()");
                }
                if ui.button("Back 5 s").clicked() {
                    command = Some("player.seekTo(Math.max(0, player.getCurrentTime() - 5), true)");
                }
                ui.separator();
                ui.label("Move and resize the Video window: the video follows.");
                ui.label("Menus over the video are hidden behind it (as in the browser).");
                let mut text = String::new();
                ui.text_edit_singleline(&mut text);
            });
            egui::CentralPanel::default().show(root, |ui| {
                ui.label("The score would be here.");
            });
            egui::Window::new("Video")
                .default_pos(egui::pos2(520.0, 120.0))
                .default_size(egui::vec2(640.0, 360.0))
                .resizable(true)
                .show(&ctx, |ui| {
                    let room = ui.available_size().max(egui::vec2(160.0, 90.0));
                    let (rect, _) = ui.allocate_exact_size(room, egui::Sense::hover());
                    ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
                    video_rect = Some(rect);
                });
        });
        s.video_rect = video_rect;
        if let Some(painter) = s.painter.as_mut() {
            let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
            let px = [
                (size.x * scale).round() as u32,
                (size.y * scale).round() as u32,
            ];
            painter.clear(px, [0.1, 0.1, 0.1, 1.0]);
            painter.paint_and_update_textures(
                px,
                output.pixels_per_point,
                &primitives,
                &mut output.textures_delta,
            );
        }
        if let Some(command) = command {
            s.command = Some(command);
        }
    }
    // The web view where egui's Video window has its picture.
    match state.borrow().video_rect {
        Some(rect) => {
            web.set_margin_start(rect.min.x.round() as i32);
            web.set_margin_top(rect.min.y.round() as i32);
            web.set_size_request(rect.width().round() as i32, rect.height().round() as i32);
            web.set_visible(true);
        }
        None => web.set_visible(false),
    }
    if let Some(command) = state.borrow_mut().command.take() {
        web.evaluate_javascript(command, None, None, gtk4::gio::Cancellable::NONE, |_| {});
    }
}

/// GTK's pointer, scroll and keys to egui events.
fn input(area: &gtk4::GLArea, state: &Rc<RefCell<State>>) {
    let motion = gtk4::EventControllerMotion::new();
    motion.connect_motion({
        let state = state.clone();
        move |_, x, y| {
            let mut s = state.borrow_mut();
            let pos = egui::pos2(x as f32, y as f32);
            s.pointer = Some(pos);
            s.events.push(egui::Event::PointerMoved(pos));
        }
    });
    motion.connect_leave({
        let state = state.clone();
        move |_| state.borrow_mut().events.push(egui::Event::PointerGone)
    });
    area.add_controller(motion);

    let click = gtk4::GestureClick::new();
    click.set_button(0);
    let button_event = |state: &Rc<RefCell<State>>, gesture: &gtk4::GestureClick, x: f64, y: f64, pressed: bool| {
        let button = match gesture.current_button() {
            3 => egui::PointerButton::Secondary,
            2 => egui::PointerButton::Middle,
            _ => egui::PointerButton::Primary,
        };
        let mut s = state.borrow_mut();
        let modifiers = s.modifiers;
        s.events.push(egui::Event::PointerButton {
            pos: egui::pos2(x as f32, y as f32),
            button,
            pressed,
            modifiers,
        });
    };
    click.connect_pressed({
        let state = state.clone();
        move |gesture, _, x, y| {
            if let Some(widget) = gesture.widget() {
                widget.grab_focus();
            }
            button_event(&state, gesture, x, y, true);
        }
    });
    click.connect_released({
        let state = state.clone();
        move |gesture, _, x, y| button_event(&state, gesture, x, y, false)
    });
    area.add_controller(click);

    let scroll = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::BOTH_AXES);
    scroll.connect_scroll({
        let state = state.clone();
        move |_, dx, dy| {
            let mut s = state.borrow_mut();
            let modifiers = s.modifiers;
            s.events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(-dx as f32, -dy as f32),
                modifiers,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
            });
            glib::Propagation::Stop
        }
    });
    area.add_controller(scroll);

    let keys = gtk4::EventControllerKey::new();
    let key_event = |state: &Rc<RefCell<State>>, key: gdk::Key, mods: gdk::ModifierType, pressed: bool| {
        let modifiers = egui::Modifiers {
            alt: mods.contains(gdk::ModifierType::ALT_MASK),
            ctrl: mods.contains(gdk::ModifierType::CONTROL_MASK),
            shift: mods.contains(gdk::ModifierType::SHIFT_MASK),
            mac_cmd: false,
            command: mods.contains(gdk::ModifierType::CONTROL_MASK),
        };
        let mut s = state.borrow_mut();
        s.modifiers = modifiers;
        if let Some(egui_key) = key_name(key) {
            s.events.push(egui::Event::Key {
                key: egui_key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            });
        }
        if pressed
            && !modifiers.ctrl
            && let Some(c) = key.to_unicode()
            && !c.is_control()
        {
            s.events.push(egui::Event::Text(c.to_string()));
        }
    };
    keys.connect_key_pressed({
        let state = state.clone();
        move |_, key, _, mods| {
            key_event(&state, key, mods, true);
            glib::Propagation::Stop
        }
    });
    keys.connect_key_released({
        let state = state.clone();
        move |_, key, _, mods| key_event(&state, key, mods, false)
    });
    area.add_controller(keys);
}

/// The few keys the prototype needs.
fn key_name(key: gdk::Key) -> Option<egui::Key> {
    Some(match key {
        gdk::Key::BackSpace => egui::Key::Backspace,
        gdk::Key::Delete => egui::Key::Delete,
        gdk::Key::Return | gdk::Key::KP_Enter => egui::Key::Enter,
        gdk::Key::Escape => egui::Key::Escape,
        gdk::Key::Tab => egui::Key::Tab,
        gdk::Key::Left => egui::Key::ArrowLeft,
        gdk::Key::Right => egui::Key::ArrowRight,
        gdk::Key::Up => egui::Key::ArrowUp,
        gdk::Key::Down => egui::Key::ArrowDown,
        gdk::Key::space => egui::Key::Space,
        gdk::Key::Home => egui::Key::Home,
        gdk::Key::End => egui::Key::End,
        _ => return None,
    })
}
