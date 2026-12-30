# Desktop stack spike (spec 0032A)

Throwaway comparison of the three candidates from spec 0032A: **Rune**, **GPUI**, and
**egui/eframe + wgpu**. Each demo implements the same workload: native window, virtualized
10,000-row list, streaming markdown, editable text input, click/scroll, and one embedded PNG.
This directory is **not** part of the root Cargo workspace, and no production code depends on it.

## Layout

- `common/` — shared fixtures (`assets/spike.png`, stream chunks) and the metrics protocol
  (`--report <path>`, `READY <ms>` on stdout, `METRICS <json>` + JSON file at exit).
- `egui-demo/` — eframe `=0.38.1` + wgpu (default features, AccessKit).
- `gpui-demo/` — `gpui =0.3.0` + `gpui_platform =0.3.0` with the `x11` feature; a small
  `EntityInputHandler` text field lives in `src/input*.rs`; rows carry AccessKit roles/labels.
- `rune-demo/` — `anomalyco/rune` pinned to git rev
  `81485f63ea61d5a818ba020873cd4478aef8242e` (MIT), features `full-runtime`, `text-full`,
  `text-edit`, `text-selection`, `embedded-fonts`, `virtual-list`, `headless`, `png`, `x11`,
  `accessibility`, `a11y-tree`, `cpu-boot`, `retained-paint`, `json`; extensionless rune
  dependencies are not used, each demo is its own workspace.

## Build

```sh
# Run from the repository root; use separate target dirs to avoid mixing workspaces.
CARGO_TARGET_DIR=$HOME/.cache/desktop-spike-target/egui cargo build --release --manifest-path apps/desktop-spike/egui-demo/Cargo.toml
CARGO_TARGET_DIR=$HOME/.cache/desktop-spike-target/gpui cargo build --release --manifest-path apps/desktop-spike/gpui-demo/Cargo.toml
CARGO_TARGET_DIR=$HOME/.cache/desktop-spike-target/rune cargo build --release --manifest-path apps/desktop-spike/rune-demo/Cargo.toml
```

On this Linux host the GPUI X11 build needed `pkg-config`, fontconfig, xkbcommon and libxcb
development files (the host had runtime libraries only). The spike build extracted `pkgconf`,
`libfontconfig-dev`, `libfreetype-dev`, `libexpat1-dev` and `pkgconf-bin`/`libpkgconf7` locally
and passed `PKG_CONFIG_PATH`, `LIBRARY_PATH`, `LD_LIBRARY_PATH` and `C_INCLUDE_PATH`; a normal
developer machine with `libfontconfig1-dev libxkbcommon-dev libxcb1-dev` needs none of that.
The Rune spike measurements were taken from a local checkout of the exact pinned revision;
the committed manifest uses the git rev. `Cargo.lock` and `target/` are ignored here.

## Run / measure

The report harness is `scripts/desktop-spike-report.mjs` (no production dependency). It runs
each binary with `--report <json>`, measures external cold start from spawn to the `READY` line,
reads the final metrics JSON, computes raw/stripped binary sizes and prints a markdown table:

```sh
# Any X server works; a virtual display avoids compositor throttling in headless CI:
Xvfb :99 -screen 0 1440x900x24 -nolisten tcp &
DISPLAY=:99 WAYLAND_DISPLAY= \
  node scripts/desktop-spike-report.mjs \
    --egui  $HOME/.cache/desktop-spike-target/egui/release/egui-demo \
    --gpui  $HOME/.cache/desktop-spike-target/gpui/release/gpui-demo \
    --rune  $HOME/.cache/desktop-spike-target/rune/release/rune-demo \
    --out spike-report.json
```

`--json` prints the raw array; `SPIKE_EGUI_BIN`/`SPIKE_GPUI_BIN`/`SPIKE_RUNE_BIN` override the
default per-demo `target/release/<demo>` paths. Each demo reports `RssAnon` and `VmRSS` sampled
from `/proc/self/status` after 1.5 s idle and after a 3 s active phase (scroll offset moves
every frame, markdown chunks append, composer text grows), plus first-frame elapsed time,
scroll frames/elapsed/fps, selected row 123, markdown chunk count, input text and image-loaded.

The decision and measured numbers are recorded in `specs/0032A-desktop-stack.md`; the selected
stack is **Rune**. This spike is kept only as reproducible evidence and is excluded from builds.
