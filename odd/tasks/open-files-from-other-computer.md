# Open files kept on the other computer

A key whose file lives on the owner's other computer (Windows or Mac) brings a copy over SSH and opens it with this computer's own viewer.
Branch: main (owner's rule: commit and push straight to main). Delivery: single slice. Tests: `cargo test --manifest-path src-tauri/Cargo.toml`, headless Edge for UI.

## Specs

- S1 — Problems show in the middle: "ese mensajito de abajo me gustaría que quede Al centro de la pantalla. Encima de la app. Un poco más grande y a color. dando un aviso".
- S2 — A file on the other computer opens here: "Una imagen Está alojada en Windows. Le hago clic Desde la Mac y por ese SH tendrías que abrir Porque ese es un archivo que. La MAC los puede No es un archivo exce de ejecución. Un pN gesto. Y lo que tendría que hacer la mat, abrirlo con su propio programa de imágenes".
- S3 — Documents too, both ways: "Lo mismo podría darse con los documentos de Word. PPT. Excel. PDF. Aunque estén En el disco de otro sistema. Los visores de. Por ejemplo, si estoy en la mac, lo pueden abrir. Y viceversa, por supuesto."
- S4 — A program of the other system is not run: "estando en la Mac. Abre una cay. que es un programa The Windows. Me larga abajo un mensaje Como diciendo que este archivo para este sistema" — the warning says it is a program of the other system.
- S5 — Access: the owner authorized the Mac to reach Windows over SSH ("si te autorizo").
- S6 — Programs open on their own computer: "los exe de las app desde mac que lo abran igual pero sabiendo que la debe abrie en windows y viceversa" (replaces the S4 warning for programs).
- S7 — Pictures travel: "y traer sus iconos" / "los .png o lo quese que tiene en windows su imagen poner en la mac su imagen minuatura y viceversa y no dar error" / "lo mismoen los config".

## Tasks

- [x] T1 (S1) inline — centred red warning for errors. Commit 7aac7c1.
- [x] T2 (S5) inline — Mac to Windows SSH. Already set up on the Mac (`Host windows`, key `id_ed25519_windows`); `scp` checked both ways with spaces in names. No change needed.
- [x] T3 (S2, S3, S4) inline — press on a key without a program here: a document of the other OS is copied with `scp` (SSH hosts `mac` on Windows, `windows` on the Mac) to the temp folder and opened; a program of the other OS gives the S4 warning. Commit c2c07d0.

- [x] T4 (S6) inline — a program of the other OS is started there over SSH: `open` on the Mac; on Windows a scheduled task run in the owner's session (an SSH session has no desktop), deleted afterwards. Commit c54b7fc.
- [x] T5 (S7) inline — keys without a picture whose program or file lives on the other computer take the icon and thumbnail that computer already made, read from its config and `icons/` over `scp`; at start and after a shared layout is taken. Commit c54b7fc.

## Log

- L1 (2026-12-22) Request: "Qué pasa si en un país. estando en la Mac. Abre una cay. que es un programa The Windows. Me larga abajo un mensaje Como diciendo que este archivo para este sistema o algo así ese mensajito de abajo me gustaría que quede Al centro de la pantalla. Encima de la app. Un poco más grande y a color. dando un aviso Pero se da el otro caso que Una imagen Está alojada en Windows. Le hago clic Desde la Mac y por ese SH tendrías que abrir Porque ese es un archivo que. La MAC los puede No es un archivo exce de ejecución. Un pN gesto. Y lo que tendría que hacer la mat, abrirlo con su propio programa de imágenes y dejar si ver se entiende, dejarlos Y, por supuesto. Y viceversa no. Lo mismo podría darse con los documentos de Word. PPT. Excel. PDF. Aunque estén En el disco de otro sistema. Los visores de. Por ejemplo, si estoy en la mac, lo pueden abrir. Y viceversa, por supuesto."
- L2 (2026-12-22) Owner: "si te autorizo" (Mac to Windows SSH access).
- L3 Evidence: Windows sshd running; Mac already logs in to Windows as `jcc` with BatchMode. `scp` in SFTP mode takes Windows paths as `C:/Users/...`; spaced names work both ways.
- L4 (2026-12-22) The app uses Windows' own OpenSSH, which refused `~/.ssh/config`: the folder inherited Modify rights for two deleted accounts from `C:\Users\Sancho`. Fixed by giving `.ssh` only JCC, SYSTEM and Administrators (undo: `icacls C:\Users\Sancho\.ssh /reset /T`).
- L5 Evidence: `cargo test` 138 passed on Windows, 131 on the Mac; the ignored test `copies_a_real_file_from_the_other_computer` passed both ways. Version 2026.1222.1244 built on both. Not checked by pressing a real key in the running apps.
- L6 (2026-12-22) Request: "los exe de las app desde mac que lo abran igual pero sabiendo que la debe abrie en windows y viceversa y traer sus iconos 2) los .png o lo quese que tiene en windows su imagen poner en la mac su imagen minuatura y viceversa y no dar error lo mismoen los config"
- L7 Evidence: cargo test 141 passed on Windows, 134 on the Mac. After start, Windows took the Mac icons of Apps and App Store (256x256 PNG); the Mac took the Windows icons of Docker Desktop, Open, Explordor, Notepad and the thumbnail of "A cozy room". The ignored test starts_a_real_program_on_the_other_computer opened Calculator on the Mac from Windows and on the Windows desktop (session 1) from the Mac.
