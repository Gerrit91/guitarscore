// The YouTube video a song links (M27): YouTube's own embedded player (the IFrame Player
// API), in an iframe laid over the app's canvas where the app's floating Video window has
// its room. The app (`crates/gscore-app/src/video.rs`) drives it through
// `globalThis.guitarscoreVideo` once a frame: where it is, play, pause, seek, speed and
// volume, and reads back what it does (its time, its state). The score follows the video's
// clock; an ad or buffering holds the score until the video plays again.
//
// Nothing here touches what YouTube shows: ads play as YouTube decides (a Premium sign-in
// in this browser has none).

const API = "https://www.youtube.com/iframe_api";
// YouTube's player states.
const STATE = { "-1": "unstarted", 0: "ended", 1: "playing", 2: "paused", 3: "buffering", 5: "cued" };

let apiLoading = null;
let player = null;
let video = null; // the video id the player has
let ready = false;
let error = null;
let host = null;

function loadApi() {
  if (apiLoading) return apiLoading;
  apiLoading = new Promise((resolve) => {
    const previous = globalThis.onYouTubeIframeAPIReady;
    globalThis.onYouTubeIframeAPIReady = () => {
      previous?.();
      resolve();
    };
    const script = document.createElement("script");
    script.src = API;
    script.onerror = () => {
      error = "YouTube could not be reached";
      apiLoading = null;
    };
    document.head.append(script);
  });
  return apiLoading;
}

function hostElement() {
  if (host) return host;
  host = document.createElement("div");
  host.id = "guitarscore-video";
  Object.assign(host.style, {
    position: "fixed",
    zIndex: "5",
    background: "#000",
    display: "none",
    overflow: "hidden",
  });
  const inner = document.createElement("div");
  inner.id = "guitarscore-video-player";
  host.append(inner);
  document.body.append(host);
  return host;
}

function create(id) {
  ready = false;
  error = null;
  video = id;
  if (player) {
    player.destroy();
    player = null;
    hostElement().innerHTML = '<div id="guitarscore-video-player"></div>';
  }
  loadApi().then(() => {
    if (video !== id) return;
    player = new YT.Player("guitarscore-video-player", {
      videoId: id,
      width: "100%",
      height: "100%",
      playerVars: { playsinline: 1, rel: 0, modestbranding: 1, disablekb: 1 },
      events: {
        onReady: () => {
          if (video === id) ready = true;
        },
        onError: (event) => {
          error =
            event.data === 101 || event.data === 150
              ? "the video's owner does not allow it to be played in other sites"
              : event.data === 100
                ? "the video is not there (removed or private)"
                : `YouTube reported error ${event.data}`;
        },
      },
    });
  });
}

globalThis.guitarscoreVideo = {
  // Shows video `id` at the CSS pixel rectangle (x, y, w, h); a new id loads it.
  show(id, x, y, w, h) {
    const element = hostElement();
    if (id !== video) create(id);
    // The page's loading screen is below this element (it is added later and has a
    // z-index): keep the video away until the screen is gone, the app shows it every frame.
    const loading = document.getElementById("loading");
    const covered = Boolean(loading) && !loading.classList.contains("hidden");
    Object.assign(element.style, {
      display: covered ? "none" : "block",
      left: `${x}px`,
      top: `${y}px`,
      width: `${Math.max(1, w)}px`,
      height: `${Math.max(1, h)}px`,
    });
  },
  // Hides the video (collapsed, closed, or another song): it is paused.
  hide() {
    if (host) host.style.display = "none";
    if (ready) player.pauseVideo();
  },
  // Takes the video away (the link is gone).
  remove() {
    video = null;
    ready = false;
    if (player) player.destroy();
    player = null;
    if (host) {
      host.style.display = "none";
      host.innerHTML = '<div id="guitarscore-video-player"></div>';
    }
  },
  // What the player does: [ready, state, time (s), duration (s), error or "", speed,
  // title]. The speed is the one it plays at: YouTube rounds one it does not offer.
  status() {
    if (!ready || !player?.getPlayerState) return [false, "loading", 0, 0, error ?? "", 1, ""];
    let title = "";
    try { title = player.getVideoData()?.title ?? ""; } catch (e) {}
    return [
      true,
      STATE[player.getPlayerState()] ?? "unknown",
      player.getCurrentTime() || 0,
      player.getDuration() || 0,
      error ?? "",
      player.getPlaybackRate() || 1,
      title,
    ];
  },
  play() {
    if (ready) player.playVideo();
  },
  pause() {
    if (ready) player.pauseVideo();
  },
  seek(seconds) {
    if (ready) player.seekTo(Math.max(0, seconds), true);
  },
  rate(rate) {
    if (ready && Math.abs(player.getPlaybackRate() - rate) > 0.001) player.setPlaybackRate(rate);
  },
  // 0 to 100; 0 mutes.
  volume(volume) {
    if (!ready) return;
    if (volume <= 0) {
      if (!player.isMuted()) player.mute();
    } else {
      if (player.isMuted()) player.unMute();
      if (Math.abs(player.getVolume() - volume) >= 1) player.setVolume(volume);
    }
  },
};
