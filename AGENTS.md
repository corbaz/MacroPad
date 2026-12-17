# AGENTS.md — MacroPad

## What this is

MacroPad is a desktop launcher pad for Windows and macOS, inspired by the Elgato
Stream Deck. It lives in the system tray; a click opens a small floating panel of
pressable keys that launch installed applications and control system audio.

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
2. **Internet** — browsers and web apps.
3. **Sistema** — system applications, depending on the OS.
4. **Macros** — sequences of actions (later stage).
5. **Config** — output device selection, button editor.

Every key is configurable. A key shows the application icon with its name below.

## Configuration

Stored in the OS app-data folder (`%APPDATA%\MacroPad` on Windows,
`~/Library/Application Support/MacroPad` on macOS). Extracted icons are saved as
PNG files next to it under `icons/`.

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

## Testing on macOS

The Mac is reachable over SSH as host `mac`. Its repos live under `~/www`.
macOS builds can only be produced on the Mac, so after pushing:

```sh
ssh mac 'cd ~/www/MacroPad && git pull && cargo test --manifest-path src-tauri/Cargo.toml'
```

## Status

- [x] Repository and versioning
- [ ] Tray icon and popup panel
- [ ] TOML configuration and tabs
- [ ] Launch keys, drag and drop, icon extraction
- [ ] Audio: volume, mute, output devices
- [ ] Macros
