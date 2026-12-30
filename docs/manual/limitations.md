# Known limitations

What does not work yet, or not as you might expect.

[Everywhere](#everywhere) · [In the browser](#in-the-browser) · [On the desktop](#on-the-desktop)

## Everywhere

| Topic | Limitation |
|---|---|
| **Guitar sound** | Some steel and electric notes still have audible flaws in pitch, buzz or balance |
| **Starting mid-note** | A long note is not heard when playback starts in the middle of it |
| **Crowded music** | Signs can touch in very full bars. Move them in [design mode](page.md#move-signs-by-hand) |
| **Recording** | Notes can be entered with a MIDI instrument step by step, not in real time |
| **MusicXML** | At most four voices per staff are read |
| **Guitar Pro** | See [Coming from Guitar Pro](guitar-pro.md#what-is-missing) |

## In the browser

| Not available | Instead |
|---|---|
| Audio export, comparing songs | Use the desktop app |
| Plugins, MIDI devices, your own SoundFont or cabinet files | Use the desktop app |
| Playing your instrument through a track | The tuner works; for playing, use the desktop app |
| Saving over the same file | Each save downloads a new copy |

**Also good to know**

- Changing a tone while the song plays can cause a short dropout.
- After a crash, up to the last second of editing can be missing.

## On the desktop

| Topic | Limitation |
|---|---|
| **macOS** | Plugins and videos have not been tested on a Mac |
| **Signing** | Windows and macOS warn at the first start, see [Installation](../../README.md#installation) |
| **Windows printing** | Opens the PDF in your PDF viewer, to print from there |
| **Your own cabinets and rooms** | The song stores only where the WAV file is, so it is missing on another computer |
| **Hardware effects** | Tested with simulated interfaces only. Not heard in exports |

Something else? Please [report it](https://github.com/Gerrit91/guitarscore/issues), ideally with a file
that shows it.
