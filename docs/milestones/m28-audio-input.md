# M28: real audio input — planning document (workstream D)

**Status:** about 90 % (2026-12-23). Steps 1-6 and 8 are built and in `main`: input
discovery and settings, capture with a level, the pitch detector, the desktop tuner,
monitoring through a track's sound chain (merged 2026-12-21, `93f5333e`) and the browser
tuner (merged 2026-12-22, `b1b806fd`, with less delay in cabinets and rooms). Step 7,
monitoring in the browser, is not needed for now. What is left are checks on real devices.

## What is missing

- [ ] The tuner on every string of a 6-string guitar, a 5-string bass and one alternate
      tuning; noise, hum and fading strings show no wrong note.
- [ ] Listening to live cabinets and rooms since their delay was cut (2026-12-22).
- [ ] Monitoring on hardware with plugins and mirrored bus sends at small buffers, and over
      a longer time (the input's and the output's clocks can drift apart).
- [ ] Unplugging and replugging a real interface while the tuner or the monitor runs.
- [ ] Refusing the microphone on macOS and Windows: the message names the right setting.
- [ ] The browser tuner with a real microphone, on the iPhone too.
- [ ] A measured round trip: the latency shown is an estimate (see "Loopback latency").

## Settled (maintainer)

- [x] Tuning through an interface: good results (2026-12-21).
- [x] Monitoring with a smaller output buffer: near-direct (2026-12-21).
- [x] A lost input reopened every two seconds, and the capo targets: fine (2026-12-21).
- [x] Monitoring goes through a track's own chain, picked in the grid (2026-12-21, "Step 5
      plan" below).
- [x] No monitoring in the browser for now (2026-12-21).
- [x] The browser's input and channel choice, and **Listen** asking for the microphone at
      once (2026-12-22).

## What is built

**Desktop.** `gscore-cli audio-inputs` lists native input names and IDs. Input settings
round-trip through TOML and synthetic stereo callbacks exercise channel selection, mono
mixing, peak measurement and buffering. Settings → Audio I/O → Audio & MIDI input exposes
the preferences and rescans inputs automatically; Test input runs a meter without playback
and reconnects like the tuner. The tuner shows a level, note, frequency and cents.
Monitoring has the grid loudspeaker, the Mixer's Input strip and the tuner's passthrough.

**Browser tuner (step 6, 2026-12-21).** `gscore_audio::Microphone` asks `getUserMedia`
for the default microphone with echo cancellation, noise suppression and automatic gain
off, and feeds an `AnalyserNode` (not connected to the output) in its own
`AudioContext`. The UI thread reads the newest window about every 32 ms and runs the
same `pitch_detector::track` as the desktop worker; `Meter` and `Stopped` live in the
shared `input_reading` module. The app's `live_input_web.rs` stands in for the
desktop's live input: the tuner opens on Play a tone (never a prompt by itself), and
**Listen** asks at once (owner, 2026-12-22; before, a Use microphone button did). Once
a microphone was heard, the tuner opens listening; closing it stops the tracks.
A refusal (`NotAllowedError`) waits for Retry; a missing or busy microphone and an
ended track are lost and asked for again every two seconds. The smoke test stubs
`getUserMedia` with a refusal, then with a 110 Hz oscillator, and reads A2 through
`globalThis.guitarscoreTunerReading` and the reason through
`globalThis.guitarscoreTunerProblem`. The practice drawer's tuner page has the same
Play a tone | Listen row (2026-12-22), without Close.

**Browser input choice (2026-12-22, owner decisions).** Settings › Audio I/O › Audio &
MIDI input has the desktop's device and channel boxes in the browser too
(`settings_window/input_web.rs`, a level test, the reference A; no rates, buffers or
monitoring), and the tuner's line its **Audio I/O…** button. `MicrophoneList` lists
`enumerateDevices` every two seconds (never a prompt; names only once the site may use
the microphone; Chrome's `default` and `communications` entries are the settings' own
Browser default). The `deviceId` is asked for as `ideal`, so a missing input opens the
default instead of failing; the track's settings tell, and the tuner says so. A chosen
channel asks for `channelCount: { ideal: max(channel, 2) }` and reads that channel
through a `ChannelSplitterNode`; fewer channels mix all, said too. The choice is kept
with the settings (`localStorage`); an id the browser changed is found again by the
saved name (the settings page, and the tuner after a fallback). The smoke test lists
two stub inputs, chooses "Smoke Interface" and channel 2 through the settings, reads D3
there (the stub's second channel), finds the choice in `localStorage`, finds it again
under a new id, and with the inputs gone sees the fallback and the mix
(`globalThis.guitarscoreTunerInput`).

**Bench (step 8).** `engine_bench` times the monitor: one second of input through
drive, amp, cabinet, delay and reverb plus a reverb send, 38.9 ms on the maintainer's
machine (2026-12-21), beside the capture ring and the detector.

**Loopback latency.** `virtual_monitor_round_trip` (opt-in, an isolated Pulse server
with two null sinks) checks the monitor is heard. A measured round trip (a click out,
captured back) needs a loopback cable or a scripted virtual pair and sample-accurate
timing across two streams; not built.

**Design:** `gscore-audio` owns host discovery and returns names and IDs to
`gscore-cli`. Both directions share host selection and ALSA filtering, with cpal
checking the requested direction. The CLI reports enumeration errors separately
from an empty list. The tuner requires explicit device selection.

`gscore-app` stores the device ID and display name in `[audio_input]`. Selecting a new
device defaults to averaging all channels (0). Previously saved channels are kept.
Automatic buffering requests 10 ms on PulseAudio and uses the host default
elsewhere. The input prefers the output rate. Provisional limits are 64 channels,
8192 frames per callback and A4 from 415 to 466 Hz (default 440). The monitor
starts muted every session. Opening the desktop tuner starts capture from the
selected input. Hearing it through the output requires explicit confirmation.

`gscore_audio::capture::prepare` checks the channel against the actual interface
width and allocates 128 blocks of 64 mono samples. The producer marks each block
started before writing it and finished afterwards. The reader checks for overwrite
after copying and substitutes silence on a race. Each end has one owner. A slow
reader skips overwritten blocks and counts losses. The tuner worker measures
the peak of the blocks it reads. Tests supply samples without opening a device.

**Detector (step 3).** `gscore_audio::pitch_detector::detect` accepts a normalized
mono window and reference A4. Use 4096 samples at 44.1/48 kHz or 8192 at
88.2/96 kHz. A worker can maintain an overlapping window as capture blocks arrive.
YIN finds the first likely period at coarse intervals, then a full-rate search
and parabolic interpolation refine it. Acquiring a note requires an AC RMS of 0.001.
The worker can follow it down to 0.0001 within 50 cents of the preceding reading.
A missing pitch or dropped block resets that history. Each estimate still requires
at least 2% of signal power at the candidate fundamental. This rejects some
two-note combinations and may miss a string with a very weak fundamental. A
steady 60 Hz hum can still register as a note. Test these thresholds on real
instruments before tuning them further.

**Listening (step 4).** The desktop tuner owns a `gscore_audio::tuner_input::Listener`
in Listen mode, the default when opened with a configured input. Its native worker opens the selected device and
processes overlapping windows about every 32 ms. A bounded channel carries
meter readings or errors to the UI. Dropping the listener signals the worker to
close the device. Permission denial, device loss and two seconds without data
stop the session until the user retries. The UI uses `gscore_model::Pitch` for
names. A fixed target adds the difference in semitones to the detected cents.
The initial in-tune tolerance is ±3 cents. The UI requires two estimates within
40 cents among the last three. The dot eases to each new position over 125 ms
and jumps directly to a new scale. The text refreshes every 150 ms, ignores changes under
one cent and holds the last clear pitch for up to 650 ms during gaps. A new
confirmed pitch replaces it on the next refresh. Monitoring runs independently.

**String offsets (2026-12-21).** The desktop Listen panel edits local cent
offsets keyed by the ordered open-string pitches. Each numbered string has its
own correction, including unisons. Subtract the correction from the measured
deviation and multiply the reference frequency by `2^(cents/1200)`. Leave
chromatic readings, score data and song playback unchanged. Direct note choices
use a separate offset per tuning and MIDI note. Never add both corrections.

**Reconnection and capo (2026-12-21).** `Listener::poll` returns `Stopped { message,
lost }`. Lost covers a device missing at open, cpal `DeviceNotAvailable`, `DeviceBusy`
and `HostUnavailable`, a stream error and two seconds without data. The tuner reopens
the same input every two seconds while lost and shows "Waiting for the input"; it never
picks another device, and the monitor stays muted until confirmed again. Permission,
settings and format failures are not lost and wait for Retry. `DeviceChanged` is
ignored: a stream on a named device keeps running. With a capo on the shown track,
"Capo on fret N" (off by default, not saved) raises the string targets by the capo;
string offsets stay keyed by the open strings.

**Dry monitoring (step 5, partial).** The tuner owns an optional monitor handle.
A second reader starts at the live end of the capture ring, independent of the
tuner's cursor. A worker opens a separate output stream at the input rate and
refuses missing selected outputs. No song or effect chain is involved. Monitor
gain tops out at −12 dB and a sustained loud input latches mute until the user
confirms again. Independent clocks can still drift. The guard cannot prevent all
feedback. Measure latency and drift on hardware before expanding the routing.

**Monitor output buffer (2026-12-21).** The app stores `monitor_buffer_frames`
separately from the input request. Releasing the knob or selecting a size restarts
only the monitor output and resends its chain. The audio worker requests 32–8192
frames in powers of two. Automatic keeps the previous host policy. The callback
publishes its actual frame count through an atomic for the latency readout.

## Step 5 plan: monitoring through a track's chain (decided 2026-12-21)

Owner decisions:

- **Which chain.** Stringed tracks (tracks with a tuning) get a loudspeaker icon in the
  grid. Clicking it monitors the input through that track's sound chain; clicking
  another track's icon moves monitoring there; clicking the lit icon switches it off.
  Drums, media rows and tracks without a tuning have no icon.
- **Signal path.** Input (Mixer Input strip, with its own mute) → the tuner reads it →
  the tuner's passthrough → the monitored track's chain → parallel sends and
  dry signal → monitor level → limiter.
  The grid and Mixer share the speaker action. The Input fader stores linear gain
  from 0 to 4, with 1 still the default, so old preferences keep the same loudness.
- **Controls.** An "Input" strip in the Mixer: input mute, input meter, trim before the
  chain, monitor fader, the monitored track's name and the latency (input buffer +
  plugins + output buffer). Muting the input there closes it: the tuner cannot read it
  then and says so. The input starts unmuted at every start; nothing opens until the
  tuner listens or a track is monitored. Which track is monitored is never saved.
- **Tuner.** The tuner sits in front of the chains. Its switch is a passthrough: while
  the tuner is open, the input does not reach the chain by default (most users never
  touch it); switched on, the input goes on into the monitored track's chain while
  tuning. With no monitored track nothing is heard either way. The tuner's dry monitor
  and its own confirmation go away; closing the tuner lets the input through again.
- **Routing.** The monitor keeps its own output stream (as the dry monitor today); the
  system mixes it with the song. Works while the song is stopped.
- **Plugins.** Plugin effect blocks run in the monitor too (their own host process, the
  same parameters as the track's), and the strip shows the latency they add.
- **Safety.** The first loudspeaker click after the app starts asks to confirm (low
  volume, headphones); later clicks switch at once. A setting in Audio I/O turns the
  warning off for studio setups. The loud-input guard stays and says why it muted.

Building blocks:

1. `gscore-audio`: one shared input session (`tuner_input::Listener` grows into it) that
   the tuner and the monitor both read, opened while the tuner listens or a track is
   monitored, with the reconnect from 2026-12-21.
2. `gscore-audio`: the monitor output runs a `Chain` on the mono input
   (`Chain::process`). Chains are prepared on the monitor's worker and swapped in whole,
   knob changes are applied in place, the replaced chain is freed off the callback.
   Trim, fader and input mute are atomics. No allocation or locks in the callback.
3. `gscore-app` `Playback`: a monitored track; whatever `send_chain`/`send_chain_knobs`
   send for that track also goes to the monitor (plugins resolved by `chain_spec`).
4. Grid loudspeaker icon, Mixer Input strip, tuner mute in front of the chains,
   confirmation once per session, the Audio I/O setting.
5. Tests: chain applied to a known input, switching track swaps the chain, input mute,
   guard, no allocation in the callback, snapshots for the grid icon and the strip.

Original plan from `docs/milestones/round-2026-12-07.md` (2026-12-07) follows.

## Why

The tuner today is a **reference tone**: `gscore-audio/src/tuner.rs` plays one sine (with
overtones) at a chosen note, and `app/tuner.rs` offers a note picker, the shown track's
open strings and Play/Stop. The player tunes by ear against it. That is useful, but the
obvious next step for a guitar app is to listen to the guitar: show the note and how many
cents off it is, and let the player hear the instrument through an amp and effects while
practising. The app has no audio input at all today.

This is monitoring and tuning, **not recording**. Recording against the metronome is a
separate, later item (M23's "later, not part of M23" list).

## What exists today (facts this plan builds on)

- **Output only.** `cpal` 0.18.2 is a dependency of `gscore-audio` and is used for output
  streams in `synth_player.rs` and `tuner.rs`; there is no `build_input_stream` anywhere in
  the workspace. `OutputDevice`/`output_devices()` (`output_device.rs`) list outputs, with
  PulseAudio first on Linux and a filtered ALSA list otherwise. `SAMPLE_RATES` is
  44.1/48/88.2/96 kHz; the engine renders in 64-frame blocks (`gscore_audio::BLOCK`).
- **A pattern for input devices already exists.** MIDI input (M23, `app/midi_input.rs`,
  `gscore-audio/src/midi_in.rs`) keeps the chosen port connected, rescans the port list
  every 2 seconds, reconnects when a device returns, reports an unplugged device once, and
  treats every message as hostile input. Settings › Audio I/O already has an "Input"
  section for it (`midi_input_settings`). Audio input should follow the same shape.
- **Chains and mixing.** Each track has an effect chain (`gscore-guitar::Chain`: drive,
  amp, cabinet/IR, EQ, delay, reverb, compressor, and the external plugin block); there are
  drum-part chains, three mixer buses, a master chain, meters, plugin latency compensation
  (`compensation.rs`) and a safety limiter at -0.5 dBFS (`limiter.rs`). The mixer works on
  64-frame blocks and never allocates while playing.
- **The tuner UI** (`app/tuner.rs`): a small window (about 410 × 430 points) with a sine
  picture, the note name and frequency, a semitone stepper and a C1–C8 note picker, the
  shown track's open strings as buttons, Play/Stop, Space and Escape. It plays through
  `Playback::output_device()`.
- **The browser** has no audio input. Playback runs in an AudioWorklet
  (`web/worklet.js`); the synth node is created with `numberOfInputs(0)`
  (`web_player.rs`). `tuner_web.rs` is a stub that always errors ("the tuner is not
  available in the browser build yet"); B10 in the task list proposes a reference tone
  there. M28 would replace that stub with a real input where the browser allows it.
- **macOS already declares microphone use.** `xtask/src/mac_app.rs` writes
  `NSMicrophoneUsageDescription` ("GuitarScore records and tunes from the audio input you
  choose"). Recording is out of scope here, so the text should be reworded to tuning and
  monitoring.
- **No permission handling** exists for a microphone on any platform yet: no denial path,
  no explanation, no settings guidance.

## Goals and non-goals

**Goals.**

- Choose an audio input device and channel, with the sample rate and buffer made explicit,
  and a visible level.
- A real tuner: detect the played note and its cents, against the shown track's tuning and
  a configurable reference A.
- Hear the input through one of our sound chains (amp, cabinet, effects; plugin effects
  where M24 allows them), with monitoring that is off by default and safe against feedback.
- Never crash, never block the UI, never allocate or lock on the audio thread; unplug,
  permission denial and garbage input are notices, not failures.
- Desktop and browser, with the browser's scope decided (below).

**Non-goals (explicitly out of scope).**

- Recording against the metronome, overdubs, multi-track recording, punch-in, take
  management. That is the M23 "later" item; M28 writes no audio to disk.
- Audio-to-MIDI or transcription; audio-driven step entry.
- Amp profiling or capture; new amp/cab models (M22 owns the sound).
- Plugin instruments taking audio input, or hosting changes in `gscore-plugin` (M24
  instruments are fed notes, and a plugin without an audio input is refused as a chain
  block).
- Driving the modelled string engine with the input as an exciter. It is a research step
  (the engine generates a string from an excitation; it is not an audio effect), not M28.
- MIDI input (built in M23), the mobile/practice view (M25), and guaranteeing latency over
  Bluetooth.
- New backends: cpal's PulseAudio/ALSA on Linux, WASAPI on Windows and CoreAudio on macOS.
  No JACK, PipeWire-native, or ASIO backend in M28.

## Input path

### Devices, channels, rates, buffers

- **Enumeration.** Add `InputDevice`/`input_devices()` beside the output list, with the
  same host order and the same "ask off the UI thread" rule (ALSA probes take time). Keep
  cpal's `<host>:<device>` id in the settings, as outputs do, plus the name for display.
- **Channel.** A guitar is mono. Offer channel 1..N, plus "mix all channels to mono" for
  interfaces that route the instrument to the second input. Default: channel 1, or the
  channel of the last successful meter.
- **Sample rate.** Default to the output device's rate (the engine's `SAMPLE_RATES`), ask
  the input for the same, and show the actual rate once open. If the input cannot do it,
  either resample in a fixed, preallocated buffer or refuse monitoring with a clear
  message (the tuner can still use its own rate). v1: prefer the same rate and refuse
  monitoring rather than run two clocks silently.
- **Buffer size.** Let cpal choose the device default first; offer a fixed size only where
  the backend honours it. The app already reads the output latency from
  `OutputCallbackInfo`; cpal 0.18's `InputCallbackInfo::timestamp()` gives the capture
  instant (`capture` vs `callback`) where the backend provides it. Store both and show them
  in Settings, because the player will ask why monitoring feels late.
- **Clock.** Input and output are separate streams. A PulseAudio server or a macOS
  aggregate device can share a clock; two independent devices drift. v1 prefers one device
  (an interface with both directions) for monitoring. The tuner alone does not care about
  drift: it only needs pitch.
- **Latency.** The budget is capture buffer + device capture latency + processing + output
  buffer + device playback latency. At 48 kHz one 64-frame block is 1.33 ms, 128 frames
  2.67 ms, 256 frames 5.33 ms; both sides add up, and the driver/device usually dominates.
  The UI shows the measured numbers instead of a promise. The acceptance target is
  "playable while monitoring" (maintainer's ear), not a fixed millisecond figure.

### Live convolution (2026-12-22)

The monitor worker in `gscore-audio` prepares tracks and sends with
`ChainSpec::prepare_for_monitor`. In `gscore-guitar` the first 64 taps run directly
on the latest samples. The FFT stages start with tap 64, so their 64-frame delay
places the tail exactly after the direct part. The dry path passes through at once.
The extra work is bounded per channel. Playback and export keep the less expensive
partitioned path. Neither path shortens the impulse response.

Run `cargo run --release -p gscore-audio --example monitor_latency` to compare
onset and check callback cost without a device. Hardware loopback is needed for
round-trip timing.

### Capture and the audio thread

- **One producer, one consumer.** The capture callback writes sanitized samples into a
  preallocated, power-of-two ring buffer with atomics. It does not allocate, lock, read
  files, format strings, or log. The UI (or the tuner worker) drains the ring; the mixer
  reads the monitor ring in the output callback.
- **Sanitize once per block.** Non-finite samples become 0; extreme values are clamped at
  the input stage (not at the master, where the limiter already handles overs). A device
  that delivers garbage must produce silence or a meter reading, never a panic.
- **Overflow and underflow are normal.** If the ring is full, drop the oldest block and
  count it; if it is empty, the monitor contributes silence for that block. A counter in
  the status line says when this happens; do not log per block.
- **Errors and hot plug.** The stream's error callback sets a reason and a flag; the
  stream is torn down and rebuilt off the audio thread. Rescan inputs every 2 seconds like
  MIDI, reconnect a device that returns, and never switch silently to a different device:
  a different input changes the level and the sound.
- **Permission denied.** A notice names the place to change it (below) and editing
  continues; a denied device is not retried in a loop.
- **Panic containment is a net, not the plan.** On native builds the callback body can be
  wrapped so a panic silences the monitor and sets a flag; the code is written so it cannot
  panic (bounded indices, checked arithmetic, no `unwrap`). On wasm nothing unwinds, so the
  browser path relies on the same never-panic rules and is exercised by the smoke test.

## Monitoring and routing

```
input device
  → capture callback → sanitized ring
        ├→ pitch detector (tuner worker / worklet)
        └→ monitor strip: trim → chain (amp, cab, effects, plugin effects)
              → level / mute → master (and its limiter)

output callback ← mixer (song tracks + monitor strip)
```

- **Direct monitoring first.** Most interfaces have a hardware direct-monitor switch; it
  has no software latency and should be recommended in the UI. The app cannot control it.
- **A dedicated monitor strip**, not a song track. The input must not become a track's
  notes, must not be recorded, and must not be confused with the song's sound. The strip
  gets a trim, a level meter, mute, a fader and one effect chain. The chain can be chosen
  from the shown track's tone/chain (so "through our sound chains" means the same blocks),
  and edits in the Sound chain window can apply to it; the choice is a device/user setting,
  not part of the song.
- **What can process the input.** Our effect chain and plugin **effects** process audio, so
  they work. A plugin effect adds its own latency and the host pipeline's fixed delay to
  what the player hears; for live monitoring that delay is heard, not compensated away
  (M24's compensation delays the other tracks to match a plugin, which is not what a
  monitor needs), so v1 may leave plugins out of the monitor chain or show the added
  latency. The **SoundFont** does not process audio: it is a sample synthesizer keyed by
  notes. The **modelled string engine** does not either: it generates a string from an
  excitation, and feeding it live audio is the research step excluded above. Plugin
  **instruments** take notes, not audio (M24), so they are not an input processor.
- **Buses (2026-12-21).** The monitor mirrors the track's reverb, compressor and
  chorus sends in its own stream. Each effect is prepared on the monitor worker
  on first use. Send, level, mute and built-in knob changes keep the effect alive.
  The dry path stays independent of playback buffering and bus plugin delay.
  Monitor gain applies to the combined sound. Playback faders, pan, master
  processing and bus meters remain independent. This costs extra DSP and the
  compressor responds only to the live instrument.
- **Feedback guard.** Monitoring is off by default. Turning it on with the speakers warns
  about feedback; a fast detector on the input (sustained level above a threshold for a
  short time, for example 100 ms, with hysteresis) ducks or mutes the monitor and shows
  why. The master limiter is a safety net for the mix, not a feedback solution, and it does
  not protect the player's ears. Thresholds are settings/tests, not fixed by this note.
- **Bluetooth and aggregate devices.** A Bluetooth headset with its microphone in use
  switches to the hands-free profile: high latency and narrow band, unusable for
  monitoring. Warn. macOS aggregate devices combine input and output on one clock, which is
  the good case; Windows "Stereo Mix" and Linux "Monitor of …" are loopbacks of the output,
  not guitars — a name hint, never a guarantee.

## A real tuner

- **Detector class.** YIN (cumulative mean normalized difference) or normalized
  autocorrelation with parabolic interpolation for the period, then `f = rate / period`.
  Pure Rust, no dependency unless approved, wasm-clean so desktop and browser share it.
  It lives beside `gscore-audio`'s tuner code (or in a small module compiled into the
  worklet), and takes a `&[f32]` window plus the sample rate; it allocates nothing per call.
- **Window and range.** At 48 kHz, 4096 samples are about 85 ms and cover two periods down
  to about 23.4 Hz, enough for a 5-string bass's low B (30.87 Hz); 2048 samples only reach
  about 47 Hz and would miss it. Proposal: 4096-sample window, 30–1400 Hz range (open
  strings through the upper frets). The lowest note in the score is not the limit; the
  tuner should also work for a bass and a down-tuned guitar.
- **Note and cents.** Nearest equal-tempered note at the reference A, the note name through
  `gscore_play::Pitch`, the frequency, and cents as `1200 · log2(f / target)`. A clarity/
  level gate (YIN's aperiodicity plus RMS) decides "no note" for noise and silence. "In
  tune" is a small tolerance (a few cents; the exact figure is a decision), shown as a
  needle or a strobe, not a claim of measurement accuracy.
- **Reference A.** Default 440 Hz; a setting for players at 442 or another pitch. The range
  (for example 415–466) is a decision, not a fact.
- **Targets from the score.** The tuner offers the shown track's open strings from
  `track.tuning()` (4 to 8 strings, any tuning), plus a chromatic mode. A capo does not
  change what an open string sounds like; a "capo on" option can raise the targets by the
  capo's frets for players who tune with it in place (decide whether to offer it). Never
  hard-code six strings or standard tuning.
- **The existing UI.** Keep the window and its picture; add a **Listen / Play a tone**
  switch (the reference tone remains useful), an input device picker with a link to
  Settings › Audio I/O, a level meter, the note/cents display, the open-string buttons as
  targets, and one-line errors for permission/device. A snapshot for the listening state
  and one for "no signal".
- **Where detection runs.** The callback only copies; pitch detection runs on a worker (or
  on the UI thread in small chunks) and publishes the latest note/cents. A 4096-sample YIN
  pass is a bounded amount of work, but it must never stutter drawing; a worker with a
  latest-value cell is the safer default.
- **Browser.** `tuner_web.rs` becomes a real implementation: `getUserMedia({audio: …})` →
  a `MediaStreamAudioSourceNode` → a worklet that runs the same detector and posts
  note/cents (and, if monitoring is in scope, mixes the input through the chain). The synth
  node is created with no inputs today, so this needs a second node or an input-aware
  worklet node. B10's reference tone can land first if the maintainer prefers; M28 extends
  it with capture rather than conflicting with it.

## Never crash, never block

- **Input buffers are hostile.** Arbitrary lengths, channel counts and sample formats,
  NaN/Inf, DC, clipping, 60 Hz hum, two notes at once, a device that stops sending without
  an error. Validate the stream configuration once, sanitize every block, and let the
  detector return "no note" rather than a wrong one.
- **No allocation, locks, I/O or panics on the audio thread.** Preallocate the ring, the
  resampler and the monitor buffers when the stream is built; commands from the UI go
  through a bounded channel, as `SynthPlayer` already does; a full queue drops a command,
  never blocks.
- **The UI thread never waits for the device.** Opening, closing, rescanning and
  reconnecting happen on a worker; the UI polls flags and messages, as it does for MIDI
  input.
- **Device hot-plug and unplug.** Covered above: rescan, reconnect, notice, no silent
  switch. A device that reports an absurd rate or channel count is refused with a message.
- **Editing continues.** An input failure disables the tuner's listening and the monitor,
  like an output failure disables playback today; the song, its undo history and saving are
  unaffected.

## Privacy and permissions

- **Capture only while needed.** The stream opens when the tuner's Listen is on or
  monitoring is enabled, and stops when the window closes or monitoring is turned off. The
  OS/browser microphone indicator then goes away. No samples are stored, written to the
  recovery journal, or sent anywhere; no level history is kept.
- **macOS.** `NSMicrophoneUsageDescription` already exists in the generated `Info.plist`
  (`xtask/src/mac_app.rs`); reword it to tuning/monitoring. The system asks at the first
  capture; a denial is remembered by macOS and the app explains where to change it (System
  Settings › Privacy & Security › Microphone). A signed/notarized build (M20) may be needed
  for a smooth first prompt on some systems.
- **Windows.** Settings › Privacy & security › Microphone must allow the app (and desktop
  apps in general); a packaged MSIX build would need the `microphone` capability, which the
  current zip builds do not have. Denial produces a message naming the setting.
- **Linux.** No OS-wide permission; PulseAudio/PipeWire expose sources, and Flatpak/Snap
  may mediate capture through a portal. The chosen device is visible in the system mixer.
- **Browser.** `getUserMedia` needs a secure context (HTTPS or `localhost`), may require a
  user gesture, and prompts per origin. Denial → a message with the site-permission
  instructions; the microphone indicator is the browser's; tracks are stopped when done.
  Nothing leaves the page.

## Tests

- **Detector, synthetic signals.** Sines at known pitches (for example B0 30.87 Hz, E2
  82.41 Hz, A4 440 Hz, E4 329.63 Hz) → the right note within a few cents; white noise,
  silence, DC, 60 Hz hum, a clipped sine and two simultaneous notes → "no note" or a
  confident single note, never a panic and never NaN; NaN/Inf and empty/huge buffers →
  refused or silent. A deterministic table with tolerances.
- **Monitor path.** A fake source feeds a known buffer through the monitor strip; the
  output is the expected chain result, and a counting allocator proves the callback path
  allocates nothing. NaN/Inf input never reaches the master unclamped.
- **Latency.** A unit test over fake clocks asserts how many frames the ring holds; a real
  loopback test (output a click, capture it on a loopback device) measures the round trip
  and skips itself without a device, as the existing audio tests do.
- **Hot plug and permission.** A fake device list removes and re-adds the chosen device; no
  panic, the notice appears once, the stream reconnects. A denied permission is a notice,
  not a retry loop.
- **Settings and commands.** If monitor level/route or the tuner's settings become commands,
  `panic_hunt` covers them; settings parsing is tested with wrong types, absurd numbers and
  missing fields, and still yields defaults. No new settings value may panic on load.
- **Browser.** The smoke test stubs `navigator.mediaDevices.getUserMedia` to return a
  `MediaStream` from a Web Audio oscillator, opens the tuner and checks the detected note;
  a denied-permission variant checks the message. The worklet's detector gets the same
  synthetic cases as the desktop one.
- **No device needed in CI.** Every test that needs a real device skips itself; the
  synthetic source and the fake capture stream are the default.

## Ordered steps

1. **Devices and settings (headless).** `InputDevice` enumeration, a CLI subcommand to list
   inputs (name to be chosen), settings fields (device, channel, rate, buffer, monitor
   level/mute, reference A), a fake input source for tests, and permission/denial paths.
   No sound yet. Done when a machine lists its inputs and settings round-trip.
2. **Capture and level.** Open the chosen stream, sanitize, ring buffer, input meter in
   Settings and the tuner, hot-plug rescan, device loss and errors. Done when the meter
   follows a guitar and unplugging is a notice.
3. **Pitch detector.** The pure YIN/autocorrelation module, synthetic tests, wasm check,
   and a bench entry. Done when the table above passes.
4. **Tuner UI.** Listen/Play-a-tone, note/cents, reference A, tuning targets and the capo
   option, input picker and error lines; snapshots for listening and no-signal. Done when a
   plucked guitar reads the right note on the maintainer's machine.
5. **Monitoring (desktop).** The monitor strip, chain selection, trim/mute/level, feedback
   guard, latency display; same-device/rate first, with a refusal or a bounded resampler
   otherwise. Done when the maintainer plays through an amp chain with playable latency and
   no surprise feedback.
6. **Browser capture.** `getUserMedia`, the input-aware worklet or a second node, the
   tuner; the smoke test with a fake stream and a permission-denied case. Done when the
   browser tuner reads the fake oscillator and a real microphone.
7. **Browser monitoring (if in scope).** Route the capture through the worklet's chain; the
   node currently has no inputs, so this is new graph work. Done when the browser hears the
   input through the selected chain.
8. **Polish and docs.** `cargo xtask bench` entry for detector + monitor, an
   allocation-free assertion for the callback, `docs/usage.md`, `docs/gaps.md`,
   `docs/parity.md`, `docs/devlog.md`, and the manual checks on macOS and Windows.

## Acceptance criteria

- The maintainer plugs a guitar into the chosen interface, opens the tuner, and sees the
  note and cents within a few cents on every string of a 6-string guitar, a 5-string bass
  and one alternate tuning; noise and silence show "no signal", not a wrong note.
- The tuner follows the shown track's tuning and reference A; a capo setting behaves as
  decided; the reference tone still works.
- Monitoring through an amp/cab/effects chain is playable by ear on the maintainer's
  machine, is off by default, warns about feedback, and mutes itself when the guard trips.
- Unplugging the interface, denying the microphone, and a device that sends garbage each
  produce one actionable message; editing and saving continue; no panic, no hang.
- The audio callback allocates nothing and never blocks; the UI stays responsive while the
  input runs; the CPU cost is recorded by `cargo xtask bench`.
- The browser tuner works with a real microphone on the maintainer's browser and with the
  smoke test's fake stream; permission denial is explained.
- `cargo xtask ci` is green, the settings fuzz/`panic_hunt` cases pass, and no song file
  changes because of M28.

## Decision needed (maintainer)

1. **Dependency.** Implement the pitch detector in-tree (recommended, pure Rust, wasm), or
   approve a crate? If a crate: license, maintenance, wasm support and the layer check come
   first. No dependency is added by this note.
2. **Scope of v1.** Tuner only, tuner + desktop monitoring, or tuner + desktop + browser
   monitoring? The browser's worklet has no audio input today, so browser monitoring is the
   largest step.
3. **Routing.** A dedicated monitor strip (recommended) or the input through the cursor
   track's existing chain? Should the monitor strip reach the buses, or only the master in
   v1?
4. **Device policy.** Require one device/one rate for monitoring (recommended, simple and in
   time), or support separate input and output devices with drift correction?
5. **Tuner semantics.** Reference A range and the "in tune" tolerance; whether a "capo on"
   mode raises the targets; whether the reference tone stays beside listening (recommended:
   yes).
6. **Browser order.** Does B10's reference tone land first, or does M28 replace the stub
   directly?
7. **Registration.** Listed in the milestone index and gaps as started (2026-12-20).
8. **Permissions text.** Reword the macOS `NSMicrophoneUsageDescription` (recording is out
   of scope), and decide whether Windows needs a manifest capability now or only after an
   installer exists.
