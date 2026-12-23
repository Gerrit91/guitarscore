# M32: External sends and returns

**Status:** planned, 0 % (2026-12-23).

## What is missing

- [ ] Trace the existing Sends block and M28 input paths. Agree on a routing design.
- [ ] Give the **Send** block **Internal** and **External** tabs.
- [ ] Route mono and stereo signals through independent interface channels.
- [ ] Support send only, insert and parallel processing in playback and live monitoring.
- [ ] Measure round-trip latency and compensate where possible.
- [ ] Handle missing devices, unsafe routing, reopening scores and audio export.
- [ ] Verify with simulated devices and a real audio interface.

## Goal

Put a physical effect anywhere in a sound chain. For example, a guitarist places
**Send** between a compressor and an amp, sends the compressed guitar through
output 3 to a pedal and brings it back on input 2. The amp hears the pedal.
The main mix still goes to outputs 1 and 2.

## Agreed interaction

Use the existing movable block, labelled **Send**. Selecting a tab only changes
which controls are visible. Each tab has its own enable switch. Both can run at
once. Bypassing the whole block disables both paths and preserves their settings.

- **Internal** keeps the existing reverb, chorus and compressor levels and track
  defaults. Existing scores sound the same with External off.
- **External** offers output and input channel selectors, mono or stereo routing,
  send and return levels with meters, mode, dry/wet mix, latency measurement
  and manual adjustment. Show unavailable channels and explain how to reconnect.

| External mode | Signal sent out | Signal continuing to the next block |
|---|---|---|
| Send only | Signal at the block, scaled by send level | Original signal. No return input required. |
| Insert | Same | Return at the selected return level |
| Parallel | Same | Dry and returned signals blended by the mix control |

Show the mix control for Parallel. At 0% the listener hears dry only, at 100%
the return only. Keep the external send independent of that mix.

## Implementation order

### 1. Trace the signal and settle the routing decisions

Start with the 2026-12-23 devlog entry “Movable Sends block for track sounds”,
`m28-audio-input.md` and `docs/gaps.md` under Live input. Follow the block from
`crates/gscore-app/src/app/sound_chain.rs` through sound state, playback in
`crates/gscore-audio/src/mixer.rs` and the separate live monitor path. Check how
the device backend exposes physical channels and what it does with unused outputs.

Write a short design note before changing several crates (AGENTS.md §§3 and 5).
Settle these questions with the maintainer.

- When both tabs are active, should Internal tap the signal entering Send or
  the signal after the external return? The proposed default is the entering
  signal, so enabling External leaves the existing internal sends unchanged.
- Can the first version use one duplex interface and one clock? What happens
  when the selected device exposes only the main stereo pair?
- How should simultaneous tracks, overlapping sounds and live monitoring share
  a physical loop? A mixed hardware return cannot be separated into its sources.
- Can the current chain represent multiple Send blocks? Keep that possibility
  open and agree on its scope before changing the saved representation.

### 2. Prove the routing without hardware

Use a simulated interface with four outputs and two inputs. Feed output 3 back
to input 2 with a known delay and gain. Use distinct signals on the main pair
and unused input. Check each mode against the table above, then repeat with
distinct left and right signals for stereo. Assert that no main mix leaks into
the send, no unrelated input reaches the chain and bypass stops the send.
Test both tabs together and a block after Send that audibly changes the return.

Keep buffers bounded and allocated before processing. Exercise unequal callback
sizes, missing input frames and device loss. Follow AGENTS.md §5 decision 9.

### 3. Connect the UI and save the settings

Use commands for score edits. Test undo, redo, GP7 reopen and an older score
with internal sends only. Keep physical assignments local. Opening someone
else's score must never activate an arbitrary output. Exercise tab switching,
independent enable states and bypass in the headless app harness. Render and
inspect both tabs offscreen.

Detect conflicts with main outputs and monitor routes before enabling a send.
Explain that external cabling and interface direct monitoring can create
feedback outside the app. On device loss, stop the send, bypass the unavailable
route with a visible warning and keep editing available. Never silently remap.

### 4. Measure latency and verify export

Offer a user-initiated level-controlled test pulse. Check a known delay, silence
and ambiguous returns. Preserve the previous calibration on failure. Invalidate
stale measurements when routing, sample rate or buffer settings change.
Check alignment against a dry reference in playback and Parallel mode. Show
the remaining live delay. Compensation cannot make a live return arrive earlier.

Plan real-time export for active returns. An offline render cannot include a
physical processor. Before export, explain any unavailable route and require
an explicit choice before omitting its effect. Cover cancellation and device
loss without replacing a good file with a partial render. On unsupported
platforms preserve the block and show its bypassed state.

## Done when

- [ ] Automated tests cover the routing table, latency, failures, undo and reopen.
      The existing internal routing and timing tests still pass.
- [ ] A real-interface check records the device, channel map, sample rate, buffer
      size, measured delay and results for playback, monitoring and export.
- [ ] `cargo xtask ci` passes. Run the applicable checks in AGENTS.md §6,
      including panic hunt, corpus, release benchmarks and browser smoke tests
      for the affected paths. Record results and remaining limitations.
