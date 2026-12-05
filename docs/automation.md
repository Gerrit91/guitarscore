# The automation channel (M26)

GuitarScore can be driven from tests and agents while it runs: open a song, move the
cursor, play and stop, read the cursor, playback and the meters, take a screenshot, render
bars to a WAV file, and click or type as a person would. This is how an agent can check what the maintainer hears and sees
without the maintainer's help.

It is a **development tool**. A release build refuses `--control`, and nothing listens
unless the flag is given. The browser build has no channel.

## Starting it

```sh
cargo build -p gscore-app -p gscore-cli          # a development (debug) build
./target/debug/guitarscore --control -- some/song.gp
# automation: listening on 127.0.0.1:4317 (token and port in ~/.config/guitarscore/control.json)
```

`--control [ADDR]` listens on loopback (default `127.0.0.1:4317`; `127.0.0.1:0` picks a
free port). `--control-token TOKEN` sets the shared secret (or `GSCORE_CONTROL_TOKEN`);
without one the app generates 128 random bits. `--control-file FILE` moves the connection
file. On exit the app removes the file.

The app writes the connection file next to its settings (`config.toml`: XDG config dir
on Linux, `Application Support` on macOS, `%APPDATA%` on Windows) with mode **0600** on
Unix. Tools read it to find the port and token; a file another user can read is refused.

**An agent's own settings.** `GUITARSCORE_CONFIG_DIR=<folder>` gives the app (and
`gscore-cli control`/`mcp`, which find the connection file the same way) a settings folder
of its own, so an agent driving the app never changes the user's settings (recent files,
window, tones). Set but empty, nothing is read or written at all; the connection file then
needs `--control-file`. Crash reports and the recovery journal still go to their usual
folders.

Security, in short: loopback only (a connection file with a non-loopback address is
refused), a token compared in constant time, one connection = one token handshake, at most
8 connections, 2 s to hand over the token, 8 MiB per line and one request in flight per
connection. A misbehaving client only loses its own connection. The channel is compiled
into the binary but cannot open a port in a release build.

## Protocol

One JSON object per line, both ways. A connection begins with

```json
{"token": "0123…cdef"}
```

and the app answers `{"ok": true, "message": "GuitarScore v0.4.0-…"}` (or `ok: false` and
the reason, never repeating the token). Then every line is a request:

```json
{"id": 7, "method": "app.state", "params": {}}
```

and every request gets exactly one reply line:

```json
{"id": 7, "ok": true, "result": {…}}
{"id": 7, "ok": false, "result": null, "error": {"code": "no-song", "message": "no song is open"}}
```

`code` is one of `bad-request`, `bad-params`, `no-song`, `unknown-method`, `failed` or
`timeout`. A request the app cannot answer within 600 s gets a `timeout` reply and the
connection closes. The app answers between frames; a request that arrives while the window
is idle wakes it, so it does not wait for a mouse move.

`app.info` lists every method:

```sh
gscore-cli control app.info
```

## Methods

Measure, track and string numbers are **1-based** (as Guitar Pro shows them); a beat is
**0-based**.

| Method | Parameters | Result |
| --- | --- | --- |
| `app.info` | — | `protocol`, `version`, `release`, `methods` (name and description) |
| `app.state` | — | `songs` (index, path, title, measures, tracks, dirty), `active`, `cursor`, `selection`, `playback` (state, tick, measure, loop, speed), `audio` (output, soundfont, device, modelled_guitars, sample_rate, meters), `notice` |
| `app.issues` | — | The active song's model issues (`text`, `track`, `measure`, `voice`, `beat`) and their count |
| `song.open` | `path` | The state after opening; the song becomes the active tab. Reuses a tab that already has the file. |
| `cursor.set` | Any of `measure`, `track`, `beat`, `string`; a measure, track or string not given stays as it is, the beat goes to 0 unless given | The state after the move; an out-of-range measure or track is an error |
| `play` | `from_measure`, `to_measure` (optional), `track` (optional), `loop` (default `true` when `to_measure` is given) | The state after playback has started. The range is selected, and looped when `loop` is true. |
| `stop` | — | The state (see the note below) |
| `screenshot` | `path` (optional) | `width`, `height`, `bytes`, and either `path` or `png_base64` |
| `audio.render` | `from_measure`, `to_measure` (optional), `path` | `path`, `start_seconds`, `end_seconds`, `bytes`, `sample_rate` |
| `ui.find` | `name`, `role` (an AccessKit role: `Button`, `CheckBox`, `TextInput`, ...), `within` (the name of an enclosing group or window), `index` (which match, in reading order) | `name`, `role`, `rect` (`[x, y, width, height]` in points), `enabled`, `focused`, `covered`, and `value`, `toggled` where the control has them |
| `ui.click` | `x`, `y` (points) or a control as for `ui.find` (`name`, `role`, `within`, `index`: its centre), `button` (`left`, `right`, `middle`), `count` (1-3), `shift`/`alt`/`ctrl`/`command` or `modifiers` (names) | The state after the frame that saw the click |
| `ui.key` | `key` (egui's name: `A`, `0`, `Enter`, `Left`, `F5`; `Esc` and `Return` too), `text` (what it types; from the key when absent), the same modifiers | The state after the frame that saw the key |
| `ui.drag` | `from` and `to` (`{"x", "y"}` in points), `button`, `steps` (1-200), the same modifiers | The state after the frame that saw the drag |

Notes:

- **`stop` is asynchronous.** The player's own thread acknowledges it, so the state in the
  reply can still say `playing` for a moment. Poll `app.state` until it says `stopped`.
- **`play` starts the app's real playback** (the same engine, and possibly a MIDI port). If
  the output cannot be opened, playback stays stopped and `notice` says why; the call
  itself still succeeds.
- **`screenshot`** asks the renderer for the frame it is drawing, so it shows the window as
  it is (theme, zoom, panels). The PNG is deflated (a window is a few hundred KiB). Without
  a `path` it comes back base64-encoded (the MCP tool hands it over as an image); an
  inline PNG over 5 MiB is refused (the reply line is capped at 8 MiB).
- **Paths** are the app's: a relative one means the app's working folder. `gscore-cli
  control` and `gscore-cli mcp` make a relative `path` absolute against their own folder
  before sending it.
- **`audio.render`** renders the song offline with the app's current sound settings (engine
  per track, modelled strings, tones, buses, sample rate) and keeps the requested bars plus
  0.25 s of tail. It is *not* a recording of the audio device: the audio thread has no
  capture tap, and the offline render is what the app would play from the same engine and
  settings. It needs the SoundFont the app uses (or one found on disk). `to_measure`
  defaults to `from_measure`; a bar behind a repeat ending cannot be rendered on its own.
  The render runs on a worker thread from the song's start (the strings and effects need
  what came before) and stops after the last requested bar and its tail; the request
  waits for it.
- **`ui.click`, `ui.key` and `ui.drag`** are a person's input: the events go into the next
  frame through `eframe`'s raw-input hook, and the reply waits until that frame has drawn, so
  it reports what the click or key produced (a moved cursor, an opened window). Positions are
  egui points, not screenshot pixels: divide a screenshot's pixel by the scale factor
  (screenshots are the window's pixels). One input at a time; a second while one waits is
  `busy`. A key sends its text too (`Event::Text`), as a keyboard does; `Enter`, `Tab`, the
  arrows and the other named keys type no text unless `text` is given.
- **`ui.find`** reads egui's AccessKit tree, which the app turns on while a channel is
  attached and copies at the end of every frame (egui takes it away when the frame ends), so
  it answers for the last frame drawn. A name matches ignoring case, surrounding white space
  and one trailing `:`. Without `index` exactly one control may match (otherwise
  `no-control` or `ambiguous`); before the first frame with the tree it is `no-tree`.
  Controls are in reading order: the window's panels, then windows and popups, each top to
  bottom and left to right. `covered` says another window lies over the control's centre;
  `ui.click` by name refuses such a control (`covered`) rather than clicking what covers it.
  Only controls that report a name are listed (egui's buttons, checkboxes, labels, fields;
  a custom-painted control needs a `widget_info` to be found). This is craft-automation's
  target shape, on crates.io egui: no fork needed.
- **`meters`** (inside `app.state.audio`) is present with the built-in synthesizer and
  reports `left`, `right`, `mark_left`, `mark_right` per track, for the master and the
  three buses. With MIDI output there is no meter.

## CLI

```sh
# One method, printed as pretty JSON; the connection file is found automatically.
gscore-cli control app.state
gscore-cli control song.open --params '{"path": "/home/me/song.gp"}'
gscore-cli control play      --params '{"from_measure": 11, "to_measure": 12}'
gscore-cli control audio.render --params '{"from_measure": 11, "to_measure": 12, "path": "/tmp/bars11-12.wav"}'
gscore-cli control screenshot   --params '{"path": "/tmp/app.png"}'
gscore-cli control stop

# Explicit address and token (no connection file), and another connection file.
gscore-cli control app.state --addr 127.0.0.1:4317 --token 0123456789abcdef
gscore-cli control app.state --connection /tmp/control.json
```

`--params` must be one JSON object. A bad one is a usage error (exit code 2); an error the
app reports is a failure (exit code 1) with the app's message.

## MCP server

`gscore-cli mcp` speaks the Model Context Protocol on stdin/stdout (newline-delimited
JSON-RPC 2.0, protocol `2024-11-05`) so an agent can call the channel as tools. It logs to
stderr only. Point an MCP client at it:

```json
{
  "mcpServers": {
    "guitarscore": {
      "command": "/path/to/gscore-cli",
      "args": ["mcp"]
    }
  }
}
```

Tools: `guitarscore_info`, `guitarscore_state`, `guitarscore_issues`,
`guitarscore_open_song`, `guitarscore_set_cursor`, `guitarscore_play`,
`guitarscore_stop`, `guitarscore_screenshot`, `guitarscore_render_audio`,
`guitarscore_find_control` (`ui.find`), `guitarscore_click` (`ui.click`, by name or place),
`guitarscore_drag` (`ui.drag`) and `guitarscore_press_key` (`ui.key`). Each is one
request on the channel; the text content is the pretty-printed result, and an app error is
`isError: true` with the message. The server reconnects on the next call if the app was
restarted. It is not shipped in releases (it talks to a channel that release builds do not
open).

## An agent's round trip (the M26 "done when")

```sh
cargo build -p gscore-app -p gscore-cli
./target/debug/guitarscore --control &
# Wait until ~/.config/guitarscore/control.json appears (the startup line says where).
gscore-cli control song.open --params '{"path":"'$PWD'/testdata/basic/advanced_ornaments.gp"}'
gscore-cli control play      --params '{"from_measure":1,"to_measure":2}'
gscore-cli control screenshot --params '{"path":"/tmp/guitarscore.png"}'
gscore-cli control audio.render --params '{"from_measure":1,"to_measure":2,"path":"/tmp/bars1-2.wav"}'
gscore-cli control stop
```

The maintainer or a reviewing agent can open `/tmp/guitarscore.png` and play
`/tmp/bars1-2.wav`; nothing was clicked by hand.

## Design

- `gscore-automation` (L2, native only) holds the transport: protocol types, bounded line
  reads, token, loopback listener with one thread per connection, the client, the
  connection-file record, and the two small encoders the channel needs (PNG deflated with
  `miniz_oxide`, already in the app's tree, and a 16-bit PCM WAV slicer). No new codec
  dependency.
- `gscore-app`'s `app/control.rs` is the method table. Requests are drained at the top of
  the frame (`poll_control`); anything slower than a frame becomes a `Pending` entry
  (opening a song: wait for its tab or for the open to fail; screenshot: wait for the
  renderer's callback; audio: a worker thread) and is answered when it settles. Nothing
  blocks drawing beyond the request itself.
- The listener holds a `Waker`; the app sets it to `egui::Context::request_repaint`, so an
  idle window still answers. Work that finishes off the UI thread (the screenshot's
  encoding, the audio render) wakes it too.
- Audio: the app already has a complete offline renderer for WAV export
  (`tasks::render_wav_to`, shared by the export and the channel); the channel renders with
  the app's `AudioExport` and slices the bars, rather than adding a capture tap to the
  audio callback. If a real capture of the
  device is ever wanted (the milestone's "record what the device plays (loopback)"), it is
  a separate change to `gscore-audio`.
- The whole channel is native (`#[cfg(not(target_arch = "wasm32"))]`), so the browser build
  and the wasm check are unaffected.

## Not in this version

- Real playback recording (loopback of the output device), and measuring loudness of it.
- Recorded action lists and replay.
- A JSON control channel for the browser build.
