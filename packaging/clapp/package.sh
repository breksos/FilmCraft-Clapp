#!/usr/bin/env bash
# Assemble the Clatch depot in pkg/ and print its path (only that, on stdout):
#
#   pkg/clatch.json                      launch names this host's OS only; cliBin its exe
#   pkg/bin/filmcraft[.exe]              the clapp: `filmcraft app` + the agent's CLI
#   pkg/editor/filmcraft[.exe]           the FilmCraft editor window it runs
#   pkg/editor/filmcraft-cli[.exe]       the headless engine behind `filmcraft headless`
#   pkg/assets/app-icon/filmcraft-1024.png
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

# One OS per depot (format.md § 6): keep this host's launch key, and spell cliBin as the
# file that is actually there.
node -e '
  const fs = require("fs");
  const [src, dst, os, exe] = process.argv.slice(1);
  const m = JSON.parse(fs.readFileSync(src, "utf8"));
  const cmd = m.launch[os];
  if (!cmd) { console.error("clatch.json has no launch." + os); process.exit(1); }
  m.launch = { [os]: cmd, args: m.launch.args };
  m.connector.cliBin = "bin/" + m.connector.cli + exe;
  fs.writeFileSync(dst, JSON.stringify(m, null, 2) + "\n");
' "$ROOT/clatch.json" "$DEPOT/clatch.json" "$OS" "$EXE" || fail "could not write the depot manifest"
ok

step "self-check"
for f in "bin/filmcraft$EXE" "editor/filmcraft$EXE" "editor/filmcraft-cli$EXE" "$ICON" clatch.json; do
  [ -e "$DEPOT/$f" ] || fail "pkg/$f is missing"
done
ok "manifest and files agree"

printf '%s\n' "$DEPOT"
