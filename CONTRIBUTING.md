# Contributing

Bug reports, ideas and pull requests are welcome.

## Report a bug

[Open an issue](https://github.com/Gerrit91/guitarscore/issues) with:

1. What you did, what happened and what you expected
2. The song, if you may share it
3. The log from **Help › Show app logs…** (it names the files you opened)

## Build it

1. Install Rust with [rustup](https://rustup.rs).
2. On Linux, install the development files:

   | Distribution | Command |
   |---|---|
   | Arch | `sudo pacman -S alsa-lib gtk4 webkitgtk-6.0` |
   | Ubuntu | `sudo apt install libasound2-dev pkg-config libgtk-4-dev libwebkitgtk-6.0-dev` |

3. Download the sounds and start the app:

   ```bash
   cargo xtask sounds drum-kits soundfonts/FluidR3_GM.sf2
   cargo gui testdata/basic/ornaments.gp
   ```

## Change it

1. Work on a branch.
2. Add a test for what you change.
3. Run `cargo xtask ci`. It checks formatting, lints, tests and the layers.
4. Open a pull request.

## Find your way

| Crate | Job |
|---|---|
| `gscore-gp`, `gscore-io` | Read and write files |
| `gscore-model` | The song and its checked edits |
| `gscore-layout` | Notes to pages |
| `gscore-play`, `gscore-audio` | Playback and sound |
| `gscore-edit` | Commands, undo, shortcuts |
| `gscore-app`, `gscore-cli` | The app and the command line tool |

**Going deeper:** [project rules](AGENTS.md) · [architecture](docs/architecture.md) ·
[development notes](docs/development.md) · [browser version](docs/web.md) ·
[open work](docs/milestones/README.md)
