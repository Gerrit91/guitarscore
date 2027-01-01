# Settings and help

## Audio

**Settings › Audio I/O**

| Setting | For |
|---|---|
| **Output › Output device** | Speakers, headphones or interface; used from the next play |
| **Input** | The tuner and your own instrument; **Test input** checks the level |
| **MIDI** | A MIDI keyboard or guitar, and [your own amp](sound.md#switching-your-own-amp) |
| **Output › Choose SoundFont…** | Another General MIDI sound set (`.sf2`) |
| **Output › Plugins (CLAP, VST3)** | Turning plugins on, adding folders |

## Updates

*Desktop only.* **Help › Check for updates…** finds new versions and, where possible, installs them.
Songs and settings are not touched, and a version that crashes at its first start is undone.

Copies from a package manager are updated there.

## When something goes wrong

1. Look at the **bell** in the toolbar: errors and warnings are kept there.
2. Open **Help › Show app logs…** and press **Copy**.
3. Paste it into a [bug report](https://github.com/Gerrit91/guitarscore/issues). The log names the
   files you opened, so read it first.

| System | Log folder |
|---|---|
| Linux | `~/.local/state/guitarscore/logs` |
| Windows | `%LOCALAPPDATA%\guitarscore\logs` |
| macOS | `~/Library/Logs/guitarscore` |
