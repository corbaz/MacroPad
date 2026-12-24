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
| R2   | Lives in the system tray; opens with one click.                                  | Done    |
| R3   | Tabs to group keys: Internet (Chrome, Firefox, …) and Sistema (OS applications). | Done    |
| R4   | Every key is programmable: the owner chooses what it runs.                       | Done    |
| R5   | Dropping a desktop shortcut onto an empty key programs it automatically, with    | Done    |
|      | the application icon on the key and its name underneath.                         |        |
| R6   | Audio on the main tab: volume 0–10 with a meter, mute (controls, not keys).      | Done    |
| R7   | A tab to choose the sound output (monitor speakers, TV, Bluetooth or wired       | Done    |
|      | headphones), detecting devices as they connect.                                  |        |
| R8   | Macros: a key runs a sequence of actions automatically.                          | Later  |
| R9   | The UI must look like a real device, not a terminal.                             | Done    |
| R10  | Core in Rust; configuration stored as simple key/value pairs.                    | Done    |
| R11  | Version is the build time in Argentina: `yyyy.MMdd.HHmm`, changed on every      | Done   |
|      | commit and visible in the app.                                                   |        |
| R12  | The repository is public on GitHub for now.                                      | Done   |
| R13  | An empty key can record the microphone (MP3), the screen (MP4) or a region of    | Done   |
|      | the screen (PNG), asking for a name; the extension is added automatically.       |        |
| R14  | A screen video holds the sound that was heard plus the microphone, both clear.   | Done   |
| R15  | On startup: volume 5, balance centred, microphone 9.                             | Done   |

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

### D6 — Audio enhancer through VB-Cable

The system default output is switched to "CABLE Input"; the app captures
"CABLE Output", applies the equaliser and boost, and plays the result on the
output the owner chose. The cable stays at 100 % and unmuted, and the volume
knob and mute act on the real output, so the volume applies after the boost.
UI labels for the enhancer are in Spanish at the owner's request
("Ecualizador", Plano, Clásica, Voz, Graves+, Agudos+). CABLE devices are
hidden from the output list so the layout does not move.

### D7 — How recordings mix the voice with what was heard

Recordings capture the output being heard (WASAPI loopback, silence filled in
to keep sync) and the microphone, then mix them in `platform/capture.rs`:

1. Mains hum (50 or 60 Hz and harmonics) is detected per second and notched
   out. The owner's G432 headset picks it up through its cable.
2. A 100 Hz high-pass removes rumble.
3. The voice is levelled in 0.5 s stretches against the room noise nearby,
   because the G432 microphone gets about 20 dB louder once its output starts
   playing. The overall level comes from the median stretch of speech, so a
   knock cannot lower the whole voice.
4. A fast compressor holds knocks and shouts near the voice.
5. Pauses are lowered 12 dB, opening 50 ms early so words are not cut.
6. What was heard is lowered 6 dB while the owner speaks, then both are
   summed under a soft limiter.

The last two stems are kept as `%TEMP%\macropad-last-played.wav` and
`macropad-last-voice.wav`; the ignored test `remix_last_recording` remixes
them, which is how problems the owner reports are analysed.

### D8 — Screen capture

Screen video uses FFmpeg (gdigrab on Windows, avfoundation on macOS) and is
muxed with the mixed sound. The owner chooses all screens (default) or one;
one screen also records the output named after that monitor (a TV). Region
screenshots use the Snipping Tool on Windows and `screencapture -i` on macOS.

### D9 — Two computers working as one (2026-12-22)

A key made on the other computer works here: its document is copied over SSH
and opened here; its program is started over there (`open` on the Mac, a
scheduled task in the owner's session on Windows, because an SSH session has
no desktop) and can be closed the same way; its icon or thumbnail is copied
from the other computer's `icons/`.

### D10 — Panel behaviour (2026-12-22)

- Home has no audio keys: the volume, mute and output controls under its keys
  replace them, and its first keys are free like any other.
- Tabs sit in two rows of six with Config last.
- Each program key has a cross that closes the program if it is open.
- The panel stays on top, and goes to the tray after a key opens a window here.
- Starting the app shows the panel on Windows and macOS; it never starts hidden
  in the tray (2026-12-24).

## Environment

- Dev machine: Windows, Git 2.56, Rust 1.99, Tauri CLI 2.11, Node 26, GitHub
  account `corbaz` (authenticated through `gh`).
- Mac: reachable as `ssh mac` (user `jucorbaz`). macOS 26.7, Apple Silicon,
  Rust 1.98, Xcode installed, no Node. Repos live under `~/www`.
- The SSH key and config had inherited permissions that Windows OpenSSH rejected;
  inheritance was removed from those two files on 2026-12-16.

### Herdr on both computers (2026-12-23)

The owner works in Herdr on the Windows HP monitor and on the TV connected to
the Mac, both 1920x1080. Both apps show the same terminals, which run on
Windows, and the last computer that touches one sets its size. When the two
windows do not give the same grid, every switch resizes the terminals and
their contents end up overlapped or cut off.

- The grid must be 231 columns by 51 rows on both. It was measured there with
  Herdr's default font and zoom, a 44 px side bar and the window filling the
  screen.
- Zoom, side bar width, window size and an open Files or Changes panel change
  the grid, so keep them the same on both.
- Herdr stays off the Mac's built-in display: that screen is 16:10 and Retina,
  has no 1920x1080 mode, and gives another grid (195x49 with the defaults).
  The owner decided not to tune it. Values that did give 231x51 there, with a
  1728x1038 window: `zoom` 1.07, `font_size` 11.2, `terminal_line_height`
  1.106 in `~/.config/herdr-app/settings.json`, and an 80 px side bar.
- To read a terminal's grid: `herdr-core get <terminal> --json` (`cols`,
  `rows`).
