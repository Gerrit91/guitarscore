# Sound

[Tones](#tones) · [Effects](#effects) · [Drums](#drums) · [Mixer](#mixer) ·
[Changes during a song](#changes-during-a-song) · [Your own instrument](#your-own-instrument) ·
[Plugins](#plugins) · [Hardware effects](#hardware-effects) ·
[Switching your own amp](#switching-your-own-amp)

## Tones

Click a **tone preset** in the track panel. While the song plays, point at the loudspeaker
on the right of one to hear it before you choose.

## Effects

The pedal icon beside a track's **M** and **S** opens its sound chain.

<img src="../media/manual/sound-chain.png" width="560" alt="A sound chain: strings, drive, amp and cabinet">

| To | Do |
|---|---|
| Add an effect | Click a **+** |
| Change its controls | Click it |
| Replace it | Click it again |
| Reorder | Drag it |
| Bypass, copy, remove | Right-click it |
| Keep the sound for other songs | **Save as…** |

**Played by** chooses what makes the sound:

| Choice | Sound |
|---|---|
| **PM** | Modelled guitar or bass strings |
| **MIDI** | The SoundFont |
| **MIDI out** | An external synthesizer |
| **Plugin** | A plugin instrument |

**Good order:** Gate → Wah → Pitch → Drive → Amp → Cab → Delay → Reverb. An Amp needs a Cab after it.

**Pitch:** *Smooth* sounds best in playback, *Live* reacts faster when you play through it.

## Drums

| Choice | Sound |
|---|---|
| **Samples** | Recorded rock or jazz kit, each with mixes |
| **MIDI** | The SoundFont's kits |

**Humanize** varies timing and strength. At 0 the kit plays exactly as written.

## Mixer

`F3` switches the grid to the mixer.

![The mixer](../media/manual/mixer.png)

- **Reverb, Chorus, Comp** on a strip send the track to a shared effect, whose strip is on the right.
- The **Send** block in a chain sets those sends for one sound only.
- Click a level to type it.

## Changes during a song

| To change | Do |
|---|---|
| The sound | Give the track two sounds, right-click a beat, **Add automation point** |
| Volume, pan | Right-click the track in the grid and add an automation lane |
| Tempo | The same on the **Master** row |

Double-click a lane to unfold it, then drag its points. `Ctrl` places them between beats.

## Your own instrument

*Desktop only.* Click the loudspeaker on a guitar or bass track to play through its effects.

1. Choose your input in **Settings › Audio I/O › Input**.
2. Start quietly, and use headphones with a microphone.
3. If it crackles, raise **Monitor output buffer**; if it feels late, lower it.

## Plugins

*Desktop only.* Turn on **Plugins (CLAP, VST3)** in **Settings › Audio I/O**. Then:

- **Effects** are added as a Plugin block in any chain.
- **Instruments** are chosen under **Played by › Plugin**.

A plugin that crashes is bypassed, and the song goes on. **Restart** brings it back.

## Hardware effects

*Desktop only.* The **External** tab of a Send block uses a pedal connected to an audio interface with
more than two outputs.

1. Connect the pedal from output 3 or higher to an input. Turn direct monitoring off.
2. Choose both channels in the block.
3. Press **Measure** to line up the delay.

On Linux, choose the interface's **Pro Audio** profile if only two outputs appear. Exports leave the
pedal out.

## Switching your own amp

*Desktop only.* The song can switch an amp, a modeller or a pedalboard over MIDI while you play along.

1. Choose it under **Settings › Audio I/O › MIDI**.
2. Press `A` for the sound automation, and click a change's **MIDI messages**.

| To | Do |
|---|---|
| Switch together with a sound | Add messages to that sound |
| Switch without changing the sound | Choose **MIDI only** as the change's sound |
| Try the messages | **Send now** |

Two small lights at the bottom right blink with each MIDI message, the left one for what comes in, the
right one for what goes out. Point at one for details, such as the last message sent to your device.

*PC* chooses a preset, *CC* sets one value. Each message has its own channel, so several devices can share
one port. Playback that starts in the middle of a song
sends what belongs there first.
