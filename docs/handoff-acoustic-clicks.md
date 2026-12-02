# Handoff: high clicks on the steel-string acoustic (palm mutes, chords)

Status 2026-12-02: the acoustic palm-mute and block-chord clicks are fixed and measured on
the owner's `08-riff.gp`. Reported by the owner: the first bars sounded good; from bar 7 the
acoustic crackled and sounded broken, and after the palm fix the chords were still broken.
Bar 6 is a whole-bar rest, so bar 7 is exactly where the first palm-muted low-E notes play.
The fixes to the recorded plucks (a3838a1a, 2f35c15f, 401057c9) were already in the build
that was heard. The next agent's branch state and open work are in
`docs/handoff-acoustic-chords-next.md`.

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
the tone chain. The owner's chord at 8.906 s jumped by 0.182 in one sample (peak 0.334).

Only a written brush stroke now brings stroke air (`PlayedNote::brushed`); a block chord
does not. Strong recorded plucks and the strum brightness stay as they were. The regression
test `repeated_four_note_chords_do_not_click` failed before with a largest jump of 0.094
(against 0.017 without air) and passes now.

Through the app's built-in Steel Fingerpicked tone chain, the owner's chord attacks:

| | before | after |
|---|---|---|
| peak | 0.334-0.351 | 0.328-0.347 |
| largest one-sample jump | 0.061-0.182 | 0.0045-0.0183 |

## The owner's riff, full offline render before / after

`gscore-cli wav --modelled ~/Downloads/08-riff.gp`, mono mix of the stereo samples:

| | before | after |
|---|---|---|
| bars 7-9 and 11-13, peak | 0.938 on every bar | 0.127-0.145 |
| those bars, largest one-sample jump | 0.906-0.966 | 0.012-0.014 |
| whole file, largest one-sample jump | 0.966 | 0.048 |

Every sample before bar 7 is unchanged, and so is every later bar without palm mutes.

## Still open

Whatever still uses the steel's computed strike (dead notes, harmonics, or an explicitly
selected computed variant): its spike must not reach the limiter.

Written brush strokes still use the air clips as recorded. They contain sparse one-sample
spikes (up to 0.61 between neighbours near zero); a simple load-time de-click removed them
but changed the air's low-band balance, so it was undone. No brush stroke in this riff, so
its chords no longer take that path. A proper fix belongs in the air generation or its
analysis, not in a generic smoother.
