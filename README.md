<p align="center">
  <img src="assets/icon/JoystickGobloon.svg" width="140" alt="Joystick Gobloon logo">
</p>

<h1 align="center">Joystick Gobloon</h1>

<p align="center">
  <b>Device hiding, virtual joysticks and input mapping for Windows and Linux — in one app.</b>
</p>

<p align="center">
  <a href="https://github.com/h0useRus/JoystickGobloon/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/h0useRus/JoystickGobloon?label=release"></a>
  <a href="https://github.com/h0useRus/JoystickGobloon/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/h0useRus/JoystickGobloon/ci.yml?branch=dev&label=CI"></a>
  <img alt="Windows 10 / 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4">
  <img alt="Linux" src="https://img.shields.io/badge/Linux-AppImage-FCC624">
  <a href="https://discord.gg/8cd9APqwG4"><img alt="Discord" src="https://img.shields.io/badge/Discord-join-5865F2?logo=discord&logoColor=white"></a>
  <a href="LICENSE"><img alt="GPL-3.0 license" src="https://img.shields.io/badge/license-GPL--3.0-green"></a>
</p>

<p align="center">
  <a href="https://h0userus.github.io/joystick-gobloon/"><b>Website</b></a> ·
  <a href="https://github.com/h0useRus/JoystickGobloon/releases/latest"><b>Download</b></a> ·
  <a href="https://h0userus.github.io/joystick-gobloon/learn.html"><b>Documentation</b></a> ·
  <a href="https://h0userus.github.io/joystick-gobloon/emulation.html"><b>Virtual devices and hiding</b></a> ·
  <a href="https://discord.gg/8cd9APqwG4"><b>Discord</b></a>
</p>

<p align="center">
  <img src="https://h0userus.github.io/joystick-gobloon/img/vjoy.png" width="860" alt="vJoy page: device tabs, the device editor and the output tester">
</p>

---

HOTAS players usually run three tools side by side: [HidHide](https://github.com/nefarius/HidHide) to hide the
physical sticks from games, [vJoy](https://github.com/jshafer817/vJoy) for virtual joysticks, and
[Joystick Gremlin](https://github.com/WhiteMagic/JoystickGremlin) to map one to the other. **Joystick Gobloon**
replaces all three user interfaces with one fast, native app written in Rust. It talks to the drivers directly,
imports Joystick Gremlin profiles and keeps the workflow you know.

## Features

- **Opens Joystick Gremlin profiles** (R14 and later) without losing anything; **Map controls** matches a profile
  made on another PC to your devices.
- **Every Gremlin action** — map to vJoy, response curves, tempo, double tap, chain, macros, keyboard and mouse
  output, merge and split axis, conditions, sounds, text to speech and more — plus modes, undo / redo.
- **Axis from buttons** (throttle on two buttons, trim on an encoder, detents in steps) and button outputs that
  hold, pulse, repeat or toggle.
- **New profile wizard**: name the profile, pick the virtual joystick each stick maps to, and every axis, button
  and hat is mapped at once.
- **Modifiers and layers**: hold M1, M2 or both and the same button or axis does something else.
- **Virtual joysticks and gamepads** configured right in the app; profiles remember the ones they use, and the
  tester shows which outputs the profile uses and where two inputs fight over one.
- **Device hiding** with one click on a stick's eye, so games see only the virtual devices.
- **Game bindings**: read a game's joystick bindings and write the profile's straight into the game's own
  settings files, with a backup ([supported games](https://h0userus.github.io/joystick-gobloon/game.html)).
- **Device pictures**: your stick, throttle or pedals on screen with every control lighting up; pictures for VKB,
  VIRPIL, Honeycomb, Logitech, MOZA and Thrustmaster controllers download with one click, or make your own from a photo
  ([how](https://h0userus.github.io/joystick-gobloon/devices.html)).
- **Profile per program**: the profile and mode switch by themselves when a game comes to the front.
- **Game overlay**: mode, layer, the action just run, latency and voice status on top of the game.
- **Voice commands**: hold a push-to-talk button and say a phrase; recognized offline on your PC
  ([how](https://h0userus.github.io/joystick-gobloon/voice.html)).
- **Stream Deck and touch panels**: keys and faders sent over OSC (Stream Deck through Bitfocus Companion) work
  like joystick buttons and axes, and profiles can send the mode back to the keys
  ([how](https://h0userus.github.io/joystick-gobloon/panels.html)).
- **Lua scripts**: your own logic next to the actions, like Joystick Gremlin's user scripts, sandboxed
  ([how](https://h0userus.github.io/joystick-gobloon/scripts.html)).
- **Input viewer and calibration**, with a jitter filter for worn axes and debounce for bouncing buttons; tray
  icon, light and dark theme that follow the system, seven languages.

| | Windows 10 / 11 | Linux |
| --- | --- | --- |
| Package | Installer (with the drivers) or portable zip, self-updating | AppImage, self-updating |
| Virtual devices | vJoy joysticks | uinput joysticks and Xbox-style gamepads |
| Device hiding | HidHide, for every program | System Gobloon, for every program (or exclusive reading while the app runs) |

Everything else — every action with a picture of its editor, Windows and Linux differences, the FAQ — is on the
[website](https://h0userus.github.io/joystick-gobloon/).

## Getting started

**Windows 10 / 11 (x64):** download the installer from the
[latest release](https://github.com/h0useRus/JoystickGobloon/releases/latest) (or the portable zip). It installs the
signed **HidHide** and **vJoy 2.1.9.1** drivers when they are missing. Import your Joystick Gremlin profile (use
**Map controls** on the Devices page if it was made on another PC) or start one with the **wizard** (the wand
button), hide your sticks and press **Activate** (▶).

**Linux (x86_64):** download `JoystickGobloon-<version>-x86_64.AppImage`, make it executable (Properties →
Executable as Program, or `chmod +x`) and start it. Click **Install** on the System Gobloon banner and enter your
password once, then import your profile or use the wizard as above.

Code signing through SignPath is being set up ([code signing policy](docs/CODE_SIGNING.md)); until then Windows
SmartScreen may warn on the first start: *More info → Run anyway*.

> **Status:** 1.0 — stable. Bugs and ideas are welcome in [issues](https://github.com/h0useRus/JoystickGobloon/issues)
> and on [Discord](https://discord.gg/8cd9APqwG4).

## Building from source

Rust is pinned in [`rust-toolchain.toml`](rust-toolchain.toml).

```sh
cargo run -p joystick-gobloon        # debug build
cargo test --workspace
```

## Contributing

Bug reports, ideas, controller pictures, translations and code are all welcome. The
[contribution guide](.github/CONTRIBUTING.md) explains how, in a few minutes, and most of it needs no programming.

## Credits

Built on [HidHide](https://github.com/nefarius/HidHide) by Benjamin Höglinger-Stelzer (Nefarius),
[vJoy](https://github.com/shauleiz/vJoy) by Shaul Eizikovich (signed 2.1.9.1 build by
[Justin Shafer](https://github.com/jshafer817/vJoy)) and
[Joystick Gremlin](https://github.com/WhiteMagic/JoystickGremlin) by Lionel Ott.
Voice commands are recognized by [tinyasr](https://github.com/dkaraush/tinyasr) by dkaraush.
Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org)
([code signing policy](docs/CODE_SIGNING.md)).

## License

[GNU GPL 3.0](LICENSE) or later. Parts by others: [third-party notices](assets/THIRD-PARTY-NOTICES.txt).
