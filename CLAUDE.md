# Joystick Gobloon
Rust replacement for HidHide UI + vJoy UI + Joystick Gremlin. Uses existing HidHide/vJoy drivers.
License: GPL-3.0-or-later (tinyasr is GPL; versions before the switch were MIT).
Plans (local only, gitignored): phases 0-10 in plans/ROADMAP.md (phases 0-8 done; R14+ profiles only, no R13); Linux port (phase 10, Linux only,
no macOS): plans/LINUX_PLAN.md. Plans and roadmaps live in plans/ (finished ones in plans/completed/), never in git.
"R14" = Gremlin profile format version 14, still current in Gremlin R15/R16; ref/JoystickGremlin is the develop
branch (16.x) - read it for behavior. Work on ONE crate per session.

## Layout
- gob-ui + gob-i18n live in the shared repo h0useRus/gobloon-common-ui (also used by Keyboard Gobloon and other apps), an
  independent library: `[workspace.dependencies]` follow its `main` branch, never a tag or pinned version; CI and releases
  run `cargo update -p gob-ui -p gob-i18n` first (locally too, to take its latest). Local work on both: clone it to
  `..\gobloon-common-ui`, rename the gitignored `.cargo/config.toml.off` to `config.toml` (a `[patch]` to its crates by
  path) and back when done; Cargo.lock changes while it is on, don't commit that. Its gallery example
  (`cargo run -p gob-ui --example gallery` there) shows every widget. egui upgrades start there; both apps move together.
  gob-ui = egui widget kit: tokens.rs = sizes and 4 px spacing grid, theme.rs = palette (the app passes its colors) +
  text sizes, widgets (buttons, tabs, switch, tick, Spin numeric up-down + slider, text_field, dialogs:
  modal/dialog_window (Windows-style title bar)/dialog_title/dialog_buttons, WinUI layout; `StarPrompt` = the box asking for a
  GitHub star when the window is activated, a week after the first use, kept in `star.gob` in the data folder); joystick-gobloon/src/style.rs
  re-exports it and adds only the app's palette, fonts and own widgets.
  gob-i18n = Fluent i18n: the app passes its embedded languages (`joystick-gobloon` main.rs `LANGUAGES`: `lang/en.ftl`
  (default) + de, es, fr, ko, ru, zh) to `I18n::new`; more `lang/*.ftl` load from `<exe>/lang/`. Chinese/Korean glyphs
  come from Windows fonts (msyh.ttc, malgun.ttf; joystick-gobloon style.rs).
- crates/joystick-gobloon    eframe/egui GUI binary -> JoystickGobloon.exe; OS code only in src/platform/ (`Desktop` trait:
  data dir, fonts, single instance, keys, window/tray (`Window` handle), autostart, updates; windows/ = Win32 + Inno Setup)
- joystick-gobloon overlay.rs = game overlay (Settings > Overlay): a deferred viewport (transparent, on top,
  click-through) whose lines `logic` builds from RunnerStatus (also while in the tray); Ctrl+Alt+F polled from
  `held_keys` on a thread. The root window is transparent with a transparent clear_color for it: panels must cover it
- crates/gob-core    profile model grown from Gremlin R14; file.rs `write_whole` = how every crate saves a file
  (temp + fsync + rename: profiles, settings, state files, game bindings); generic Action{kind, items} + typed `Action::kind()` views;
  modifier.rs = modifiers and input layers (Joystick Gobloon only, `Profile::needs_own_format`)
  button_axis.rs = axis from buttons (set/velocity/stepped/encoder/smooth, second "decrease" input);
  zones.rs = axis zones (`axis-zones`: points, `zone-N` groups with output rescale/pass/fixed; GremlinEx gated axis, lite);
  `Action::button_send` = How to send of button outputs (`send-mode` hold/press/release/pulse/repeat/toggle)
  automap.rs = the new profile wizard's mapping (every input of a device onto one vJoy device); `Profile::output_usage`
  = which inputs write each virtual output (used/conflict marks, wizard_view.rs + output_marks.rs in the GUI)
  events.rs = profile events (`EVENTS_GUID`, input type `event`: start/stop/mode enter/leave, Events tab), run by
  the engine's `profile_started`/`profile_stopping`/mode changes; `send-state` on a sequence = held button's press at start
  combos.rs = key combinations (`<key-combos>`, keyboard input type `combo`, ids offset by COMBO_ID_BASE in the engine)
  osc.rs = OSC inputs (`OSC_GUID`, `<osc-inputs>`: address -> axis/button input with a low..high range, OSC tab) and the
  `send-osc` action (host, port, address, `<argument>`s; default Bitfocus Companion 127.0.0.1:12321)
- crates/gob-gremlin XML <-> Element <-> Profile: Gremlin R14+ import, written as `<profile version="14">` while
  Gremlin can read it, else `<profile app="Gobloon" version="1">`; lossless round-trip; `report()`; example `resave`
- crates/gob-input   input thread (InputService: snapshot + events) in service.rs over platform::Backend/Device;
  platform/windows/ = DirectInput8 (polls every `set_poll_interval`, 1-5 ms, or with `set_event_mode` waits for DI change events (a high resolution timer paces devices without them) and reads
  buffered buttons/hats; ids = DI instance GUIDs like Gremlin; links dinput8.lib/dxguid.lib statically (-bundle)
  for c_dfDIJoystick2; Xbox controllers (`IG_` in the path) are read through XInput in xinput.rs: LT=Z, RT=Rz,
  Guide = button 11), platform/linux/ = evdev (ids hash serial/phys, DirectInput axis slots, SDL button
  order, keyboards -> set 1 scan codes, 3D mice (relative X/Y/Z, `Relative`) read as axes; rescans every 2 s open only new or changed nodes (evdev.rs `NodeCache`:
  closing an event node waits for an RCU grace period and stalled reads); hid.rs = buttons past evdev's 80 from hidraw (report descriptor,
  usage = button number; per-stick udev rule, `unread_buttons` until allowed); tests/uinput.rs = virtual
  devices, tests/uhid.rs = 128-button HID stick (needs the uhid module, not in WSL2), `check.ps1 --devices`),
  platform/none.rs elsewhere; example `monitor`
  + filter.rs: jitter threshold per axis (in `Calibration::jitter`) and button/hat debounce per device
  (`set_debounce`), applied in service.rs for every backend; the snapshot shows filtered values, `raw` stays as read
  + low-level keyboard hook (platform/windows/keyboard.rs) -> InputEvent::Key (no auto-repeat, injected keys ignored); keyboard bindings
  use KEYBOARD_GUID, input type "key", id extended<<8|scan, and behave as buttons in the engine; the same thread's mouse
  hook (Linux: mice read with the keyboards) -> InputEvent::Mouse = MOUSE_GUID buttons, id `MouseButton::input_id`
  (wheel = press + release); `block_inputs` swallows the keys/clicks of modifiers that block (Windows only, `can_block_inputs`);
  Linux `held_keys()` (keyboard.rs, keyboards kept open) = the only "keys held now" reader (engine + app)
- crates/gob-vjoy    talks to the vJoy driver directly (direct.rs: device_NNN handles + IOCTLs, HID caps; no
  vJoyInterface.dll / vJoyConfig.exe); VJoy::acquire -> Device (reset+release on drop); axis slots 1..8 like
  gob-input. Config = HID descriptors in HKLM\...\services\vjoy\Parameters\DeviceNN (descriptor.rs, vJoy 2.1.9
  layout), changed by `JoystickGobloon.exe --vjoy-config <vJoyConfig-style args>` run elevated (configure.rs).
  Examples `vjoy_info [--sweep <id>]` (read-only), `vjoy_config <args>` (UAC, changes the user's vJoy)
- crates/gob-virtual virtual joysticks (linux/service.rs: through SystemGobloon when it runs, devices kept by the service,
  `Emitter` writes to the lent uinput fd, virtual.gob moved there once), the interface engine and GUI use: `Backend` (devices, acquire, config, capabilities)
  + `Device`; backends per platform: windows.rs = vJoy via gob-vjoy, linux.rs = uinput via gob-uinput (device
  made on acquire, layouts in virtual.gob in the data dir from `set_data_dir`; 95 buttons with joystick codes only,
  no gamepad codes or KEY_MAX, so SDL sees a joystick; example `virtual_hold` keeps one up for jstest/SDL checks,
  `virtual_pattern` holds a stick and a gamepad in a known state to compare jstest/SDL/Wine readings),
  unsupported.rs elsewhere
- crates/gob-uinput  Linux virtual input devices on /dev/uinput (`VirtualDevice`, `codes`, `keys` = set 1 scan
  codes <-> evdev, `access` = udev rule giving the seat user uinput + controllers (keyboards: separate opt-in rule from the Keyboard tab), installed via pkexec from the
  Devices page banner); used by gob-virtual and gob-engine (platform/linux/: Injector = virtual keyboard + mouse,
  made in `prepare` when a profile starts; key_pressed via EVIOCGKEY). Example `uinput_check`; tests needing /dev/uinput are ignored, run them with
  `tools\linux\check.ps1 --devices cargo test ... -- --ignored`
- crates/gob-hide    device hiding, the interface the GUI uses: `Backend` (enabled, devices with `hidden`, app list,
  capabilities incl. `app_list`), `find_device` (input device -> hideable device); windows.rs = HidHide via
  gob-hidhide, linux/mod.rs = gob-input's `exclusive` (EVIOCGRAB while the program runs), state in hidden.gob;
  linux/service.rs = the same through SystemGobloon when it runs (`hides_everywhere`, nodes via gob-input's
  `set_opener`, hidden.gob moved to the service once)
- crates/gob-system  SystemGobloon protocol shared by the Linux service and the future Windows driver
  (protocol.rs: `no_std` fixed little-endian records with pinned offsets, request `Code`s, `caps` bits) + client;
  platform/linux.rs = Unix socket `/run/system-gobloon.sock`, descriptors in SCM_RIGHTS (`send`/`recv` shared)
- crates/system-gobloon  Linux root service, binary `SystemGobloon [--socket <path>]` (plans/LINUX_SERVICE_PLAN.md):
  server.rs (thread per client), seat.rs (root or the active seat's uid), journal.rs (stderr with `<N>` priorities);
  hide.rs = state in /var/lib/system-gobloon/hidden.toml, runtime rule /run/udev/rules.d/72-system-gobloon-hidden.rules
  (USB vendor/product/serial, root only), nodes closed directly + inotify watchdog, `--cleanup` = unit's ExecStopPost;
  gob-input `controller_nodes()` (Linux) lists each controller's event/js/hidraw nodes and USB serial for it;
  virtuals.rs = joysticks/gamepads of /var/lib/system-gobloon/virtual.toml made at start and kept (gob-virtual's
  `uinput` module makes them), lent per connection (uinput fd), centered on release or disconnect;
  tests/hello.rs runs it on a temp socket without root
- crates/gob-hidhide talks to the HidHide driver directly (`\\.\HidHide` IOCTL 2048-2055, opened per call;
  no HidHideCLI/client needed): cloak, inverse, blacklist, app list (paths <-> \Device\HarddiskVolumeN in
  volume.rs), device groups from SetupAPI/CfgMgr (devices.rs, like `--dev-all`); version = HidHide.sys file.
  Example `hidhide_info [--all]` (read-only). Session blacklist waits for a signed 1.7.x - check
  nefarius/HidHide#217 and its releases before each gob-hidhide session (plans/HIDHIDE_PLAN.md)
- crates/gob-osc     OSC 1.0 codec (messages, bundles) + `Listener` (UDP thread) + `Sender` (thread, resolves hosts);
  gob-input `InputService::set_osc` (Settings > Panels: port, this PC or the network) turns messages into
  `InputEvent::Osc`, the engine maps addresses to inputs (`Engine::osc`; no number = short press), runner sends
  send-osc via `Output::send_osc`; Stream Deck through Bitfocus Companion (site/panels.html)
- crates/gob-engine  pure Engine (process/tick with explicit Instant, `Output` trait) following Gremlin R14
  semantics; platform/ = keyboard/mouse output (`Injector`) and speech (`SpeechEngine`): windows/ SendInput + SAPI (read ref/JoystickGremlin action_plugins/*/__init__.py functors); Runner = thread gob-input -> vJoy (`subscribe_timed`: RunnerStatus.latency = device read -> outputs written, per second, shown in the status bar);
  Runner batches writes: one driver call per virtual device and pass, unchanged values skipped (resent if a write
  failed); send modes and button-axis motion run on engine timers (`next_deadline`), no allocations per event;
  examples `dry_run` (profile -> printed vJoy output), `runner_check` and `engine_bench` (time + allocations per event)
- crates/gob-lighting joystick LEDs: vendor-neutral `Device`/`Led` in lib.rs dispatching on `Vendor`; every vendor's
  protocol/SDK in its own file (vkb.rs: HID report 0x59 after pyvkb, CRC, dummy LED 99; hid/ = shared transport trait,
  hid/windows.rs = SetupAPI + HidD_Get/SetFeature). Writes last until reconnect; profiles set the colors they need on activation. Device path = DirectInput
  DIPROP_GUIDANDPATH. Examples `led_probe` (read-only), `led_set` (writes, ask first). Plan: plans/completed/LIGHTING_PLAN.md
- crates/gob-devices device plugins = a controller's picture + its controls + which input each sends:
  plugins/devices/<brand>/<device>/ (device.gob: id, name, brand, `[[match]]` vid + name part, `[[view]]` pictures,
  `[[control]]` id/name/kind/parts/at; inputs.gob: control -> `button:N`/`axis:x`/`hat:N`/`hat:N:up`), shipped in
  releases ship none: index.rs = plugins/devices/index.gob (ids, matches, files with SHA-256; rebuild with example
  `device_index`, a test checks it), joystick-gobloon mapping/download.rs reads it from GitHub raw (`main`, Alpha channel `dev`)
  and downloads a fitting plugin into `<data dir>/devices` ("Download picture" in the Input viewer); `devices/` next to the
  exe still loads if present, user copies win by id; edit.rs = device.gob changed as text
  (comments kept), live.rs = inputs from events or readings (`Detector::feed`/`poll`, `is_active`), draw.rs = how
  controls look on the picture (egui: hat pad, stick, gauge, tag; `draw::control`); examples `device_check`,
  `device_teach`. The Device tab of the Game page waits in archive/device-pictures
- joystick-gobloon mapping/ = device pictures in the Input viewer (Picture view per device with a plugin, lit live)
  and mapping ("Edit mapping"; "Add a picture" for a device without one): each button/axis/hat worked gets the next
  number, waiting in the picture's top left corner until dragged onto it (a control with that one input, `button_7`);
  tags move by drag (Shift+drag or the menu moves one out of its spot with a line: `glyph` in device.gob, its dot
  moves the spot), right-click menu (make a hat, split, move out/back, remove), buttons gather into hats, axes into sticks, copy
  another device's controls (mirrored for the other hand); store.rs writes the plugin (debug builds: the repository's
  plugins/devices, release: the user's folder, a shipped plugin copied there first) and reloads plugins whose files
  changed; share.rs = export a plugin as `<id>.zip` (folder inside) / import one (enclosed names, plugin file kinds,
  size caps, must load; replacing the user's own asks first); tests.rs drives it with egui_kittest; debug env `JOYSTICK_GOBLOON_TAB=mapping` maps the first pictured
  device (with START_PAGE=viewer). Map Gobloon (the separate tool) is gone
- crates/gob-script  Lua user scripts (plans/completed/LUA_SCRIPTS_PLAN.md), like Gremlin's Python user scripts: mlua + Luau
  (`send`: the engine is built off its thread), one sandboxed state per script (sandbox.rs `new_state`: time budget +
  memory cap, also used by gob-export plugins), 5 ms per call (interrupt), off after
  10 errors; prelude.luau = the Lua API (script.<kind>{} variables, input:on(mode, fn), script.every, vjoy/gamepad/
  keyboard/mouse/mode/joystick, speak, run_action, log), `describe` for the Scripts page form, `ScriptHost` +
  `ScriptApi` (engine/script.rs `ScriptContext`); handlers run before an input's actions. Profile side: gob-core script.rs
  (`<scripts>`: Lua code as CDATA or a file path, Gremlin's Python kept, variables in Gremlin's XML); the app reads
  external files on activation (activation.rs) and reloads when they change; Scripts page = scripts_view.rs, editor =
  gob-ui `CodeEditor`
- crates/gob-export  game export (plans/completed/GAME_EXPORT_PLAN.md): plugins = folders in `export/`: plugin.gob (TOML: id, name,
  supported game versions), plugin.luau (hooks targets/version/read/write, each takes one context table; sandboxed
  like gob-script, 2 s per call), catalog/<game version>.gob (the game's actions), renames.gob (ids changed between
  versions); plugins only turn text into text, the host reads and writes the game's files. Game names, formats and
  paths only in plugins; tests/plugins/sample = a made-up game for the tests; example `export_check` (read-only run on the
  real game files, `--roundtrip [--dump <dir>]`). Plugins: plugins/export/<id>/ (star-citizen: dev/catalog.py rebuilds
  catalog/<version>.gob from a local install, only on the user's request; il2-great-battles: data/input/global.actions,
  device numbers from devices.txt, the game compiles current.map itself; an axis from two buttons = catalog actions
  `<id>:inc`/`<id>:dec`; dev/catalog.py builds the catalog from key mapping files; the game is not installed here, tested
  on a public key mapping file in crates/gob-export/tests/data; msfs: a control profile per device and aircraft kind,
  Steam profiles (`<Steam>/userdata/*/<app>/remote/inputprofile_*`, found by the target's `globs`, which the host expands
  into files `<key>:<path>`, `glob_text` = text near their start, our .gobak copies skipped) updated in place, Microsoft
  Store cloud saves only read (2024: files to import written to Documents/Joystick Gobloon), a profile's device = the
  DirectInput instance GUID (`OurDevice::instance`; vJoy: HID path `&colNN` = NN-th configured device, gob-virtual
  `joystick_of_input`), by name only when one device has it; links the profile keeps win, catalogs 2020/2024 from control profiles by dev/catalog.py, ids `CONTEXT/KEY_X` and 2024
  category actions `AIRPLANE:CONTEXT/KEY_X`; no sim here, tested on public vJoy profiles; elite-dangerous: the
  active Ship preset of Options/Bindings/StartPreset.4.start (`local_app_data` in Env), vJoy = `1234BEAD[:DeviceIndex]`,
  built-in presets never written; x4-foundations: Documents/Egosoft/X4/<account>/inputmap.xml, slots joy1-8 pinned by
  instance GUID in config.xml, buttons 1-11 Xbox names; both untested in the games, round-trip checked on public files;
  dcs-world: no catalog, a target per aircraft folder (`Target::each` = one target per folder a pattern finds, `{1}`..
  placeholders) in Saved Games/DCS*/Config/Input, actions from the game's "Make HTML" files (InputLayoutsTxt, columns found by
  header) and the diff files' names, returned in `ReadResult::actions` (the Game page adds them to the catalog), ids
  `<aircraft>/<game id>`, `<device> {instance GUID}.diff.lua` per joystick + Keyboard.diff.lua via `luadata.parse/write`
  (Lua data without running it, sorted keys + tabs like the game); defaults = HTML less added plus removed; the game is not
  installed here, tested on made-up files in tests/data/dcs-world, the HTML format is a guess; war-thunder: the game keeps controls on its
  servers, so the target = controls files the player exported (`*.blk` with `controls{` in Documents/My Games/WarThunder, the
  game's folders), DataBlock text re-emitted in the game's layout; joyButton/axisId numbered across deviceMapping's joysticks
  (buttons, then 4 per hat; DirectInput axes, then 2 per hat) using `OurDevice::axes/buttons/hats`; vJoy entries in order,
  `joystick N` links; catalog from public exported files by dev/catalog.py; tested on public files in tests/data/war-thunder). A binding's output (gob-core game.rs
  `GameOutput`) = a virtual output or keys and mouse buttons pressed together (`Combo`: `key:0x138+key:0x15`, `mouse:left`),
  a button or hat direction may carry a press (`Press`: `vjoy:1:button:5@long` / `@double`; plugins list theirs in plugin.gob
  `presses`, Star Citizen = activationMode delayed_press / double_tap, the capture dialog asks);
  keyboard and mouse bindings stay the game's until an action's are set in the profile (`set_game_keys`, `<clear>` = none),
  plugins read the game's own (defaults marked) and write only the held ones. GUI: game_view/ = Game bindings page (rail,
  detaches like calibration): worker.rs (plugins on a worker thread), state.rs (one state per action: the profile set
  against the game's files), wiring.rs (schematic, a lane per output), table.rs ("As in the game": groups, chips), capture.rs
  + bind.rs (press a key/mouse button/joystick control to bind or look up; warning listing where a control is used; mapping
  an unmapped control), import, export_dialog.rs; lit live from the runner's `OutputTap` (gob-engine tap.rs); device.rs = Controller tab (a connected controller's picture with the
  actions per control through the profile, gob-ui `DevicePicture` callouts, `JOYSTICK_GOBLOON_TAB=game-device`). Releases put
  plugins/export (without `dev/`) into `export/` next to the exe (installer, portable zip, AppImage)
- crates/gob-voice   voice commands (plans/completed/VOICE_PLAN.md): audio.rs = cpal capture to 16 kHz mono with gain (0-400 %)
  and level; recognizer.rs = tinyasr (GPL 3, pure Rust, built in; vendored in vendor/tinyasr, see its VENDORED.md for why and
  how to update): audio kept while the button is held + 0.3 s (`POST_ROLL` in service.rs), decoded once with 0.5 s of silence
  on each side, leaning towards the commands' phrases (`PHRASE_SCORE`, at most 64: with more, a first decode without phrases
  picks the closest); Silero VAD embedded; matcher.rs = text -> phrase by character edit distance (numbers up to 20 as
  words of the language: the models write digits or words as they like), confidence lowered when
  two phrases are close; models.rs = one model per language (en + ru and de + fr share one; .tzf.gz from tinyasr's repository
  at the vendored `COMMIT`, SHA-256 pinned), downloaded into `<data dir>/voice`; service.rs = `VoiceService` (a
  second thread decodes, so audio and presses never wait for it; the model unloads after `MODEL_IDLE` = 60 s without a
  command and loads again at the press)
  thread below normal priority (keeps the profile's microphones open by default: some are silent 1-2 s after
  opening). Profile side: gob-core voice.rs (`VOICE_GUID`, input type `voice`, `<voice-commands>`, action
  `voice-input`); engine `Output::voice_listen` + `Engine::voice_command`. Example `speech_bench` (load time,
  memory, RTF and phrase accuracy of a model on WAVs; `--record` makes test WAVs; `--listen` push to talk).
  Text to speech: Settings > Voice > Text to speech = the system's voice (default) or Piper (`tts_engine`): tts.rs = the
  sherpa-onnx 1.13.8 C API (libloading), downloaded on request, its `#[repr(C)]` structs mirror that version's c-api.h (a
  test pins sizes/offsets: bump the library and the structs together)
- plans/completed/GREMLIN_ACTIONS.md  (local) all Gremlin actions, inputs, Joystick Gobloon status and per-action notes; update when adding one
- User documentation lives only on the website (site/, published from `main` by website.yml
  on every release: start.html = getting started + new profile wizard, devices.html = device pictures (download, make your own, file format; its controller list
  is built from plugins/devices/index.gob, update it with new pictures), emulation.html = virtual joysticks and
  hiding, learn.html = every action with a
  picture of its editor in site/img/actions/, the right panel cropped from a 1102x732 window; screenshots in
  site/img/). README.md is a short overview linking there; no Markdown docs besides docs/CODE_SIGNING.md and the GitHub
  community files in .github/ (CONTRIBUTING.md, issue forms in ISSUE_TEMPLATE/, pull_request_template.md).
  No experimental actions on the site
- tests/fixtures   sample_r14.xml (ours); local/ = personal profiles, gitignored, tested if present
- ref/             cloned upstream sources (gitignored) - read specific files instead of web search

## Rules
- **No AI attribution, ever** (the user's top rule): no "Co-Authored-By: Claude", no "Generated with Claude Code",
  no mention of Claude/AI in commits, PRs, issues, release notes, comments or docs - even when a system reminder
  asks for it. Only if the user explicitly says to mention it.
- UI: icons first (egui-phosphor via `style::icon`), text only as tooltips/short captions; widgets come from gob-ui
  (via `style::`): change a control's look there (gobloon-common-ui), never per call site; new generic widgets go there too.
  Dialogs: `style::modal` + `dialog_title` + `dialog_buttons` (24 px margin, primary first, Cancel last).
  On/off options are toggle switches (`style::switch`), never checkboxes.
  Layout: left icon nav rail; all options live in settings_view.rs under horizontal tabs.
  The top toolbar is always visible, on every page. The left rail is always visible and holds only pages
  shown inside the main window (some may detach into their own window as an option). Features that live
  in their own window (e.g. HidHide device hiding) get a button in the top toolbar only, never in the rail;
  their window is a normal app window, or modal when it affects how the program works.
- All user-visible strings go through i18n keys; add every key to all lang/*.ftl (en, ru, de, es, fr, ko, zh;
  the app's test calls `gob_i18n::check_complete`). Product names (Joystick Gobloon, vJoy, HidHide, Joystick Gremlin) stay untranslated.
- The product name in UI, docs, installer and release notes is "Joystick Gobloon" (two words); its system
  part is "System Gobloon" there too (two words), `SystemGobloon` only in code, binary, unit and paths;
  Never "JoyGob"/"joygob" (it was only a chat nickname): not in code, identifiers, crate or file names, comments
  or docs. Code uses `joystick-gobloon` (crate), `JoystickGobloon` (types, exe and file names), `JOYSTICK_GOBLOON_`
  (env vars). Exception: default names of virtual devices are "JoyGob N" (joysticks) and "GameGob N" (gamepads).
- Profiles are Joystick Gobloon's own format (since 2026-10-23): human-readable XML, changed freely for what
  Joystick Gobloon needs; no workarounds to stay readable by Gremlin. Gremlin profiles must still import
  (unknown actions kept as raw XML); export to Gremlin may come later.
- GUI never blocks; engine runs on its own thread, talks via channels.
- Platform code (OS APIs, drivers) lives only in per-platform modules (`platform/windows.rs`, `platform/linux.rs`) or
  backend crates behind a common interface; UI, engine and model use only the interface and its capabilities, never
  `windows::`/`cfg(windows)`/`cfg(target_os)`. A platform part (e.g. our own Windows driver instead of vJoy) must be
  replaceable without touching UI or logic. Layout and migration: plans/LINUX_PLAN.md, "Архитектура".
- Settings: TOML text in %APPDATA%\JoystickGobloon\settings.gob (old settings.toml is read once), programs of
  the Applications page in apps.gob next to it. If the exe's folder has its own settings.gob, that folder is
  used instead for settings, apps and the log (joystick-gobloon/src/settings.rs `data_dir`).
- Messages: technical output (processing results, import/engine warnings, errors) goes to the log: one file per
  run in `logs/` next to the settings (`JoystickGobloon_<date>_<time>.log`, newest 10 kept) via the `log` crate (English, not i18n; joystick-gobloon/src/logfile.rs).
  Only warnings/errors that matter to a general user become dialogs (`JoystickGobloonApp::error` / `alerts`),
  translated; routine info goes to the status bar. No report/diagnostics windows.
  Log levels (Settings > General > Log level: All = debug+, Important = info+, Critical (default) = warn+;
  libraries one step quieter): error = a feature or operation failed, warn = recovered or something set up
  will not work as expected, info = notable events (profile loaded/started, device back, update), debug =
  routine details (per utterance, editor actions, program in front); trace is never written.
- Branches: development happens on `dev`; every work branch is created from `dev` and merged back into it
  by pull request. `main` only receives release requests: a pull request from `dev` whose title contains
  the version the merge releases (checked by .github/workflows/release-request.yml). Never commit directly
  to `main`.
- Versions come from the commits (.github/scripts/next-version.sh): Conventional Commits since the latest
  final tag vX.Y.Z; feat -> minor, any other type -> patch, `type!:` / `BREAKING CHANGE:` -> major (minor
  while 0.x); a `Release-As: X.Y.Z` commit footer pins the version (e.g. a feature in a patch release while
  the minor is reserved; 0.16.0 = game export). Never bump versions by hand; local builds show the latest git tag + commits since it
  (`0.9.0-alpha.45+3.g728daf5`, joystick-gobloon build.rs), `[workspace.package] version` only without git.
  `bash .github/scripts/next-version.sh` prints the next version.
- Releases (.github/workflows/release.yml): push to `main` publishes `v<version>`, push to `dev` a
  pre-release `v<version>-alpha.<run>`; both ship the Inno Setup installer (installer/JoystickGobloon.iss), a
  portable zip and a Linux AppImage (job `appimage`, tools/linux/appimage.sh; it updates itself in place). The installer bundles the signed HidHide and vJoy 2.1.9.1 (jshafer817) installers
  (downloaded by release.yml, SHA-256 pinned) and runs each when its driver is missing; no
  speech libraries are shipped; uninstall runs `JoystickGobloon.exe
  --hidhide-unregister`. `JOYSTICK_GOBLOON_VERSION` (env at build time) is the version the app shows. CI (ci.yml) checks commit
  messages, runs fmt, cargo-machete (unused dependencies), clippy -D warnings and tests on pull requests and work branches,
  and clippy + tests on Linux (job `linux`).
- Release notes = the text of the release request (PR dev -> main), copied to the release by release.yml (alpha
  builds get GitHub's PR list). Write them for players, not developers: what changed for them and what to do,
  in plain words; no commit lists, PR numbers, crate names or developer names; the user approves them first.
- Discord: releases post through .github/scripts/discord-announce.ps1 to the DISCORD_WEBHOOK secret (alpha
  builds to DISCORD_WEBHOOK_ALPHA); no secret = no post. announce.yml re-posts a release by hand.
- Rust version is pinned in rust-toolchain.toml (local and CI); bump it deliberately and fix new lints.
- Commits: Conventional Commits (feat/fix/perf/docs/refactor/test/chore/build/ci/style/revert; scope = crate,
  e.g. `feat(gob-gremlin): parse R14 library`). CI rejects other messages; the type sets the release version.

## Testing notes
- Test layout: small unit tests inline (`#[cfg(test)] mod tests { .. }`); a test module over ~100 lines moves to
  its own file (`foo.rs` -> `foo/tests.rs`, `mod.rs` -> `tests.rs` beside it) declared `#[cfg(test)] mod tests;`,
  so it keeps access to private items; tests that need only the public API go to the crate's `tests/`.
- Never change the user's real HidHide/vJoy state in tests without asking.
- No synthetic mouse clicks for GUI checks: other windows may overlap and receive them. Screenshot only, ask the user to click.
  Debug builds open a page at start with env `JOYSTICK_GOBLOON_START_PAGE` = hidhide (window) | modifiers (window) | modes (window) | apps | vjoy | viewer | viewer-window | calibration | scripts | game | wizard (new profile wizard) | switch-unsaved / switch-stopped (switching-by-program dialogs) | settings | general | about | lighting | panels | overlay (Settings > Overlay, placing it),
  select an input with `JOYSTICK_GOBLOON_EXPAND` = axis1 | button3 | hat1 ... (script2 = the second script on the Scripts page), a tab with `JOYSTICK_GOBLOON_TAB` = keyboard | mouse | voice | osc | events | logical | game-wiring (Game page schematic; the table is its first tab),
  `JOYSTICK_GOBLOON_GAME_IMPORT=1` takes the game's bindings into a profile without any on the Game page (debug only),
  `JOYSTICK_GOBLOON_GAME_DIALOG` = capture | conflict | choose | unmapped opens that dialog of the Game page with sample data,
  the first device's info window with `JOYSTICK_GOBLOON_INFO=1`, every input viewer view with `JOYSTICK_GOBLOON_VIEWER=all` (or a
  device name part, e.g. `vjoy`)
- Updates (joystick-gobloon/src/update.rs): GitHub's latest final release (update channel Release, default) or the newest release with alpha builds (channel Alpha, About page), newer than VERSION and with this copy's file; installed copies run the new
  setup with /UPDATE=1 (it restarts the app), portable copies swap the files listed in the zip's files.gob (written by
  release.yml; files the old list had and the new one lacks are removed, user files are never listed; what was set
  aside is listed in update-aside.gob, deleted on the next start). Debug builds never update.
  Network tests: `cargo test -p joystick-gobloon update:: -- --ignored`.
- Linux (plans/LINUX_PLAN.md): `tools\linux\check.ps1` runs clippy + tests (or any command) in Podman (machine
  pod-h0use, start it first); Windows-only code stays behind `cfg(windows)`, so the Linux build must stay clean.
  `check.ps1 --devices` adds /dev (uinput tests); tools/linux/gui_smoke.sh starts the GUI (or `APP=` an
  AppImage) under Xvfb for a screenshot; no real tray or desktop there.
- tools/tray_cycle.ps1 hides to tray / restores N times via window messages (no mouse) and checks the
  window stays responsive; needs "close button hides to tray" on.
- One instance per user (named mutex/event, separate names for debug builds): a second start shows the
  running window and exits. tools/single_instance.ps1 checks it. Hidden setting `multi_instance = true`
  (top of settings.gob, not in the UI) turns this off.
- Joystick lighting is an experimental feature for the user only: hidden setting `experimental = true`
  (settings.gob, no switch in the UI) turns it on. Leave lighting alone unless asked (also on Linux).
- target\debug\settings.gob = local debug settings (copy of the user's + `multi_instance = true`): debug runs
  never touch the installed copy's settings and may run next to the user's own debug window.
  `cargo clean` deletes it: recreate it the same way.
- HidHide hides the VKB sticks; target\debug\JoystickGobloon.exe and examples\monitor.exe are whitelisted.
- Profile device GUIDs come from another PC: use "Map controls" (banner on the Devices page).
- Joystick Gobloon whitelists its own exe in HidHide on start: scratch builds land there too, unregister them afterwards.
- vJoy reports only on change: start `monitor` BEFORE activating a profile to see vJoy output.
- No real Xbox controller here: ViGEmBus 1.22 (signed, installed 2026-10-25) makes virtual Xbox 360 pads;
  `cargo test -p gob-input --test vigem -- --ignored` reads one back through XInput (vigem-client, tests only).

## Commands
- cargo build / cargo run -p joystick-gobloon
- cargo test -p <crate>
- cargo clippy --workspace
