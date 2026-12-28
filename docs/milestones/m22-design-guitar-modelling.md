# Realistic guitar sound: physical modelling

Design note for M22 (maintainer, 2026-11-03). Status: the current milestone (2026-11-06); step 0
(the performance) is done, step 1 (the string engine) has a first version to listen to. Maintainer's decisions (2026-11-06): the playback sequence comes first (step 0), then
the engine; distorted and clean electric, bass and acoustic are all aimed at full quality,
none left rough.

## Why

Guitar Pro's RSE is a big part of why people compose in Guitar Pro: playback sounds close
enough to a real guitar to judge a song by ear. Our General MIDI SoundFont playback
(`gscore-audio`: `SynthEngine` on `rustysynth`) is far from that. Without comparable
sound, few people will use GuitarScore for composing. The maintainer's reference for "good
enough" is AAS Strum (Applied Acoustics Systems). It is fully physically modelled, not
sampled, and even its acoustic guitar is more than sufficient.

## Options considered

| Option | Quality | Cost | Notes |
|---|---|---|---|
| Better SoundFonts (GeneralUser GS, MuseScore General) | GM level | small | M19; still no techniques |
| Per-string MIDI channels, preset switching | GM level, more expressive | small | M18; the first step in any case |
| SFZ libraries via sfizz | good to very good | medium | C++ (BSD-2) FFI, no wasm, large downloads, few free guitar libraries |
| Plugin hosting (CLAP, VST3) | best | large | needs plugins the user owns; no wasm; section 8 stage 3 |
| **Physical modelling** | very good (Strum shows the ceiling) | medium to large | pure Rust, wasm, no assets, techniques come naturally |

Chosen: **physical modelling** as a second engine next to the SoundFont synth. The
SoundFont synth stays as the fallback and plays drums and all non-guitar instruments.

## What physical modelling is

Physical modelling records nothing. It simulates the vibrating string and computes every
sample while playing. For guitars the method is the **digital waveguide**: the two waves
running along a plucked string become a delay line in a feedback loop.

```
excitation ──► [ delay line ] ──► [ loss filter ] ──► [ dispersion ] ──┬──► output
  (pluck)          ▲                                                     │
                   └─────────────────────────────────────────────────────┘
```

- **Delay line:** a ring buffer whose length sets the pitch (110 Hz at 48 kHz is about
  436 samples).
- **Excitation:** a short burst written into the line. Its shape is pick, finger or thumb.
- **Loss filter:** a lowpass in the loop, so high harmonics fade first. Damping decides
  between a ringing note and a palm mute.
- **Dispersion:** allpass filters that model string stiffness (slightly sharp high
  harmonics; the metallic sound of wound strings).
- **Fractional delay:** exact tuning and smooth pitch changes (bends, slides, vibrato).

The simplest form is the Karplus-Strong algorithm (1983); everything since adds realism
around this loop.

## Mapping our techniques

The score already has every technique; the model plays each one by changing parameters.

| Technique | In the model |
|---|---|
| Bend, slide, vibrato, whammy | change the delay length while the note sounds |
| Hammer-on, pull-off, tapping | change the length without a new pluck (keeps the energy) |
| Palm mute | a shelving loss filter: the pick's bright attack, its highs gone within about 0.1 s, the pitch and low harmonics ring on (fitted 2026-11-21) |
| Dead note | very strong damping plus a noise burst |
| Natural, artificial harmonic | damp at the node (12th fret: middle of the line) |
| Let ring vs. staccato | damp or not when the next note starts on that string |
| Pick position, pick vs. finger | position and shape of the excitation |
| Re-striking a sounding string | the new pluck adds to the vibrating string |
| Strokes (brush up and down) | strings start a few milliseconds apart, in stroke direction |

## What makes it sound real (the gap to Strum)

A basic string model sounds like "a string", not yet like a guitar. Known parts, all
described in the literature below:

1. **Body:** for acoustic guitars, commuted synthesis. A recorded body impulse response
   is used as the excitation (all parts are linear, so their order can be swapped).
   Does most of the work.
2. **Attack:** the pick's noise and how it leaves the string; the first 50 ms decide.
3. **String coupling:** all strings share the bridge, so unplayed strings resonate along.
4. **Two directions of vibration:** horizontal and vertical with slightly different
   decay, which gives the beating and the two-stage decay of a real note.
5. **Noises:** fret noise, string squeaks, release noise.
6. **Feel:** strum timing, up and down strokes, dynamics, humanizing.
7. **Electric:** pickup position (where the line is read), then amp and cabinet.
   Distortion hides small flaws; distorted electric is the easiest target.

## Architecture

- **Sequence first (done 2026-11-06).** `gscore-play` builds a `Performance`: per track
  the sound, the kind and the sounding pitch of each open string; per note the track,
  string, fret, key, velocity, start, end and beat onset, the attack (picked, legato,
  left-hand tap, tapped, slapped, popped, a pick slide's scrape), the stroke direction,
  palm mute, dead note, harmonic, let ring, a damped end, grace, a fade, and a
  `PitchShape` for bends, slides, vibrato and whammy (`cents_at(offset)` reads it at any
  tick). Hammer-ons, pull-offs, legato and a trill's alternations are notes with a legato
  attack on the same string: the engine changes the string's length without a new pluck.
  Tremolo picking, rasgueados and strokes are already spread into the strikes a player
  makes. The `midi` module derives the `Sequence` from it with the channel borrowing of
  decision 10 (the maintainer kept it; no channel per string), and the golden events in
  `crates/gscore-play/tests/golden/` prove the MIDI did not change. Every `Sequence`
  carries its `Performance` (also excerpts, count-in, lead-in, and the browser's wire
  form), so a `Player` gets both. Velocities still hold the MIDI path's technique
  shading (legato softer, slaps louder); an engine that models the attack itself may want
  the written velocity back, which would be a new field.
- **Engine.** A new engine behind the `Player` trait (section 8), in `gscore-audio` or a
  new crate (`gscore-model-synth` or similar, decided with the layers check). One voice
  per string per track; a track's voices share a body or amp stage.
- **Real-time rules.** `render` never allocates or blocks (like `SynthEngine::render`):
  delay lines are allocated when a track is set up, sized for the lowest pitch plus the
  deepest bend down. No panics; the `indexing_slicing` and `arithmetic_side_effects` lints
  apply. A broken parameter mutes the voice instead of failing playback.
- **Portability.** Pure Rust, no C/C++, builds for wasm32 (section 5).
- **Assets.** Body and cabinet impulse responses are small (a few KB to a few hundred
  KB). Each needs a license file and a `THIRD_PARTY.md` row; preferably recorded by the
  maintainer or CC0.
- **Track settings.** A track chooses its engine (SoundFont or modelled) and model
  (steel acoustic, nylon, electric with pickup, bass); stored in the document as commands
  with undo, written to GP files where Guitar Pro has a field for it, otherwise kept in
  our own settings without breaking the file.
- **CPU.** A string voice is cheap (one delay line and a few filters); convolution for
  bodies and cabinets is the main cost. Budget: a 16-track song plays in real time on the
  maintainer's machine with headroom; checked by `cargo xtask bench`.

## The string engine (step 1, first version 2026-11-06)

- **Crate `gscore-guitar`** (layer 2, no dependencies, wasm-clean). `StringVoice` is a
  single delay loop: a ring buffer read at a fractional delay (third-order Lagrange), a
  one-pole loss filter and up to four stiffness allpasses. The delay is one period minus
  the filters' phase delay at the fundamental, recomputed every block, so every model is
  in tune (tests: within 2 cents from B0 to E6 at 44.1, 48 and 96 kHz). The output is taken
  where the wave leaves the line, so a dead note's single trip is heard.
- **Pluck:** a pulse split at the pick position (zero mean, so its harmonics have the
  pick position's comb), its edges rounded by hardness and velocity, with deterministic
  pick noise. A pick on a sounding string leaves 35 % of the vibration and adds the new
  strike. A legato attack on a sounding string glides the delay to the new pitch in 2 ms
  with a light finger tap; on a silent string it is a soft pluck.
- **Damping** moves two 60 dB decay times, the fundamental's and the harmonics' at
  2 kHz (settling in 4 ms): ringing (the model's sustain, falling with pitch, and its
  brilliance), palm muted (below), released 0.3/0.06 s, damped 0.04/0.01 s, dead
  0.015/0.005 s. The loss filter is designed from both (a bisection, redone only when
  they or the pitch change), so the highs fade at the same rate on every string. Before
  (first version) a fixed filter let a low string's highs ring about four times longer
  than a high string's: the maintainer heard the low notes as "a synthesizer with slight
  distortion" (2026-11-06). The loop's gain must stay below 1 (its zero-frequency mode has
  to decay), and a loss filter that takes a lot off the fundamental needs the loop to make
  it up; when the asked-for brilliance would need more than that room (a long sustain and
  very dark highs on a high note, where the fundamental is only an octave below 2 kHz),
  the highs are relaxed just enough instead and the fundamental keeps its sustain
  (2026-11-15: the 80s Lead preset's high solo bends died within about a second).
- **Palm mute** (2026-11-09, after the maintainer found it thin and only percussive): a
  palm-muted loop runs a shelf instead of the one-pole: pole and zero, flat up to its
  corner, twice in series (the second section exists only while the palm mutes; with no
  zero the filter is exactly the old lowpass, so open strings are unchanged). A one-pole
  cannot take the highs that much faster than the fundamental over so few octaves without
  killing the fundamental too (its loop gain would need to exceed 1). When even the plain
  lowpass at the corner cannot reach the asked-for ratio, it stays at the corner: the
  highs go as fast as they can, the low end is kept. The **Palm mute** knob (string sound,
  Strike row, 0 light to 1 heavy, 2026-11-10: the maintainer wanted to dial it) moves three
  values on a log scale, the middle being the first tuning:

  | | light (0) | middle (0.5) | heavy (1) |
  |---|---|---|---|
  | fundamental's decay on a low E | 2.7 s | 0.9 s | 0.3 s |
  | highs' decay (2 kHz) | 0.075 s | 0.03 s | 0.012 s |
  | harmonics kept (the corner) | 8.3rd | 5th | 3rd |

  The fundamental's time falls with the square root of the pitch (0.1 to 3 s, never
  longer than the open string). The strike keeps the pick's full hardness and is 1.4
  times stronger (a chug is played hard and the hand drains the string from the start),
  so the fundamental starts about as loud as an open note's. The note keeps its written
  length; at its end the finger's release and the palm together damp it (whichever is
  stronger), and the next note on the string takes over as usual. Only the SoundFont
  path (`gscore-play` `midi`, no palm-muted samples) still plays it as an eighth at most,
  85 % velocity, stopped dead; the knob does nothing there.
- **The strike** blends a sharp pulse (bright) with the string's triangular shape
  (round) by the model's softness, rounded above 400 Hz to 12 kHz by hardness and
  velocity. A resonant lowpass on each string's output stands in for the pickup or body
  (tone, resonance) until step 2 and 3 bring the real ones.
- **The pick's attack** (`pick.rs`, 2026-11-10). The strike's rounding is already the
  slip-off pulse in the loop: a pulse whose width follows hardness, 0.013 ms for a hard
  pick up to 0.4 ms for a soft one, since rounding above a frequency is smoothing over
  that time. On top of it come:
  - **The click:** one bipolar force pulse (no offset) as wide as the pick takes to slip
    off, 0.6 ms soft to 0.1 ms hard.
  - **The scrape:** noise above 1.2 kHz dying with a 6 ms (soft) to 2 ms (hard) time
    constant.

  The click and the scrape go into what the pickup or bridge hears, not into the loop,
  so the note is unchanged after about 50 ms. Their level is the strike's amplitude
  times the **Pick noise** knob (0 to 1, default 0.5), times the attack's share: pick,
  slap and pop full, a tap 0.3, legato and a scrape none.

  A hard pluck also starts sharp (**Attack pitch**, cents at full strength, default 4,
  0 to 20). The string's tension rises with its swing, so the rise grows with the square
  of the strike's amplitude and settles with a 15 ms time constant (within about 50 ms).
  It goes on top of the bend, retuning both loops and the pickup. Dead notes and
  harmonics have none.

  Every preset has the same defaults, so sounds saved before these knobs get them too.
- **The acoustic body** (`body.rs`, 2026-11-11, rebuilt 2026-11-12), computed, no
  recording.
  - Since 2026-11-12 a body is a Cab block's built-in response (Acoustic, Classical), not
    part of the string sound: `body_response` renders it once at its own size into an
    impulse response, played by the block's convolver. Every part is linear, so this is
    commuted synthesis in the other order. The Body tab and its Size knob are gone; the
    block's Mix is how much of it is heard.
  - A low cut, then a **radiation curve** (broad bells and a high shelf: what the body
    does to every note), and sixteen **modes** side by side, narrow band-passes rung from
    the curve, each standing a few dB out of it and ringing on briefly.
  - The first version (eight narrow bells in series) changed a strummed chord by under
    2 dB in any octave: the maintainer heard no difference between the bodies.
  - **Dreadnought** (steel), fitted to the maintainer's reference, an impulse response of a
    dreadnought. Only its third-octave figures and its narrow peaks were
    taken from it, no samples. It has:
    - the air near 95 Hz (+13 dB) and the top and back near 240 Hz up;
    - a deep scoop at 400 Hz, the mids well down, a notch near 2 kHz;
    - a strong presence from 3 to 9 kHz and little above 10 kHz;
    - its narrow resonances (480 Hz to 8.9 kHz) ringing for a few milliseconds.

    Within 1.8 dB of the reference per third octave on average (test: under 2.5).
  - **Classical** (nylon): a softer curve (air near 100 Hz, the top near 200 Hz, a dip at
    600 Hz, a high shelf at 4 kHz down 4 dB) and denser low modes (96 Hz to 2.5 kHz) that
    ring longer: warmer and rounder, darker than the dreadnought (test).
  - The trims keep a strummed chord within 2 dB of the bare strings (test).
  - A string sound saved with a body keeps those fields in the file, unread. A tone
    that should sound through a body needs a Cab block on Acoustic or Classical.
- **Knobs:** every `StringModel` value has a range (`gscore_guitar::ranges`); the Sound
  chain window (track panel › Sound › the stomp box) turns them per kind of string, next
  to the board, heard at once (`Command::StringModel`), kept in the settings, used by WAV
  export.
- **Presets** (`GuitarModel`): nylon, steel (the maintainer's dialed-in sound), electric,
  bass; chosen by default from the track's General MIDI program (24 nylon, 25 steel, 26-31
  electric, 32-39 bass) through `PerformanceTrack::engine`, or per track in the Sound
  chain window.
- **Two directions of vibration and the bridge** (2026-11-06): each string is two loops,
  the second detuned by a few cents and decaying faster (beating, two-stage decay); the
  output blends the string's swing with the force on the bridge (its change), which
  carries much less of the fundamental, as a bridge or a magnetic pickup does; then a low
  cut. Without them the low notes sounded like a synthesizer bass (maintainer).
- **In the synth engine** (`gscore-audio::guitars`): 16 tracks x 8 string voices are made
  with the engine. Notes start at the block they are due (as MIDI events do), pitch
  shapes and fades are applied per block, tracks are mixed with their volume and pan. The
  SoundFont gets no note-ons or bends of a modelled track. 96 ringing strings took about
  57 ms per second of audio with one loop per string (budget 250 ms, `cargo xtask
  bench`); with two loops, the bridge force and the pickup about 280 ms on a busy machine
  (load 3; 244 ms there without the pickup), so this worst case is over its budget.
- **Pickup** (`gscore-guitar::pickup`, 2026-11-06): a magnetic pickup hears the string at
  its spot: the string's output minus itself delayed by twice the time from the pickup to
  the bridge (`2 · position · period`), a comb whose notches fall on the overtones with a
  node under the pickup. Bridge (0.09 of the string) keeps the mid overtones and thins the
  fundamental, the neck (0.26) loses the octave and is round (tests). A humbucker reads two
  spots 0.028 apart (18 mm of 648 mm), averaged: the comb evens out where the two coils
  are half a wave apart. The delays follow the pitch per block (bends), linear
  interpolation. Each comb is scaled to about the level of the string heard at the
  bridge. The coil's resonance is the voice's resonant tone filter after it: choosing a
  single coil sets it to 4.5 kHz, Q 2.2, a humbucker 3 kHz, Q 1.8. Electric preset: a
  humbucker at the bridge, tone 3 kHz, resonance 1.8. Sounds saved before pickups existed
  take their kind's pickup (`StringSound::for_kind`), so an older steel sound gets none.
- **Not yet:** coupling (step 3), noises and feel (step 4). Everything is one generic string model now; a
  distorted part sounds distorted once its chain has an Amp block (below). Harmonics play the
  harmonic's pitch with a purer pluck rather than damping at a node.

## Fitted to the reference recordings (2026-11-21)

The maintainer's first electric recordings (`docs/reference-recordings.md`; an electric guitar with a
high-output bridge humbucker, DI through an RNDI) were compared with the string model note
by note: the 54 single notes of `01` and the light and heavy palm mutes of `03`, rendered
from the same tabs with `cargo run --release -p gscore-guitar --example render_notes`.
Measured the same way on both: each partial's frequency (the inharmonicity `B`), its level
from 20 ms to 5 s (spectrum and decay per band, open and fretted apart), and for palm
mutes each partial's time to fall 20 dB. The knobs were then fitted (Nelder-Mead over 13 of
them) and the structure changed where no knob could reach. The maintainer's verdict before
this: the DI through GuitarScore's own amp and cab sounded right, the strings did not.

- **Inharmonicity per string** (new `inharmonicity`, B of an open string at 110 Hz, 1e-4
  for the electric): an open string's B follows its pitch as `(110 / f) ^ 1.4` (measured:
  low E 1.5e-4, high E 0.2e-4; the plain G is stiffer than that). A fretted note grew
  stiffer with the square of how much shorter the string is (fret 12: four times, as
  measured) until 2026-12-10; now it keeps its open string's (see "Fretted notes no
  stiffer than their open string" below). The voice learns
  the open string's pitch from the note's fret (`StringVoice::set_open`); the four
  stiffness allpasses' coefficient is fitted per note to the target partials (a golden
  search, at the pluck only). The old `stiffness` knobs still apply when it is 0. The old
  allpasses made high notes inharmonic and low ones not at all: the reverse of a guitar.
- **Fretted notes ring shorter** (new `fretted_sustain`, 0.6): measured below 400 Hz,
  open strings fall 4.3 dB/s, fretted ones 6.6-7.7.
- **Palm mute:** a real mute keeps the pick's bright attack (its highs at 600 Hz-2.5 kHz
  only 7-15 dB under the note's loudest partial in the first 20 ms) and loses them within
  about 0.1 s, while the low E's fundamental rings about half a second (20 dB). Light and
  heavy differ little; heavy is a few dB darker and a little shorter. Before, the mute took
  everything above the 3rd to 8th harmonic at once and the note was 130 dB down after a
  second. Now the shelf keeps 3 harmonics flat (`PALM_KEEPS`), the highs at 2 kHz ring
  0.13 s light to 0.07 s heavy, the fundamental 2.0 to 1.6 s (low E); dark strings (a
  brilliance under 0.5 s, as the bass) are muted by their own loss filter instead, which
  already takes their top harder.
- **The fitted electric preset:** sustain 16 s (exponent 0.32), brilliance 1.35 s, pick at
  0.08, hardness 0.67, roundness 0.24, coil tone 1350 Hz with resonance 1.45, bridge 0.9,
  low cut 70 Hz, second vibration 0.05. Against the DI: the spectrum of open notes within
  about 2 dB per band (was up to 9), the palm mutes' within 1-5 dB; the low partials'
  decay close.
- **Saved tones:** a sound saved before the two knobs gets its kind's values when it is
  read for a kind (as the pickup); without a kind it leaves them out (0 and 1).
- **Still apart (2026-11-21):** the second vibration nearly off (its faster decay did not
  match the recordings); the velocity steps (measured p to mf 6 dB, mf to ff 1 dB); the
  clean amp in the recordings was crunchy, so the clean tone is the least checked.

### The treble corner (2026-11-22)

The maintainer heard the mids still off. Measured per partial (dB per second, 0.2 to 1.5 s,
only while 15 dB above the noise): the DI's loss rises with the pitch up to about 1.5 kHz
and then stays nearly flat (about 20 dB/s at 1.5-2 kHz, 27 at 3-5 kHz), while the one-pole
loss filter kept rising (37 and 68 dB/s): the top died soon after the pick. Now a ringing
string's loss filter is one shelf section (new `treble_corner`, Hz; 0 the old lowpass):
flat below the corner, falling to a floor above it, the floor set by the brilliance. Fitted
again with it: corner 1120 Hz, brilliance 2.7 s (was 1.35), sustain 15.3 s (exponent
0.43), fretted sustain 0.58, coil tone 1400 Hz (resonance 1.43), pick 0.087, hardness
0.68, roundness 0.27, bridge 0.93, low cut 68 Hz. The decay per band is now within about
1 dB/s of the DI's above 300 Hz; the spectrum stays within about 2 dB. Still apart: in the
first 0.4 s the DI's mids and highs fall faster (23-48 dB/s) than later, the model's at one
rate (a two-stage decay; the second vibration's job). The palm mute keeps its own shelf.

### The chugs (2026-11-22)

The maintainer heard the chugs thinner than a hardware modeller's. Measured on the palm-mute passages
(third-octave spectra, each normalised to its total): the maintainer's DI through GuitarScore's
high-gain chain was 6-7 dB short at 60-100 Hz against the modeller on the same DI, while
on chords the same chain matched within 1 dB. The amp's Lead voice cut its input at 160 Hz
(second order) before the stages: a chord's lows come back out of the clipping of all its
notes together, a palm-muted low E (mostly its 82 Hz fundamental) was left little to drive.
At 90 Hz the DI's chugs match (63-127 Hz +0.2 dB, the whole spectrum 1.4 dB rms) and the
chords stay (0.9 dB rms). The lead tone the same way.

The modelled strings' palm mute still falls short of the DI through the same chain
(63-127 Hz -1.7 dB, 1-4.5 kHz +2.3 dB): its highs ring about 1.3-1.5 times as long as the
DI's. Shortening them by the constants does not work: the mute's one-pole shelf cannot take
the highs down faster without taking the fundamental as well (the loop's gain limit then
relaxes the shelf), and a higher corner for the light mute fixed its timing but made the
knob's middle darker than its heavy end. The palm mute needs a steeper loss filter.

### The steep palm shelf and the chugs (2026-11-22)

- **A second-order palm shelf** (`filters::SteepShelf`) replaces the palm's two first-order
  sections: maximally flat on its poles and zeros, so its loss below the corner grows with
  the fourth power of the frequency (a third below its corner it takes 0.6 %, a first-order
  shelf about 5 %). The first-order shelf could not take the highs down as asked without
  taking the fundamental too, and the loop's gain limit then relaxed it; the steep one
  keeps the fundamental and takes the highs as fast as asked. Its gain and phase delay come
  from the analog prototype at prewarped frequencies (exact), so the loop stays in tune.
- **Fitted to the single palm-muted notes** (03, light and heavy): light keeps 3.2
  harmonics flat, heavy 2.2; the highs at 2 kHz ring 0.104 and 0.122 s, the fundamental
  1.7 and 1.4 s (low E). The attack spectra within 0.7 and 1.5 dB of the DI (0.9 and 1.9
  before), the highs' 20 dB fall 1.16 times the DI's (1.45 and 1.33).
- **A fit to the chugs, tried and dropped:** the DI's chugs (low E eighths, 03 bars 27-28)
  are a heavier mute than the single notes: their first 30 ms already dark (2.4-4.8 kHz
  some 20 dB under the fundamental), the fundamental swelling about 5 dB after the pick.
  Fitted with a softer strike, less click and a stronger palm strike, the dry chugs came
  within a few dB of the DI's in attack, body and tail; but through the high-gain chain
  they were further from the modeller (63-127 Hz -4.8 dB against +0.5 with the
  single-note fit, both at the DI's level). The DI's chugs carry energy the model does not
  make (below), and the lighter mute's longer low harmonics stand in for some of it.
- **Levels:** the fitted strings' chords came out 8 dB under the maintainer's DI, so in the
  previews they drove the amps less than the DI (and the modeller's reamp) did. The DI's
  level is its preamp's setting, while the amps are calibrated to the preset's own level
  (`real_strings_crunch_at_half_gain_and_stay_clean_on_the_clean_voice`): the preset keeps
  0.35, and the tones compared with the DI set their string level to 0.88.
- **Through the high-gain chain** at the DI's level the model's chugs now come within
  about 0.5 dB of the modeller at 63-127 Hz (+1.3 dB at 1-4.5 kHz; the whole spectrum
  3.6 dB rms, the DI's own 1.4). **Still apart**, the dry passages show: the DI has 5-14 dB more at 50 Hz (the hand's thump, below the note), at 101-127 Hz
  (not the open A ringing along, as was thought here: see the next section) and at 250-400 Hz (the other strings' overtones); the
  model plays only the picked strings. And the first period of a chug leaves the loop
  before the palm acts on it, so its attack is as bright as the strike (2.5-3.2 kHz 12 dB
  over the DI's). Next: the strings ringing along (the coupling recording, 06) and the
  palm's effect on the strike.

### The palm mute fitted to how the chugs fade (2026-11-22)

- **What the DI's chugs do** (03 bar 27, low E eighths, per band from the hit to 440 ms):
  the fundamental holds (about 5 dB down, as slowly as almost a ringing note), the 2nd
  harmonic fades from +7 to -20 dB (against the fundamental's peak), the 3rd from +8 to
  -36, 300-600 Hz from +12 to -43. The model (steep shelf, single-note fit) let the
  fundamental fall 14 dB and everything from the 3rd harmonic on vanish within 100 ms: the
  note did not come through after the hit (maintainer: "more of the actual note comes through
  after the initial hit" on the modeller).
- **The fit** (a scratch script, outside the repo): the band envelopes every 20 ms, the
  palm at the knob's middle, its ends keeping the single notes' spread. Error 282 before;
  first-order shelf 32, one-pole loss 34, the steep shelf 59 (its harmonics ring as long
  as the fundamental, then nothing). So the palm's shelf is first order again
  (`PALM_SECTIONS`; `SteepShelf` stays for a heavier mute or another string): light keeps
  6.4 harmonics, heavy 4.4, the fundamental rings 3.5 and 2.9 s (low E, the limit raised to
  6 s), the highs at 2 kHz 0.1 and 0.117 s; the strike is 0.71 as bright, its click 0.19
  as loud. The second vibration (the DI shows a fast first 80 ms, then a slow fade) did not
  help (30.6 with it at its limit).
- **Through the high-gain chain**, against the DI through the same chain (rms of the
  third-octave difference): bars 27-28 3.2 dB (4.0 before), both chug passages 2.8 (2.8),
  the palm-muted chords 3.5 (3.4); but 63-127 Hz 2-3.5 dB under the DI's (within 1.2
  before). The maintainer found it better by ear.
- **Still apart:** the 2nd harmonic fades a little slower than the DI's and the
  fundamental a little faster (a first-order shelf grows its loss more gently from the 1st
  to the 2nd harmonic than the hand does); the hit has 3-6 dB less at 150-600 Hz; the DI's
  hit has a thump at 30-45 Hz some 13 dB stronger. There is no open A ringing along in
  these bars (110 Hz 37 dB down: the note above about it was wrong). A high E's palm-muted
  highs now come out about -53 dB against the open note's (measured: -46 at most).

### The palm-muted hit's thud (2026-11-22)

- **The maintainer:** the palm-muted power chords sound good now, the single-note hits "lack a
  bit of the oomph".
- **The DI's chug hit** (03 bar 27, first 15 ms, against the body's fundamental): +3 to
  +9 dB at 95-1200 Hz and -18 at 2.4-4.8 kHz, gone to the body's balance within about
  40 ms. The model's: -5 to 0 at 95-450 Hz and +9 at 1.2-2.4 kHz, a thin, bright hit; a
  strike goes into the loop, so it cannot fade faster than the note.
- **A thud:** a palm-muted pick on a magnetic pickup's string adds one push (a sine
  period, like the click: `PickNoise::thud`) of 1.7 ms and 0.46 of the strike's
  amplitude, most of it at 100-600 Hz, into what the pickup hears; the strike is 0.1 as
  bright (the fit is flat below 0.2). Fitted to the first 80 ms by band: error 86 to 29;
  the first 15 ms within 1-2 dB of the DI's up to 2.4 kHz. An acoustic's palm mute keeps
  its strike (its attack would fall below the test's 0.6 of the open note's).
- **Through the high-gain chain**, against the DI through the same chain: bars 27-28 rms
  3.2 to 2.6 dB, 63-127 Hz -2.5 to -1.9, 1-4.5 kHz +1.9 to +1.1; both chug passages 2.8
  to 2.5, the palm-muted chords 3.6 to 3.4.
- **Known gap:** a palm-muted high E's highs come out about -57 dB against the open
  note's (measured -46 at most): the palm is fitted on the low E only, not per pitch.

### The chords refit: the bridge mix (2026-11-22)

- **The maintainer:** with H the chugs are convincing, but the chords have too many highs;
  the first chord does not sound good. B (the DI through the maintainer's own tone) is the
  reference for a chord.
- **Not the cab, not the palm:** H's chords are H's G (the palm refit does not touch a
  ringing note). B is darker than C, H and the app's matched cab above 4.5 kHz (about
  7 dB): the maintainer's own cab. Against C (the DI, same chain) H's ring is right; its strike
  is not.
- **The strike:** against the DI through the same chain, H's first 50 ms were 6-9 dB
  short at 80-500 Hz and 2-9 dB too bright above 500 Hz (15-30 dB through the clean amp,
  which does not compress), and the ring died too soon (dry: 80-200 Hz 6 dB short, single
  notes 10 dB too far down by 2-4 s). Pick hardness, click, excitation shape, brilliance
  and pickup tone each moved the dry strike by at most 2 dB; the bridge mix did it. The
  maintainer's own tones (bridge 0.18) were dialed in there by ear.
- **The fit:** to five strums (E, G, A5 down; E, G up) by band over 0-50 ms, 50-300 ms and
  the ring (0.6-3 s), through the clean, high-gain and lead chains with the onsets taken
  from the dry signals, and to the dry ring's absolute band levels: bridge 0.3 (was
  0.93), brilliance 4 s (2.7), level 0.23 (0.35; 0.578 in the tones compared with the DI).
  Error 12.7 to 5.1; the strike through the three amps 80-500 Hz -6.9 to -3.2 dB, 2-5 kHz
  +7.8 to +2.3, 5-12 kHz +9.4 to +4.1; the dry ring within +3/-1 dB by band. Single notes:
  how far down at 2-4 s, error 10.2 to 4.8 dB.
- **The chugs keep theirs:** with the ringing mix they gained up to 3.5 dB at 40-80 Hz
  through the high-gain amp and lost the hit's thud (-9.4 dB against the body, the DI's
  +3 to +9). So a palm-muted or dead note on a string with a pickup is heard through its
  own mix, `palm_bridge` (0.93 on the electric), levelled to the ringing mix's loudness at
  500 Hz: the chugs through the high-gain chain differ from before by -53 dB. A sound
  saved before the knob uses its own `bridge` for it, so it plays as it did.
- **Known gaps:** the strike's first 50 ms still 3 dB short in the bass and 2-4 dB bright
  above 2 kHz; dry, a palm-muted low E's fundamental is now about 10 dB under an open
  one's (the DI: about the same), hidden through the amps; the clean amp's strike stays
  the furthest off.

### The bass fitted (2026-11-28)

The maintainer's bass recordings (`bass1`, outside the repo: a five-string bass with two
active humbuckers, both on, EQ flat, played with the fingers 17 cm from the saddle; DI
through an RNDI) were compared with the bass model note by note: the 45 finger-played
single notes of `01` (the low B's pass included), rendered with `render_notes`
(`model=bass`). Measured the same way on both: each band's level shortly after the pluck,
each overtone's level by harmonic number (open, fret 5 and fret 12 apart), each band's
decay early (0.1-1 s) and late (1-3 s), and the inharmonicity over the first 16 overtones.

- **Two pickups** (new knobs `second_pickup` and `pickup_blend`, Pickup tab "Blend" and
  "Second"): a second comb of the same kind mixed in, 0.5 both equally.
- **Fixed spots** (new `fixed_spots`, Strike tab "Fixed spots" / "Moving spots"): the pick
  and the pickups stay where they are on the instrument when a fret shortens the string, so
  a fretted note is plucked and heard further along its shorter string. The DI shows it
  clearly: plucked at 0.197 of the open string, the 12th fret's overtones dip where 0.39
  of its half-length string puts the nodes. Only the bass has it on; the fitted electric
  keeps moving spots.
- **The strike covers one whole period** (a fix for every string): it was written into the
  delay line over the line's own delay, but the stiffness allpasses hold part of the
  period (8 % on an electric's low E, more on a bass), so the strike was squeezed, the pick
  position's nodes filled in and broadband highs came in. Now it goes in where the wave
  leaves the line, one sample a step over the loop's real period; a strike still going in
  is cut to one period when the loop retunes (a legato jump). On the electric this brought
  its spectrum closer to its DI (the first fit's measure, 33.8 to 26.7); its palm mutes'
  highs fade a little further from the DI's.
- **The stiffness search reaches further** (coefficients down to -0.995, the allpasses at
  most half the loop): it stopped at -0.95, so a low B got about a fifth of its stretch.
  Four equal first-order allpasses follow the stretch only over the first 16 overtones;
  above them a bass's real stretch keeps growing and the model's does not (known gap).
- **The fitted bass:** sustain 19.8 s (exponent 0.2), brilliance 2.6 s, treble corner
  1780 Hz, fretted sustain 0.56, second vibration 0.5 (the two-stage decay: the DI's highs
  fall two to four times as fast in the first second as later), humbuckers at 0.115 and 0.2
  blended equally, tone 3090 Hz (resonance 0.74), bridge 0.36, pick 0.215, hardness 0.36,
  softness 0.52, low cut 54 Hz, inharmonicity 3.4e-5, level 0.27 (as loud in the first
  half second as before). Against the DI (the fit's error, decay weighted most): 2250
  before, 180 now; each band's decay within a few dB/s.
- **Measured, not reached:** the inharmonicity by string (low B 4.0e-4, E 1.5e-4, A, D and
  G about 4.5e-5; the pitch rule gives 2.0e-4, 1.4e-4, 9e-5, 6e-5, 4e-5). The DI's first four
  overtones are about equally loud and its top falls steeply from the 6th; the model is a
  few dB weak in the 2nd to 4th and a little bright above (no knob combination reached
  both). Picked palm mutes keep their 150-300 Hz on the DI (about 0.56 s to fall 20 dB);
  the palm's shelf, fitted on the electric, takes that band down 17 dB and stops it in
  0.2 s. The dynamics step 7.5 then 1.9 dB on the DI (p to mf to ff), 4.5 then 3.0 in the
  model (the velocity curve the maintainer set by ear, kept).
- The bass tracks' built-in tones carry their own string sounds, so they do not play the
  fitted preset yet.
- **Refit on the spectrum (later the same day):** the first fit weighted the decays and
  left the strings thin and bright (80-315 Hz 4-13 dB short, 1.6-10 kHz 6-12 dB hot). The
  strike, the pickups, the tone and the low cut were fitted again to the third-octave
  levels of the lines and single-note tabs, the decays kept: tone 1495 Hz (resonance 0.5),
  low cut 70 Hz, pick 0.134, pickups 0.077 and 0.299, hardness 0.58, softness 0.64. A
  picked tone (the maintainer's, not built in) takes hardness 0.97, softness 0.35, pick 0.115.
- **Bass amp:** the Amp block's Bass voice (`AmpVoice::Bass`), calibrated on the maintainer's
  hardware modeller's bass preset: linear over everything the bass sends, clipping from about
  -20 dBFS peak in.

## Recorded plucks (2026-11-28)

The maintainer's verdict after the bass refit: the strings sound "like noise exciting a string,
not like a pick or a finger"; a real note has a build-up, a metallic pick attack and a
non-metallic decay. The fitted decays and spectra were close; the strike was the gap. So
the strike is now taken from the maintainer's DI recordings (commuted synthesis: the string is
a fixed linear filter, so a real note divided by the model's response leaves the pluck
that set the real string going). Module `gscore-guitar::plucks`, sets made by the `plucks`
example from `plucks/data/manifest.txt` in `guitarscore-sounds`, played by `gscore-audio`'s `guitars::recorded`.

- **Extraction.** The note from 40 ms before its onset; the model's response measured with
  a strong click on the very voice that will play it (a weak lone click lets the voice
  switch itself off as silent before the wave comes round); divided below 1.2 kHz (where
  the model's overtones sit where the real ones do; above, the model's stretch is wrong
  from the 16th overtone on and the division rings), fading out by 2.4 kHz, regularised at
  1e-6 of the response's peak power. The **loop part** (75 ms after the pre-roll) goes into
  the string; the **direct part** is what the loop part does not make of the real attack
  (60 ms after the pre-roll): the pick's own sound, the transient, the build-up. It is heard
  once beside the string and never rings in it: fed into the loop, the pick noise became
  ringing metallic overtones (the maintainer heard the decay as metallic).
- **Playing.** A recorded pluck plays through neutral output filters (low cut 25 Hz, tone
  12 kHz flat): the recording carries the colour. A note takes the nearest string (by open
  pitch), the nearest recorded fret and strength; a pluck carried to another note is played
  by the ratio of the pitches (a shorter string's pluck happens faster: at its own speed
  the old note's overtones fell between the new note's and came out up to 15 dB loud). It
  starts 40 ms before the note (a look-ahead in playback; not while an earlier note on its
  string is still to come). Picked notes, and palm mutes on strings heard at the bridge,
  take one; dead notes, harmonics, legato, slaps and palm mutes on a magnetic pickup's
  strings keep the computed strike.
- **Acoustic palm mutes (2026-12-02).** The palm's damping applies to the recorded pluck's
  string instead of replacing its strike with the computed one
  (`StringVoice::pluck_recorded_onset_palm`). The computed steel strike drove the maintainer's
  a test riff from bar 7 into the limiter on every palm-muted low E (peak 0.938,
  one-sample jumps 0.906-0.966); with the recorded plucks those bars peak at 0.127-0.145
  and jump by at most 0.014. Every non-palm-muted bar is unchanged. The magnetic-pickup
  palm's fitted soft strike, click and thud stay as they were. Details and the remaining
  computed-strike cases are in `docs/milestones/m22-handoff-acoustic-clicks.md`.
- **Level.** A set is scaled so that its pluck for the tone tool's reference note (an A2
  at velocity 0.8) is as loud as the computed strike: tones keep their levels. The other
  notes keep the recordings' balance: on the electric the low E is about 6-8 dB stronger
  than the computed strike and the high E about 7 dB weaker (the computed strike is even
  across strings).
- **Sets.** Bass with the fingers (E, A, D, G at the open string, frets 5 and 12, p, mf
  and ff), bass with a pick (open and fret 5, one strength), electric with a pick (six
  strings, open, 5 and 12, p, mf, ff; one note missing in the recording). The low B has
  no plucks of its own yet (it takes the E's, slower). About 1.2 MB, the loop part at
  12 kHz. The maintainer approved shipping these short pieces of the recordings.
- **Engine fixes found on the way** (they limited every strike): a strike was cut to one
  period at the next retune, and a quietly starting strike could make the voice switch
  itself off as silent.
- **Known.** The tone's own tone and low-cut knobs do not act on recorded plucks; a tone
  whose string knobs differ much from the preset the plucks were taken with plays them
  less exactly.

## The steel-string acoustic fitted, with recorded plucks and a measured body (2026-11-28)

The maintainer's acoustic recordings (`acoustic1`, outside the repo: a steel-string acoustic
with an under-saddle pickup, 80/20 bronze strings 10-47, a heavy pick 11 cm from the
saddle; the pickup through an RNDI and a large-diaphragm microphone recorded together, all
eight tabs). The pickup hears what the string model makes; the microphone what the body
and the air make of it.

- **The recordings.** Complete and on the grid (01 from 13.37 s, one note a bar pair; one
  note missing: the high E at fret 5, soft). No clipping, no gate (zeros only before the
  first event). The pickup's floor is about -73 dBFS, 15 dB above the electric's DI (the
  soft notes lie within 20-30 dB of it), the microphone's about -62 dBFS before playing
  and -74 later. Dynamics p to ff about 14 dB; tuning within ±10 cents (fret 12 up to +16).
- **The loop** (the Steel preset), fitted to the 18 medium notes of `01`: first on each
  partial's decay and the inharmonicity (render_notes, `model=steel`), then on each band's
  decay from 0.05-0.3 s to 0.3-1.5 s and 1.5-4 s. Sustain 20 s (the knob's top; the
  exponent 0.095: the guitar rings long on every string), brilliance 4.7 s, treble corner
  1440 Hz, fretted sustain 0.67, second vibration 0.75 (detune 0.89 cents), inharmonicity
  1e-4 (measured: low E 1.0e-4, A 6e-5, D 3e-5, the plain strings below 2e-5; fretted notes
  more, as the pitch rule has it). Each band's late decay now within 0 to 4 dB of the
  pickup's (the old preset died 3-7 dB too soon in the lows and mids). The strike's knobs
  (the computed pluck's) are unchanged.
- **Recorded plucks** for the acoustic: picked (six strings, open, 5 and 12, p, mf, ff; 53
  plucks) and with the fingers (low E, D and B, open and fret 5). The preset plays the
  picked ones. A set now keeps its own **loop top** (pluck file version 2; version 1 reads
  as 1.2 kHz): the acoustic's is 6 kHz, its loop part at 24 kHz. Cut at 1.2 kHz like the
  electric's, its notes rang 15-23 dB too dark above 2.4 kHz for their first second and a
  half (an electric's humbucker hears little up there; an acoustic's ringing highs are the
  recording's too). At 6 kHz, through the engine, every band of every window of the single
  notes is within about 2 dB of the pickup's (1.2-2.4 kHz rings about 6 dB long after 1.5
  s). The extraction also waits for the note to rise above the noise before it (the soft
  notes' 5 % lay within the acoustic's noise).
- **The measured body** (Cab block, built-in "Miked acoustic",
  `gscore_guitar::measured_body_response`): the ratio of microphone to pickup over six
  recordings (energy-weighted, so the strings' own partials carry it), kept as gains at
  every 24th of an octave from 40 Hz (a 12th above 500 Hz, a 6th above 2 kHz), made into a
  minimum-phase response once. The air resonance at 100 Hz, about 9 dB over 160 Hz and
  25-30 dB over the mids (250 Hz to 2 kHz), a lift around 3.6 kHz, falling above 6 kHz. The
  bridge taps of `07` agree from 90 Hz up (the air resonance within 0.5 dB). Through it the
  pickup's recordings come within about 3 dB of the microphone's from 100 Hz to 2.5 kHz in
  every third octave. The computed Acoustic body stays as it was (saved tones keep their
  sound).
- **Brighter plucks, strums lifted most** (after the maintainer's listening: single notes good,
  chords and strums too dull, "more air in the real signal"). Played as recorded, the
  model's strums had the real strums' top but 5-7 dB more body (absolute, on the
  pickup): a strummed string leaves the pick brighter than an aimed single note, and
  strumming puts more into the guitar (the maintainer: the pick is not held back, an acoustic
  is very dynamic, its tone runs through a compressor anyway). So the body is kept and
  the top raised: every acoustic recorded pluck gets a high shelf (2 kHz) of +3 dB, a
  note struck by a stroke +9 dB (`StringVoice::pluck_recorded_onset`'s `lift`, chosen in
  `guitars::recorded`). Against the pickup, the strums and chords now match within about
  5 dB in every third octave (they were 8-11 dB short above 2.5 kHz), single notes within
  2 dB; the strums come out about 6 dB louder than played, which a compressor takes.
  Against the microphone, through the measured body, strums gained 6-9 dB above 2.5 kHz;
  what is left (about 9 dB at 2.5 kHz, 15 dB at 10 kHz) is the air-borne part: on strums
  84-96 % of the microphone's energy above 5 kHz is not explained by the pickup at all,
  coming in a burst 10-50 ms after each stroke that fades over about 150 ms (the pick
  sweeping the strings, heard through the air).
- **Stroke air** (the maintainer: studio records mic acoustics for a reason; the microphone is
  the target). `gscore_guitar::StrokeAir`, `data/air/steel-strokes.gsar`: 8 down and 8 up
  strokes of the maintainer's strumming (06, all four chords). For each, the microphone less
  the pickup through the measured complex ratio of the two (phase and all), high-passed at
  1.5 kHz (zero phase), from 40 ms before the stroke to 200 ms after, faded in over 2 ms
  and out over 30 ms; then divided by the measured body (and its level offset) and scaled
  like the picked pluck set, so it goes in beside the strings and the Cab block makes it
  the microphone's again (round trip within 9 %). In the 200 ms after a stroke that
  residual is 69 % of the microphone's energy above 1.5 kHz. A stroke's first string
  carries its clip (`StringVoice::add_air`, into its pluck's direct part), the clips of
  each direction taken in turn, at 2.5 times the recording's balance with its strings
  (the strummed strings play louder than recorded: their lift), scaled by velocity. Only
  brush strokes (`PlayedNote::brushed`: a pick stroke's direction on a single note and an
  arpeggio are no strum; the strum lift now keys on it too) and only where the track's
  chain plays the measured body (`Chain::hears_air`: a Cab block on it, in and not all
  dry; elsewhere the air would come out wrongly coloured). Through the engine, the
  strumming now matches the microphone within about 3 dB in every third octave (was 8-16
  dB short from 2.5 kHz up), compressed or not; chords within about 5 dB.
- **Only a written brush brings air (2026-12-02).** A four-note chord with no brush was
  also taken for a strum, so the maintainer's block chords each carried a recorded sweep. The
  air clips' sparse one-sample synthesis spikes then clicked through the measured body and
  the tone chain (a chord at 8.906 s of the test riff jumped by 0.182 in one sample). The
  air now keys on `PlayedNote::brushed` alone, as this section always said; the block
  chords' jumps are 0.0045-0.0183 at the same peak. Strong recorded plucks and the strum
  brightness are unchanged. The clips' own spikes for real brush strokes are still open
  (`docs/milestones/m22-handoff-acoustic-clicks.md`).
- **Acoustic dead notes take the recorded pluck (2026-12-02).** Like the palm mutes, a dead
  note on strings heard at the bridge is struck with its recorded pluck and the dead
  note's damping (`StringVoice::pluck_recorded_onset_dead`). The computed steel strike
  made each one a one-sample spike (jump 0.249 against a recorded note's 0.030) and a muted
  strum of six stacked them into the limiter; now the strum peaks at 0.080 (jump 0.018).
  Harmonics still take the computed strike; its spike comes from the bridge force reading
  a sharp edge going round the loop (`docs/milestones/m22-handoff-acoustic-clicks.md`).
- **Rough takes are not played (2026-12-02).** A take whose ring holds far more between
  its harmonics than its string's other takes (more than 15 dB over their median,
  1.5-7 kHz, 30-110 ms in) gives way to a clean one: the note's own strength at the
  nearest fret within 7, then any clean take (`RecordedPluck::rough`,
  `PluckBank::take_for`). The steel's soft high E at fret 5 rang with a tone at 11.4
  times the note, heard harsh at fret 3 of a test riff. Measured over 30
  periods of the note at its stretched partials, so the low strings are judged too.
- **Evened along the fretboard (2026-12-02).** The sets have takes at frets 0, 5 and 12;
  a note between borrows the nearest one, sped up or slowed down. The attack's brightness
  jumped by up to 19 dB where one take handed over to the next and rose about 1 dB a fret
  within a take's reach. Each take's brightness is measured as the set loads (its own fret,
  3 semitones either way), and a note is brought to the straight line between the takes
  around its fret by a high shelf at 3 kHz (`PluckBank::tone`, `PluckColour::tone`).
- **Raised takes keep their pick sound (2026-12-02).** A take evened up to its set's
  loudness curve raises its string, not its direct part: that is lowered by the raise as
  the set loads (`PluckBank::quiet_direct`). The steel's quiet fret-5 high E take, raised
  12 dB, made a high E at fret 3 harsh on its attack (4-8 kHz 12-18 dB over the maintainer's
  pickup recording of `08`, 45 ms in).
- **Single-note air, evened strums, brighter (maintainer: "something wrong in the strumming,
  especially the D chord: high frequencies that should not be there"; "a bit brighter to
  match the mic").** Found: the D chord's strings were 7-12 dB strong from 630 Hz up
  against the microphone. Strummed notes all took the single mf pluck of their string and
  fret, and the recordings' single notes are uneven (the open G's mf take 15-20 dB darker
  and mid-heavy against its p and ff, the high E's played soft): one odd take on every
  stroke. Strummed notes (a brush stroke, or three or more notes at once with no stroke
  written; an arpeggio is none) now take the plucks at least about as strong as the note
  by turns (`PluckBank::choose_strong`), evened out to the set's median loudness for their
  strength within 9 dB (`RecordedPluck::loudness`, measured as the set loads). The real D
  bar also had the open A ringing along (110 Hz, a D/A): the tab's four-string D is
  thinner than the recording's by nature. The air: made pitch-free (the residual still
  held its own chord's overtones, wrong on another chord; now the same short-time
  spectrum smoothed over a sixth of an octave with random phase); a stroke's air scaled
  by its size ((strings/6)^0.75, measured: G, C, D strokes 0, -1.4, -2.8 dB); single
  picked notes bring their own (24 clips from `01`: every string, open and fret 5, mf and
  ff; nearest string and strength; 1.5 times the recording's balance). The pluck colour
  (`PluckColour`): a high shelf at 5 kHz, +6 dB on every acoustic pluck, +8 on a strummed
  one, and -6 dB at 4.2 kHz (the plucks through the body were 6-9 dB strong there against
  the microphone everywhere). Referenced to the mids (630 Hz-1.6 kHz), strums, chords and
  notes now sit within a few dB of the microphone up to 14 kHz; single strums scatter by
  up to 10 dB around 4 kHz with the plucks they draw.
- **Strumming without rattling takes (maintainer on the result: "a paper strip between the
  strings, a rustling sound").** Strums took the hard takes by turns, and several of the
  recorded single notes rattled or clicked as played (the hard open high E's attack 19 dB
  brighter than the set's middle; the soft high E's evened up by 9 dB on top). Each pluck's
  attack brightness is measured as the set loads (`RecordedPluck::attack_top`: its direct
  part's 3-12 kHz against 0.2-1.5 kHz); strums leave out takes more than 8 dB above the
  set's median when a clean one exists. The stroke air is the recorded residual again,
  its phase kept (random phase had turned the pick's clicks into hiss); only its narrow
  lines are taken down to 1.5 times the median spectrum around them (1024-point frames).
  The single notes' air stays pitch-free noise (the maintainer found the notes good).
- **No pick noise on single notes (2026-11-29; maintainer on a fingerpicked song at mp and p:
  "an unnatural, rattling noise, shh shh", and "very loud harmonics").** The single
  notes' recorded pick noise (the residual clips above) was most of the sound above 4
  kHz on such a part: without it that band fell by 12 dB. A single note now plays none;
  a strum keeps its stroke's. The partials around 4.3-5.6 kHz (13-16 on a B-string F)
  stood 8-9 dB over the ones below and rang about 5 s, two of them beating: the program's
  tone ("Steel Fingerpicked") lost its +2.5 dB shelf at 4 kHz. What the maintainer calls air is
  the strings' own natural overtones, which stay: the recorded pick noise was the rattle.
- **Known.** Above 4 kHz the microphone also hears the pick and the strum through the air
  (up to 10 dB more on strums than the pickup's notes give through the body). A hard open
  G rattles (its highs 20 dB above the other notes; no model of it). Late in a strummed
  chord (2-5 s) the model's highs above 2.5 kHz are 10-20 dB under the pickup's, though
  single notes match: likely the strings ringing together through the bridge, which the
  model does not couple. The built-in acoustic tones carry their own string knobs, so
  they play the recorded plucks on loops they were not taken with.
- **Found on the way:** the `plucks` example measured the string's response with a click
  at the pluck's first sample, which the recorded pluck's 2 ms fade-in (fc77788) silenced:
  regenerating any set gave near silence. The click now comes after the pre-roll. The sets
  made before were not affected (regenerated, they match within 0.4 % of their level).

## The nylon-string classical guitar fitted, with recorded plucks and a measured body (2026-12-01)

The maintainer's nylon recordings (`nylon1`, outside the repo: a classical guitar with an
under-saddle pickup, strings about a year old; the pickup through an RNDI and a
large-diaphragm microphone recorded together, all eight tabs of the acoustic set). The
notes name a pick, but `01` was played with the fingers: its attacks measure like `05`'s
finger notes (above 2 kHz about -32 dB of the attack at mf, against about -15 with the
pick), as the recording guide asks for a nylon guitar.

- **The recordings.** Complete: all 54 single notes on the grid (01 from 3.9 s; 05 starts
  one note pair later than its tab, from 15.0 s), no clipping, no gate; the pickup's floor
  about -80 dBFS. The guitar is tuned 5-17 cents flat throughout (measured against each
  note's own pitch, it does not matter). Dynamics p to ff about 10-13 dB.
- **The loop** (the Nylon preset), fitted to the 18 medium notes of `01` struck with their
  own recorded plucks: each overtone's level 0.03-0.2 s, 0.3-1.5 s and 1.5-4 s after the
  pluck, against the pickup's, relative to the note's first overtones; where the pickup's
  overtone lies within 10 dB of its noise the model need only stay under it. Sustain 8.26 s
  (exponent 0.266), brilliance 2.4 s, no treble corner (with one the top above 2.5 kHz rang
  about 20 dB long in its first second: the nylon's highs keep losing faster as they rise),
  fretted sustain 0.68, second vibration 0.47 (detune 0.39 cents), inharmonicity 1.5e-5
  (measured about 2e-5 on every open string: the thick nylon trebles do not follow the
  pitch rule's fall). The old preset died two to ten times too fast. Medium and soft notes
  now within about 2-5 dB of the pickup per octave in every window.
- **Recorded plucks:** `nylon-finger` (54: six strings, open, 5 and 12, p, mf, ff, from
  `01`) and `nylon-pick` (6: low E, D and B, open and fret 5, from `05`), loop top 6 kHz
  as the steel's. The preset plays the finger set.
- **The measured body** (Cab block, built-in "Miked classical",
  `gscore_guitar::measured_nylon_body_response`): microphone over pickup over `01`-`07`,
  kept as the steel's table is. The air resonance near 95 Hz about 12 dB over its
  surroundings, 200 Hz to 2 kHz 15-25 dB under it. Through it the pickup's recordings come
  within about 3 dB of the microphone's from 80 Hz to 8 kHz in every third octave.
- **The tone** "Nylon Classical" (program 24) plays the fitted strings with the finger
  plucks through "Miked classical" (its low cut at 60 Hz, below the air resonance),
  levelled with the others.
- **Known.** Hard notes keep their top above 1.3 kHz 7-13 dB too long after 0.3 s (the
  pickup's ff highs die faster than its mf ones; one loop serves every strength). No air
  of its own (the steel's stroke air is for pick strums).

### The acoustics' plucks held above their 16th overtone (2026-12-01)

The maintainer heard a rough, almost distorted high noise on the acoustics' low strings (the low
E above all), as the note begins to ring and gone after that, whatever the string knobs. It
came from the plucks: the loop part is the recording divided by the model's response up to
6 kHz, regularised only at 1e-6 of the response's peak power. High up on a low string
(above about the 16th overtone, where the four stiffness allpasses stop following the real
stretch) a real overtone lies a little off the model's, in a valley of its response, and
the division raised it by up to 60 dB; cut to 115 ms, that burst rang on in the string
once the direct part ended. Measured through the engine against the pickup, 0.06-0.5 s
after the pluck: the steel's low E 10-17 dB too strong at 3-12 kHz, the nylon's 12-17 dB
between its overtones at 3-6 kHz. Now the division of the acoustics' sets is also held to
the response's power averaged over one overtone's spacing, from the 16th overtone on and
fully from the 32nd (above 1.2 kHz only: the electric's and the bass's sets are unchanged).
The steel's low E now within about 5 dB of its pickup in every band, its A string's ringing
at 1-3 kHz kept; the nylon's noise 6-12 dB lower (its A string's faint overtones above 3
kHz with it). The higher strings, whose 16th overtone lies near the loop top, barely change.

The 12th fret on the low strings was measured too: the model's overtones there lie within
about 10 cents of the maintainer's guitars' up to the 12th (the steel's low E at fret 12: real
+14, +23, +34 cents at the 4th, 6th and 8th, model +12, +27, +43); the real string
stretches further above. The fretted-stiffness cap (bass) is not reached on a guitar.

### Fretted notes no stiffer than their open string (2026-12-10)

The maintainer heard a bass C2 (E string, 8th fret) and a distorted C power chord sound
out of tune together, though each alone sounded right. Measured in the render: the
guitars' overtones lay on the harmonics of C within 2 cents (the distortion's mixing
products of the chord), the bass's ran sharp, +9 cents at 392 Hz and +17 at 523 Hz, 2.5
times as stiff as the open E from the fretting. Physical, but heard against distortion as
beating. A fretted note now keeps its open string's stiffness (`inharmonicity_at`); open
strings keep theirs, the instrument's character. The same note: +3.8 and +7.3 cents. The
recorded sets were not rebuilt (their excitations were cut against the stiffer fretted
string); `test_tuning` holds every note within its limits.

## The electric's recorded palm mutes (2026-12-10)

The maintainer heard the palm mutes on Modern Metal Rhythm as far too weak against records.
Measured against the reference DI (electric1 `03`), the computed palm mute was 7-11 dB
weaker in its first half second on the low E, 1-4 dB on the A string. Two tunings of the
palm shelf had not closed that gap, so palm mutes on the recorded electric now play
recorded palm mutes.

- **Two sets**, `electric-palm-light` and `electric-palm-heavy` (`PluckSet::palm`): each
  string open and at fret 5, mf, from `03`. They are separate sets so the bank evens and
  measures them on their own. They take the ringing set's scale, which keeps the DI's
  balance between palm-muted and ringing notes: within 2 dB on the low E and A, the chug
  strings.
- **Cut against a muted string.** Each take is divided by the string's response with the
  palm's damping at the take's weight (light 0, heavy 1). It keeps 200 ms of its real
  attack as its direct part, against 60 ms for a ringing take, so a chug plays almost
  entirely as recorded and the model's palm damping carries only the tail. The voice's
  room for a recorded pluck grew to 0.36 s to fit that part played at 0.7 speed.
- **Played at their own level.** A palm set is not evened out across its takes. Evened,
  the low E's chug, the loudest on the guitar too, came out up to 7 dB weaker.
- **Tuned on their attack.** Played as recorded, the chugs started 8-26 cents (light) and
  19-54 cents (heavy) sharp in their first 0.12 s: the palm pulls the strings sharp.
  That is half a semitone off a bass playing with them. The builder reads each take's
  pitch on that attack (partials 1-6) and resamples the take onto its written pitch.
  Played back, light ones start within 4 cents, heavy ones within 12. The tuning test
  measures the palm sets palm-muted (`Strike::RecordedPalm`).
- **The Palm mute knob blends them.** Light end: the light take only. Heavy end: the
  heavy take only. Between, both, at `1 - knob` and `knob` of their level, played
  together (`StringVoice::pluck_recorded_onset_palm_pair`). An even mix measured within
  2 dB of the expected level on every string, so the two do not cancel. The knob still
  sets the tail's damping as before.

Dead notes and the computed strike keep the computed palm mute. Notes past the recorded
frets take the nearest take sped up, as ringing notes do.

## The effect chain (2026-11-06)

- **The board** (maintainer's design): per kind of string, six boxes in a fixed row joined by
  cables, like a pedal board; the order cannot change and boxes do not move. The strings
  come first and cannot be removed (their box shows the engine, the kind of string and
  their sound in the window itself); the five places after them hold nothing or a block.
  Opened from the track panel's Sound section.
- **The built-in cabinet** (`gscore-guitar::cabinet`, 2026-11-12): the Cab block's **Rock**
  response, a computed 4×12 (the block's dropdown: Rock, Acoustic, Classical, or Load
  file…; choosing a Cab opens no file dialog, it starts on Rock). It is modelled after the maintainer's reference, a Marshall 1960A
  with Celestion G12M speakers and an MD 421 at the cap; only its figures were taken.
  - A chain of filters fitted to the reference's third-octave response (within 2 dB on
    average; test under 2.5): the closed back's low cut near 90 Hz with a little thump, a
    broad body from 150 to 400 Hz, a dip around 1.1 kHz, the presence from 2.4 to 4 kHz,
    a steep fourth-order fall above 5 kHz levelling off quietly above 10 kHz, and the
    cone's narrow breakup peaks from 620 Hz to 5.3 kHz.
  - Rendered once into a 200 ms impulse response at 48 kHz, scaled to unit energy like a
    loaded file, and played through the same convolution: mix, gain and the cuts work as
    for a file. Loading a file into the block replaces it; a Room without a file stays
    empty.
- **Blocks:** *Cabinet / body*, an impulse response from a WAV file played mono with
  mix, gain, low cut and high cut: what amp modelers call a cab block, and an acoustic
  guitar's body too. *Room*, a room's impulse response (stereo if recorded so): a
  convolution reverb with its length (the decay stretched 0.5× to 4×, below), mix, gain,
  cuts and width. *Reverb*, computed (below): size,
  decay, pre-delay, damping, modulation, width, mix, and a low and high cut on its sound.
  *Amp* and *Drive*, computed (below).
- **Amp** (`gscore-guitar::amp`, 2026-11-06): no capture of a real amp, the parts that
  make a tube preamp sound as it does. An input pad (0.5: a chord picked hard sustains
  at about 0.035 RMS after the tight cut; see "Calibration" below), a low cut before the clipping (*tight*: 40, 90, 160 Hz by
  voice) and a mid bell (the lead voice pushes 750 Hz by 7 dB, like a boost pedal in
  front), the Gain knob, then one to three soft-clipping stages, a little lopsided (a
  tube's bias: even harmonics), each followed by a coupling low cut and a plate high
  cut. The stages run 4× oversampled (sixth-order Butterworth up and down), so the
  harmonics they make above half the sample rate do not fold back as fizz (test: a 3 kHz
  tone clipped hard leaves under 3 % between its harmonics). After them the tone stack
  (bass shelf 120 Hz, mid bell 700 Hz, treble shelf 3 kHz, ±12 dB each). The amp plays
  direct; its speaker is a Cab block after it (the amp's own speaker filter and its
  Speaker knob went on 2026-11-13, once the Cab block had a built-in cabinet). Voices: *Clean*
  (one stage, the pad given back so it plays at the strings' level), *Crunch* (two),
  *Lead* (three). At half gain a crunch is 14 dB and a lead 22 dB louder than the dry
  chord, as they were before the calibration, so tones and mixes keep their level. About
  0.9 % of a core per track (release).
- **Drive** (`gscore-guitar::drive`): an overdrive pedal after the green mid-hump kind.
  The signal above the **Tight** knob's low cut (2026-11-11: 90 Hz loose to 720 Hz
  tight, the classic pedal, default 0.5 at about 250 Hz) is driven (6 to 42 dB) into a
  symmetric soft clip (4× oversampled, smoothed at 6.5 kHz); the lows below it pass clean
  beside it, then a tone lowpass (900 Hz to 7 kHz) and Level. With some Drive the clipped
  part stands far above the clean lows, so at Tight 1 the chug thins: the low band of a
  chord through the pedal and a lead falls to about half of the amp's alone (the maintainer
  heard it: "the drive takes away all the chuggy bass/midrange"). Loose keeps it as full
  as the amp alone (test).
- **Delay** (`gscore-guitar::echo`, 2026-11-11): a digital delay for leads.
  - Time: **Sync**, a note value at the song's tempo as played (tempo changes and the
    playback speed included: the engine hands every chain the tempo before each block),
    1/2 down to 1/16T, dotted and triplets; or **Free**, 1 ms to 2.5 s. A new time
    glides there over about 40 ms (no click).
  - **Feedback** up to 0.95; the repeats pass a **Low cut** and a **High cut** each time
    round, so they get thinner and darker as they fade.
  - **Level**: the echoes under the dry guitar, which stays at full level, as on a delay
    pedal.
  - **Ping-pong**: 0 in the middle, 1 bouncing left, right, left.
  - The chain counts as ringing while echoes are on their way, so an echo after a long
    silence (a half note at a slow tempo) is still played.
  - Not on the mixer's buses.
- **Calibration** (2026-11-11). Until then the amp's input pad was 0.15 and the drive's
  low cut fixed at 720 Hz. Both were tuned against a test chord that was summed wrongly:
  a scratch block was never cleared, so the "chord" was a running sum of everything
  played, bass-heavy and about 25 dB too hot. On real strings the clean and crunch voices
  played far too clean, and the lead (already saturated) had less gain than meant.
  - The pad is now 0.5. At half gain a hard chord's peaks stand about 6 times its body
    through the clean voice (about 7 times dry), twice through a crunch, and less through
    a lead (test).
  - The trims keep each voice's level at half gain, and the drive's level at its default
    Drive, as before.
  - Tones that used the old Crunch or Lead now sound dirtier at the same Gain.

- **Reverb** (`gscore-guitar::reverb`, 2026-11-06, replacing the Freeverb copy the maintainer
  did not like): a feedback delay network after Geraint Luff's design for Signalsmith
  Audio (MIT article; no code taken). Pre-delay up to 250 ms; the stereo signal spread to
  eight channels; four diffusion stages (each: eight delays spread over its length,
  shuffle with sign flips, Hadamard mix; lengths doubling up to 0.6 × the room) for a
  dense onset; a tail of eight delay lines (one to two times the room, 25 to 220 ms by
  Size) fed back through a Householder matrix. The loop gain per line gives the Decay
  time exactly (0.3 to 30 s); a shelf at 2.5 kHz in the loop gives the highs a shorter
  decay (Damping: down to 0.1×). Each tail line drifts by up to 4 ms at its own slow rate
  (0.11 to 0.83 Hz; Modulation), so long tails shimmer instead of ringing metallic. The
  diffusion's output also goes out (early part, 0.35). Size and pre-delay glide (80 ms),
  so turning them while playing does not click. All wet it stays 4-6 dB under the dry
  strings from a small room to a 30 s cathedral. Allocated once for the largest size
  (about 1 MB at 48 kHz), 1.3 % of a core per instance (release; linear interpolation
  in the diffusers, third-order in the drifting tail).
- **Convolution** (`gscore-guitar::convolver`): an own FFT and partitioned overlap-save in
  three stages (partitions of 64, 1024 and 8192 samples): 64 samples of lag, and long
  tails cheap. The two large stages are one block later and spread their frame (a
  resumable FFT, the multiply-add in slices every 16 samples) over that block; done all
  at once, a frame took 1.3-1.6 ms inside one 64-sample block (1.33 ms of audio) and long
  rooms stuttered (maintainer, Voxengo IRs). Measured per track, release: a 4 s stereo hall
  about 3 % of a core, worst block 0.13 ms; a 0.2 s body about 1 %; the computed reverb
  0.1 %. The dry signal is delayed by the lag so a mix does not comb-filter.
- **Impulse responses:** WAV, 16/24/32-bit PCM or 32/64-bit float, up to two channels,
  read defensively, capped at 6 s, scaled to unit energy, resampled linearly to the
  engine's rate. No responses ship with the program (licenses); the user loads their own.
- **Real time:** a new block or file prepares the track's chain on the synth's own thread
  (which knows the device rate; a 6 s stereo room needs about 9 MB) and swaps it into the
  callback with its knob values; the old one is freed on that thread. Knob values go
  straight to the callback, so tails are not cut while a knob turns. A tail counts as over
  after 0.5 s of silence. WAV export uses the same chains.
- **Per track** (2026-11-06, see Tones): the engine keeps a string model and a chain per
  track (`gscore-audio::chains::TrackTones`, room for 64 tracks made with the engine), by
  the song's track index, which a one-track beat excerpt keeps; the kind's model is the
  fallback. Playback remembers what each track was given and sends only what differs
  (a model, a new chain, or knob values). Export applies the tracks' engine choices too
  (it used to apply only the global switch).
- **Longer (or shorter) rooms** (`ImpulseResponse::lengthened`, committed 2026-11-06): the
  decay time is measured from the energy decay curve (fitted -5 to -25 dB); the recording
  keeps its start under an envelope that turns its decay into the new one, and where it
  fades out a diffuse noise tail coloured by the late response carries it on, darker as it
  goes, down to -80 dB, at most 16 s. Deterministic; 30-400 ms to compute per room. The
  Room block's *Length* knob sets the factor (0.5-4). Because it changes the response
  itself, not a value the audio thread can take, the room is built again when the knob is
  let go (a click or an arrow key applies at once), not on every step of a drag.
- **Browser:** the worklet's synthesizer gets the string models, the chains, the buses
  and the drum parts as `gscore_audio::SoundMessage` bytes (`sound_wire.rs`; an impulse
  response travels as its samples) and prepares a chain itself. No file dialog for
  impulse responses there.
- **Not yet:** A
  preset's tone is local to this machine (the settings file): it does not travel with the
  song, and the impulse responses it names are absolute paths. The tones set for presets
  are kept per machine, which is what the maintainer wants for a personal library.

## Tones (maintainer's decisions, 2026-11-06 and 2026-11-07)

- **A tone** is what a modelled track sounds like: what plays it (MIDI or PM synthesis,
  the kind of string), the sound of its strings and its effect chain. Called *Tone* in
  the program, so it is not mistaken for the track's *preset* (its General MIDI program).
- **A tone belongs to the track preset, not to the track** (maintainer, 2026-11-07). The Sound
  chain window edits the tone of the shown track's preset: every track with that preset,
  in every song, plays it from then on. This is what fixes the maintainer's first report
  (dialing in a 30: Distortion Guitar track changed a 29: Overdriven Guitar track, since
  both are electric strings): 29 and 30 are different presets, so they have different
  tones.
- **Kept locally, in the settings** (`preset_tones`, by General MIDI program, with the
  kind of string it was dialed in on). Switching the tone row back to **Built-in**
  forgets the preset's tone; its kind of string's default from the settings plays again.
  The maintainer's library became the first four: *Natural Steel 1* for 27 Clean Guitar (so
  that preset plays steel strings), *Muted Overdriven Guitar* for 28 Muted Guitar,
  *Metal Guitar 1* for 30 Distortion Guitar and *Clean Bass 1* for 33 Fingered Bass.
- **Saved tones:** the user can save a tone under a name (their library, in our format)
  and give it to any preset, in any song.
- **Not in the song file:** a preset's tone stays this machine's (settings file), so the
  songs of a band that all use GuitarScore keep their own sounds without carrying data
  Guitar Pro would drop, and the tones work for every song at once. The price: a tone
  does not travel with a song, and the impulse responses it names are absolute paths.
  (This replaces the earlier idea of keeping a tone per track inside the GP7 file.)

## Faust

Faust (faust.grame.fr, GRAME) is a functional language for signal processing that
compiles to C++, Rust, WebAssembly and others (`faust -lang rust` gives plain Rust with
no runtime). Its `physmodels.lib` (mainly Romain Michon) has complete guitars
(`pm.guitar`, `pm.nylonGuitar`, `pm.elecGuitar`) and building blocks. The online IDE
(faustide.grame.fr) plays them in the browser with nothing to install:

```faust
import("stdfaust.lib");
process = pm.elecGuitar_ui_MIDI <: _,_;
```

Plan: use Faust to prototype and to find the sound quickly; the final engine is
hand-written Rust (full control over technique changes during a note, our lint rules).
**Check the licenses of the Faust libraries before any generated code goes into the
repository** (section 2: no GPL code without an maintainer decision; flag LGPL). The Faust
compiler itself is only a tool and is not shipped.

## Steps

0. **Playback sequence with strings and techniques** (shared with M18).
1. **Minimal string engine:** exact tuning, loss filter, dispersion; bends, slides,
   hammer-ons, palm mute, let ring, harmonics. Expressive but still synthetic. Bass
   guitar comes almost for free.
2. **Electric guitar:** pickup position, simple amp (waveshaping) and cabinet impulse
   response. First point where it can match RSE for rock and metal.
3. **Acoustic guitar:** commuted synthesis body, string coupling, two vibration
   directions, better attack. The long stretch toward Strum quality.
4. **Feel:** strum timing, noises, humanizing.
5. Later: amp captures (Neural Amp Modeler format, MIT; captures on ToneHunt, licenses
   per capture), more models (12-string, baritone).

## Evaluation

- A few short reference passages (single notes, chords, strums, each technique), recorded
  by the maintainer or rendered from Strum and RSE for private comparison only (never
  committed). How the maintainer records them (DI, the amp modeller, pickup and microphones on
  the acoustic) and the tabs played along to: `docs/reference-recordings.md`
  (2026-11-17).
- Each step is judged by ear against them by the maintainer, plus spectrum and decay plots.
- Tests: deterministic rendering (same input, same samples), golden checks on pitch
  (fundamental within a few cents), decay times, bend targets, silence after damping, no
  NaN or clipping, no allocation in `render`, `panic_hunt` over random parameters.

## Reading

- Julius O. Smith, *Physical Audio Signal Processing*, free at
  ccrma.stanford.edu/~jos/pasp/ (plucked strings, commuted synthesis). Start here.
- Karplus and Strong, "Digital Synthesis of Plucked-String and Drum Timbres", Computer
  Music Journal, 1983.
- Jaffe and Smith, "Extensions of the Karplus-Strong Plucked-String Algorithm", Computer
  Music Journal, 1983 (tuning, pick position, dynamics).
- Karjalainen, Välimäki and Tolonen, "Plucked-String Models: From the Karplus-Strong
  Algorithm to Digital Waveguides and Beyond", Computer Music Journal, 1998 (the best
  overview).
- Välimäki et al., "Physical Modeling of Plucked String Instruments with Application to
  Real-Time Sound Synthesis", Journal of the Audio Engineering Society, 1996.
- Stefan Bilbao, *Numerical Sound Synthesis* (finite differences; background).
- Faust documentation and `physmodels.lib` reference at faust.grame.fr.
