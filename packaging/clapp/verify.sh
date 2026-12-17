#!/usr/bin/env bash
# The gate: build -> package -> clatch validate -> the agent CLI reaches the running window,
# through the packaged binary. Needs a desktop session: the editor window has to open.
. "$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/lib.sh"

DIST="$(bash "$ROOT/packaging/clapp/package.sh")"
BIN="$DIST/$(manifest connector.cliBin "$DIST/clatch.json")"

step "clatch validate"
if CLATCH="$(find_clatch)"; then
  "$CLATCH" validate "$DIST" >&2 || fail "clatch validate rejected the depot"
  ok
else
  note "clatch not found - skipped. Put it on PATH or set CLATCH_BIN"
fi

step "help lists the declared verbs"
"$BIN" help >/dev/null || fail "\`filmcraft help\` failed"
ok

step "round-trip - agent CLI <-> FilmCraft window"
LOG="${TMPDIR:-/tmp}/filmcraft-clapp-verify.log"
CLATCH_STANDALONE=1 "$BIN" app --empty >"$LOG" 2>&1 &
PID=$!
OUT=""
for _ in $(seq 1 600); do
  if OUT="$("$BIN" status 2>&1)"; then break; fi
  OUT=""
  sleep 0.2
done
if [ -z "$OUT" ]; then
  kill "$PID" 2>/dev/null || true
  fail "\`filmcraft status\` never reached the app (120s). Tail of $LOG:
$(tail -n 20 "$LOG" 2>/dev/null | sed 's/^/      /')"
fi
printf '%s\n' "$OUT" | sed 's/^/      /' >&2
ok "\`filmcraft status\` answered"

"$BIN" exec sequence.inspect >/dev/null 2>&1 && ok "\`filmcraft exec\` reached the engine" || note "exec sequence.inspect failed (no sequence in an empty project is fine)"

"$BIN" close >/dev/null 2>&1 || true
for _ in $(seq 1 50); do kill -0 "$PID" 2>/dev/null || break; sleep 0.2; done
kill "$PID" 2>/dev/null || true

printf '\n✓ PASS - filmcraft builds, packages, and its two surfaces talk.\n' >&2
