# Contributing to Joystick Gobloon

Thanks for wanting to help! Joystick Gobloon is made for players, and most of what makes it better comes from
players: a bug report with a log, a picture of a controller, a translation, a game's bindings file, or code.
You don't need to be a programmer for most of it.

**Quick links:** [Website and docs](https://h0userus.github.io/joystick-gobloon/) ·
[Discord](https://discord.gg/8cd9APqwG4) · [Issues](https://github.com/h0useRus/JoystickGobloon/issues) ·
[Discussions](https://github.com/h0useRus/JoystickGobloon/discussions)

## Ways to help

| You'd like to… | Do this |
| --- | --- |
| Ask how something works | [Discord](https://discord.gg/8cd9APqwG4) is the fastest; the [docs](https://h0userus.github.io/joystick-gobloon/learn.html) may already have it |
| Report a bug | [New issue → Something doesn't work](https://github.com/h0useRus/JoystickGobloon/issues/new/choose); attach the log |
| Suggest a feature | [New issue → Idea](https://github.com/h0useRus/JoystickGobloon/issues/new/choose), or a discussion if it needs talking through |
| Add your controller's picture | Make it in the app ([how](https://h0userus.github.io/joystick-gobloon/devices.html)), then share the `.zip` in a [Device picture](https://github.com/h0useRus/JoystickGobloon/issues/new/choose) issue |
| Help with a game's bindings | Attach the game's bindings file in a [Game bindings](https://github.com/h0useRus/JoystickGobloon/issues/new/choose) issue |
| Translate | See [Translations](#translations) below |
| Write code | Read on |

Alpha builds come out on every change, so a fix usually reaches you within a day. To try them: Settings → About →
update channel **Alpha**.

## A good bug report

The two things that help most:

1. **The log.** Settings → General → Log level → **All**, make the problem happen once more, then attach
   the newest file from the `logs` folder (one file per run, named by date and time; the last 10 are kept).
   That folder is next to the settings: `%APPDATA%\JoystickGobloon` on Windows,
   `~/.config/JoystickGobloon` on Linux, or next to the program for a portable copy.
2. **The profile** (`.xml`) if the problem is about a profile.

Plus the version (Settings → About) and the steps. That's usually enough to find the cause without questions back
and forth.

## Translations

The app's texts are [Fluent](https://projectfluent.org/) files in [`lang/`](../lang), one per language
(`en.ftl` is the original). To fix a translation, edit the file and open a pull request, or post the corrected
lines in an issue if Git is not your thing.

A new language: copy `en.ftl` to `<code>.ftl` (e.g. `pl.ftl`), translate the text after each `=`, and keep the
keys and `{ $placeholders }` as they are. To try it without building, put a `lang` folder with your file next to
`JoystickGobloon.exe` and pick it in Settings. Product names (Joystick Gobloon, vJoy, HidHide, Joystick Gremlin)
stay untranslated.

## Code

### Getting started

Joystick Gobloon is written in Rust with [egui](https://github.com/emilk/egui). The Rust version is pinned in
[`rust-toolchain.toml`](../rust-toolchain.toml); `rustup` installs it on the first build.

```sh
git clone https://github.com/h0useRus/JoystickGobloon
cd JoystickGobloon
git switch dev
cargo run -p joystick-gobloon
```

- **Windows 10/11:** Visual Studio Build Tools (C++ workload). vJoy and HidHide (the release installer puts both
  in) are needed to try virtual joysticks and hiding, not to build.
- **Linux:** the system libraries the CI uses, e.g. on Debian/Ubuntu:
  `sudo apt install pkg-config libasound2-dev libgtk-3-dev libxdo-dev libayatana-appindicator3-dev libudev-dev libssl-dev libxkbcommon-dev libwayland-dev`

> Debug builds keep their own settings: put a `settings.gob` next to `target/debug/JoystickGobloon.exe` (an empty
> file is fine) so your build never touches the settings of the copy you play with.

### Where things are

The workspace is split into crates by job; each library crate describes itself at the top of its `lib.rs`.

| Crate | What it does |
| --- | --- |
| `joystick-gobloon` | The app: every page, dialog and setting (egui) |
| `gob-core` | The profile model: inputs, actions, modes |
| `gob-gremlin` | Reading and writing profiles (XML), Joystick Gremlin import |
| `gob-engine` | Turns input into output while a profile runs, on its own thread |
| `gob-input` | Reads controllers and the keyboard (DirectInput/XInput on Windows, evdev on Linux) |
| `gob-virtual`, `gob-vjoy`, `gob-uinput` | Virtual joysticks and gamepads (vJoy on Windows, uinput on Linux) |
| `gob-hide`, `gob-hidhide` | Hiding devices from games (HidHide on Windows, System Gobloon on Linux) |
| `gob-devices` | Controller pictures; the pictures themselves are in [`plugins/devices`](../plugins/devices) |
| `gob-export` | Game bindings; one plugin per game in [`plugins/export`](../plugins/export) |
| `gob-script`, `gob-voice`, `gob-osc` | Lua scripts, voice commands, Stream Deck and panels over OSC |
| `system-gobloon`, `gob-system` | System Gobloon, the Linux service, and the protocol it speaks |

Joystick Gremlin is the reference for how actions behave: when in doubt, Joystick Gobloon does what Gremlin does.

### How we write it

A few rules keep the app consistent. Reviews will point them out, so don't worry about getting them all right the
first time.

- **System code stays in its corner.** Windows and Linux code lives only in `platform/` modules or the backend
  crates. Pages, the engine and the profile model use the shared interfaces and never `cfg(windows)`.
- **The window never freezes.** Anything slow (devices, files, network, the engine) runs on its own thread and
  talks to the window through channels.
- **Every text is translated.** No text in the code: add a key to every `lang/*.ftl` file (English text is fine
  in the other languages, say so in the pull request). A test checks that all files have all keys.
- **Icons first.** Buttons are icons with a tooltip. Controls come from the shared widget kit
  ([gobloon-common-ui](https://github.com/h0useRus/gobloon-common-ui)), so a look changes in one place. On/off
  options are switches, never checkboxes. All options live on the Settings page.
- **Errors go to the log, not to dialogs.** Technical messages are written to the log in English. Only problems a
  player has to act on become a (translated) dialog; routine news goes to the status bar.
- **Tests:** small ones next to the code in `#[cfg(test)] mod tests`, bigger ones in their own file. Tests never
  change the real vJoy or HidHide setup.
- **The website is the manual.** If players see or do something differently, update the page in [`site/`](../site)
  in the same pull request. There are no other docs to keep.

### Before you open a pull request

Run what CI runs:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

CI does the same on Windows and Linux for every pull request, so if you only have one system, CI covers the other.

### Branches, commits, releases

- Work happens on **`dev`**. Branch off `dev` and open the pull request into `dev`. `main` only receives
  releases.
- **Commit messages** follow [Conventional Commits](https://www.conventionalcommits.org/):
  `type(scope): summary`, with the crate as the scope, e.g. `fix(gob-engine): curve applied before the vJoy output`.
  Types: `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `build`, `ci`, `chore`, `style`, `revert`. CI checks
  this, because the version comes from the commits: `feat` makes a minor release, everything else a patch.
  No need to bump any version by hand.
- Add `Fixes #123` at the end of the message when the commit fixes an issue; it closes when the fix is released.
- Every merge into `dev` publishes an alpha build. A release is a pull request from `dev` into `main`, made by the
  maintainer, with release notes written for players.

Small fixes can go straight into a pull request. For bigger changes (a new action, a new page, a change to the
profile format), please open an issue or discussion first, so we can agree on the way before you spend an evening
on it.

## Device pictures and game plugins in Git

You don't need Git for these (an issue with the `.zip` or file is perfect), but if you prefer a pull request:

- **Device pictures:** add the folder under `plugins/devices/<brand>/<device>/`, then run
  `cargo run -p gob-devices --example device_index` to update the list of pictures (a test checks it).
  Use only photos you took or are allowed to share.
- **Game plugins:** each game is a folder in `plugins/export/<game>/` (`plugin.gob`, `plugin.luau` and the
  game's action catalog). Look at an existing one to start; the `export_check` example in `gob-export` runs a
  plugin on your real game files without changing them.

## Be kind

Be friendly and patient, assume good intent, and remember that everyone here does this in their free time.
Harassment or insults are not tolerated; the maintainer may remove them and block the account.

## Security

Found a security problem (for example in System Gobloon, which runs as root on Linux)? Please don't open a public
issue: use [Report a vulnerability](https://github.com/h0useRus/JoystickGobloon/security/advisories/new) instead.
