# Milestones

One file per milestone; the list with each one's status is below.

- `mNN-<topic>.md` is the milestone itself: status (a rough percentage until the
  maintainer calls it done), what is missing as check boxes, then the goal, steps,
  decisions and "done when". Files of milestones written before 2026-12-15 keep their
  original text from `AGENTS.md` under "Original text".
- `mNN-plan-*.md`, `mNN-handoff-*.md`, `mNN-design-*.md` and `mNN-evaluation-*.md` belong
  to that milestone: plans, handovers between sessions, design notes and evaluations.
- `round-<date>.md`: a round of work that spans milestones (fixes, several small items),
  with its checklist; done rounds stay as the record, their leftovers move to milestones.
- `backlog.md`: ideas without a milestone.
- Reference docs that describe a feature as it is, for users and agents
  (`docs/play-along.md`, `docs/automation.md`, `docs/usage.md`, `docs/web.md`), stay in
  `docs/`.

When a milestone changes status, update its file and its row below.
A new milestone gets a file here and a row below; the text goes in the file, not in
`AGENTS.md`.

## Status

Headless editing and saving came before the UI (maintainer decision, 2026-11-01): features
are built and tested through the command layer and the CLI first, and the UI drives the
same commands. Every milestone's status was reviewed with the maintainer on
2026-12-15/16; percentages are rough until the maintainer calls a milestone done. This
table was `AGENTS.md` section 9 until 2026-12-18.

| Milestone | Status | File |
|---|---|---|
| M0 Foundation | done 2026-11-01 | `m00-foundation.md` |
| M1 Song model | done 2026-11-01 | `m01-model.md` |
| M2 Import | done 2026-11-01 | `m02-import.md` |
| M3 Safe save | done 2026-11-01 | `m03-save.md` |
| M4 Commands with undo | done 2026-11-01 | `m04-commands.md` |
| M5 Headless layout | done 2026-11-01 | `m05-layout.md` |
| M6 The app | done 2026-11-01 | `m06-app.md` |
| M7 MIDI output | done 2026-11-01 | `m07-midi.md` |
| M8 Keyboard editing | done 2026-11-01 | `m08-keyboard-editing.md` |
| M9 Internal synthesizer | done 2026-11-02 | `m09-synth.md` |
| M10 Performance budgets | done 2026-11-02 | `m10-performance.md` |
| M11 Recovery | done 2026-11-02 | `m11-recovery.md` |
| M12 App shell and settings | done 2026-11-02 | `m12-app-shell.md` |
| M13 Track and song grid, mixer | done 2026-11-02 | `m13-grid-mixer.md` |
| M14 Edit palette | done 2026-11-02 | `m14-edit-palette.md` |
| M15 Track panel | done 2026-11-02 | `m15-track-panel.md` |
| M16 App design | done 2026-11-03 | `m16-app-design.md` |
| M17 Layout polish | done 2026-11-05 | `m17-layout-polish.md` |
| M18 Playback | ~99 % (built; the maintainer's check left) | `m18-playback.md` |
| M19 SoundFonts | done 2026-12-15 | `m19-soundfonts.md` |
| M20 Release | ~95 % (v0.1.0 2026-11-06) | `m20-release.md` |
| M21 Pages, multi-track scores, print | ~98 % (Windows printing waits for `winprint`; device checks left) | `m21-pages.md` |
| M22 Modelled guitar sound | done 2026-12-15 | `m22-modelled-sound.md` |
| M22.2 Guitar synthesis and instrument character | exploratory, ~5 % (2026-12-18) | [Plan](m22.2-guitar-synthesis.md), [research](m22.2-research-guitar-synthesis.md), [first experiment](m22.2-evaluation-first-listen.md) |
| M23 Step entry and MIDI input | ~90 % | `m23-step-entry.md` |
| M24 Plugin hosting | done 2026-12-16 | `m24-plugins.md` |
| M25 Practice on phones and tablets | ~90 % | `m25-practice-mobile.md` |
| M26 craft-libs, automation channel | closed 2026-12-03 (~98 %); MIDI import window built 2026-12-26 | `m26-craft-libs-automation.md` |
| M27 Play along with a recording or video | done 2026-12-16 | `m27-play-along.md` |
| M28 Real audio input | ~90 % (hardware checks left) | `m28-audio-input.md` |
| M29 Diff and merge tabs in version control | ~95 % (steps 1–3 built, in `main` since 2026-12-17; the maintainer's look and a Guitar Pro 7 check left) | `m29-tab-diff.md` |
| M30 Automation: sounds, volume, pan and tempo | sounds ~90 %; volume, pan and tempo lanes built 2026-12-26, Guitar Pro 7 and listening checks open | `m30-sound-automation.md` |
| M31 Refactoring and testing | ~98 % (2026-12-25; the maintainer's look left) | `m31-refactoring-and-testing.md` |
| M32 External sends and returns | ~65 % (plays in playback, delay measured; monitor, export and a real pedal open) | `m32-external-sends-and-returns.md` |
| M33 What Guitar Pro 7 has and we do not | started 2026-12-26: the list, from the official guide | `m33-guitar-pro-7-parity.md` |
| M34 The layout arranger: bars per line per section | rules, lines, views and window built 2026-12-29, lines by hand and from Guitar Pro too, awaiting a look; next writing Guitar Pro's own fields | `m34-layout-arranger.md` |
| M35 What Guitar Pro 8 adds | the list; small topics handed over 2026-12-29, not needed for v1 | `m35-guitar-pro-8-parity.md` |

Ideas without a milestone: `docs/milestones/backlog.md`.
