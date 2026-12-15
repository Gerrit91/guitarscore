# Handoff: high clicks on the steel-string acoustic (palm mutes, chords)

Status 2026-12-02: the acoustic palm-mute, dead-note and block-chord clicks are fixed and measured on
a test riff (`08-riff.gp`, outside the repo). Reported: the first bars sounded good; from bar 7 the
acoustic crackled and sounded broken, and after the palm fix the chords were still broken.
Bar 6 is a whole-bar rest, so bar 7 is exactly where the first palm-muted low-E notes play.
The fixes to the recorded plucks (a3838a1a, 2f35c15f, 401057c9) were already in the build
that was heard. The next agent's branch state and open work are in
`docs/milestones/m22-handoff-acoustic-chords-next.md`.

## What played a palm mute on the acoustic

Recorded plucks played only plain picked notes: `Recorded::pluck_for`
(`crates/gscore-audio/src/guitars/recorded.rs`) returned `None` for palm mutes, dead notes
and harmonics. Those took the steel model's computed strike (`StringVoice::pluck`,
`crates/gscore-guitar/src/string.rs`): hardness 0.9, softness 0, tone 16 kHz.

The palm's softening of the hit (`PALM_HARDNESS`, `PALM_CLICK`, `PALM_THUD`) applies only
to strings with a magnetic pickup (`pickup != Pickup::None`); it was fitted to the
electric's chugs (2026-11-22) when the acoustic still played computed plucks everywhere.
The acoustic's palm mute therefore kept the full computed strike.

## Measured before the fix (raw strings, no tone chain, 48 kHz, velocity default)

Low E open, then string 5 fret 3 and string 3 fret 5 alike:

| | peak | largest one-sample jump / peak | 6-12 kHz | 12-20 kHz |
|---|---|---|---|---|
| steel, plain note (recorded pluck) | 0.088 | 0.34 | 2.0 dB | -0.7 dB |
| steel, palm mute (computed strike) | 0.938 | 0.87 | 20.0 dB | 21.3 dB |
| nylon, palm mute | 0.227 | 0.26 | 1.6 dB | -13.3 dB |
| electric, palm mute | 0.138 | 0.09 | -14.8 dB | -31.1 dB |

0.938 is the engine's limiter (`limiter::CEILING`, 0.944): the computed steel strike
drives the output into it. The steel's computed strike without palm mute does the same
(peak 0.938, a single-sample spike 2.5 ms after the note), and so does an E chord with
the computed strike. An E chord with the recorded plucks has no spike (peak 0.21, largest
jump 0.08), so clicks in other chords still need the passage they were heard in.

Tried and undone (not kept): giving the acoustic the palm's softer hardness and click.
The peak halved (0.44-0.54) but the largest jump then sat one period after the note
(+12.1 ms on the low E): a sharp pulse went round the string and clicked every period.

## Fix

An acoustic palm mute now takes its instrument's recorded pluck and applies the existing
palm damping to the string (`StringVoice::pluck_recorded_onset_palm`). The pluck keeps its
recorded build-up and attack, including when it has to wait for a ringing string to fade.
Dead notes and harmonics still use the computed strike. Palm mutes heard by a magnetic
pickup keep their fitted computed strike, so the electric and bass sounds are unchanged.

The regression test `an_acoustic_palm_mute_uses_a_recorded_pluck_without_a_spike` failed
before the fix with no recorded build-up, peak 0.938 and largest one-sample jump 0.813;
it passes now.

## The chord clicks

A chord struck at once without a brush stroke was treated as a strum for the acoustic's
stroke air. Every four-note chord therefore carried a recorded microphone sweep, and the
air clips' sparse one-sample synthesis spikes became clicks through the measured body and
the tone chain. The maintainer's chord at 8.906 s jumped by 0.182 in one sample (peak 0.334).

Only a written brush stroke now brings stroke air (`PlayedNote::brushed`); a block chord
does not. Strong recorded plucks and the strum brightness stay as they were. The regression
test `repeated_four_note_chords_do_not_click` failed before with a largest jump of 0.094
(against 0.017 without air) and passes now.

Through the app's built-in Steel Fingerpicked tone chain, the maintainer's chord attacks:

| | before | after |
|---|---|---|
| peak | 0.334-0.351 | 0.328-0.347 |
| largest one-sample jump | 0.061-0.182 | 0.0045-0.0183 |

## The maintainer's riff, full offline render before / after

`gscore-cli wav --modelled 08-riff.gp`, mono mix of the stereo samples:

| | before | after |
|---|---|---|
| bars 7-9 and 11-13, peak | 0.938 on every bar | 0.127-0.145 |
| those bars, largest one-sample jump | 0.906-0.966 | 0.012-0.014 |
| whole file, largest one-sample jump | 0.966 | 0.048 |

Every sample before bar 7 is unchanged, and so is every later bar without palm mutes.

## Dead notes (muted strums)

Through the engine, a single steel dead note on the computed strike peaked at 0.243 with a
one-sample jump of 0.249 (a recorded plain note: 0.088 and 0.030). A muted strum (six dead
strings at once, "x" chords) stacked them into the limiter: peak 0.938, jump 0.424.

Dead notes on strings heard at the bridge now take the recorded pluck with the dead note's
damping (`StringVoice::pluck_recorded_onset_dead`), as palm mutes do. A single steel dead
note: peak 0.029, jump 0.010; the muted strum: peak 0.080, jump 0.018 (regression test
`an_acoustic_muted_strum_uses_recorded_plucks_without_a_spike`, failed before). The nylon's
dead notes take its recorded plucks too (they did not click before: peak 0.122 -> 0.130,
jump 0.027 -> 0.026). Dead notes heard by a magnetic pickup keep the computed strike.

## Still open

The steel's computed strike, where it is still used: harmonics, and a track set to the
computed strike (plain notes and palm mutes there still reach the limiter, peak 0.938).
Through the engine a steel harmonic peaks at 0.13-0.16 with a jump of 0.15-0.17 (a plain
recorded note: 0.030); the nylon's 0.015.

What the spike is, measured on a raw steel string (harmonics of 82 and 196 Hz):

- It is the bridge read-out: with `bridge` at 0 (the swing alone) the largest jump falls
  from 0.243 to 0.031. The force is the swing's first difference, a rise of 6 dB an octave
  up to the top, and the steel's tone (16 kHz) leaves it; at tone 5 kHz the jump is 0.054.
- It recurs a period after the strike (6.10 ms on a 164.8 Hz harmonic, 1.31 and 2.58 ms
  on 784 Hz), so a sharp edge is going round the loop.
- Not the strike's rounding: hardness 0.2 instead of 0.9 leaves it (0.245), and so did
  a second rounding pole, starting the rounding at the period's end value, and both
  together (tried, undone). Pick noise, the stiffness and the brilliance knob changed
  nothing either; softness 0.5 made it worse (0.579).

The recorded plucks do not have it: their loop part is band-limited (below twice the set's
loop top) before it goes in. Next to try: band-limit the computed strike's shape the same
way on strings heard at the bridge, or a gentle low-pass on the force alone.

Written brush strokes still use the air clips as recorded. They contain sparse one-sample
spikes (up to 0.61 between neighbours near zero); a simple load-time de-click removed them
but changed the air's low-band balance, so it was undone. No brush stroke in this riff, so
its chords no longer take that path. A proper fix belongs in the air generation or its
analysis, not in a generic smoother.

## Bar 3's second note and measure 15's slide (maintainer, 2026-12-02)

- Bar 3, high E fret 3 (let ring): harsh as it starts on every model. Cause: the quiet
  fret-5 take raised 12 dB lifted its pick sound with it. Fixed (`PluckBank::quiet_direct`).
  Still about 11 dB too much at 3-4 kHz 45 ms in, from the take's string part; compare
  with `acoustic1/08 - DI Track.wav` (it lines up with song time) referenced to 500 Hz.
- Measure 15, slide in from below on a three-string chord: swept 4-9 semitones from the
  previous notes. Fixed: a whole step. The ramp is still an eighth note
  (`SLIDE_IN_RAMP_TICKS`); shorten it if the maintainer still hears the slide as too slow.
- Whole fretboard (maintainer: "the guitar must sound well throughout the fretboard"): the
  borrowed takes' brightness is now evened between the recorded frets (`PluckBank::tone`).
  Sweep tool kept outside the repo; re-run it as a scratch test: every string, frets
  0-15, velocity 79 and 100, bands 3-8 kHz vs 0.2-1.5 kHz in 0-80 ms and 40-100 ms.
- Fret 3 still harsh in the app (maintainer): the steel's high E fret-5 soft take is rough
  (a tone at 11.4 times the note); rough takes are now skipped. Check maintainer complaints
  with `cargo xtask tones mix FILE --machine --track N --out DIR` (the maintainer's own tones
  and chain), not the raw strings. Measure rings from a spectrum, not band filters
  (they leak the mids, 60 dB above the top).

