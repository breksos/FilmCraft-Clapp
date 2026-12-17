#!/usr/bin/env bash
# Assemble the Clatch depot in pkg/ and print its path (only that, on stdout):
#
#   pkg/clatch.json                      launch names this host's OS only; cliBin its exe
#   pkg/bin/filmcraft[.exe]              the clapp: `filmcraft app` + the agent's CLI
#   pkg/editor/filmcraft[.exe]           the FilmCraft editor window it runs
#   pkg/editor/filmcraft-cli[.exe]       the headless engine behind `filmcraft headless`
#   pkg/assets/app-icon/filmcraft-1024.png
#
# On macOS the three binaries go into one bundle instead, so the Dock shows FilmCraft's icon:
#
#   pkg/bin/FilmCraft.app/Contents/MacOS/filmcraft          the clapp (launch + cliBin)
#   pkg/bin/FilmCraft.app/Contents/MacOS/editor/filmcraft   the editor window
#   pkg/bin/FilmCraft.app/Contents/MacOS/editor/filmcraft-cli
#
# Usage: clatch validate "$(packaging/clapp/package.sh)"
. "$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/lib.sh"

OS="$(host_os)"
EXE="$(exe_suffix)"
ID="$(manifest id)"
VERSION="$(manifest version)"
ICON="$(manifest icon)"
REL="$ROOT/target/release"

step "build - $ID $VERSION ($OS/$(host_arch))"
(cd "$ROOT" && cargo build --release -p filmcraft -p filmcraft-cli -p filmcraft-clapp >&2) \
  || fail "the build failed - run it directly to see why"
for b in filmcraft-clapp filmcraft filmcraft-cli; do
  [ -f "$REL/$b$EXE" ] || fail "the build produced no $REL/$b$EXE"
done
ok

step "assemble pkg/"
rm -rf "$DEPOT"
mkdir -p "$DEPOT/bin" "$DEPOT/editor" "$DEPOT/$(dirname -- "$ICON")"
cp "$REL/filmcraft-clapp$EXE" "$DEPOT/bin/filmcraft$EXE"
cp "$REL/filmcraft$EXE" "$REL/filmcraft-cli$EXE" "$DEPOT/editor/"
[ -n "$EXE" ] || chmod +x "$DEPOT/bin/filmcraft" "$DEPOT/editor/filmcraft" "$DEPOT/editor/filmcraft-cli"
cp "$ROOT/$ICON" "$DEPOT/$ICON"
for f in LICENSE-APACHE LICENSE-MIT NOTICE; do
  [ -f "$ROOT/$f" ] && cp "$ROOT/$f" "$DEPOT/$f"
done

# macOS: one .app bundle around all three binaries. A bare Mach-O has no icon identity (the
# Dock shows a generic tile), so the clapp is the bundle's executable and the editor it
# spawns lives inside the same bundle (main.rs `locate` looks in <exe dir>/editor).
CLAPP_BIN="bin/filmcraft$EXE"
EDITOR_DIR="editor"
if [ "$OS" = macos ]; then
  NAME="$(manifest name)"
  APP="$DEPOT/bin/$NAME.app"
  mkdir -p "$APP/Contents/MacOS/editor" "$APP/Contents/Resources"
  mv "$DEPOT/bin/filmcraft" "$APP/Contents/MacOS/filmcraft"
  mv "$DEPOT/editor/filmcraft" "$DEPOT/editor/filmcraft-cli" "$APP/Contents/MacOS/editor/"
  rmdir "$DEPOT/editor"
  if [ -f "$ROOT/assets/app-icon/filmcraft.icns" ]; then
    cp "$ROOT/assets/app-icon/filmcraft.icns" "$APP/Contents/Resources/filmcraft.icns"
  else
    work="${TMPDIR:-/tmp}/filmcraft-icon-$$"; rm -rf "$work"; mkdir -p "$work/filmcraft.iconset"
    for s in 16 32 128 256 512; do
      sips -z "$s" "$s" "$ROOT/$ICON" --out "$work/filmcraft.iconset/icon_${s}x${s}.png" >/dev/null
      sips -z $((s * 2)) $((s * 2)) "$ROOT/$ICON" --out "$work/filmcraft.iconset/icon_${s}x${s}@2x.png" >/dev/null
    done
    iconutil -c icns "$work/filmcraft.iconset" -o "$APP/Contents/Resources/filmcraft.icns" || fail "iconutil failed"
    rm -rf "$work"
  fi
  cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>filmcraft</string>
  <key>CFBundleIdentifier</key><string>$ID</string>
  <key>CFBundleName</key><string>$NAME</string>
  <key>CFBundleDisplayName</key><string>$NAME</string>
  <key>CFBundleIconFile</key><string>filmcraft</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>FilmCraft records voice-over from your microphone.</string>
</dict></plist>
PLIST
  plutil -lint "$APP/Contents/Info.plist" >/dev/null || fail "the generated Info.plist is not valid"
  # Ad-hoc signature (inner binaries first, then the bundle): Apple silicon refuses to run
  # unsigned code, and TCC keys permissions to the signature.
  for b in "$APP/Contents/MacOS/editor/filmcraft-cli" "$APP/Contents/MacOS/editor/filmcraft"; do
    codesign --force --sign - "$b" >&2 || fail "codesign failed on $b"
  done
  codesign --force --sign - --identifier "$ID" "$APP" >&2 || fail "codesign failed on the bundle"
  CLAPP_BIN="bin/$NAME.app/Contents/MacOS/filmcraft"
  EDITOR_DIR="bin/$NAME.app/Contents/MacOS/editor"
fi

# One OS per depot (format.md § 6): keep this host's launch key, and spell launch and cliBin
# as the file that is actually there.
node -e '
  const fs = require("fs");
  const [src, dst, os, bin] = process.argv.slice(1);
  const m = JSON.parse(fs.readFileSync(src, "utf8"));
  if (!m.launch[os]) { console.error("clatch.json has no launch." + os); process.exit(1); }
  m.launch = { [os]: bin, args: m.launch.args };
  m.connector.cliBin = bin;
  fs.writeFileSync(dst, JSON.stringify(m, null, 2) + "\n");
' "$ROOT/clatch.json" "$DEPOT/clatch.json" "$OS" "$CLAPP_BIN" || fail "could not write the depot manifest"
ok

step "self-check"
for f in "$CLAPP_BIN" "$EDITOR_DIR/filmcraft$EXE" "$EDITOR_DIR/filmcraft-cli$EXE" "$ICON" clatch.json; do
  [ -e "$DEPOT/$f" ] || fail "pkg/$f is missing"
done
ok "manifest and files agree"

printf '%s\n' "$DEPOT"
