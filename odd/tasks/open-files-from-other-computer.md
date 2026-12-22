# Open files kept on the other computer

A key whose file lives on the owner's other computer (Windows or Mac) brings a copy over SSH and opens it with this computer's own viewer.
Branch: main (owner's rule: commit and push straight to main). Delivery: single slice. Tests: `cargo test --manifest-path src-tauri/Cargo.toml`, headless Edge for UI.

## Specs

- S1 — Problems show in the middle: "ese mensajito de abajo me gustaría que quede Al centro de la pantalla. Encima de la app. Un poco más grande y a color. dando un aviso".
- S2 — A file on the other computer opens here: "Una imagen Está alojada en Windows. Le hago clic Desde la Mac y por ese SH tendrías que abrir Porque ese es un archivo que. La MAC los puede No es un archivo exce de ejecución. Un pN gesto. Y lo que tendría que hacer la mat, abrirlo con su propio programa de imágenes".
- S3 — Documents too, both ways: "Lo mismo podría darse con los documentos de Word. PPT. Excel. PDF. Aunque estén En el disco de otro sistema. Los visores de. Por ejemplo, si estoy en la mac, lo pueden abrir. Y viceversa, por supuesto."
- S4 — A program of the other system is not run: "estando en la Mac. Abre una cay. que es un programa The Windows. Me larga abajo un mensaje Como diciendo que este archivo para este sistema" — the warning says it is a program of the other system.
- S5 — Access: the owner authorized the Mac to reach Windows over SSH ("si te autorizo").

## Tasks

- [x] T1 (S1) inline — centred red warning for errors. Commit 7aac7c1.
- [x] T2 (S5) inline — Mac to Windows SSH. Already set up on the Mac (`Host windows`, key `id_ed25519_windows`); `scp` checked both ways with spaces in names. No change needed.
- [ ] T3 (S2, S3, S4) inline — press on a key without a program here: a document of the other OS is copied with `scp` (SSH hosts `mac` on Windows, `windows` on the Mac) to the temp folder and opened; a program of the other OS gives the S4 warning.

## Log

- L1 (2026-12-22) Request: "Qué pasa si en un país. estando en la Mac. Abre una cay. que es un programa The Windows. Me larga abajo un mensaje Como diciendo que este archivo para este sistema o algo así ese mensajito de abajo me gustaría que quede Al centro de la pantalla. Encima de la app. Un poco más grande y a color. dando un aviso Pero se da el otro caso que Una imagen Está alojada en Windows. Le hago clic Desde la Mac y por ese SH tendrías que abrir Porque ese es un archivo que. La MAC los puede No es un archivo exce de ejecución. Un pN gesto. Y lo que tendría que hacer la mat, abrirlo con su propio programa de imágenes y dejar si ver se entiende, dejarlos Y, por supuesto. Y viceversa no. Lo mismo podría darse con los documentos de Word. PPT. Excel. PDF. Aunque estén En el disco de otro sistema. Los visores de. Por ejemplo, si estoy en la mac, lo pueden abrir. Y viceversa, por supuesto."
- L2 (2026-12-22) Owner: "si te autorizo" (Mac to Windows SSH access).
- L3 Evidence: Windows sshd running; Mac already logs in to Windows as `jcc` with BatchMode. `scp` in SFTP mode takes Windows paths as `C:/Users/...`; spaced names work both ways.
