# MacroPad

A desktop launcher pad for **Windows** and **macOS**, modelled on the Elgato
Stream Deck. It lives in the system tray; a click opens a floating panel of
keys that launch programs, files, folders and web links, and control the
system audio.

- **Core**: Rust. **UI**: plain HTML, CSS and JavaScript in `ui/` (no bundler,
  no Node). **Shell**: Tauri 2 (WebView2 on Windows, WKWebView on macOS).
- **Config**: one hand-editable TOML file in the OS app-data folder.
- The version is the build time in Argentina (`yyyy.MMdd.HHmm`), shown in the
  panel footer, the tray tooltip and `macropad --version`.

## Features

- Tabs in two rows of six: Home, Favorites, Internet, System, Macros, six
  custom panels you can rename, and Config last.
- Keys show the program icon, a web preview or a picture thumbnail. Drop a
  shortcut, file or link on a key or on a tab button to create a key.
- Each key has a star (Favorites), a lock, copy, edit, clear, and a cross that
  closes its program if it is open.
- Home holds the audio: volume, mute, output and microphone choice (Bluetooth
  headset microphones included), a ten-band equaliser with boost (needs
  VB-Cable / BlackHole), and recordings from empty keys (microphone MP3,
  screen video MP4, screenshot PNG).
- The panel stays on top; opening something from a key puts it away to the tray.
- **Two computers**: the layout syncs through a private GitHub repository, and
  over SSH a key made on the other computer opens its document here, starts
  its program over there, closes it, and shows the icon that computer made.

## Install (people)

1. Install the prerequisites for your system (see the table below).
2. `git clone https://github.com/corbaz/MacroPad.git && cd MacroPad`
3. Build: `cargo tauri build` (Windows) or `./scripts/build-mac.sh` (macOS).
4. Start the built app: the panel opens on screen. The tray icon hides it and
   brings it back.

| System  | Required | Optional |
| ------- | -------- | -------- |
| Windows 10/11 | Rust (`rustup`, MSVC toolchain), Visual Studio Build Tools with "Desktop development with C++", WebView2 (included in Windows 11), Tauri CLI | VB-Cable, FFmpeg, GitHub CLI, OpenSSH client |
| macOS 13+ | Rust (`rustup`), Xcode command line tools (`xcode-select --install`), Tauri CLI | BlackHole 2ch, FFmpeg (`brew install ffmpeg`), GitHub CLI |

Tauri CLI: `cargo install tauri-cli --version "^2" --locked`.

## Install (AI agents)

Follow these steps in order; each ends with a check. Do not skip a check.

1. **Detect the system** with `uname -s` (macOS prints `Darwin`) or
   `$env:OS` in PowerShell (Windows prints `Windows_NT`).
2. **Rust**: run `cargo --version`. If it fails, install rustup
   (Windows: `winget install Rustlang.Rustup`; macOS:
   `curl https://sh.rustup.rs -sSf | sh -s -- -y`, then `source ~/.cargo/env`).
   Check: `cargo --version` prints a version.
3. **Native toolchain**:
   - Windows: `winget install Microsoft.VisualStudio.2022.BuildTools --override "--quiet --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`.
     Check: `rustup show` lists an `x86_64-pc-windows-msvc` toolchain.
   - macOS: `xcode-select -p` must print a path; otherwise run
     `xcode-select --install` and ask the user to finish the dialog.
4. **Tauri CLI**: `cargo tauri --version`; if missing,
   `cargo install tauri-cli --version "^2" --locked`.
5. **Clone**: `git clone https://github.com/corbaz/MacroPad.git` and `cd MacroPad`.
6. **Test**: `cargo test --manifest-path src-tauri/Cargo.toml`.
   Check: every `test result:` line says `ok`. Ignored tests need real
   hardware or the other computer; do not run them unasked.
7. **Build**:
   - Windows: `cd src-tauri && cargo tauri build`. The program is
     `src-tauri/target/release/macropad.exe`; installers are under
     `src-tauri/target/release/bundle/`. Use `--no-bundle` to skip installers.
   - macOS: `./scripts/build-mac.sh`. The app is
     `src-tauri/target/release/bundle/macos/MacroPad.app`. Without the
     owner's local signing keychain it is signed ad hoc, and macOS asks again
     for recording permissions after each build.
8. **Run**: Windows `Start-Process src-tauri\target\release\macropad.exe`;
   macOS `open src-tauri/target/release/bundle/macos/MacroPad.app`.
   Check: `macropad --version` (Windows) prints the content of `VERSION`.
9. **Before committing** run `pwsh scripts/bump-version.ps1` (never edit the
   version by hand) and use Conventional Commits. Read `AGENTS.md` for the
   working rules and `memory.md` for the decisions behind them.

Never run `cargo fmt` on this repository: it is not rustfmt-formatted and the
command would reformat every file.

## Sync between two computers (optional)

1. Install the GitHub CLI and run `gh auth login` on each computer. The app
   reads the token from `gh auth token` and stores no secret.
2. Once, create the private repository: `gh repo create macropad-sync --private`.
3. Start the app on both computers; the footer shows "Synced" or why not.

Opening, starting and closing things on the other computer, and bringing its
icons, uses SSH host aliases with key login and no password prompt:
`mac` in `~/.ssh/config` on Windows, `windows` on the Mac. Check with
`ssh -o BatchMode=yes mac true` (or `windows`). Windows needs the OpenSSH
server running to be reached.

## Where things live

| What | Windows | macOS |
| ---- | ------- | ----- |
| Configuration | `%APPDATA%\MacroPad\config.toml` | `~/Library/Application Support/MacroPad/config.toml` |
| Icons and thumbnails | `%APPDATA%\MacroPad\icons\` | `~/Library/Application Support/MacroPad/icons/` |

| Path | Purpose |
| ---- | ------- |
| `ui/` | Panel UI: presentation only, calls Tauri commands. |
| `src-tauri/src/` | Rust core: configuration, actions, audio, sync, platform code behind per-OS files. |
| `scripts/` | `bump-version.ps1` (version), `build-mac.sh` (signed Mac build). |
| `AGENTS.md` | Rules and conventions for anyone changing the code. |
| `memory.md` | Requirements and decisions agreed with the owner. |
| `odd/tasks/` | Feature documents of larger pieces of work. |

## Troubleshooting

- **"failed to remove file macropad.exe"** while building on Windows: close
  the running app (`taskkill /F /IM macropad.exe`) and build again.
- **Equaliser unavailable**: install VB-Cable (Windows) or BlackHole 2ch (macOS).
- **Screen video fails**: install FFmpeg; it is looked for in `PATH`,
  `C:\FFmpeg\bin`, `/opt/homebrew/bin` and `/usr/local/bin`.
- **Mac recording is silent or asks every build**: build with
  `scripts/build-mac.sh` and a stable signing identity; see `AGENTS.md`.
