//! The smoke test's checks of the running editor page (after it has started): a new
//! build takes over at the first visit after a deploy, an edit leaves a rescue copy of the
//! song with the page, the song plays (messages reach the worklet and sound comes out),
//! the crash screen a panic shows offers it for download, and the next visit offers to
//! restore it. Driven through the page's own events (a dropped file, typed keys), as a
//! user would.

use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::cdp::Browser;

/// How long a new build may take to replace the old one in the page.
const TAKE_OVER: Duration = Duration::from_secs(30);

/// Plays a deploy: once the service worker controls the page, the built `sw.js` and
/// `index.html` change as a new build's would; one visit later the page must run the new
/// build (the old worker serves that visit, the page reloads itself when the new one takes
/// over). The built files are restored afterwards.
pub(super) fn new_build_takes_over(
    browser: &mut Browser,
    out: &Path,
    url: &str,
) -> Result<(), String> {
    let controlled = "new Promise((resolve) => { const started = Date.now(); \
                      const poll = () => { if (navigator.serviceWorker?.controller) return resolve('ok'); \
                      if (Date.now() - started > 15000) return resolve('no service worker took control'); \
                      setTimeout(poll, 100); }; poll(); })";
    let result = browser.eval(controlled)?;
    if result != "ok" {
        return Err(result);
    }
    let (worker, page) = (out.join("sw.js"), out.join("index.html"));
    let read = |path: &Path| {
        std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
    };
    let (old_worker, old_page) = (read(&worker)?, read(&page)?);
    let new_worker = old_worker.replacen(
        "const CACHE = `${PREFIX}",
        "const CACHE = `${PREFIX}next-",
        1,
    );
    let new_page = old_page.replacen(
        "</head>",
        "<meta name=\"gscore-build\" content=\"next\" />\n  </head>",
        1,
    );
    if new_worker == old_worker || new_page == old_page {
        return Err("cannot make a new build from sw.js and index.html".to_owned());
    }
    let write = |path: &Path, text: &str| {
        std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
    };
    write(&worker, &new_worker)?;
    write(&page, &new_page)?;
    // The smoke server keeps `sw.js` in the browser's HTTP cache like GitHub Pages does, so
    // a plain fetch still sees the old worker: the page's cache-busting fetch is what makes
    // the deploy visible. Without that path this check would pass even on a real host.
    let cached = "fetch('./sw.js').then((r) => r.text()).then((t) => \
                  t.includes('next-') ? 'fresh' : 'cached').catch((e) => 'failed: ' + e)";
    let result = match browser.eval(cached) {
        Ok(state) if state == "cached" => visit_until_new(browser, url),
        Ok(state) => Err(format!(
            "the browser did not keep the old worker script in its HTTP cache ({state}); \
             this run cannot prove that a deploy gets past a stale worker"
        )),
        Err(error) => Err(error),
    };
    write(&worker, &old_worker)?;
    write(&page, &old_page)?;
    result
}

/// Plays a broken deploy: a new `sw.js` whose build is missing its wasm (a transient
/// error, a half-uploaded site). The new worker's install must fail, so the running build
/// and its cache stay in charge (review W-1: the install ignored failed files, and the
/// incomplete build replaced the working one, deleting its cache). The built files are
/// restored afterwards.
pub(super) fn a_broken_deploy_keeps_the_running_build(
    browser: &mut Browser,
    out: &Path,
    url: &str,
) -> Result<(), String> {
    let worker = out.join("sw.js");
    let wasm = out.join("guitarscore_bg.wasm");
    let hidden = out.join("guitarscore_bg.wasm.hidden");
    let old_worker = std::fs::read_to_string(&worker)
        .map_err(|e| format!("cannot read {}: {e}", worker.display()))?;
    let broken_worker = old_worker.replacen(
        "const CACHE = `${PREFIX}",
        "const CACHE = `${PREFIX}broken-",
        1,
    );
    if broken_worker == old_worker {
        return Err("cannot make a broken build from sw.js".to_owned());
    }
    std::fs::write(&worker, &broken_worker)
        .map_err(|e| format!("cannot write {}: {e}", worker.display()))?;
    std::fs::rename(&wasm, &hidden).map_err(|e| format!("cannot hide the wasm: {e}"))?;
    // The new worker starts installing on this visit; once it is done installing, it must
    // be neither waiting nor active (an untouched page would reload into a waiting one).
    // The new worker starts installing on this visit. Once it is done (and a moment more,
    // for an activation to follow), it must be neither waiting nor active: the running
    // build's own cache, which an activated new worker deletes, must still be there.
    let outcome = "new Promise((resolve) => { const started = Date.now(); \
         const running = (keys) => keys.some((key) => key.startsWith('guitarscore-') && \
           !key.includes('broken-') && !key.startsWith('guitarscore-soundfonts-')); \
         const poll = async () => { \
           const reg = await navigator.serviceWorker.getRegistration(); \
           const tried = (await caches.keys()).some((key) => key.includes('broken-')); \
           if (reg && tried && !reg.installing) { \
             await new Promise((wait) => setTimeout(wait, 2000)); \
             const now = await navigator.serviceWorker.getRegistration(); \
             if (now?.waiting) return resolve('the broken build is waiting to take over'); \
             if (!running(await caches.keys())) \
               return resolve('the broken build took over and deleted the running build'); \
             return resolve('kept'); } \
           if (Date.now() - started > 20000) return resolve('the broken build was never \
             tried (installing: ' + !!reg?.installing + ')'); \
           setTimeout(poll, 200); }; poll(); })";
    let result = browser
        .evaluate(url, "'visited'")
        .and_then(|_| browser.eval(outcome))
        .map_err(|e| format!("the page went away (the broken build took over?): {e}"));
    std::fs::rename(&hidden, &wasm).map_err(|e| format!("cannot restore the wasm: {e}"))?;
    std::fs::write(&worker, &old_worker)
        .map_err(|e| format!("cannot write {}: {e}", worker.display()))?;
    match result? {
        kept if kept == "kept" => Ok(()),
        other => Err(other),
    }
}

/// After [`new_build_takes_over`] the page runs the test's "next" build while the files on
/// disk are the real build again: one more deploy. A page in use (a key was pressed) must
/// not be reloaded under the user: the app offers the update in its Notifications, and
/// their Reload (`guitarscoreTakeUpdate`) brings in the new build.
pub(super) fn a_page_in_use_is_offered_the_update(browser: &mut Browser) -> Result<(), String> {
    let touch_and_check = "window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Shift' })); \
         globalThis.guitarscoreCheckForUpdate(); 'checked'";
    browser.eval(touch_and_check)?;
    let offered = "new Promise((resolve) => { const started = Date.now(); \
         const poll = () => { const offered = globalThis.guitarscoreUpdateOffered; \
         if (offered === 'app') return resolve( \
           document.querySelector('meta[name=gscore-build]') ? 'ok' : 'reloaded under the user'); \
         if (offered) return resolve('offered by the fallback bar, not the app'); \
         if (Date.now() - started > 15000) return resolve('not offered'); \
         setTimeout(poll, 100); }; poll(); })";
    let result = browser.eval(offered)?;
    if result != "ok" {
        return Err(format!("a page in use and a new build: {result}"));
    }
    browser.eval("globalThis.guitarscoreTakeUpdate(); 'taken'")?;
    let check = "(document.querySelector('meta[name=gscore-build]') ? 'old' : 'new') + \
                 (document.body?.dataset.guitarscoreReady === 'true' ? ' ready' : '')";
    let started = Instant::now();
    let mut last = String::from("nothing");
    while started.elapsed() < TAKE_OVER {
        if let Ok(state) = browser.eval(check) {
            if state == "new ready" {
                return Ok(());
            }
            last = state;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!(
        "Reload in the notifications did not bring the new build ({last})"
    ))
}

/// Visits `url` once and waits (through the page's own reload) for the new build's page
/// with the editor running.
fn visit_until_new(browser: &mut Browser, url: &str) -> Result<(), String> {
    let _ = browser.evaluate(url, "'visited'")?;
    let check = "(document.querySelector('meta[name=gscore-build]') ? 'new' : 'old') + \
                 (document.body?.dataset.guitarscoreReady === 'true' ? ' ready' : '')";
    let started = Instant::now();
    let mut last = String::from("nothing");
    while started.elapsed() < TAKE_OVER {
        // While the page reloads, its context is gone and the evaluation fails.
        if let Ok(state) = browser.eval(check) {
            if state == "new ready" {
                return Ok(());
            }
            last = state;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!(
        "the page still runs the previous build after one visit ({last})"
    ))
}

/// A small test song, dropped on the page.
const SONG: &[u8] = include_bytes!("../../../testdata/basic/steel_guitar_dadgad.gp");
const SONG_NAME: &str = "steel_guitar_dadgad.gp";

/// The script that drops `bytes` on the editor as a file called `name`.
fn drop_file(name: &str, bytes: &[u8]) -> String {
    let mut list = String::with_capacity(bytes.len() * 4);
    for (index, byte) in bytes.iter().enumerate() {
        if index > 0 {
            list.push(',');
        }
        let _ = write!(list, "{byte}");
    }
    format!(
        "{{ const canvas = document.getElementById('guitarscore'); \
           const file = new File([new Uint8Array([{list}])], '{name}'); \
           const transfer = new DataTransfer(); transfer.items.add(file); \
           for (const type of ['dragenter', 'dragover', 'drop']) \
             canvas.dispatchEvent(new DragEvent(type, {{ dataTransfer: transfer, \
               bubbles: true, cancelable: true }})); }}"
    )
}

/// Drops [`SONG`] on the editor, types a fret, and waits for the rescue copy of the edited
/// song (`app/web_rescue.rs`): a Guitar Pro 7 file (a zip) under the song's name.
pub(super) fn edit_leaves_a_rescue_copy(browser: &mut Browser) -> Result<String, String> {
    let drop = drop_file(SONG_NAME, SONG);
    let script = format!(
        "new Promise((resolve) => {{ \
           {drop} \
           const canvas = document.getElementById('guitarscore'); \
           const started = Date.now(); \
           const key = (type, k, code) => canvas.dispatchEvent(new KeyboardEvent(type, \
             {{ key: k, code, bubbles: true, cancelable: true }})); \
           let typed = false; \
           const poll = () => {{ \
             const copies = globalThis.guitarscoreRescue?.copies() ?? []; \
             const copy = copies.find((c) => c && c.name === '{SONG_NAME}'); \
             if (copy) {{ const b = copy.bytes; \
               return resolve(b[0] === 80 && b[1] === 75 ? 'ok, ' + b.length + ' bytes' \
                 : 'the copy is not a .gp file'); }} \
             if (!typed && Date.now() - started > 1500) {{ \
               typed = true; canvas.focus(); \
               key('keydown', '5', 'Digit5'); key('keyup', '5', 'Digit5'); }} \
             if (Date.now() - started > 15000) \
               return resolve('no rescue copy after an edit (opened and typed: ' + typed + ')'); \
             setTimeout(poll, 100); }}; \
           poll(); }})"
    );
    let result = browser.eval(&script)?;
    if result.starts_with("ok") {
        Ok(result)
    } else {
        Err(result)
    }
}

/// Shows the crash screen (the function the panic hook calls) and checks that it offers
/// the rescue copies for download. Run last on the page: the editor is hidden after it.
pub(super) fn crash_screen_offers_the_copies(browser: &mut Browser) -> Result<(), String> {
    let script = "(() => { const copies = globalThis.guitarscoreRescue?.copies() ?? []; \
                  globalThis.guitarscoreCrashed('smoke test: a simulated panic'); \
                  const screen = document.getElementById('crashed'); \
                  if (!screen || screen.hidden) return 'the crash screen is not shown'; \
                  const buttons = [...screen.querySelectorAll('#crash-rescue button')]; \
                  if (copies.length === 0) return 'no copies to offer'; \
                  if (buttons.length !== copies.length || \
                      !buttons.every((b, i) => b.textContent.includes(copies[i].name))) \
                    return 'the copies are not offered: ' + screen.textContent; \
                  return 'ok'; })()";
    let result = browser.eval(script)?;
    if result == "ok" { Ok(()) } else { Err(result) }
}

/// After the crash screen: the next visit to `url` must find the crashed page's copy in
/// storage, ask about it (`data-guitarscore-recovery="asking"`), and on Enter (Restore)
/// open it in a tab whose copy the page now keeps. The stored copies are cleared
/// afterwards, so later visits are not asked again.
pub(super) fn the_next_visit_restores_the_copy(
    browser: &mut Browser,
    url: &str,
) -> Result<(), String> {
    let asked = "new Promise((resolve) => { const started = Date.now(); \
         const poll = () => { const body = document.body; \
         if (body?.dataset.guitarscoreReady === 'true' && \
             body.dataset.guitarscoreRecovery === 'asking') return resolve('ok'); \
         if (Date.now() - started > 30000) return resolve('not asked (ready: ' + \
           body?.dataset.guitarscoreReady + ', recovery: ' + body?.dataset.guitarscoreRecovery + \
           ', found: ' + JSON.stringify(globalThis.guitarscoreRescue?.found?.map((c) => c.name)) + ')'); \
         setTimeout(poll, 100); }; poll(); })";
    let result = browser.evaluate(url, asked)?;
    if result != "ok" {
        return Err(format!("the next visit after a crash: {result}"));
    }
    let restore = format!(
        "new Promise((resolve) => {{ \
           const canvas = document.getElementById('guitarscore'); canvas.focus(); \
           const key = (type) => canvas.dispatchEvent(new KeyboardEvent(type, \
             {{ key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }})); \
           key('keydown'); key('keyup'); \
           const started = Date.now(); \
           const poll = () => {{ \
             const state = document.body.dataset.guitarscoreRecovery; \
             const own = globalThis.guitarscoreRescue.copies().some((c) => c.name === '{SONG_NAME}'); \
             if (state === 'restored' && own) return resolve('ok'); \
             if (Date.now() - started > 10000) \
               return resolve('not restored (recovery: ' + state + ', kept as this page\\'s copy: ' + own + ')'); \
             setTimeout(poll, 100); }}; \
           poll(); }})"
    );
    let result = browser.eval(&restore)?;
    if result != "ok" {
        return Err(format!("Restore: {result}"));
    }
    let clear = "new Promise((resolve) => { const open = indexedDB.open('guitarscore-recovery'); \
         open.onerror = () => resolve('cannot open the store'); \
         open.onsuccess = () => { const transaction = open.result.transaction('copies', 'readwrite'); \
           transaction.objectStore('copies').clear(); \
           transaction.oncomplete = () => { open.result.close(); resolve('ok'); }; \
           transaction.onerror = () => resolve('cannot clear the store'); }; })";
    let result = browser.eval(clear)?;
    if result == "ok" { Ok(()) } else { Err(result) }
}

/// Run in every page before its own scripts ([`Browser::before_each_page`]): records what
/// the page posts to the audio worklet (`smokeAudio.sent`: type, or `command:<name>`) and
/// the worklet's status replies (`smokeAudio.status`), and puts an analyser beside the
/// speakers (`smokeAudio.analyser`) so the test can tell sound from silence. It also keeps
/// the last song sent (`smokeAudio.song`) and the files saved (`smokeAudio.saved`). It only
/// listens; the page plays as it would without it.
pub(super) const AUDIO_PROBE: &str = r#"(() => {
  const probe = { sent: [], status: [], analyser: null, oscillators: [], song: null, saved: [] };
  globalThis.smokeAudio = probe;
  const listened = new WeakSet();
  const post = MessagePort.prototype.postMessage;
  MessagePort.prototype.postMessage = function (message, ...rest) {
    if (message && typeof message === "object" && typeof message.type === "string") {
      probe.sent.push(message.type === "command" ? "command:" + message.name : message.type);
      if (message.type === "sequence" || message.type === "replace")
        probe.song = Array.from(new Uint8Array(message.bytes)).join();
      if (!listened.has(this)) {
        listened.add(this);
        this.addEventListener("message", (event) => {
          const data = event.data;
          if (data && data.type === "status") {
            probe.status.push({ position: data.position, state: data.state });
          }
        });
      }
    }
    return post.call(this, message, ...rest);
  };
  const connect = AudioNode.prototype.connect;
  AudioNode.prototype.connect = function (target, ...rest) {
    const result = connect.call(this, target, ...rest);
    if (typeof AudioWorkletNode !== "undefined" && this instanceof AudioWorkletNode &&
        target instanceof AudioDestinationNode && !probe.analyser) {
      probe.analyser = this.context.createAnalyser();
      probe.analyser.fftSize = 2048;
      connect.call(this, probe.analyser);
    }
    return result;
  };
  // A saved file is a click on a download link: keep the very bytes it hands over.
  const click = HTMLAnchorElement.prototype.click;
  HTMLAnchorElement.prototype.click = function () {
    if (this.download) {
      const name = this.download;
      fetch(this.href).then((file) => file.arrayBuffer()).then((bytes) =>
        probe.saved.push({ name, bytes: Array.from(new Uint8Array(bytes)).join() }));
    }
    return click.call(this);
  };
  // The tuner's reference tone is a plain OscillatorNode (not the worklet): record its
  // frequency at start and whether it was stopped, so the smoke test can check it.
  if (typeof BaseAudioContext !== "undefined") {
    const createOscillator = BaseAudioContext.prototype.createOscillator;
    BaseAudioContext.prototype.createOscillator = function () {
      const oscillator = createOscillator.call(this);
      const entry = { frequency: null, started: false, stopped: false };
      probe.oscillators.push(entry);
      const start = oscillator.start;
      oscillator.start = function (...args) {
        entry.frequency = oscillator.frequency.value;
        entry.started = true;
        return start.apply(oscillator, args);
      };
      const stop = oscillator.stop;
      oscillator.stop = function (...args) {
        entry.stopped = true;
        return stop.apply(oscillator, args);
      };
      return oscillator;
    };
  }
})();"#;

/// With a song open: opens Settings (Ctrl+,), clicks its Page layout tab, and checks that
/// the page preview laid the song out (its pages and drawing operations, its ink). Leaves
/// the window open for the caller's screenshot; [`close_settings`] closes it.
pub(super) fn settings_page_preview_shows_ink(browser: &mut Browser) -> Result<String, String> {
    let open = "(() => { const canvas = document.getElementById('guitarscore'); canvas.focus(); \
        const key = (type, k, code) => canvas.dispatchEvent(new KeyboardEvent(type, \
          { key: k, code, ctrlKey: true, bubbles: true, cancelable: true })); \
        key('keydown', ',', 'Comma'); key('keyup', ',', 'Comma'); return 'sent'; })()";
    browser.eval(open)?;
    settle(browser, 700)?;
    // The Settings window is 780x580 in the smoke test's 1280x900 window; the "Page
    // layout" tab sits in its first row.
    click(browser, 358, 155)?;
    let check = "new Promise((resolve) => { const started = Date.now(); \
         const poll = () => { const info = globalThis.guitarscorePagePreview; \
         if (info && info.pages > 0 && info.ops > 0) \
           return resolve('ok, ' + info.pages + ' pages, ' + info.ops + ' draw operations'); \
         if (Date.now() - started > 10000) return resolve('no ink: ' + JSON.stringify(info)); \
         setTimeout(poll, 100); }; poll(); })";
    let result = browser.eval(check)?;
    if result.starts_with("ok") {
        Ok(result)
    } else {
        Err(result)
    }
}

/// Closes the Settings window the test opened (Escape), so the next check starts clean.
pub(super) fn close_settings(browser: &mut Browser) -> Result<(), String> {
    let close = "(() => { const canvas = document.getElementById('guitarscore'); canvas.focus(); \
        const key = (type) => canvas.dispatchEvent(new KeyboardEvent(type, \
          { key: 'Escape', code: 'Escape', bubbles: true, cancelable: true })); \
        key('keydown'); key('keyup'); return 'sent'; })()";
    browser.eval(close)?;
    settle(browser, 300)?;
    Ok(())
}

/// Firefox's phone emulation changes `devicePixelRatio` but not the device pixels a
/// `ResizeObserver` reports; the page must then work them out (`web/index.html`), and
/// leave them alone where both agree. Asked of an element of its own, 100 by 50.
pub(super) fn an_emulated_pixel_ratio_sizes_the_canvas(
    browser: &mut Browser,
) -> Result<String, String> {
    let script = "(async () => { \
        const box = document.createElement('div'); \
        box.style.cssText = 'position:fixed;left:0;top:0;width:100px;height:50px;visibility:hidden'; \
        document.body.append(box); \
        const size = () => new Promise((resolve) => { \
          const observer = new ResizeObserver(([entry]) => { observer.disconnect(); \
            const [device] = entry.devicePixelContentBoxSize; \
            resolve(device.inlineSize + 'x' + device.blockSize + \
              (device instanceof ResizeObserverSize ? '' : ' of the wrong type')); }); \
          observer.observe(box, { box: 'device-pixel-content-box' }); }); \
        const own = Object.getOwnPropertyDescriptor(globalThis, 'devicePixelRatio'); \
        const real = await size(); \
        const emulated = 3 * devicePixelRatio; \
        Object.defineProperty(globalThis, 'devicePixelRatio', \
          { configurable: true, get: () => emulated }); \
        const phone = await size(); \
        Object.defineProperty(globalThis, 'devicePixelRatio', own); \
        box.remove(); \
        return real + ', ' + phone; })()";
    let sizes = browser.eval(script)?;
    // A frame drawn meanwhile has everything in other places: the next click would miss.
    settle(browser, 0)?;
    if sizes == "100x50, 300x150" {
        Ok(sizes)
    } else {
        Err(format!("100x50, 300x150 expected, got {sizes}"))
    }
}

/// Opens the tuner (its toolbar button), plays the reference tone, checks it is A4 within a
/// cent in the page's AudioContext ([`AUDIO_PROBE`] records the oscillator), stops it (the
/// oscillator must stop), and closes the window.
pub(super) fn tuner_plays_a_reference_tone(
    browser: &mut Browser,
    out: &Path,
) -> Result<String, String> {
    click(browser, 1180, 52)?;
    settle(browser, 700)?;
    browser.screenshot(&out.join("smoke-tuner-tone.png"))?;
    // The bottom row follows the Play a tone | Listen row, the reference offset and the
    // string controls.
    let button_y = 616;
    click(browser, 679, button_y)?;
    let check = "new Promise((resolve) => { const started = Date.now(); \
         const poll = () => { const probe = globalThis.smokeAudio; \
         const play = (probe?.oscillators ?? []).find((o) => o.started); \
         if (play) { \
           const cents = 1200 * Math.log2(play.frequency / 440); \
           if (Math.abs(cents) > 1) \
             return resolve('the tone is ' + play.frequency.toFixed(3) + ' Hz, ' + \
               cents.toFixed(2) + ' cents from A4'); \
           return resolve('ok, ' + play.frequency.toFixed(3) + ' Hz'); } \
         if (Date.now() - started > 10000) return resolve('the tuner started no tone'); \
         setTimeout(poll, 100); }; poll(); })";
    let result = browser.eval(check)?;
    if !result.starts_with("ok") {
        browser.screenshot(&out.join("smoke-tuner-failed.png"))?;
        return Err(result);
    }
    // Play is now Stop; the tone must stop. Then Close.
    click(browser, 679, button_y)?;
    settle(browser, 400)?;
    let stopped = "(() => { const probe = globalThis.smokeAudio; \
         const play = (probe?.oscillators ?? []).find((o) => o.started); \
         if (!play) return 'no tone was played'; \
         return play.stopped ? 'ok' : 'the tone did not stop'; })()";
    let result = browser.eval(stopped)?;
    if result != "ok" {
        return Err(result);
    }
    click(browser, 779, button_y)?;
    settle(browser, 300)?;
    Ok(result)
}

/// A `getUserMedia` that refuses, as a browser does when the user blocks the microphone.
const REFUSING_MICROPHONE: &str = "(() => { navigator.mediaDevices.getUserMedia = () => \
    Promise.reject(new DOMException('blocked', 'NotAllowedError')); return 'ok'; })()";

/// A `getUserMedia` whose stream is an oscillator at 110 Hz (A2, the open fifth string),
/// recording the constraints it was asked with. Asked for channels, it gives two: A2 on
/// the first, D3 (146.83 Hz) on the second. Its inputs (`enumerateDevices`) are "Smoke
/// Microphone" and "Smoke Interface" (whose id is "smoke-interface", or with
/// `globalThis.smokeRenamed` "smoke-interface-2"); a `deviceId` among them is the one it
/// reports opening (with its label), else the default with one channel, as with
/// `globalThis.smokeInputsGone`.
const OSCILLATOR_MICROPHONE: &str = "(() => { \
    const inputs = () => globalThis.smokeInputsGone ? [] : \
      [{ kind: 'audioinput', deviceId: 'default', label: 'Default' }, \
       { kind: 'audioinput', deviceId: 'smoke-mic', label: 'Smoke Microphone' }, \
       { kind: 'audioinput', label: 'Smoke Interface', \
         deviceId: globalThis.smokeRenamed ? 'smoke-interface-2' : 'smoke-interface' }]; \
    navigator.mediaDevices.enumerateDevices = async () => inputs(); \
    navigator.mediaDevices.getUserMedia = async (constraints) => { \
      globalThis.smokeMicrophone = { constraints }; \
      const audio = constraints.audio ?? {}; const wanted = audio.deviceId?.ideal; \
      const input = inputs().find((input) => input.deviceId === wanted); \
      const known = !!input; \
      const stereo = known && (audio.channelCount?.ideal ?? 0) >= 2; \
      const context = new AudioContext(); \
      const sink = context.createMediaStreamDestination(); \
      sink.channelCount = stereo ? 2 : 1; sink.channelCountMode = 'explicit'; \
      sink.channelInterpretation = 'discrete'; \
      const merger = context.createChannelMerger(2); merger.connect(sink); \
      [110, 146.83].slice(0, stereo ? 2 : 1).forEach((frequency, channel) => { \
        const oscillator = context.createOscillator(); \
        oscillator.frequency.value = frequency; oscillator.connect(merger, 0, channel); \
        oscillator.start(); }); \
      await context.resume(); \
      const track = sink.stream.getAudioTracks()[0]; \
      track.getSettings = () => ({ deviceId: known ? wanted : 'default', \
        channelCount: stereo ? 2 : 1 }); \
      if (known) Object.defineProperty(track, 'label', { value: input.label }); \
      return sink.stream; }; return 'ok'; })()";

/// Opens the tuner and clicks Listen with a refusing microphone: that click alone must
/// ask for it, and the reason must be the refusal. Then, with an oscillator for a microphone,
/// Retry must read A2 within a few cents, asked for without the browser's voice
/// processing. Closes the window (Escape).
pub(super) fn tuner_listens_to_a_microphone(
    browser: &mut Browser,
    out: &Path,
) -> Result<String, String> {
    browser.eval(REFUSING_MICROPHONE)?;
    click(browser, 1180, 52)?;
    settle(browser, 700)?;
    if browser.eval("globalThis.guitarscoreTunerProblem ? 'asked' : 'ok'")? != "ok" {
        return Err("the tuner asked for the microphone before Listen".to_owned());
    }
    click(browser, LISTEN.0, LISTEN.1)?;
    let refused = "new Promise((resolve) => { const started = Date.now(); \
         const poll = () => { const problem = globalThis.guitarscoreTunerProblem; \
         if (problem) return resolve(problem.includes('refused') ? 'ok' : 'said: ' + problem); \
         if (Date.now() - started > 5000) return resolve('no reason was given'); \
         setTimeout(poll, 100); }; poll(); })";
    let result = browser.eval(refused)?;
    browser.screenshot(&out.join("smoke-tuner-refused.png"))?;
    if result != "ok" {
        return Err(format!("a refused microphone: {result}"));
    }
    browser.eval(OSCILLATOR_MICROPHONE)?;
    click(browser, RETRY.0, RETRY.1)?;
    let heard = "new Promise((resolve) => { const started = Date.now(); \
         const poll = () => { const reading = globalThis.guitarscoreTunerReading; \
         if (reading && reading.note === 45 && Math.abs(reading.cents) < 5) { \
           const audio = globalThis.smokeMicrophone?.constraints?.audio ?? {}; \
           if (audio.echoCancellation !== false || audio.noiseSuppression !== false || \
               audio.autoGainControl !== false) \
             return resolve('asked with voice processing: ' + JSON.stringify(audio)); \
           return resolve('ok, A2 ' + reading.cents.toFixed(2) + ' cents, ' + \
             reading.frequency.toFixed(2) + ' Hz'); } \
         if (Date.now() - started > 10000) \
           return resolve('no A2: ' + JSON.stringify(reading) + ' problem: ' + \
             globalThis.guitarscoreTunerProblem); \
         setTimeout(poll, 100); }; poll(); })";
    let result = browser.eval(heard)?;
    browser.screenshot(&out.join("smoke-tuner-heard.png"))?;
    close_settings(browser)?;
    if result.starts_with("ok") {
        Ok(result)
    } else {
        Err(result)
    }
}

/// Chooses "Smoke Interface" and its channel 2 in Settings › Audio I/O › Audio & MIDI
/// input (the microphone stub of [`tuner_listens_to_a_microphone`] stays): the tuner must
/// then read D3 from that channel, asked for with that `deviceId`, and the choice must be
/// in the saved settings. Under a new id ("smoke-interface-2") it must be found by its
/// name and opened under that id. With the inputs gone, the tuner must say it fell back
/// to the default input and mixes it.
pub(super) fn tuner_listens_to_the_chosen_input(
    browser: &mut Browser,
    out: &Path,
) -> Result<String, String> {
    let open = "(() => { const canvas = document.getElementById('guitarscore'); canvas.focus(); \
        const key = (type, k, code) => canvas.dispatchEvent(new KeyboardEvent(type, \
          { key: k, code, ctrlKey: true, bubbles: true, cancelable: true })); \
        key('keydown', ',', 'Comma'); key('keyup', ',', 'Comma'); return 'sent'; })()";
    browser.eval(open)?;
    settle(browser, 700)?;
    click(browser, AUDIO_TAB.0, AUDIO_TAB.1)?;
    settle(browser, 400)?;
    click(browser, INPUT_PAGE.0, INPUT_PAGE.1)?;
    settle(browser, 800)?;
    browser.screenshot(&out.join("smoke-input-settings.png"))?;
    click(browser, DEVICE_BOX.0, DEVICE_BOX.1)?;
    settle(browser, 400)?;
    browser.screenshot(&out.join("smoke-input-devices.png"))?;
    click(browser, INTERFACE_ENTRY.0, INTERFACE_ENTRY.1)?;
    settle(browser, 400)?;
    click(browser, CHANNEL_BOX.0, CHANNEL_BOX.1)?;
    settle(browser, 400)?;
    browser.screenshot(&out.join("smoke-input-channels.png"))?;
    click(browser, CHANNEL_TWO.0, CHANNEL_TWO.1)?;
    settle(browser, 400)?;
    browser.screenshot(&out.join("smoke-input-chosen.png"))?;
    close_settings(browser)?;
    click(browser, 1180, 52)?;
    let heard = "new Promise((resolve) => { const started = Date.now(); \
         const poll = () => { const reading = globalThis.guitarscoreTunerReading; \
         const audio = globalThis.smokeMicrophone?.constraints?.audio ?? {}; \
         if (reading && reading.note === 50 && Math.abs(reading.cents) < 5) { \
           if (audio.deviceId?.ideal !== 'smoke-interface') \
             return resolve('asked for ' + JSON.stringify(audio)); \
           const saved = Object.keys(localStorage).some((key) => \
             (localStorage.getItem(key) ?? '').includes('smoke-interface')); \
           if (!saved) return resolve('the choice was not saved'); \
           return resolve('ok, D3 ' + reading.cents.toFixed(2) + ' cents on channel 2'); } \
         if (Date.now() - started > 10000) \
           return resolve('no D3: ' + JSON.stringify(reading) + ' asked ' + \
             JSON.stringify(audio) + ' problem: ' + globalThis.guitarscoreTunerProblem); \
         setTimeout(poll, 100); }; poll(); })";
    let result = browser.eval(heard)?;
    browser.screenshot(&out.join("smoke-tuner-chosen.png"))?;
    close_settings(browser)?;
    if !result.starts_with("ok") {
        return Err(result);
    }
    browser.eval("globalThis.smokeRenamed = true; 'ok'")?;
    click(browser, 1180, 52)?;
    let found_again = "new Promise((resolve) => { const started = Date.now(); \
         const poll = () => { const reading = globalThis.guitarscoreTunerReading; \
         const audio = globalThis.smokeMicrophone?.constraints?.audio ?? {}; \
         const saved = Object.keys(localStorage).some((key) => \
           (localStorage.getItem(key) ?? '').includes('smoke-interface-2')); \
         if (audio.deviceId?.ideal === 'smoke-interface-2' && saved && reading && \
             reading.note === 50) return resolve('ok'); \
         if (Date.now() - started > 10000) \
           return resolve('not found again: asked ' + JSON.stringify(audio) + ', saved ' + \
             saved + ', ' + JSON.stringify(reading)); \
         setTimeout(poll, 100); }; poll(); })";
    let again = browser.eval(found_again)?;
    browser.screenshot(&out.join("smoke-tuner-renamed.png"))?;
    close_settings(browser)?;
    if again != "ok" {
        return Err(again);
    }
    browser.eval("globalThis.smokeInputsGone = true; 'ok'")?;
    click(browser, 1180, 52)?;
    let fell_back = "new Promise((resolve) => { const started = Date.now(); \
         const poll = () => { const input = globalThis.guitarscoreTunerInput; \
         const reading = globalThis.guitarscoreTunerReading; \
         if (input && input.fellBack && input.mixed && reading && reading.note === 45) \
           return resolve('ok'); \
         if (Date.now() - started > 10000) \
           return resolve('no fallback: ' + JSON.stringify(input) + ' ' + JSON.stringify(reading)); \
         setTimeout(poll, 100); }; poll(); })";
    let fallback = browser.eval(fell_back)?;
    browser.screenshot(&out.join("smoke-tuner-fell-back.png"))?;
    close_settings(browser)?;
    if fallback != "ok" {
        return Err(fallback);
    }
    Ok(format!(
        "{result}; found again under a new id; fell back to the default input when it was gone"
    ))
}

/// Settings › Audio I/O, its Audio & MIDI input page, the input device and channel boxes
/// and their entries for "Smoke Interface" and "Channel 2", in the smoke test's window.
const AUDIO_TAB: (i32, i32) = (610, 155);
const INPUT_PAGE: (i32, i32) = (400, 199);
const DEVICE_BOX: (i32, i32) = (490, 281);
const INTERFACE_ENTRY: (i32, i32) = (415, 378);
const CHANNEL_BOX: (i32, i32) = (427, 313);
const CHANNEL_TWO: (i32, i32) = (420, 410);

/// The tuner's Listen tab and Retry button in the smoke test's window.
const LISTEN: (i32, i32) = (568, 230);
const RETRY: (i32, i32) = (750, 590);

/// Waits `milliseconds`, and until the page has drawn some frames since: what a click or a key
/// opens takes a few of them to be there, which on a busy machine last longer than any fixed
/// time.
fn settle(browser: &mut Browser, milliseconds: u64) -> Result<(), String> {
    std::thread::sleep(Duration::from_millis(milliseconds));
    let frames = "new Promise((resolve) => { let left = 8; \
         const frame = () => { left -= 1; \
         if (left > 0) requestAnimationFrame(frame); else resolve('ok'); }; \
         requestAnimationFrame(frame); })";
    browser.eval(frames).map(|_| ())
}

/// Dispatches a left click at the page point `(x, y)` on the editor's canvas.
/// The page's clock stands still meanwhile: the app draws a frame between the press and the
/// release, and on a busy machine that took longer than a click may (0.8 s), so the button
/// was held, not clicked.
fn click(browser: &mut Browser, x: i32, y: i32) -> Result<(), String> {
    let script = format!(
        "(() => {{ const canvas = document.getElementById('guitarscore'); \
           const options = {{ clientX: {x}, clientY: {y}, bubbles: true, cancelable: true, \
             pointerId: 1, pointerType: 'mouse', button: 0, buttons: 1, isPrimary: true }}; \
           const now = performance.now(); performance.now = () => now; \
           try {{ \
             canvas.dispatchEvent(new PointerEvent('pointermove', options)); \
             canvas.dispatchEvent(new PointerEvent('pointerdown', options)); \
             canvas.dispatchEvent(new PointerEvent('pointerup', {{ ...options, buttons: 0 }})); \
           }} finally {{ delete performance.now; }} \
           return 'clicked'; }})()"
    );
    browser.eval(&script).map(|_| ())
}

/// With the dropped song open: its string sounds and chains have reached the worklet;
/// Space sends the song (it goes over when it is first played) and play, the worklet
/// reports playing with a moving position, and the output is not silent; Space again
/// stops it ([`AUDIO_PROBE`] records all of it).
pub(super) fn space_plays_the_song(browser: &mut Browser) -> Result<String, String> {
    let script = "new Promise((resolve) => { \
       const probe = globalThis.smokeAudio; \
       if (!probe) return resolve('the audio probe is missing'); \
       const canvas = document.getElementById('guitarscore'); canvas.focus(); \
       const space = () => { for (const type of ['keydown', 'keyup']) \
         canvas.dispatchEvent(new KeyboardEvent(type, \
           { key: ' ', code: 'Space', bubbles: true, cancelable: true })); }; \
       const sentBefore = probe.sent.length, statusBefore = probe.status.length; \
       space(); \
       const started = Date.now(); let loudest = 0; let stopping = 0; \
       const samples = new Float32Array(2048); \
       const poll = () => { \
         if (probe.analyser) { probe.analyser.getFloatTimeDomainData(samples); \
           let sum = 0; for (const v of samples) sum += v * v; \
           loudest = Math.max(loudest, Math.sqrt(sum / samples.length)); } \
         const sent = probe.sent.slice(sentBefore); \
         const status = probe.status.slice(statusBefore); \
         const playing = status.filter((s) => s.state === 1); \
         const moved = playing.length > 1 && \
           playing[playing.length - 1].position > playing[0].position; \
         const report = () => 'sent ' + JSON.stringify(sent) + ', ' + playing.length + \
           ' playing reports, loudest rms ' + loudest.toFixed(4) + \
           ', before play: ' + JSON.stringify(probe.sent.slice(0, sentBefore)); \
         const song = probe.sent.includes('sequence') || probe.sent.includes('replace'); \
         if (!stopping && song && sent.includes('command:play') && moved && loudest > 0.001) { \
           stopping = Date.now(); space(); } \
         if (stopping) { \
           const last = probe.status[probe.status.length - 1]; \
           const stopSent = probe.sent.slice(sentBefore).some((m) => \
             m === 'command:pause' || m === 'command:stop'); \
           if (stopSent && last && last.state !== 1) return resolve('ok, ' + report()); \
           if (Date.now() - stopping > 5000) return resolve('Space did not stop it: ' + report()); \
         } else if (Date.now() - started > 15000) return resolve('not played: ' + report()); \
         setTimeout(poll, 50); }; \
       const before = probe.sent.slice(0, sentBefore); \
       if (!before.includes('sound')) \
         return resolve('no string sound or chain reached the worklet: ' + JSON.stringify(before)); \
       poll(); })";
    let result = browser.eval(script)?;
    if result.starts_with("ok") {
        Ok(result)
    } else {
        Err(result)
    }
}

/// Two guitars: the first plays in bar 1, the second in bar 2 (`testdata/web/README.md`).
const ALTERNATING: &[u8] = include_bytes!("../../../testdata/web/alternating_tracks.gp");
/// A song with a drum track.
const WITH_DRUMS: &[u8] = include_bytes!("../../../testdata/basic/multi_staff.gp");

/// The mute buttons of the two tracks in the smoke test's window.
const MUTE_FIRST: (i32, i32) = (248, 650);
const MUTE_SECOND: (i32, i32) = (248, 674);

/// How loud each bar of [`ALTERNATING`] was.
#[derive(Debug, Clone, Copy)]
struct Bars {
    first: f64,
    second: f64,
}

/// Plays the open song from its start to its end and measures both bars, each from just
/// after its note starts to well before the next one, so a release cannot count for the
/// other bar.
fn listen_to_both_bars(browser: &mut Browser) -> Result<Bars, String> {
    let script = "new Promise((resolve) => { \
       const probe = globalThis.smokeAudio; \
       const canvas = document.getElementById('guitarscore'); canvas.focus(); \
       const press = (key, code, ctrlKey) => { for (const type of ['keydown', 'keyup']) \
         canvas.dispatchEvent(new KeyboardEvent(type, \
           { key, code, ctrlKey, bubbles: true, cancelable: true })); }; \
       press('Home', 'Home', true); \
       const before = probe.status.length; \
       setTimeout(() => press(' ', 'Space', false), 300); \
       const loud = [0, 0]; const heard = [0, 0]; \
       const samples = new Float32Array(2048); const started = Date.now(); \
       const poll = () => { \
         const status = probe.status.slice(before); const now = status[status.length - 1]; \
         const played = status.some((s) => s.state === 1); \
         if (now && now.state === 1 && probe.analyser) { \
           const at = now.position % 3840; const bar = Math.floor(now.position / 3840); \
           if (bar < 2 && at > 200 && at < 1400) { \
             probe.analyser.getFloatTimeDomainData(samples); \
             let sum = 0; for (const v of samples) sum += v * v; \
             loud[bar] = Math.max(loud[bar], Math.sqrt(sum / samples.length)); heard[bar]++; } } \
         if (played && now.state !== 1) \
           return resolve(heard[0] > 3 && heard[1] > 3 ? 'ok ' + loud[0] + ' ' + loud[1] \
             : 'too few measurements: ' + JSON.stringify(heard)); \
         if (Date.now() - started > 15000) \
           return resolve('did not play to the end: ' + JSON.stringify(now)); \
         setTimeout(poll, 20); }; poll(); })";
    let result = browser.eval(script)?;
    let mut parts = result.split(' ');
    let (ok, first, second) = (parts.next(), parts.next(), parts.next());
    match (ok, first.map(str::parse), second.map(str::parse)) {
        (Some("ok"), Some(Ok(first)), Some(Ok(second))) => Ok(Bars { first, second }),
        _ => Err(result),
    }
}

/// Opens [`ALTERNATING`], hears both tracks, mutes the second with its button (only bar 2
/// goes quiet), unmutes it and mutes the first (only bar 1 does), then hears both again.
pub(super) fn a_muted_track_goes_quiet_alone(
    browser: &mut Browser,
    out: &Path,
) -> Result<String, String> {
    let drop = drop_file("alternating_tracks.gp", ALTERNATING);
    browser.eval(&format!(
        "new Promise((resolve) => {{ {drop} setTimeout(() => resolve('ok'), 1500); }})"
    ))?;
    browser.screenshot(&out.join("smoke-mixer.png"))?;
    let both = listen_to_both_bars(browser)?;
    let sounds = |now: f64, open: f64| now > open * 0.5;
    let quiet = |now: f64, open: f64| now < open * 0.05;
    if both.first < 0.001 || both.second < 0.001 {
        return Err(format!("both tracks should sound: {both:?}"));
    }
    click(browser, MUTE_SECOND.0, MUTE_SECOND.1)?;
    let first_only = listen_to_both_bars(browser)?;
    browser.screenshot(&out.join("smoke-mixer-muted.png"))?;
    if !sounds(first_only.first, both.first) || !quiet(first_only.second, both.second) {
        return Err(format!(
            "with the second track muted: {first_only:?}, open: {both:?}"
        ));
    }
    click(browser, MUTE_SECOND.0, MUTE_SECOND.1)?;
    click(browser, MUTE_FIRST.0, MUTE_FIRST.1)?;
    let second_only = listen_to_both_bars(browser)?;
    if !quiet(second_only.first, both.first) || !sounds(second_only.second, both.second) {
        return Err(format!(
            "with the first track muted: {second_only:?}, open: {both:?}"
        ));
    }
    click(browser, MUTE_FIRST.0, MUTE_FIRST.1)?;
    let again = listen_to_both_bars(browser)?;
    if !sounds(again.first, both.first) || !sounds(again.second, both.second) {
        return Err(format!("unmuted again: {again:?}, open: {both:?}"));
    }
    Ok(format!(
        "bars 1 and 2: open {:.4} {:.4}, second muted {:.4} {:.4}, first muted {:.4} {:.4}",
        both.first,
        both.second,
        first_only.first,
        first_only.second,
        second_only.first,
        second_only.second
    ))
}

/// Opens a song with a drum track and waits until the worklet has read its recorded kit.
pub(super) fn a_drum_track_gets_its_recorded_kit(browser: &mut Browser) -> Result<String, String> {
    let drop = drop_file("multi_staff.gp", WITH_DRUMS);
    let result = browser.eval(&format!(
        "new Promise((resolve) => {{ {drop} const started = Date.now(); \
           const poll = () => {{ const kit = globalThis.guitarscoreDrumKit; \
             const took = Date.now() - started; \
             if (kit) return resolve('ok ' + kit + ' after ' + took + ' ms'); \
             if (took > 30000) return resolve('no recorded kit was read'); \
             setTimeout(poll, 100); }}; poll(); }})"
    ))?;
    let kit = result.strip_prefix("ok ").ok_or(result.clone())?;
    Ok(kit.to_owned())
}

/// Saves the edited song (Ctrl+S) and returns the bytes of the download, and the song the
/// page last played, as the lists the probe keeps.
pub(super) fn save_the_edited_song(browser: &mut Browser) -> Result<(Vec<u8>, String), String> {
    let script = format!(
        "new Promise((resolve) => {{ const probe = globalThis.smokeAudio; \
           const canvas = document.getElementById('guitarscore'); canvas.focus(); \
           for (const type of ['keydown', 'keyup']) canvas.dispatchEvent(new KeyboardEvent(type, \
             {{ key: 's', code: 'KeyS', ctrlKey: true, bubbles: true, cancelable: true }})); \
           const started = Date.now(); \
           const poll = () => {{ const file = probe.saved.find((f) => f.name === '{SONG_NAME}'); \
             if (file && probe.song) return resolve('ok ' + file.bytes + ' ' + probe.song); \
             if (Date.now() - started > 10000) return resolve('nothing was downloaded: ' + \
               JSON.stringify(probe.saved.map((f) => f.name))); \
             setTimeout(poll, 100); }}; poll(); }})"
    );
    let result = browser.eval(&script)?;
    let mut parts = result.split(' ');
    let (Some("ok"), Some(file), Some(song)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(result);
    };
    let bytes: Result<Vec<u8>, _> = file.split(',').map(str::parse).collect();
    Ok((bytes.map_err(|e| e.to_string())?, song.to_owned()))
}

/// Edits the song once more after [`save_the_edited_song`]: a saved song has no rescue copy,
/// and the crash checks need one.
pub(super) fn edit_after_the_save(browser: &mut Browser) -> Result<(), String> {
    let script = format!(
        "new Promise((resolve) => {{ \
           const canvas = document.getElementById('guitarscore'); canvas.focus(); \
           const kept = () => globalThis.guitarscoreRescue.copies() \
             .some((copy) => copy && copy.name === '{SONG_NAME}'); \
           const started = Date.now(); let typed = false; \
           const poll = () => {{ \
             if (!typed && !kept()) {{ typed = true; \
               for (const type of ['keydown', 'keyup']) canvas.dispatchEvent(new KeyboardEvent( \
                 type, {{ key: '7', code: 'Digit7', bubbles: true, cancelable: true }})); }} \
             if (typed && kept()) return resolve('ok'); \
             if (Date.now() - started > 15000) return resolve(typed \
               ? 'no rescue copy after another edit' : 'the saved song kept its rescue copy'); \
             setTimeout(poll, 100); }}; poll(); }})"
    );
    let result = browser.eval(&script)?;
    if result == "ok" { Ok(()) } else { Err(result) }
}

/// Opens the unedited song and then the `saved` bytes in a page that has kept nothing (`url`
/// is another origin, so no rescue copy and no recent song exists there): the saved file
/// must play exactly the `edited` song, which the unedited one must not.
pub(super) fn the_saved_file_plays_the_edit_elsewhere(
    browser: &mut Browser,
    url: &str,
    saved: &[u8],
    edited: &str,
) -> Result<String, String> {
    let ready = "new Promise((resolve) => { const started = Date.now(); \
         const poll = () => { const body = document.body; \
         if (body?.dataset.guitarscoreReady === 'true' && body.dataset.guitarscoreSound) \
           return resolve(globalThis.guitarscoreRescue?.found?.length || localStorage.length > 1 \
             && Object.keys(localStorage).some((key) => key.includes('song')) \
             ? 'the page kept songs' : 'ok'); \
         if (Date.now() - started > 60000) return resolve('the page did not start'); \
         setTimeout(poll, 100); }; poll(); })";
    let result = browser.evaluate(url, ready)?;
    if result != "ok" {
        return Err(result);
    }
    let original = played_after_opening(browser, "unedited.gp", SONG)?;
    if original == edited {
        return Err("the edit is not in the song the first page played".to_owned());
    }
    let reopened = played_after_opening(browser, "reopened.gp", saved)?;
    if reopened != edited {
        return Err(format!(
            "the saved file plays another song than the edited one (as unedited: {})",
            reopened == original
        ));
    }
    Ok(format!("{} bytes saved", saved.len()))
}

/// Drops `bytes` as `name`, plays it for a moment and returns the song the page sent.
fn played_after_opening(browser: &mut Browser, name: &str, bytes: &[u8]) -> Result<String, String> {
    let drop = drop_file(name, bytes);
    let script = format!(
        "new Promise((resolve) => {{ const probe = globalThis.smokeAudio; \
           const canvas = document.getElementById('guitarscore'); \
           const space = () => {{ for (const type of ['keydown', 'keyup']) \
             canvas.dispatchEvent(new KeyboardEvent(type, \
               {{ key: ' ', code: 'Space', bubbles: true, cancelable: true }})); }}; \
           {drop} probe.song = null; \
           setTimeout(() => {{ canvas.focus(); space(); }}, 1500); \
           const started = Date.now(); \
           const poll = () => {{ \
             if (probe.song && probe.status[probe.status.length - 1]?.state === 1) {{ \
               space(); return setTimeout(() => resolve('ok ' + probe.song), 500); }} \
             if (Date.now() - started > 15000) return resolve('{name} did not play'); \
             setTimeout(poll, 100); }}; poll(); }})"
    );
    let result = browser.eval(&script)?;
    result
        .strip_prefix("ok ")
        .map(str::to_owned)
        .ok_or(result.clone())
}
