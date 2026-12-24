# AGENTS.md — MacroPad

## What this is

MacroPad is a desktop launcher pad for Windows and macOS, inspired by the Elgato
Stream Deck. Starting it opens a small floating panel of pressable keys that
launch installed applications and control system audio; its icon in the system
tray hides the panel and brings it back.

The UI must look like a physical device: matte dark body, keys recessed in their
sockets, coloured icons, a key that sinks when pressed. The reference is a
photograph of a Stream Deck, not a terminal or a flat web page.

## Stack

- **Core**: Rust. All logic lives here (configuration, actions, audio, launching).
- **UI**: static HTML, CSS and JavaScript in `ui/`. No bundler and no Node are
  required to build, so the Mac can compile with Rust alone.
- **Shell**: Tauri 2 (`src-tauri/`). WebView2 on Windows, WKWebView on macOS.
- **Config**: one TOML file with key/value pairs. It must stay readable and
  editable by hand.

## Layout

| Path          | Purpose                                                     |
| ------------- | ----------------------------------------------------------- |
| `ui/`         | Panel UI (HTML, CSS, JS). Presentation only, no business logic. |
| `src-tauri/`  | Rust core: Tauri commands, platform code, unit tests.        |
| `scripts/`    | Versioning and helper scripts.                                |
| `VERSION`     | Current version. The single source of truth.                 |
| `memory.md`   | Decisions and requirements agreed with the owner.            |

## Versioning (mandatory)

The version is the build time in Argentina (UTC-3), formatted `yyyy.MMdd.HHmm`
(for example `2026.1216.1430`).

- Run `pwsh scripts/bump-version.ps1` **before every commit**. Never invent or
  hand-edit a version.
- The number must be visible in the running app: the panel footer, the tray
  tooltip and `macropad --version`.
- Cargo and Tauri need a semantic version, which forbids leading zeros. The
  script writes the same numbers without them (`2026.0105.0703` becomes
  `2026.105.703`) into `Cargo.toml` and `tauri.conf.json`. Only `VERSION` holds
  the format above.
- The owner checks this number to know which build is under test.

## Tabs

1. **Principal** — audio: volume 0–10, mute, current output.
   A Bluetooth headset microphone that Windows left disconnected is listed
   and gets connected when chosen or tested.
   Home shows its keys under the tabs, then the display; its enhancer row holds a volume slider and a mute button
   beside the boost, and they drive whichever output is in use.
2. **Internet** — browsers and web apps.
3. **Sistema** — system applications, depending on the OS.
4. **Macros** — sequences of actions (later stage).
5. **Config** — key editor laid out like the Stream Deck software: the panels on
   top (the chosen one is renamed there), its keys as they sit on the pad, and an
   inspector for the chosen key (action, title, address, star, lock, test, close
   app, clear, move or copy to another panel). A double click on a key opens it.

The tabs sit in two rows of six: Home, Favorites, Internet, System, Macros and
the first custom tab, then the other five custom tabs and Config last of all.
The six custom tabs
(`custom1`..`custom6`, 5x5 keys each, like every key tab; Home has 5x2) show "Panel 7".."Panel 12" until named.
Every tab but Config and Favorites (which wears a yellow star) can be renamed
(at most 16 characters); the names are kept
in `[tab_names]` of the config, and an empty name restores the default.

Every key is configurable. A key shows the application icon with its name below.
The panel stays on top of other windows; a key that opens a program, file,
folder or link on this computer puts it away to the tray so that window shows.
A key that opens a program (`.exe`, a shortcut to one, a Mac `.app`) has a
power button that closes it if it is open, on the computer that runs it: here,
or the other computer over SSH for a program of the other system.
A link or shortcut dropped on a tab button goes to that panel's first empty key,
and the panel is shown. A key dragged onto another panel's tab (or its chip in
Config) moves to that panel's first empty key.

## Configuration

Stored in the OS app-data folder (`%APPDATA%\MacroPad` on Windows,
`~/Library/Application Support/MacroPad` on macOS). Extracted icons are saved as
PNG files next to it under `icons/`.

## Sync between computers

A key with a YouTube channel address is named after the channel (read from
its page) unless the owner gave it a title.

The layout is shared through `config.json` in the owner's private GitHub
repository `macropad-sync` (contents API, token from `gh auth token`; the app
stores no secret). Each app pushes a local change within seconds and reads the
repository at start, when the panel opens and once a minute; the newest change
wins. Keys, stars, locks, tab names and theme travel; pictures, the enhancer and
the audio devices stay on each computer. A program key keeps one program per OS
(`other_os` in the config); on a computer without one it asks for it. Before a
shared layout replaces the local one, the config is copied to
`config.before-sync.toml`; `sync.json` remembers the last agreed version. A key
whose document (a picture, a PDF, an Office file) is kept on the other computer
copies it with `scp` (SSH host `mac` on Windows, `windows` on the Mac) and opens
it here; a program of the other system is started on that computer (`open` on the
Mac, a scheduled task in the owner's session on Windows). Keys made on the other
computer take the icon or thumbnail it made, read from its config and `icons/`
over `scp` at start and after a shared layout is taken. The
footer shows "Synced" or the reason it is not. Without a logged-in `gh`
(`gh auth login`) the app works as before.

## Working rules

- **Always test.** Every change ships with a passing check: `cargo test`,
  a command that proves the behaviour, or a screenshot of the UI.
- Keep logic out of the UI. The UI calls Tauri commands and renders their result.
- Platform code goes behind a trait with one implementation per OS, selected with
  `#[cfg(target_os)]`. Never scatter `cfg` through shared logic.
- Conventional commits only. No AI attribution or co-author lines in commits.
- Code, identifiers, comments and UI strings are in English.

## Commands

| Task                     | Command                                   |
| ------------------------ | ----------------------------------------- |
| Set the version          | `pwsh scripts/bump-version.ps1`           |
| Rust tests (this OS)     | `cargo test --manifest-path src-tauri/Cargo.toml` |
| Run the app in dev       | `cargo tauri dev`                         |
| Build the installer      | `cargo tauri build`                       |
| Build the Mac app        | `./scripts/build-mac.sh` (on the Mac)     |

## Optional tools

| Tool | Used for | Where it is looked for |
| ---- | -------- | ---------------------- |
| VB-Cable (Windows) / BlackHole 2ch (macOS) | Audio enhancer (the system sound is routed through it) | Installed audio device "CABLE Input" / "BlackHole 2ch" |
| FFmpeg | Screen video recording | `PATH`, then `C:\FFmpeg\bin`, `/opt/homebrew/bin`, `/usr/local/bin` |

Without them the matching feature reports an error; the rest of the app works.

## Testing on macOS

The Mac is reachable over SSH as host `mac`. Its repos live under `~/www`.
macOS builds can only be produced on the Mac, so after pushing:

```sh
ssh mac 'cd ~/www/MacroPad && git pull && cargo test --manifest-path src-tauri/Cargo.toml'
```

`scripts/build-mac.sh` signs the app with the local "MacroPad Local"
certificate (keychain `~/Library/Keychains/macropad-signing.keychain-db`, its
password in `~/.macropad-signing-password`, both only on the Mac). A stable
signature keeps the Screen & System Audio Recording permission between builds;
an ad-hoc signature changes every build and macOS asks again. `Info.plist`
declares the microphone and system-audio usage that recordings need, and
`Entitlements.plist` grants `com.apple.security.device.audio-input`: a signed
build runs with the hardened runtime, which otherwise refuses the microphone
without asking and records silence.

To check recordings with the app's own permissions (an SSH session has none):

```sh
ssh mac 'open -W -n ~/www/MacroPad/src-tauri/target/release/bundle/macos/MacroPad.app --args --check-recording /tmp/mp-check.txt; cat /tmp/mp-check.txt'
```

It reports the microphone, the default output while a chime plays, and a
3-second screen video with sound.

To check that a key closes its program the way the app does it:

```sh
ssh mac 'open -W -n ~/www/MacroPad/src-tauri/target/release/bundle/macos/MacroPad.app --args --check-close /System/Applications/Calculator.app /tmp/mp-close.txt; cat /tmp/mp-close.txt'
```

## Status

Checked items work on Windows. The macOS side of the newer features has not
been compiled on the Mac yet.

- [x] Repository and versioning
- [x] Tray icon and popup panel
- [x] TOML configuration and tabs
- [x] Launch keys, drag and drop, icon extraction, web link previews
- [x] Audio: volume, mute, balance, microphone, output devices, sound test
- [x] Audio enhancer through VB-Cable: ten-band equaliser with the 18 Winamp/VLC presets, boost
- [x] Recording from empty keys: microphone (MP3), screen video (MP4), screenshot (PNG)
- [ ] macOS build of the features above
- [ ] Macros
