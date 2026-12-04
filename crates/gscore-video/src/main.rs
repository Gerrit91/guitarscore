//! `gscore-video`: the desktop app's Video window (M27).
//!
//! The desktop app has no browser engine of its own, so it starts this small program, which
//! opens a window with the system's webview (WebView2 on Windows, WKWebView on macOS,
//! WebKitGTK on Linux) and plays the song's YouTube video in YouTube's own embedded player
//! there: the same page the browser build uses (`web/youtube.js`). Being a program of its
//! own, the app starts and plays on a machine without the webview library; only the video
//! is missing there.
//!
//! The page is served from `http://127.0.0.1:<port>/`: YouTube refuses to play an embed
//! whose page has no web address (its "error 153"), and a local address is one.
//!
//! **Talking to the app.** The app writes one JSON array per line to the program's input,
//! the call and its arguments:
//!
//! | line | does |
//! |---|---|
//! | `["show", id]` | shows the window with video `id` (a new id loads it) |
//! | `["hide"]` | hides the window; the video pauses |
//! | `["remove"]` | takes the video away and hides the window |
//! | `["play"]`, `["pause"]` | plays, pauses |
//! | `["seek", seconds]` | moves the video |
//! | `["rate", speed]` | the playback speed (YouTube rounds to the ones it offers) |
//! | `["volume", 0..100]` | the volume, 0 mutes |
//! | `["sign_in"]` | opens YouTube's own page in the window, to sign in (Premium: no ads) |
//!
//! and reads one JSON object per line from its output: `{"status": [ready, state, seconds,
//! duration, error, speed]}` ten times a second, `{"closed": true}` when the window's close
//! button hides it. The program ends when its input ends (the app quit or let it go).

use std::io::{BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;

use serde_json::Value;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::WindowBuilder;
use wry::{WebContext, WebViewBuilder};

/// YouTube's player, shared with the browser build.
const PLAYER_JS: &str = include_str!("../../../web/youtube.js");

/// The window around it: the player fills the page and follows the window's size; the
/// video id comes from the address (`?v=`) or from the app later.
const PAGE: &str = r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>Video</title>
<meta name="referrer" content="strict-origin-when-cross-origin">
<style>html,body{margin:0;height:100%;background:#000;overflow:hidden}</style>
</head><body>
<script>/*PLAYER*/</script>
<script>
let current = new URLSearchParams(location.search).get("v");
const fit = () => {
  if (current) guitarscoreVideo.show(current, 0, 0, innerWidth, innerHeight);
};
globalThis.guitarscoreDesktop = {
  load(id) {
    current = id;
    fit();
  },
};
addEventListener("resize", fit);
fit();
setInterval(() => {
  window.ipc.postMessage(JSON.stringify({ status: guitarscoreVideo.status() }));
}, 100);
</script>
</body></html>
"#;

/// The window's first size (the picture, 16:9) and its smallest.
const FIRST_SIZE: (f64, f64) = (480.0, 270.0);
const MIN_SIZE: (f64, f64) = (240.0, 135.0);

/// The calls the page's player takes as they come from the app.
const PLAYER_CALLS: &[&str] = &["play", "pause", "seek", "rate", "volume"];

/// What reaches the window's event loop.
#[derive(Debug)]
enum Message {
    /// A line from the app.
    Call(Vec<Value>),
    /// The app's input ended.
    Quit,
}

fn main() {
    if let Err(error) = run() {
        // The app reads this line and shows it.
        say(&serde_json::json!({ "error": error }));
        std::process::exit(1);
    }
}

/// One line to the app; the program ends when nobody reads them any more.
fn say(message: &Value) {
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{message}")
        .and_then(|()| out.flush())
        .is_err()
    {
        std::process::exit(0);
    }
}

/// The folder the webview keeps its cookies in (a YouTube sign-in), from `--data <dir>`.
fn data_dir() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--data" {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

/// Serves the page at a free local port; returns its address.
fn serve_page() -> Result<String, String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("no local address: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("no local address: {e}"))?
        .port();
    let page = PAGE.replace("/*PLAYER*/", PLAYER_JS);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            answer(stream, &page);
        }
    });
    Ok(format!("http://127.0.0.1:{port}/"))
}

/// Answers one request: the page for `/`, nothing else.
fn answer(mut stream: TcpStream, page: &str) {
    let mut request = [0_u8; 2048];
    let read = stream.read(&mut request).unwrap_or(0);
    let head = String::from_utf8_lossy(request.get(..read).unwrap_or_default());
    let path = head.split_whitespace().nth(1).unwrap_or("");
    let response = if path == "/" || path.starts_with("/?") {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
             Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
            page.len()
        )
    } else {
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
    };
    let _ = stream.write_all(response.as_bytes());
}

/// Passes the app's lines to the event loop; `Quit` when they end.
fn read_input(proxy: EventLoopProxy<Message>) {
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(Value::Array(call)) = serde_json::from_str(&line)
                && proxy.send_event(Message::Call(call)).is_err()
            {
                return;
            }
        }
        let _ = proxy.send_event(Message::Quit);
    });
}

/// The script that makes the page's player do `call` (`None`: not a player call). The
/// arguments are numbers, written as JSON, so nothing from the line runs as code.
fn player_script(call: &[Value]) -> Option<String> {
    let (name, args) = call.split_first()?;
    let name = name.as_str().filter(|name| PLAYER_CALLS.contains(name))?;
    let args: Vec<String> = args
        .iter()
        .filter_map(|arg| arg.as_f64())
        .map(|arg| arg.to_string())
        .collect();
    Some(format!(
        "globalThis.guitarscoreVideo && guitarscoreVideo.{name}({})",
        args.join(",")
    ))
}

/// A YouTube video id: 11 characters of `A-Z a-z 0-9 - _`.
fn video_id(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|id| {
        id.len() == 11
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    })
}

fn run() -> Result<(), String> {
    let page = serve_page()?;
    let event_loop = EventLoopBuilder::<Message>::with_user_event().build();
    read_input(event_loop.create_proxy());
    let window = WindowBuilder::new()
        .with_title("Video")
        .with_inner_size(LogicalSize::new(FIRST_SIZE.0, FIRST_SIZE.1))
        .with_min_inner_size(LogicalSize::new(MIN_SIZE.0, MIN_SIZE.1))
        .with_always_on_top(true)
        .with_visible(false)
        .build(&event_loop)
        .map_err(|e| format!("no window: {e}"))?;
    let mut context = WebContext::new(data_dir());
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(&page)
        .with_autoplay(true)
        .with_ipc_handler(|request| {
            if let Ok(message) = serde_json::from_str::<Value>(request.body()) {
                say(&message);
            }
        })
        // A link in the player (YouTube's logo, "Watch on YouTube") stays out of this
        // window: it is the player's window.
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny);
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let webview = builder.build(&window);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window
            .default_vbox()
            .ok_or_else(|| "no room for the webview".to_owned())?;
        builder.build_gtk(vbox)
    };
    let webview = webview.map_err(|e| format!("no webview: {e}"))?;
    // The page in the window is the player's (not YouTube's sign-in page).
    let mut on_page = true;
    let mut video: Option<String> = None;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        // The context lives as long as the webview that uses it.
        let _ = &context;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                let _ = webview.evaluate_script("globalThis.guitarscoreVideo?.hide()");
                window.set_visible(false);
                say(&serde_json::json!({ "closed": true }));
            }
            Event::UserEvent(Message::Quit) => *control_flow = ControlFlow::Exit,
            Event::UserEvent(Message::Call(call)) => match call.first().and_then(Value::as_str) {
                Some("show") => {
                    let Some(id) = video_id(call.get(1)) else {
                        return;
                    };
                    if !on_page {
                        let _ = webview.load_url(&format!("{page}?v={id}"));
                        on_page = true;
                    } else if video.as_deref() != Some(id) {
                        let _ =
                            webview.evaluate_script(&format!("guitarscoreDesktop.load({id:?})"));
                    }
                    video = Some(id.to_owned());
                    window.set_visible(true);
                }
                Some("hide") => {
                    let _ = webview.evaluate_script("globalThis.guitarscoreVideo?.hide()");
                    window.set_visible(false);
                }
                Some("remove") => {
                    let _ = webview.evaluate_script("globalThis.guitarscoreVideo?.remove()");
                    video = None;
                    window.set_visible(false);
                }
                Some("sign_in") => {
                    let _ = webview.load_url("https://www.youtube.com/");
                    on_page = false;
                    window.set_visible(true);
                }
                _ => {
                    if on_page && let Some(script) = player_script(&call) {
                        let _ = webview.evaluate_script(&script);
                    }
                }
            },
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_player_calls_with_numbers_reach_the_page() {
        let call = |text: &str| player_script(&serde_json::from_str::<Vec<Value>>(text).unwrap());
        assert_eq!(
            call(r#"["seek", 12.5]"#).as_deref(),
            Some("globalThis.guitarscoreVideo && guitarscoreVideo.seek(12.5)")
        );
        assert_eq!(
            call(r#"["play"]"#).as_deref(),
            Some("globalThis.guitarscoreVideo && guitarscoreVideo.play()")
        );
        assert_eq!(call(r#"["eval", 1]"#), None);
        assert_eq!(
            call(r#"["volume", "1);alert(1"]"#).as_deref(),
            Some("globalThis.guitarscoreVideo && guitarscoreVideo.volume()")
        );
        assert_eq!(call("[]"), None);
    }

    #[test]
    fn only_video_ids_are_loaded() {
        assert_eq!(
            video_id(Some(&Value::from("aB3_dE5-gH7"))),
            Some("aB3_dE5-gH7")
        );
        assert_eq!(video_id(Some(&Value::from("aB3\");x(\""))), None);
        assert_eq!(video_id(Some(&Value::from(3))), None);
        assert_eq!(video_id(None), None);
    }

    #[test]
    fn the_page_is_served_and_nothing_else() {
        let address = serve_page().unwrap();
        let get = |path: &str| {
            let mut stream =
                TcpStream::connect(address.trim_start_matches("http://").trim_end_matches('/'))
                    .unwrap();
            write!(stream, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut text = String::new();
            stream.read_to_string(&mut text).unwrap();
            text
        };
        let page = get("/?v=aB3_dE5-gH7");
        assert!(page.starts_with("HTTP/1.1 200"));
        assert!(
            page.contains("globalThis.guitarscoreVideo = {"),
            "the player is inlined"
        );
        assert!(get("/secret").starts_with("HTTP/1.1 404"));
    }
}
