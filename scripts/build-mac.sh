#!/usr/bin/env bash
# Builds the Mac app for Apple silicon and Intel into release/, checks it and starts it once.
# With the Apple secrets in the environment it is signed and notarized, and with the update key it can
# be released. Without them it is signed ad hoc, for testing only. See docs/releasing.md.
# Writes signed=true|false to GITHUB_OUTPUT.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="${RUNNER_TEMP:-$(mktemp -d)}"
target="${CARGO_TARGET_DIR:-target}/universal-apple-darwin/release/bundle"
config=()

if [[ -n "${APPLE_CERTIFICATE:-}" && -n "${APPLE_API_KEY_P8_BASE64:-}" ]]; then
  signed=true
  : "${TAURI_SIGNING_PRIVATE_KEY:?A release needs the update key}"
  printf '%s' "$APPLE_API_KEY_P8_BASE64" | base64 --decode > "$tmp/AuthKey.p8"
  trap 'rm -f "$tmp/AuthKey.p8"' EXIT
  export APPLE_API_KEY_PATH="$tmp/AuthKey.p8"
  config=(--config src-tauri/tauri.release.conf.json)
else
  signed=false
  echo "::warning::No Apple signing secrets, so this is a test copy and won't be released."
  unset APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_API_KEY APPLE_API_ISSUER TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD
  export APPLE_SIGNING_IDENTITY=-
fi
unset APPLE_API_KEY_P8_BASE64
echo "signed=$signed" >> "${GITHUB_OUTPUT:-/dev/null}"

# The bash on macOS treats an empty array as unset.
pnpm --dir app tauri build --target universal-apple-darwin ${config[@]+"${config[@]}"} -- --locked

app="$target/macos/Yepbar.app"
codesign --verify --deep --strict --verbose=2 "$app"
lipo "$app/Contents/MacOS/yepbar" -verify_arch arm64 x86_64
if [[ "$signed" == true ]]; then
  spctl --assess --type execute --verbose=2 "$app"
  xcrun stapler validate "$app"
fi

# The packaged app starts and draws its icon.
log="$HOME/Library/Logs/io.github.ianlee74.yepbar/yepbar.log"
"$app/Contents/MacOS/yepbar" --at-sign-in &
pid=$!
for _ in $(seq 60); do grep -qs 'tray face=0 .*ok=true' "$log" && break; sleep 0.5; done
kill "$pid" || { echo "::error::Yepbar stopped by itself"; exit 1; }
cat "$log"
grep -q 'notifications registered=Ok(()) listening=Ok(())' "$log"
grep -q 'tray face=0 .*ok=true' "$log"

if [[ "$signed" == true ]]; then node scripts/package-mac.mjs --release; else node scripts/package-mac.mjs; fi
