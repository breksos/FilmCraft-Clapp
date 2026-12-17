# Shared by the clapp scripts. Bash: macOS, Linux, and Git Bash on Windows.
set -eu
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)"
DEPOT="$ROOT/pkg"

step() { printf '\n▸ %s\n' "$*" >&2; }
ok()   { printf '  ✓ %s\n' "${*:-ok}" >&2; }
note() { printf '  · %s\n' "$*" >&2; }
fail() { printf '  ✗ %s\n' "$*" >&2; exit 1; }

host_os() {
  case "$(uname -s)" in
    Darwin) echo macos ;;
    Linux) echo linux ;;
    MINGW*|MSYS*|CYGWIN*) echo windows ;;
    *) fail "unsupported host: $(uname -s)" ;;
  esac
}
host_arch() {
  case "$(uname -m)" in
    x86_64|amd64) echo x64 ;;
    arm64|aarch64) echo arm64 ;;
    *) uname -m ;;
  esac
}
exe_suffix() { [ "$(host_os)" = windows ] && echo .exe || true; }

# A field of clatch.json (dotted path), via node, which every clapp toolchain has.
manifest() {
  node -e '
    const m = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
    const v = process.argv[2].split(".").reduce((o, k) => (o == null ? o : o[k]), m);
    if (v == null) process.exit(1);
    process.stdout.write(String(v));
  ' "${2:-$ROOT/clatch.json}" "$1"
}

find_clatch() {
  if [ -n "${CLATCH_BIN:-}" ] && [ -x "$CLATCH_BIN" ]; then echo "$CLATCH_BIN"; return; fi
  command -v clatch 2>/dev/null || command -v clatch.exe 2>/dev/null || return 1
}
