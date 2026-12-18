#!/bin/sh
# Builds MacroPad.app on macOS, signed with the local "MacroPad Local"
# certificate when its keychain exists. A stable signature keeps the screen
# and audio recording permissions across builds; an ad-hoc signature changes
# with every build and macOS asks again.
set -e
cd "$(dirname "$0")/.."
KEYCHAIN="$HOME/Library/Keychains/macropad-signing.keychain-db"
# The keychain password stays on the Mac, outside the repository.
PASSWORD_FILE="$HOME/.macropad-signing-password"
if [ -f "$KEYCHAIN" ] && [ -f "$PASSWORD_FILE" ]; then
  security unlock-keychain -p "$(cat "$PASSWORD_FILE")" "$KEYCHAIN"
  # codesign only finds identities in the keychain search list.
  if ! security list-keychains -d user | grep -q macropad-signing; then
    security list-keychains -d user -s $(security list-keychains -d user | tr -d '"') "$KEYCHAIN"
  fi
  export APPLE_SIGNING_IDENTITY="MacroPad Local"
fi
cargo tauri build --bundles app
