# FilmCraft as a clapp

FilmCraft ships as a Clatch app: Clatch launches the editor window for the human, and the
agent drives the same open project through the `filmcraft` command. The contract is
[`clappkit/docs/`](../clappkit/docs/index.md); this page is how FilmCraft meets it.

## 1. Shape

| piece | where | is |
|---|---|---|
| manifest | `clatch.json` | identity, launch, the 16 agent verbs, the `changed` signal |
| the clapp | `apps/filmcraft-clapp` | one binary, two roles: `filmcraft app` and `filmcraft <verb>` |
| the window | `apps/filmcraft` | the existing egui editor, unchanged, run by the clapp |
| the SDK | `clappkit/` | control pipe, private GUI<->CLI socket, role dispatch (excluded from the workspace) |
| packaging | `packaging/clapp/` | `package.sh` -> `pkg/`, `pack.sh` -> `.clapp`, `verify.sh` the gate |

`filmcraft app` registers with Clatch, starts `editor/filmcraft` with `--control` on a free
loopback port and a fresh token only it knows, and serves the agent's CLI on clappkit's
private socket. Every verb goes CLI -> socket -> app -> the editor's control channel
([control-protocol.md](control-protocol.md)), so the agent reaches everything the menus,
panels and `filmcraft-cli` can do. The app exits when the window closes, and closes the
window when Clatch stops it (`app.quit`: unsaved work stays in the recovery journal).

## 2. Signals

| id | type | when |
|---|---|---|
| `changed` | context | the project's revision moved with no agent call in flight, then held still for 3 s |

Only the human's edits signal: every agent call re-reads the revision afterwards and takes
it as the baseline. A human edit made during an agent call is folded into that call.

## 3. Build and ship

Bash (Git Bash on Windows) with `cargo` and `node`:

```sh
bash packaging/clapp/verify.sh      # build -> package -> clatch validate -> CLI <-> window
bash packaging/clapp/pack.sh        # ai.storyteller.filmcraft-<version>-<os>-<arch>.clapp
clatch install ./ai.storyteller.filmcraft-*.clapp && clatch run ai.storyteller.filmcraft
filmcraft status
```

Dev without Clatch: `CLATCH_STANDALONE=1 target/release/filmcraft-clapp app`, then
`target/release/filmcraft-clapp status`. `FILMCRAFT_CLAPP_EDITOR_DIR` points the clapp at
another editor build.

A depot carries one OS. `package.sh` builds for the host. On macOS it wraps the clapp and the
editor in one ad-hoc-signed `bin/FilmCraft.app` (the clapp is the bundle's executable, the
editor sits in `Contents/MacOS/editor/`), and the depot manifest's `launch.macos` and `cliBin`
point inside it.

CI: `.github/workflows/clapp.yml` builds and packs the `.clapp` for Windows x64 and macOS
arm64 on every push and pull request (download it from the run's artifacts). Pushing a `v*`
tag also attaches both `.clapp` files to a GitHub release.
