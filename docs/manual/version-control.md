# Version control

Keep your songs in Git or Subversion and see what changed as tablature, not as "binary files differ".
Desktop app only.

[What it looks like](#what-it-looks-like) · [Set up Git](#set-up-git) · [Work with Git](#work-with-git) ·
[Subversion](#subversion) · [TortoiseSVN](#tortoisesvn)

## What it looks like

### Compare two versions

**Open it in the app**

1. Open the newer version of the song.
2. Choose **File › Compare with…** and pick the older one.

**Open it from Git:** `git difftool`, after the [setup](#set-up-git).

![Two versions of a riff compared, with the changed notes in red and green](../media/manual/compare.png)

- Removed notes are red, new ones green.
- Click a change on the right, or press `F8` for the next one.
- The play buttons let you hear both versions.

### Merge two versions

**Open it in the app**

1. Compare the two versions as above.
2. Click **Merge…** at the top.
3. Choose how:

   | Button | Use it when |
   |---|---|
   | **With the original version…** | You have the file both versions started from. You only decide where both changed the same place. |
   | **Two versions only** | You don't have it. You decide every difference. |

**Open it from Git:** `git mergetool`, when a merge [has a conflict](#if-a-merge-has-a-conflict).

![A merge where the version named Theirs is chosen for one beat](../media/manual/merge.png)

- Tick **Mine** or **Theirs** for each conflict on the right.
- **Result** shows how it will be.
- **Save merged file** writes the song.

## Set up Git

1. Add a file `.gitattributes` to your repository:

   ```gitattributes
   *.gp diff=gscore merge=gscore
   ```

2. Run these commands once in the repository:

   ```bash
   # Readable changes in the terminal
   git config diff.gscore.textconv "gscore-cli diff-text"

   # Compare in the app
   git config diff.tool gscore
   git config difftool.prompt false
   git config difftool.gscore.cmd 'guitarscore --diff "$LOCAL" "$REMOTE"'

   # Merge by itself, and decide conflicts in the app
   git config merge.gscore.driver "gscore-cli merge %O %A %B -o %A --path %P --no-backup"
   git config merge.tool gscore
   git config mergetool.prompt false
   git config mergetool.gscore.cmd 'guitarscore --merge-tool "$BASE" "$REMOTE" "$LOCAL" "$MERGED"'
   ```

If `guitarscore` or `gscore-cli` is not found, write its full path.

## Work with Git

| You want to | Command |
|---|---|
| See your changes in the terminal | `git diff` |
| See them in the app | `git difftool` |
| Compare with an older version | `git difftool HEAD~3 -- song.gp` |
| Read a song's history | `git log -p song.gp` |
| Merge a branch | `git merge other-branch` |

`git diff` shows the changed beats and the tablature:

```diff
-  beat 4&: eighth note: string 3 fret 5
+  beat 4&: eighth note: string 3 fret 7
   E |----------------------------||
   B |--------------3-------------||
-  G |--------2--------2--4--5----||
+  G |--------2--------2--4--7----||
```

### If a merge has a conflict

1. Run `git mergetool`. The [merge window](#merge-two-versions) opens.
2. Decide each conflict, click **Save merged file** and close the app.
3. Run `git commit`.

Until you decide, your own version stays in the file, so the song always opens.

## Subversion

```bash
svn diff --force --diff-cmd gscore-cli song.gp
```

`--force` is needed because Subversion treats `.gp` files as binary.

## TortoiseSVN

In **Settings › External Programs**, open **Diff Viewer** or **Merge Tool**, choose **Advanced…** and
add `.gp` with this command:

| For | Command |
|---|---|
| Diff Viewer | `"C:\path\to\guitarscore.exe" %base %mine --labels %bname %yname` |
| Merge Tool | `"C:\path\to\guitarscore.exe" --merge-tool %base %theirs %mine %merged` |

Every option is described in the [technical notes](../diff.md).
