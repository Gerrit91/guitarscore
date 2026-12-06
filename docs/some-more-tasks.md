Couple of things about audio sync and video integration need improvement (sorted by priority):

- [ ] It should be possible to drag and move hand-setted sync markers as well. The only difference to automatically set sync markers is that they cannot be pushed away by others.
- [ ] Probably we change the functionality of the "add sync marker" icon a bit: It should not depend on the "audio-playback only" sync mode. Instead, it opens a dialogue where to add a sync marker: Pin bar "x" (guess what bar it is but a user can also change the number here) to <current audio playhead> / <audio second xyz>. What do you think? I think it makes it an easier process to understand
  - [ ] When working on this we should also reconsider what happens when someone pins a bar to a place where other sync markers are in between, like: There's a sync marker at bar 7, users pins sync marker for bar 8 after automatically-created sync marker of bar 10 --> The bar 9 and 10 sync markers should be moved after the new sync marker for bar 8. The same goes the other way round: Sync marker at bar 7, user pins bar 8 to a place before sync marker 5 --> sync markers 5, 6 and 7 are moved before the newly set sync marker for bar 8. Does this feel logical to you? 
- [ ] It would be good if an added video would get a track in the grid panel with mute, solo and volume (before the master track). Same goes for the Audio for which we currently put the waveform on the master tack. We can free the master track again and give the audio an own, dedicated track with own mute, solo and volume. A user can then mix the sounds together if he wants to. 
  - [ ] Not sure if we should maintain the constraint for the new tracks that we made in the sync panel, which is either the audio track or the video audio can be played back. Maybe for sync purposes it's not so bad if the can both sound together?
- [ ] For importing audio we should offer an option to store the audio path relative to the guitar tab: this allows storing tabs in SVN along with some audio tracks and it will work on any computer to find the audio on load
- [ ] We should not always push a notification when a user presses "sync automatically". For importing an initial audio this notification is fine but during the sync process it seems unnecessary.
- [ ] Can we maybe move the "show video" icon from the sync panel icon bar into the grid panel icon bar to the right of the "show or hide sync strip" icon: background is that users may open the file with an associated video and they cannot directly hide the video window. Also we want the sync panel to be related mainly to audio and not to video.
  - [ ] However, adding the "Video sync marker" from the video panel additionally to the right-click context menu on the waveform (where you set sync markers for audio) would be a good addition in my opinion. This is greyed out when no video is linked.
- [ ] If you disable audio in the sync panel through the "enable icon", it would be great if the audio waveform would not disappear but just the panel would be darkened (greyed out but waveform still visible) and unclickable 
- [ ] Maybe it would be cool if there were alternative youtube videos to set as the video source
  - Background: People create backing tracks for practicing individual instruments. With that everyone in the band could choose the sync source that suits their needs. What do you think about this idea?

Then, more general ideas for improvement, which I found while I was practicing:

- [ ] When I hold shift and then click on the score to make selection, the selection will not be made (probably regression of GTK migration?), instead it select the clicked beat and from there the mouse draws the selection without holding shift
  - [ ] Write a test that this cannot happen anymore
- [ ] There should be a right-click menu on tabs: Save tab (if changes are there), Save As, save all, close this tab, close others, close to the right.
  - [ ] on an empty space in the tab bar: New, open, save all, close all
  - [ ] save all should also be carried into the file menu
  - [ ] Dragging tabs should allow reordering them
- [ ] When switching into screen view (vertical), the score does not take up the space and shows more bars per line, instead it just stretches the existing bars. This view mode is for large screens, so it would be good to make use of it. Guitar pro in this mode, in comparison, shows the first 8 bars in one line on my 4k screen.
- [ ] When you type a note into the score and close the app through the X icon on the window bar and then re-open the app does not show the recovery journal (at least when I run xtask gui, but maybe it's a general issue)
  - [ ] When you kill the application with the one note edit the recovery journal shows: When you say restore it opens the same score in a tab, now there are two tabs having opened the same file? 
- [ ] When you open the notifications video while having video playback, the video disappears and starts to stutter
- [ ] Can we somehow make the app updates replace themselves? Otherwise downloading, unpacking and moving things around is so cumbersome every time...
- [ ] The transposition +/- icons should be switched, + at the top, - at the bottom
- [ ] Clicking on "check this version" does nothing when no new version is there: This should go into the notification window, as well as when an update is available
- [ ] For some reason the tuner does not work in WASM
  - [ ] The score sheet preview is also not working in WASM
- [ ] When you start the application and start play back too fast, it pushes a notification: "playback: the synthesizer is not keeping up"... this is fine in general, but when loading something on startup this should be indicated by a spinner or progress bar, e.g. in the bottom bar, at the left of the opened file name. it should disappear one loading has finished.
- [ ] I got this weird error message when trying to save a new song, no idea what it means, we need to make this clearer: Some of the song cannot be kept Guitar Pro 7 (.gp) has no place for: • track 3: pan Some(64) became Some(105) • track 3: reverb Some(43) became Some(11)
- [ ] "New section" seems to be missing in the bar menu, also the shortcut shift+insert does not work
  - [ ] Here is the list of official shortcuts of GP8, please make a suggestion of what we could carry over to our app, but do not apply these changes yet, make a list of suggestions: https://support.guitar-pro.com/hc/en-us/articles/360001646978-GP8-List-of-keyboard-shortcuts 
- [ ] We potentially have an issue with the web version and updates: On my Windows desktop I am only able to view version 4.1 of the app despite there being a newer version, even shift reload does not load the new version from the server, this should work at least
  - [ ] I think we have a dedicated update check now for the web, I hope this will work in the future
- [ ] Double-clicking the loudness db in the grid panel tracks should allow typing in the value (like in the mixer)
- [ ] Double-clicking the volume slider handle in the grid panel tracks should reset the slider to 0db
- [ ] A next bigger task would be, write a planning document (M28): Allow configuring real audio inputs to feed the guitar into the tuner (make it a real tuner) and allow playing the guitar through our sound chains
