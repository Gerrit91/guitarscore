# Handover: acoustic palm mutes and chords

Status 2026-12-02. Full history and measurements: `docs/handoff-acoustic-clicks.md`.

## Where the work is

- Main checkout: `/home/gerrit/git/github.com/Gerrit91/guitarscore`
- Branch: `fix-acoustic-palm-mute-clicks`, based on `main` at `b6f8b77a`
- First fix: `0ef859c2 Acoustic palm mutes without the full-scale clicks`
- The block-chord fix and this handover are the commits after it, then the dead-note fix
  (acoustic muted strums).
- The branch is ready to merge; it has not been pushed or merged.
- The old worktree at
  `/home/gerrit/.local/share/opencode/worktree/fcf145/acoustic-palm-mutes` is only a
  backup and still has the first fix uncommitted.

## Fixed

1. **Palm mutes.** An acoustic palm mute now uses the recorded pluck with the existing
   palm damping (`StringVoice::pluck_recorded_onset_palm`) instead of the computed steel
   strike that hit the limiter. Magnetic-pickup palm mutes keep their fitted computed
   strike.
2. **Block chords.** A four-note chord with no brush written was treated as a strum and
   received recorded sweep air. Its air clips' sparse one-sample synthesis spikes clicked
   through the measured acoustic body and the tone chain. Air now keys on
   `PlayedNote::brushed` alone; block chords keep their strong recorded plucks and strum
   brightness but get no sweep air.

On `~/Downloads/08-riff.gp`, through the built-in Steel Fingerpicked tone chain:

| | before | after |
|---|---|---|
| palm-muted bars, peak | 0.938 (limiter) | 0.127-0.145 |
| block-chord attacks, largest one-sample jump | 0.061-0.182 | 0.0045-0.0183 |
| whole file, largest one-sample jump | 0.200 | 0.024 |

The palm figures are from the raw-string render; the chord figures are from the tone chain.

## Still open

**Written brush strokes still use the air clips as recorded.** The clips contain sparse
one-sample synthesis spikes (up to 0.61 between neighbours near zero). A simple load-time
de-click in `StrokeAir::from_file` reduced the chord jump from 0.094 to 0.056 but changed
the air's low-band balance (`a_strum_through_the_miked_body_brings_its_air` failed its
"no air low down" check). That change was undone. The owner's riff has no brush strokes,
so its chords are fixed, but a real written strum can still click.

Suggested next step: remove the spikes in the air generation (`gscore-guitar`'s `plucks`
example / `data/air/steel-air.gsar`) or use a targeted impulse repair that preserves the
1.5 kHz-and-up band; do not disable air for explicit brush strokes. Add a regression test
for a written brush chord as well as the implicit block chord.

Dead notes are fixed (recorded pluck with the dead note's damping; muted strum peak
0.938 -> 0.080). Harmonics and a track set to the computed strike still click on the steel;
what was measured and ruled out is in `docs/handoff-acoustic-clicks.md` ("Still open").

## Reproduction

Use the tone-chain renderer; `gscore-cli wav --modelled` has no tone chain and misses the
chord click.

```sh
cargo run -q -p xtask -- tones mix ~/Downloads/08-riff.gp --track 1 \
  --out /tmp/opencode/acoustic-palm-mutes/tones
```

The chords are at 8.4375, 8.75, 8.90625 and 9.0625 s. The click was at 8.9106 s, 4.4 ms
after the third chord, with a one-sample jump of 0.182.

## Tests and checks

- `cargo test -p gscore-audio --test test_guitars repeated_four_note_chords_do_not_click`
- `cargo test -p gscore-audio --test test_guitars a_strum_through_the_miked_body_brings_its_air`
- `cargo test -p gscore-audio --test test_recorded_plucks` (palm mute and muted strum)
- `cargo test -p gscore-guitar --test test_recorded_pluck`
- `cargo xtask ci` must pass before any commit.
- `cargo xtask bench`: the whole engine passes (352.4 ms of 500); the separate modelled
  strings benchmark is over its 250 ms budget on this machine both with and without these
  changes (about 260.5 ms on the unmodified branch), so that miss is pre-existing.

Read first: `crates/gscore-audio/src/guitars.rs` (air condition),
`crates/gscore-guitar/src/string.rs` (recorded pluck and palm damping),
`crates/gscore-audio/src/guitars/recorded.rs` (recorded-pluck choice), and
`crates/gscore-audio/tests/test_guitars.rs` (both chord tests).
