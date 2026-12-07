//! The YouTube page the desktop video players load, and what it reports back.
//!
//! The Linux GTK host (`gscore-gtk`) and the Windows/macOS system-web-view host
//! (`webview_video`) load the same page: YouTube's official IFrame Player API plus the
//! small `guitarscore` object the app calls. The page asks YouTube for nothing else and
//! downloads no video; YouTube plays it, ads included.
//!
//! The page reports ready/state/time/duration/error/rate as JSON. A host that can receive
//! messages (`window.ipc`, wry) gets them pushed every 100 ms while polling is on; the GTK
//! host asks for `report()` on its own timeout instead. Both read the JSON with
//! [`parse_report`], so the two hosts cannot drift apart.

use super::video_player::VideoStatus;

/// The base URL the GTK host gives the page, so its document origin is `http://localhost/`
/// (YouTube refuses `about:blank`). The Windows/macOS host serves the same page from its
/// own custom-protocol origin instead (`webview_video`).
pub const BASE: &str = "http://localhost/";

/// Whether `id` has the form of a YouTube video id (the model validates it too; this keeps
/// a hand-edited state from reaching the page).
pub fn valid_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// The page: YouTube's official IFrame Player API plus the small API the app calls.
pub fn youtube_page(id: &str) -> String {
    let id = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_owned());
    format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8">
<meta name="referrer" content="strict-origin-when-cross-origin">
<style>
html,body{{margin:0;height:100%;background:#000;overflow:hidden;color:#ddd;
  font:13px system-ui,sans-serif}}
#p{{position:absolute;inset:0;width:100%;height:100%;border:0}}
iframe{{position:absolute;inset:0;width:100%;height:100%;border:0}}
#status{{position:absolute;inset:0;z-index:2;display:flex;align-items:center;
  justify-content:center;box-sizing:border-box;padding:16px;text-align:center;
  background:#000}}
#status.hidden{{display:none}}
</style></head><body>
<div id="p"></div>
<div id="status">Loading the video…</div>
<script>
const VIDEO_ID = {id};
const STATE = {{ "-1": "unstarted", 0: "ended", 1: "playing", 2: "paused",
  3: "buffering", 5: "cued" }};
let player = null;
let ready = false;
let error = "";
let timer = null;
const status = document.getElementById("status");
function showStatus(text) {{
  status.textContent = text;
  status.classList.remove("hidden");
}}
function fail(text) {{
  error = text;
  showStatus(text);
  post();
}}
function reason(code) {{
  if (code === 2) return "That link is not a valid YouTube video.";
  if (code === 5) return "This system cannot play the video here (HTML5 playback is unavailable).";
  if (code === 100) return "The video is not there (removed or private).";
  if (code === 101 || code === 150)
    return "The video's owner does not allow it to be played on other sites.";
  return "YouTube reported error " + code + ".";
}}
function create() {{
  player = new YT.Player("p", {{
    width: "100%", height: "100%", videoId: VIDEO_ID,
    playerVars: {{ playsinline: 1, rel: 0, modestbranding: 1, autoplay: 0 }},
    events: {{
      onReady: () => {{ ready = true; status.classList.add("hidden"); post(); }},
      onError: (event) => fail(reason(event.data)),
      onStateChange: () => post(),
    }},
  }});
}}
window.onYouTubeIframeAPIReady = create;
const api = document.createElement("script");
api.src = "https://www.youtube.com/iframe_api";
api.onerror = () => fail("YouTube could not be reached.");
document.head.append(api);
function report() {{
  let state = "loading";
  let time = 0, duration = 0, rate = 1, title = "";
  if (player && typeof player.getPlayerState === "function") {{
    state = STATE[player.getPlayerState()] || "unknown";
    try {{ time = player.getCurrentTime() || 0; }} catch (e) {{}}
    try {{ duration = player.getDuration() || 0; }} catch (e) {{}}
    try {{ rate = player.getPlaybackRate() || 1; }} catch (e) {{}}
    try {{ title = player.getVideoData()?.title ?? ""; }} catch (e) {{}}
  }}
  return JSON.stringify({{ ready: ready, state: state, time: time,
    duration: duration, error: error, rate: rate, title: title }});
}}
function post() {{
  if (window.ipc) window.ipc.postMessage(report());
}}
function poll(on) {{
  if (on) {{
    if (timer === null) {{
      post();
      timer = setInterval(post, 100);
    }}
  }} else if (timer !== null) {{
    clearInterval(timer);
    timer = null;
  }}
}}
function play() {{ if (ready) player.playVideo(); }}
function pause() {{ if (ready) player.pauseVideo(); }}
function seek(seconds) {{ if (ready) player.seekTo(Math.max(0, seconds), true); }}
function rate(value) {{
  if (ready && Math.abs(player.getPlaybackRate() - value) > 0.001)
    player.setPlaybackRate(value);
}}
function volume(value) {{
  if (!ready) return;
  if (value <= 0) {{
    if (!player.isMuted()) player.mute();
  }} else {{
    if (player.isMuted()) player.unMute();
    if (Math.abs(player.getVolume() - value) >= 1) player.setVolume(value);
  }}
}}
window.guitarscore = {{ report, play, pause, seek, rate, volume, poll }};
// A host that receives messages (the Windows/macOS system web view) starts reporting at
// once; the GTK host asks for report() on its own timeout instead.
if (window.ipc) poll(true);
</script>
</body></html>"#
    )
}

/// The page's report, as `report()` writes it.
#[derive(Debug, Default, serde::Deserialize)]
struct Report {
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    state: String,
    /// The position in seconds.
    #[serde(default)]
    time: f64,
    /// The length in seconds.
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    error: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    rate: f64,
}

/// Parses the page's JSON report; `None` while it has not answered yet (an empty string
/// before the page's script is there) or if it is malformed.
pub fn parse_report(json: &str) -> Option<VideoStatus> {
    let report: Report = serde_json::from_str(json).ok()?;
    Some(VideoStatus {
        ready: report.ready,
        state: if report.state.is_empty() {
            "loading".to_owned()
        } else {
            report.state
        },
        micros: micros(report.time),
        duration_micros: micros(report.duration),
        error: report.error,
        title: report.title,
        rate: if report.rate.is_finite() && report.rate > 0.0 {
            report.rate
        } else {
            1.0
        },
    })
}

/// Seconds to microseconds, with a hostile (NaN, infinite, negative) value read as 0.
fn micros(seconds: f64) -> i64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    (seconds * 1e6).round().min(i64::MAX as f64) as i64
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn the_page_report_is_read_and_bounded() {
        let status = parse_report(
            r#"{"ready":true,"state":"playing","time":1.5,"duration":30.25,
               "error":"","rate":1.2}"#,
        )
        .expect("a report");
        assert!(status.ready);
        assert_eq!(status.state, "playing");
        assert_eq!(status.micros, 1_500_000);
        assert_eq!(status.duration_micros, 30_250_000);
        assert_eq!(status.rate, 1.2);
        assert!(status.usable());

        // The page has not run yet: no report, not an error.
        assert_eq!(parse_report(""), None);
        assert_eq!(parse_report("not json"), None);
        let bad =
            parse_report(r#"{"ready":false,"state":"","time":-4,"rate":0}"#).expect("a report");
        assert_eq!(bad.state, "loading");
        assert_eq!(bad.micros, 0);
        assert_eq!(bad.rate, 1.0);
        assert!(!bad.usable());
    }

    #[test]
    fn the_page_uses_the_official_player_and_escapes_the_id() {
        let html = youtube_page("aB3_dE5-gH7");
        assert!(html.contains("https://www.youtube.com/iframe_api"));
        assert!(html.contains(r#"const VIDEO_ID = "aB3_dE5-gH7";"#));
        assert!(html.contains("playsinline: 1"));
        assert!(html.contains("rel: 0"));
        assert!(html.contains("Loading the video…"));
        // The IPC report is what the Windows/macOS host reads.
        assert!(html.contains("window.ipc.postMessage(report())"));
        assert!(html.contains("function poll(on)"));
        assert!(html.contains("if (window.ipc) poll(true);"));
        assert!(!valid_video_id("no<script>"));
        assert!(!valid_video_id("short"));
        assert!(valid_video_id("aB3_dE5-gH7"));
    }
}
