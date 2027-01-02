# Recordings and videos

Play a song along with a real recording, and watch a YouTube video in time with it.

[How it works](#how-it-works) · [Sync a recording](#sync-a-recording) · [Correct it](#correct-the-sync) ·
[Add a video](#add-a-youtube-video) · [Good to know](#good-to-know)

## How it works

- **Recording:** a marker for each bar says when that bar is played in the recording. The score
  follows the markers, so it speeds up and slows down with the band.
- **Video:** it follows the recording. One matching moment is enough to place it.

So sync the recording first, then the video.

## Sync a recording

1. Choose **File › Sync Audio… › Link Audio…** and pick the recording.
2. Wait a moment. GuitarScore listens and places every bar by itself.
3. Press `Space` to play.
4. To see the markers, show the **sync strip** with the waveform button above the tracks (6).

![The sync strip with a marker for each bar, and the rows for audio and video](../media/manual/sync-strip.png)

| | Control | Does |
|---|---|---|
| 1 | **Hear** | Recording, video or score, also two of them together |
| 2 | **Add sync point** | Places a bar at a time you choose |
| 3 | **Sync automatically** | Places the bars again, around those you placed |
| 4 | **Steady tempo** | For a band that played to a click |
| 5 | **Tuning fork** | Transposes the recording, not the score |
| 6 | **Show or hide** | The strip (green when the audio is there) and the video |

**Blue** markers were placed by GuitarScore, **red** ones by you. The **Audio** and **Video** rows
have their own volume, mute and solo.

The **stomp box** on the Audio row opens the recording's own effects, such as an EQ to make room for
your guitar. The file itself is not changed.

## Correct the sync

| What is off | Do this |
|---|---|
| **One bar** | Zoom in and drag its marker |
| **A passage** | Drag one or two bars to the right place, then **Sync automatically** |
| **Everything** | **Clear Sync Points**, place a bar or two, then **Sync automatically** |

For fine work, click the waveform and use the keyboard:

| Key | Does |
|---|---|
| `←` `→` | Previous or next marker |
| `Alt+←` `Alt+→` | Moves the marker by 10 ms, with `Shift` by 100 ms |
| `Enter` | Makes the bar a sync point, or no longer one |

## Add a YouTube video

1. Sync a recording as above.
2. Choose **File › Sync Audio… › Link YouTube Video…** and paste the link.
3. Click **Sync Video…** in the strip.
4. Find a moment you can name, such as the first beat of the solo.
5. Enter its **bar** and **beat**, then click **Sync**.

<img src="../media/manual/sync-video.png" width="560" alt="The Sync Video window: the picture, buttons for single frames, and the bar and beat of this frame">

- **−1** and **+1** move by a single frame, **−1 s** and **+1 s** by a second.
- The video always follows the score. Searching in it does not move the score.

**No video on Linux?** Install the packages listed under
[Installation](../../README.md#linux).

## Good to know

- The song stores where the recording is, not the recording itself. If the file has moved, the strip
  asks for it and the markers stay.
- **File › Sync Audio… › Save the Audio in the File**, or the page with a wave in the sync strip, puts the recording into the song's file: it then
  plays on any computer, also in Guitar Pro 8. MP3, Ogg and M4A are kept as they are; WAV, AIFF and
  FLAC are compressed. The tip of both says how much larger the file gets. *(In the browser nothing is compressed.)*
- A song shared as a link keeps the video and the markers, but not the recording.
- Without a recording or video being heard or shown, the score plays at its written tempo.
- Recordings can be up to 30 minutes long: WAV, AIFF, FLAC, MP3, Ogg, Opus or M4A.
