# memory.md — MacroPad decisions and requirements

This file records what was agreed with the owner and why. Read it before
changing direction, and add an entry whenever a decision changes.

## Product

A multi-platform (Windows and macOS) launcher pad in the system tray, modelled on
the Elgato Stream Deck. Clicking the tray icon opens the panel; each key launches
an application installed on the machine.

## Requirements from the owner

| #    | Requirement                                                                      | Status |
| ---- | -------------------------------------------------------------------------------- | ------ |
| R1   | Windows and macOS from one code base.                                            | Planned |
| R2   | Lives in the system tray; opens with one click.                                  | Planned |
| R3   | Tabs to group keys: Internet (Chrome, Firefox, …) and Sistema (OS applications). | Planned |
| R4   | Every key is programmable: the owner chooses what it runs.                       | Planned |
| R5   | Dropping a desktop shortcut onto an empty key programs it automatically, with    | Planned |
|      | the application icon on the key and its name underneath.                         |        |
| R6   | Audio keys on the main tab: volume 0–10 with a meter, mute.                      | Planned |
| R7   | A tab to choose the sound output (monitor speakers, TV, Bluetooth or wired       | Planned |
|      | headphones), detecting devices as they connect.                                  |        |
| R8   | Macros: a key runs a sequence of actions automatically.                          | Later  |
| R9   | The UI must look like a real device, not a terminal.                             | Planned |
| R10  | Core in Rust; configuration stored as simple key/value pairs.                    | Planned |
| R11  | Version is the build time in Argentina: `yyyy.MMdd.HHmm`, changed on every      | Done   |
|      | commit and visible in the app.                                                   |        |
| R12  | The repository is public on GitHub for now.                                      | Done   |

## Decisions

### D1 — Tauri 2 with an HTML/CSS UI

Chosen over egui, iced, Slint and a TUI.

- A TUI cannot render a realistic device or a tray popup, so it was discarded.
- CSS is the natural fit for neumorphic depth: two soft shadows, rounded
  corners, press animations.
- Tauri provides the tray icon, tray-relative window positioning and file
  drag-and-drop events.

### D2 — The device is drawn in CSS, not a photo

Buttons are not overlaid on a picture of the hardware. A photo blurs when
scaled, breaks alignment when the key count changes and locks the layout. The
Stream Deck photograph is used only as a reference for materials and proportions.

### D3 — No Node in the build

The Mac has Rust and Xcode but no Node. The UI is plain HTML/CSS/JS so the Mac
compiles with Rust alone.

### D4 — One TOML configuration file

TOML reads as key/value pairs, keeps types and can be edited by hand. It lives
in the OS app-data folder.

### D5 — Version from the build time

`VERSION` holds the Argentina time of the build. The same number is written to
`Cargo.toml` and `tauri.conf.json`. The owner reads it on screen to confirm which
build is running.

## Environment

- Dev machine: Windows, Git 2.56, Rust 1.99, Tauri CLI 2.11, Node 26, GitHub
  account `corbaz` (authenticated through `gh`).
- Mac: reachable as `ssh mac` (user `jucorbaz`). macOS 26.7, Apple Silicon,
  Rust 1.98, Xcode installed, no Node. Repos live under `~/www`.
- The SSH key and config had inherited permissions that Windows OpenSSH rejected;
  inheritance was removed from those two files on 2026-12-16.
