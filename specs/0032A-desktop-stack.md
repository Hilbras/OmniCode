# 0032A — Desktop stack spike (decision record)

Status: **Accepted 2026-12-30 (W2-20)** · Decision: **Rune** (`anomalyco/rune`, MIT), pinned to
git rev `81485f63ea61d5a818ba020873cd4478aef8242e` · Fallback order: GPUI `0.3.0`, then
egui/eframe `0.38.1` + wgpu · Follow-up: `specs/0032-desktop.md` (Wave 4), W4-01..04.

## Decision

Build the desktop UI on **Rune** (Rust native GPU/CPU-fallback UI framework, MIT). It was the
default candidate in the archived desktop plan and passed every functional check in the spike,
is the only candidate with MIT as its direct crate license, posts the fastest cold start and
first frame (roughly 5× faster than GPUI/egui here), and stays inside the idle/active memory
budgets on Linux. It carries the highest startup-performance headroom for the desktop budgets
(≤100 MB idle, ≤200 MB active, ≤150 ms first frame, ≤500 ms cold start) while keeping a
native GPU renderer (Vulkan + CPU fallback) and an owned accessibility tree.

The spike's renderer ran on Mesa llvmpipe under Xvfb (software Vulkan, no DRI3 in this headless
session); **no candidate reached the 60 fps scroll target on that software rasterizer**, and
Rune's 40.2 fps is below egui's 52.8 fps in this environment. Hardware-GPU frame-rate validation
is an explicit W4-01/0032d gate; Rune's native GPU path is why the spike decision follows the
plan's default instead of the immediate-mode egui fallback. Fallback triggers are recorded below.

## Spike scope and parity

Every candidate demo (`apps/desktop-spike/{egui,gpui,rune}-demo`) implements the same workload
using its own real widgets, with shared fixtures in `apps/desktop-spike/common`:

- native window (1280×800) plus one 64×64 embedded PNG image decoded from `assets/spike.png`;
- virtualized 10,000-row list (28 pt rows) with selection and clicking;
- streaming markdown panel (headings, bullets, code, body; chunks appended during activity);
- editable single-line/IME-capable text input with visible caret/selection plumbing;
- continuous scroll activity, markdown streaming and composer typing in a 3 s active phase;
- a deterministic `--report <path>` protocol: `READY <first_frame_ms>` on stdout, `RssAnon` /
  `VmRSS` sampled from `/proc/self/status` after 1.5 s idle and after the 3 s active phase,
  scroll frame count/elapsed/fps, selected row, markdown chunk count, input text, image flag.

`apps/desktop-spike/` is excluded from the root workspace (each demo has its own `[workspace]`)
and no production crate depends on it. `scripts/desktop-spike-report.mjs` runs the three
binaries, measures external cold start (spawn → `READY`), reads each metrics JSON, computes raw
and `strip`ped binary sizes, and prints the table below.

## Measurement setup

- Host: Linux x86_64 (kernel 7.0.0), 4 cores, 15 GB RAM, Rust 1.100.1; GNOME/Wayland session was
  unavailable for frame callbacks (windows were treated as occluded), so all runs used
  `Xvfb :99 -screen 0 1440x900x24 -nolisten tcp` with `DISPLAY=:99 WAYLAND_DISPLAY=` and Mesa
  llvmpipe (`vulkan: No DRI3 support detected`). This is a software-rendered environment.
- Builds: release profile, `CARGO_PROFILE_RELEASE_DEBUG=0`, exact pins: eframe/egui `=0.38.1`,
  gpui/gpui_platform `=0.3.0` with `x11`, Rune git rev `81485f63…`; `image =0.25.10` PNG decode
  shared by all three. Rune's first clean release build took 28 min (98 workspace crates) and
  produced a 56 MB binary; egui/GPUI built in a few minutes each.
- Run: warm page cache, one run per candidate via
  `DISPLAY=:99 WAYLAND_DISPLAY= node scripts/desktop-spike-report.mjs --egui … --gpui … --rune …`
  (raw JSON from the harness was not committed). Numbers
  below are from that run; repeated direct Rune runs varied ~48–115 ms first frame and
  ~55–56 MB idle / ~83 MB active RssAnon.

## Measured results (Linux, Xvfb, llvmpipe, warm cache)

| Candidate | License | Cold start wall (ms) | First frame (ms) | Idle RssAnon (MB) | Active RssAnon (MB) | Idle VmRSS (MB) | Active VmRSS (MB) | Scroll fps | Frames / 3 s | Binary raw (MB) | Stripped (MB) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **Rune** (selected) | **MIT** | **52.3** | **48.9** | 54.6 | 81.2 | 164.5 | 191.3 | 40.2 | 121 | 55.03 | 43.75 |
| egui/eframe + wgpu | MIT OR Apache-2.0 | 246.1 | 239.1 | 40.0 | 41.1 | 155.8 | 156.9 | 52.8 | 159 | 28.05 | 20.38 |
| GPUI | Apache-2.0 | 295.0 | 289.3 | 47.4 | 48.2 | 172.0 | 172.9 | 21.3 | 64 | 40.28 | 30.41 |

Sanity checks: all three demos ended with `selected_row = 123`, appended markdown chunks
(`20`, `20`, `13` for egui/GPUI/Rune → at least the initial 3 plus streaming updates), non-empty
typed composer text (`input_text`), and `image_loaded = true`; all exited with code 0. First-frame
times are measured inside the process from `main` entry to the first rendered frame; cold start
is the harness's wall clock from spawn to the `READY` line. Rune's first frame includes its
boot path (one clean cold run of GPUI hit 2.76 s on shader/driver warm-up; the warm-cache run
is reported above and the cold-run difference is recorded as a risk).

Budget check for the chosen stack on this Linux software-rendered run:

- idle RssAnon 54.6 MB ≤ 100 MB — pass;
- active RssAnon 81.2 MB ≤ 200 MB — pass (VmRSS 191.3 MB noted; no Chromium/Node process);
- first frame 48.9 ms ≤ 150 ms — pass;
- cold start 52.3 ms ≤ 500 ms — pass;
- scroll 40.2 fps ≥ 60 fps — **not demonstrated on llvmpipe** (no candidate passed; egui 52.8).
  Must be re-measured on a real GPU in W4-01/0032d; CI scope will use Xvfb with a documented
  software-renderer allowance rather than pretending 60 fps.

## License, a11y, IME and Linux build checks

| Check | Rune | GPUI | egui/eframe |
|---|---|---|---|
| Direct license (compatible with MIT project) | MIT (workspace + `LICENSE`, `Copyright (c) 2026 Anomaly`) | Apache-2.0 | MIT OR Apache-2.0 |
| Pin strategy | git rev `81485f63ea61d5a818ba020873cd4478aef8242e` (branch `dev`, single vendor, 98 crates) | crates.io `=0.3.0` (+ `gpui_platform =0.3.0`) | crates.io `=0.38.1` (+ egui/wgpu) |
| Accessibility | `accessibility` + `a11y-tree` features compiled; owned `rune-a11y` tree with native platform adapters (Linux AT-SPI, macOS, Windows); rows are keyed list items and text labels come from the view | AccessKit compiled via `gpui_platform_linux` (x11); custom rows use `Role::ListItem` + `aria_label` + `aria_selected` | eframe default `accesskit` feature (egui-winit adapter); labels/TextEdit expose standard AccessKit nodes |
| Text input / IME | `TextEdit` + `text_input` with preedit/composition, selection, clipboard and edit features (`text-edit`, `text-selection`) | custom `EntityInputHandler` + `ElementInputHandler` (marked text underline, replace-and-mark, UTF-16 ranges, `request_virtual_keyboard`) | `TextEdit::singleline` (egui-winit IME event handling) |
| Image | `Pixels::from_rgba` decode via `image`, rendered with `El::pixels` | embedded `AssetSource` + `img("spike.png")`; `RenderImage` path available | texture upload from `ColorImage::from_rgba_unmultiplied` + painter image |
| Linux build | clean release build against pinned rev with X11 feature and embedded fonts; no additional runtime service needed (fontconfig/FreeType are optional via `text-system`, not enabled here) | x11 build works after installing pkg-config/fontconfig/freetype/xkbcommon/libxcb/xkbcommon-x11 dev files; **Wayland not smoke-tested** in this spike | clean release build; wgpu Vulkan via llvmpipe worked; no extra headers |
| macOS / Windows | stub note only: Rune declares Metal/DX12/CPU fallback and platform a11y adapters; not built in this Linux-only spike | stub note only: gpui_platform supports macOS/Windows; not built here | stub note only: eframe supports macOS/Windows; not built here |

A11y/IME verification limit (honest scope): all three a11y adapters/features are compiled in
the release binaries and wired to real widgets, but the headless Xvfb run has no AT-SPI bus and
does not drive a real IME composition; no live screen-reader tree dump or IME preedit test was
performed. W4-01 must run a live AT-SPI/VoiceOver/UIA tree check and a manual IME (including
CJK composition/caret) smoke per OS. Likewise, Wayland and macOS/Windows builds are stubs in
this spike and are gated in W4-04.

Transitive license/SBOM audit: direct crate licenses were verified from the manifests; a full
transitive license report (`cargo deny`/`cargo sbom`) is deferred to W4-01/W4-04 because this
host's `cargo-deny`/`cargo-audit` tooling is unavailable and the spike tree is excluded from
production workspaces. Rune is pinned by git rev rather than a crates.io release, so W4-01
must record the resolved rev in the desktop `Cargo.lock` and review every dependency update.

## Pin strategy and risks (Rune)

1. **Pin exactly, update deliberately.** `apps/desktop` (W4-01) depends on
   `rune = { git = "https://github.com/anomalyco/rune", rev = "81485f63ea61d5a818ba020873cd4478aef8242e", ... }`
   and commits its `Cargo.lock`; every rev bump re-runs the demo/workload report and the desktop
   state/projection tests before merging.
2. **Pre-release API churn.** Rune is a fast-moving single-vendor workspace (v0.0.1 in the
   pinned rev, 98 crates, no upstream PR acceptance). Isolate framework calls behind small
   adapter modules in `apps/desktop` and keep state machines pure so API changes stay local.
   If an upstream change blocks W4-01/W4-02, switch to GPUI (or egui as last resort) using the
   same demo as an acceptance gate; the state/projection layers are framework-independent.
3. **Build weight and compile time.** First clean Rune release build took 28 min / ~2 GB peak
   RSS on 1 job in this low-memory profile. W4 CI should cache `target`, pin toolchain, and
   keep the spike out of the root workspace build.
4. **Binary size.** 55 MB raw / 43.8 MB stripped is above the eventual ≤~25 MB compressed app
   packaging target; W4-04 must strip, profile release features (e.g. remove unused Rune
   features) and measure compressed artifacts. egui (20.4 MB stripped) is the size fallback if
   the budget is hard.
5. **Performance validation.** Software Vulkan underestimates GPU frame rate and overstates
   startup; hardware GPU (Vulkan/Metal/DX12) and real Wayland/X11 sessions must verify the
   60 fps and ≤150 ms frame budgets. CPU fallback should stay as a documented CI path, not a
   silent excuse for UI jank.
6. **Platforms and a11y.** X11 was built/run; Wayland, macOS, Windows, live AT-SPI tree and
   live IME composition remain W4-01/W4-04 gates. `#![forbid(unsafe_code)]` applies to our UI
   crates; Rune/platform FFI stays inside the selected framework/platform boundary.
7. **Spike disposition.** Keep `apps/desktop-spike/` excluded (own workspaces, ignored
   `Cargo.lock`/`target`); `scripts/desktop-spike-report.mjs` remains the reproducible metric
   harness. No production code may import the spike.

## Reproduction

See `apps/desktop-spike/README.md` for build commands (per-demo workspaces/target dirs) and the
report harness invocation. On this host the GPUI build required locally extracted
pkg-config/fontconfig/xkbcommon/libxcb dev files; a normal Linux dev install provides them
directly. Rune measurement used the cached checkout of the pinned rev; the committed manifest
uses the git rev.

## Sign-off

Measured on 2026-12-30; decision signed off by the numbers above:
**Rune** is selected for `apps/desktop` (spec 0032) with the pin strategy and risk gates above.
