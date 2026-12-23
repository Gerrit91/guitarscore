# External sends (M32): design note

Status: approved by the maintainer, 2026-12-23. Steps 1 to 5 of the order of work are
built.

## Decisions (maintainer, 2026-12-23)

- A Send block is **either Internal or External**: the tab chooses which one runs. The
  settings of the other are kept, not heard.
- Send and return use **one interface**. Two devices have two clocks, which drift.
- A hardware loop has **one user at a time**. A second track, sound or the live monitor
  shows who has it and plays on without the pedal.
- With External chosen, the internal buses get what they get from a chain without a Send
  block: the track's own levels, taken at the chain's end, so they hear the pedal.
- **One Send block** per chain, as before.

- **Delay** (2026-12-24): one knob in milliseconds, 0 at first, which **Measure** fills in.
  It is measured when asked, never at each start, and stays correctable by hand.

## What is there

- `Block::Sends` passes the sound through and copies it for the buses (`send_tap.rs`). A
  chain may hold one; the app refuses a second. That stays.
- `Block::External` (a plugin) runs on blocks of at most 64 frames (the last
  one of a callback is shorter), reports a latency, and is
  blended with a dry signal delayed by as much (`external.rs`). The mixer holds the other
  tracks back by up to 8192 frames, and an instance that cannot be made lets the sound pass.
- Playback writes channels 1 and 2 and silences the rest. It opens the device's default
  channel count.
- The live monitor has an output stream of its own. Input is captured by the tuner's worker,
  one mono channel (or the mix of all) into a lock-free ring.
- cpal opens input and output as two streams. There is no duplex stream.

## Proposal

**The loop is an external block.** `gscore-audio` gets a `HardwareLoop` implementing
`ExternalSource`/`ExternalBlock`. An External Send becomes `BlockKind::External` when the
chain is built, so blending, delay compensation, bypass and meters are those of a plugin.
`gscore-guitar` needs no new block.

| Mode | What the block does |
|---|---|
| Send only | Copies the sound out, passes it on unchanged, latency 0. Opens no input. |
| Insert | Copies it out, hands on the return. |
| Parallel | The same with the mix below 100 %; the dry side waits for the return. |

**Out.** The block runs inside the output callback. It leaves its frames in a buffer it
shares with that stream, which writes them to the chosen channels right after the block is
rendered: no added delay. The stream is opened with enough channels only while a loop is in
use. The send skips the master, the click and the limiter, so it gets its own clamp.

**Back.** An input stream on the same interface writes the return channels into a ring like
the capture ring, one per side. The block reads it at a fixed distance.

**One user.** The loop hands out one instance. While it is taken, `instance` gives `None`,
which already means the sound passes. The owner's name is kept for the message.

**What is saved.** The song keeps mode, levels, mix and a random loop id. The channels and
the measured delay for that id stay in this machine's settings. A score with an unknown id
opens with External off and asks for channels, so somebody else's score never opens an
output.

## Risks, to be tested on hardware first

1. **Is the delay the same each time the streams open?** They start independently, so the
   distance between them may change by up to a buffer. If cpal's timestamps are exact
   enough, the reader corrects for it and one measurement lasts. If not, the loop must be
   measured each time playback opens the device.
   *Virtual interface (PipeWire's PulseAudio server, 2026-12-23, ten starts):* the delay
   did not move by a frame while the streams ran, but was 1024 frames at six starts and
   1280 at four. The timestamps scattered over 959 frames and cannot correct that. So on
   Linux it has to be measured at each start; a real interface has to confirm it.
   *Real USB interface (2026-12-23, through its own mix):* the same at 20 starts, so it is
   measured once. All loops of one player share one alignment, so the delay measured on one
   holds for the others.
2. **Do channel numbers mean sockets?** Not by themselves on Linux: the server matches
   channels by name, and mixed a send into the main outputs. `interface::stream_width` asks
   for a stream whose channels are numbered as Pro Audio's are.
   **Are the extra outputs visible?** On Linux the channel count follows the interface's
   sound server profile ("Pro Audio" shows all). On Windows some drivers offer pairs of
   outputs as separate devices, which counts as two outputs here; ASIO would be needed
   and is not planned.
3. **Which input belongs to the output?** macOS gives both one id. PulseAudio and WASAPI
   give two; they have to be matched by name. Without a match External stays off.
4. **Can the tuner's input and the return be open together?** Through a sound server yes.
   Where the driver allows one stream, both must share it.

## Order of work

1. **Probe:** `gscore-cli audio-loop` lists channels, sends a quiet click out of one output,
   looks for it on one input and prints the delay. Ten fresh starts answer risk 1. It
   plays only when asked and names the output first.
2. **Loop without hardware:** `HardwareLoop` with a simulated interface (four outputs, two
   inputs, output 3 back on input 2). Tests of the three modes, stereo, bypass, a second
   user, a late or missing return, and that the main mix never reaches the send.
3. **Playback:** channels in the output stream, the input stream, device loss.
4. **Tabs and saving:** undo, GP7 reopen, older scores, unknown ids.
5. **Latency measurement** in the Send window, manual adjustment.
6. **Live monitoring:** the same block on the monitor's stream. Its delay is heard and
   cannot be made up.
7. **Export:** an offline render cannot include a pedal. First it says so and asks before
   leaving it out; recording in real time is a step of its own.
