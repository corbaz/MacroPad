# Custom tabs and Config redesign

Objective: a second row of six user-named tabs, editable tab names, and a simpler, Stream Deck style Config tab.
Branch: main (the owner's repo and the Mac sync from main). Runner: `cargo test --manifest-path src-tauri/Cargo.toml`; UI checked in the browser preview (`ui/index.html`, preview bridge) and in the built app.

## Specs

- S1. A second row of tabs: "otra linea mas de tab sin nombre 6 tab mas". Six extra panels of 4x4 keys, below the current row. Assumption: an unnamed tab shows a neutral placeholder ("Panel 7".."Panel 12") so it can be clicked.
- S2. "en config se pueden editar los nombre de cada tab". Every tab name can be edited from Config and is stored in the TOML config. Config keeps its name so the owner can always find it, and Favorites keeps its name and wears a yellow star (L6); clearing a name restores the default.
- S3. "mejoremos como manejarnos en config ... estan medio complicado de entender y debe sesencillos sus funcionalidade editar pesta tab editar titulo delkey elegido la urrl o path del comando mejora su ui/ux principalmente con todas la funcionalidade de esta pestaña eligienod lo mas pro de la comunidad en este tipo de config". Keep every current Config function (choose panel, choose key, action type, title, application or address, save, clear, move/copy to another panel, multi-select clear, favourites view, open settings folder) and lay them out like the Stream Deck software: key canvas on the left mirroring the real grid, property inspector for the chosen key on the right.
- S4. Both versions (Windows and macOS): "para ambas".

## Tasks

| ID | Specs | Route | Status | Evidence |
|----|-------|-------|--------|----------|
| T1 | S1, S2 | inline | done | RED: missing is_custom_tab/rename_tab/tab_label; GREEN 107 tests (config + lib tab tests, flags kept on edit) |
| T2 | S1 | inline | done | browser preview 780x860: two rows, Home still fits |
| T3 | S2, S3 | inline | done | browser preview: rename "Panel 7" → "Trabajo" updates the bar; create key on empty slot; Select + Clear (1); light theme |
| T4 | S4 | inline | done | 72f3186, 902f171 (v2026.1220.0823); Windows 107 tests + release build running; Mac 100 tests + signed bundle running |

- T1: core: six custom tabs, `tab_names` in config, `rename_tab` command, validation, tests.
- T2: UI: two-row tab bar.
- T3: UI: Config redesign (panel list with rename, key canvas, inspector).
- T4: docs, version bump, Windows and Mac builds, commit and push.

## Log

- L1 (2026-12-20, owner): "otra linea mas de tab sin nombre 6 tab mas en config se pueden editar los nombre de cada tab 2) mejoremos como manejarnos en config a esto me refireo para mejorar estan medio complicado de entender y debe sesencillos sus funcionalidade editar pesta tab editar titulo delkey elegido la urrl o path del comandomejora su ui/ux principalmente con todas la funcionalidade de esta pestaña eligienod lo mas pro de la comunidad en este tipo de config" (screenshots: current tab bar; current Key setup panel).
- L3: found while building T3: saving a key from Config dropped its star and lock (the editor sends no flags). Fixed in `edit_key`, pinned by `editing_a_key_keeps_its_star_and_lock`.
- L4: drag-to-reorder stays on the panels themselves; Config's canvas only selects, ticks and takes drops.
- L5: outside this feature, while checking the Mac: the enhancer did not resume ("choose the output the enhanced sound should play on") because macOS renumbered its devices; fixed in 1cae46e (output found by name), Mac shows two audio IO threads after restart.
- L2: no questionnaires (owner, earlier): design decisions are taken here and reported. Window stays 780x860; the tab rows get shorter so Home keeps its room.
- L6 (2026-12-20, owner): "redistribuye mejor los dopanels ticales que lle gn hasta abajo dale mas espacido vertical que internos que queden siempre de la mism altura aunque esten vacios que se vean todos los macros favoritos puede edirte y edita automaticamnete al que corresponde que lo adjunto a favorito favorites es el unico que no edita su nombre y el titulo de la tab es Favorites y la estrella amariila". S2 changed: Favorites is not renamable (a name stored by the earlier build is dropped on load). Done: canvas and inspector stretch to the bottom with equal height, 4x4 keys fill it (Home stays square), Favorites shows its 16 places, editing a favourite edits its own key, yellow star on the Favorites tab and chip. Checked in the browser preview.
