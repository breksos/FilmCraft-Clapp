#!/usr/bin/env bash
# Zip pkg/ into <id>-<version>-<os>-<arch>.clapp at the repository root.
. "$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/lib.sh"

DIST="$(bash "$ROOT/packaging/clapp/package.sh")"
OUT="$ROOT/$(manifest id)-$(manifest version)-$(host_os)-$(host_arch).clapp"
rm -f "$OUT"
step "pack $(basename -- "$OUT")"
if command -v zip >/dev/null 2>&1; then
  (cd "$DIST" && zip -qr "$OUT" .)
elif command -v 7z >/dev/null 2>&1; then
  (cd "$DIST" && 7z a -tzip -bso0 "$OUT" . >&2)
elif [ "$(host_os)" = windows ]; then
  powershell.exe -NoProfile -Command "Compress-Archive -Path '$(cygpath -w "$DIST")\\*' -DestinationPath '$(cygpath -w "$OUT").zip' -Force" >&2
  mv "$OUT.zip" "$OUT"
else
  fail "no zip, 7z or PowerShell to make the archive with"
fi
ok "$OUT"
printf '%s\n' "$OUT"
