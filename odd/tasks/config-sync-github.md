# Config sync through GitHub

Objective: the Windows and the Mac apps share one layout through a JSON file in a private GitHub repository; a change on one machine shows up on the other.
Branch: `main` (repository policy: commits go straight to main). Delivery: `ask-on-risk`. Test runner: `cargo test --manifest-path src-tauri/Cargo.toml`.

## Specs

- **S1** — Sync through GitHub, not Surge. User: "bueno si los puedo leer con fect des la maquina dejalos en github". The shared file is `config.json` in the private repository `corbaz/macropad-sync`, readable with an authenticated fetch from either machine.
- **S2** — A change on one machine reaches the other. User (L1): "si estoy en mac cambi y levanto switch de windows y viceversa y para cada actualizacion actulico". Every saved change is pushed; the other app pulls on start, when the panel opens and once a minute, and applies a newer document.
- **S3** — Only the JSON travels. User (L1): "solo me interezasria el json". No icons or binaries are uploaded; a key that arrives without its picture gets it again on the receiving machine (web keys fetch their preview; app keys show their initials until set).
- **S4** — Assumption: the layout is shared, programs are per OS. A key that opens a program keeps one program per OS (`chrome.exe` on Windows, `Google Chrome.app` on the Mac). On the machine without one yet, the key shows it and asks for the program of this computer when pressed.
- **S5** — Assumption: machine-specific settings stay local: the whole enhancer (output device, switch, and boost and curve, which every start resets to 300 % and Party). Tab names, keys, stars, locks and theme are shared.
- **S6** — Assumption: no new secret is stored. The app asks `gh auth token` for the GitHub token; without a logged-in `gh` the sync reports it and the app works as before.
- **S7** — Assumption: when both machines changed, the newest document wins (by its `updated` time).
- **S8** — Optional landing page: "por ahi tener el hlms una pagina de atarezaje". Not possible with a private repository on a free GitHub plan (Pages needs a public repository or a paid plan); left out unless the owner asks for a public page.

## Tasks

| ID | Specs | Route | Status | Evidence |
| -- | ----- | ----- | ------ | -------- |
| T1 | S4, S5, S7 | inline | done | shared document model and the mapping to and from the local config, pure and tested |
| T2 | S1, S6 | inline | done | GitHub store: read and write `config.json` through the contents API with the `gh` token |
| T3 | S2, S3 | inline | done | push after each save, pull on start, on show and every minute; web keys refetch their preview |
| T4 | S4 | inline | done | UI: a key without a program for this OS; sync status in the footer |
| T5 | S1 | inline | pending | create the private repository; docs in AGENTS.md; build both apps |

## Log

- **L1** (2026-12-20) User: `"deploy": "surge dist --domain bun-web.surge.sh", si armamossi estoy en mac cambi y levanto switch de windows y viceversa y para cada actualizacion actulico co enl deploy se entiend e solo me interezasria el json por ahi tener el hlms una pagina de atarezaje se entiend`
- **L2** (2026-12-20) Told the owner Surge is public and Node may be missing on the Mac; offered a private GitHub repository. User: "bueno si los puedo leer con fect des la maquina dejalos en github".
- **L3** (2026-12-20) `gh` is logged in on Windows (account corbaz, scope `repo`). On the Mac `gh` is installed at /opt/homebrew/bin but its token is invalid: the owner must run `gh auth login` there once.
- **L4** Risk: item 1 (a pulled document replaces the local layout) and item 2 (uses the GitHub token). Next: T1.
- **L5** T1 done (0be3e32), T2 done (7138fd1); private repo corbaz/macropad-sync created, real read with the gh token returned `Ok(None)`.
- **L6** S5 changed: boost and curve left out of the shared document. Every start sets them to 300 % and Party, so sharing them would make every start look like a local change and push over the other computer's newer keys.
- **L7** T3/T4 checked on Windows with the real repository: the first start pushed the layout; a change written to GitHub as if from the Mac (custom6 = "SyncTest") was taken after 45 s with `config.before-sync.toml` made, and undone the same way after 50 s.
- **L8** Independent verifier (sonnet): S1-S6 met, S7 not met. Fixed: newest wins now compares the time of the local change (`SyncState.changed_at`, kept through offline periods) with the remote `updated`, not the round time; a different program dropped on a key no longer inherits the old key's other-OS path (same title or an empty path here still does); adopt skips when a key was edited during the read; a newer format is refused before a push too; queued panel opens collapse into one round; a blank target is reported like an empty one. Regression tests: `an_old_change_made_offline_does_not_replace_a_newer_one_from_the_other_computer`, `a_different_program_dropped_on_a_key_does_not_keep_the_old_one_of_the_other_system`.
