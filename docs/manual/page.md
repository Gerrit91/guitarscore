# Page and print

## Arrange the lines

The **layout manager** gives each section its own rules. Click its tile at the top
of the edit palette, or choose **Views and layouts…** under the eye in the toolbar.

![The layout manager: four bars per line in the whole song, two in the solo](../media/manual/layout-manager.png)

1. Choose what to lay out on the left: all tracks or a single one.
2. Set the rules for the **whole song**.
3. **Add a section** that needs something else, such as a dense solo.

The score changes at once. With the rules above, the solo gets two bars per line and the rest four:

<img src="../media/manual/layout-page.png" width="420" alt="The resulting page, with four bars per line in verse and chorus and two in the solo">


| Setting | Effect |
|---|---|
| **Bars per line** | Automatic, or a fixed number |
| **Even grid** | Every bar equally wide |
| **Section start** | Flows on, new line or new page |
| **Last line** | What happens to leftover bars |

Every track and every combination of tracks can have its own layout. The **Song** tab at the right
has the layout of the view shown, too: choose the view there, then its bars per line.
An orange sign marks a section whose notes are too close together.

### Why not line breaks?

In Guitar Pro you set line breaks, or a number of bars per line. That fixes one result, and it stops
fitting when the song changes:

| | Line breaks | Rules for each section |
|---|---|---|
| **You add a bar** | It takes a bar from the next line, and so on to the end of the song | Only the lines of that section change |
| **You change the paper size** | Half-empty lines | The lines are worked out again |
| **You wonder why a line ends there** | Nothing on the page tells you | The section's row in the table does |

It is like headings and paragraphs in a text: they stay right through every edit, line breaks set by
hand don't.

**Still in your hands**

- **One line looks wrong?** In [design mode](#move-signs-by-hand), give that line a bar more or fewer.
- **Opened a Guitar Pro song with lines you like?** A button above the table takes them over.
- **Going back to Guitar Pro?** It does not know these rules and shows the song with its own lines.

## Move signs by hand

`Ctrl+Alt+D`, or its tile at the top of the edit palette, turns **design mode** on and off. It ends
step entry, and step entry ends it.

![Design mode, with handles above the beats and a moved text in orange](../media/manual/design-mode.png)

| You see | You can |
|---|---|
| **Blue triangle** | Drag it to move a beat or barline |
| **Blue frame** | Drag the sign, or click it and use the arrow keys |
| **Orange frame** | A moved sign. Double-click or right-click to put it back |
| **+** and **−** at the end of a line | Give this line a bar more or fewer |
| **Arrow** above them | Reset the layout of this line |

## Page settings

**Settings › Page layout** has the paper, bar numbers, header and footer, tablature stems and
**Chord diagrams at the top of the score** and **Show chord diagrams with the chord names**. They are
saved with the song.

**Spacing and font** there is yours and applies to every song:

| Setting | Effect |
|---|---|
| **Note spacing** | How much room the notes get, in seven steps. Lines with a fixed number of bars stay as they are |
| **Music font** | How the notation looks |

Header and footer fill in `%TITLE%`, `%ARTIST%`, `%PAGE%` and `%PAGES%`.

## Print

`Ctrl+P` prints the tracks shown.

| System | What opens |
|---|---|
| Linux, macOS | A preview with printer, pages and pages per sheet |
| Windows | The PDF in your PDF viewer |
| Browser | The browser's print window, or the share sheet on a phone |
