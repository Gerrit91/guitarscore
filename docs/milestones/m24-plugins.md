# M24: Plugin hosting

**Status:** done 2026-12-16, 100 %. The maintainer plays songs through plugin effects and
a plugin instrument, opens their editors, and saves and reopens them with the same sound: the
"done when" is met. Steps 1-6 (CLAP and VST3, the host process with its watchdog, editors,
instruments) are built and merged.

## What was open (settled 2026-12-16, maintainer)

- [x] The "done when": all of it works.
- [x] Plugin editors on macOS: no Mac available; in the backlog's Mac checks. On Windows
      the maintainer's check of 2026-12-10 found plugins working.
- [x] Known limits, documented in `docs/gaps.md`, not open work: an instrument without
      per-note tuning bends through the pitch wheel (every note sounding on the track bends,
      and it assumes ±2 semitones); notes start on 64-frame blocks; drum-part plugin latency
      is made up for up to four kits.

## Original text

As it stood in `AGENTS.md` section 9 until 2026-12-15:

- **M24: Plugin hosting** (maintainer, 2026-11-26: now; M22 waits for the maintainer's ear, M23
  for the maintainer to try it). Design note: `docs/milestones/m24-design-plugin-hosting.md`. Plugins as the sound
  source of a track (an instrument fed the track's notes, beside SoundFont, modelled
  strings and MIDI out) and as blocks of a sound chain (track, drum part, bus, master).
  Desktop only.
  - Formats: CLAP first, then VST3 (its SDK is MIT since VST 3.8; built 2026-11-29). VST3 through the `vst3`
    crate's bindings and our own host code in `gscore-plugin`, its unsafe confined to that
    module (maintainer, 2026-11-27). Not VST2 (its SDK cannot be licensed).
  - `unsafe` approved by the maintainer (2026-11-26) for this, in the isolated crate
    `gscore-plugin` only, with a comment at each place saying it is the exception and
    why. Dependencies approved: clack (`clack-host`, `clack-extensions`; `clack-plugin`
    for the test plugin), MIT/Apache-2.0, on crates.io.
  - Never crash: a plugin that faults must not take the app down, so plugins run in a
    separate host process (shared-memory audio, a watchdog, a plugin that died is
    bypassed with a message and can be restarted). Scanning runs in the background, in
    that process too, and plugins that crash while scanned go on a blocklist.
  - Plugin editors (maintainer, 2026-11-26, replacing "no editor windows"; users expect them):
    a floating window owned by the host process, X11 through XWayland on Linux (the app
    stays native Wayland), a native window on Windows and macOS. The plugin's parameters
    are also drawn in egui in the Sound chain window, styled like the built-in blocks,
    with search and favourites, always available (the fallback without an editor or an X
    server).
  - Engine: `gscore-guitar` stays pure and wasm-clean (the plugin block comes in from
    `gscore-audio` on native builds); the plugin's latency is compensated so buses and
    sends stay in time; tempo and transport go to the plugin; WAV export and
    `gscore-cli wav` render offline; changes of sample rate and block size handled.
  - Saving: the plugin's state is an opaque blob kept with the tone or the song state,
    not in the GP file. A song opened where the plugin is missing falls back
    (SoundFont, or the block bypassed) with a message the user can act on, as a missing
    SoundFont does.
  - Steps: 1 a CLAP effect, headless (*done 2026-11-26*: `gscore-plugin`,
    `gscore-cli plugins --check`); 2 the plugin block in a sound chain (in process,
    experimental; *2a-2c done 2026-11-26*: track chains, parameter view, saved with the
    tone; master, drum parts and buses *2026-11-29*); 3 the host process, watchdog and scanning (*built 2026-11-27*: a process per plugin,
    pipes, watchdog, Restart; blocklist *2026-11-29*); 4 editors (*built 2026-11-27*: floating window of the plugin's own, settings kept); 5 a CLAP
    instrument (*built 2026-11-29*, CLAP and VST3: a track's source, notes and bends
    from the performance, latency made up, offline export, kept with the song); 6 VST3 (*built 2026-11-29*: scanning, effects, parameters and value texts,
    component and controller state, latency, offline, the X11 editor, instruments, a live
    restart on a latency change; Windows (Win32) and macOS (Cocoa) editors *2026-11-30*,
    not yet tried on those machines). Also built 2026-11-29: the
    song's transport for every plugin, bends without note expressions (MIDI dialect, the
    pitch wheel), latency made up on buses and drum parts, CLAP editors kept above on
    Wayland.
  - **Done when:** the maintainer plays a song through CLAP effects and an instrument of their
    choice, opens their editors, saves and reopens it with the same sound, and a crashing
    plugin only bypasses itself.

## Related

- `docs/milestones/m24-design-plugin-hosting.md` (design note: formats, host process, editors, saving)
- `docs/milestones/m24-handoff-plugins-next.md`
