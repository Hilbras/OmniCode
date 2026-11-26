# Computer control

> **Status:** current · **Last reviewed:** 2026-11-26 · **Audience:** OmniCode users, operators, and contributors  
> English is the canonical source. Start at the [manual index](../index.md); see also the [feature inventory](../../../FEATURES.md) and [roadmap](../../../ROADMAP.md).

> Ported from the pre-rename tree (`docs/architecture/computer-control.md`);
> paths updated to this tree and every status claim re-verified on
> 2026-11-26. Original author: Hilbras.

`packages/engine/src/features/computerUse/` adds the `ComputerController`
seam: a platform-independent interface for seeing and operating a machine, with
an Ubuntu/X11 adapter behind it.

The comment-free zones in this tree are `packages/core`, `packages/server`,
and `packages/transcript` (enforced by `scripts/check-no-comments.mjs`); the
feature lives in `packages/engine`, which allows comments — this page remains
the design rationale either way.

## Layering

```
agent (model chooses the action)
  |
  v
computer.* tools           zod schema in, structured result out
  |
  v
ComputerController         validates coordinates, records actions, tracks state
  |
  v
ComputerBackend             the interface an adapter implements
  |
  v
UbuntuBackend              xdotool / wmctrl / import / xrandr
  |
  v
X11 desktop
```

The model never names an OS API. Everything platform-specific is behind
`ComputerBackend`, so a macOS or Windows adapter is a new file and no change
above it.

## Files

| File | Role |
|---|---|
| `types.ts` | `ComputerBackend` interface, geometry and window types, `ComputerControlError` |
| `computerController.ts` | Validation, action recording, state snapshot, loop detection |
| `ubuntuBackend.ts` | X11 bindings; `parseGeometry`, `parseMonitors`, `parseWindows`, `normalizeKey` |
| `observation.ts` | Failure classes, `observationPolicy`, `LoopDetector`, `ComputerState` |
| `computerUseService.ts` | DI service; owns the controller and the media handoff |
| `computerUseFeature.ts` | Feature registration, gated on the experimental flag |
| `flag.ts` | `OMNICODE_EXPERIMENTAL_COMPUTER_USE` |
| `tools/computer-use.ts` | zod schemas and tool service identifiers |
| `tools/computerUseTools.ts` | The five tools |

## Three decisions worth knowing

**Coordinates are validated before they reach the desktop.** A click at
(99999, 0) is almost always the model doing arithmetic wrong. Letting the X
server silently ignore it and return "success" teaches the model that clicks
work when they did not, so `ComputerController` rejects out-of-bounds and
non-integer points with `failureClass: 'invalid_action'` and the actual screen
size in the message.

**Errors carry a class, and the class is actionable.** Every backend failure
becomes a `ComputerControlError` with one of nine classes (`transient`,
`environment`, `invalid_action`, `authentication`, `network`, `application`,
`tool`, `model`, `unknown`). A missing binary is not a crash: `UbuntuBackend`
maps `ENOENT` to class `environment` and names the dependency, so the tool
returns "Computer control requires 'xdotool', which is not installed" instead of
dying at import.

**Key aliases are normalized at the edge.** The model is told it may say
`enter`, `esc`, `cmd` or `pageup`; `normalizeKey` maps those to the names
xdotool wants. Keeping the translation in the adapter means the tool schema can
stay in the model's vocabulary.

## Screenshots reach the model through the existing media path

No new plumbing was needed. `MediaStore` is content-addressed, so two identical
frames — common when a click changed nothing — collapse to one stored object.
`ComputerScreenshotTool` writes the PNG and returns an `image_url` content part
plus a text summary carrying the geometry and the focused window, so a model
that cannot see images still learns something.

## Observation policy

`observationPolicy(reason)` decides whether an action earns a fresh frame:

| Reason | Screenshot | State |
|---|---|---|
| `after_failure` | yes | yes |
| `after_navigation`, `after_major_change` | yes | yes |
| `before_important_action` | yes | yes |
| `after_click` | yes | no |
| `after_typing` | no | no |
| `manual` | yes | yes |

Full-resolution frames are the dominant context cost in a computer-use loop. An
unconditional capture per action fills a context window in a few dozen actions,
so failures and navigations always earn one and typing does not.

## Environment notes

Verified on the dev machine (Ubuntu 26.04.1, display `:0`) with `xdotool`,
`wmctrl` and ImageMagick installed to a user-local prefix
(`~/.local/opt/omnicode-computer-tools`) — this account has the `sudo` group but
`sudo` requires a password, and asking for one is not acceptable, so the
packages were fetched with `apt-get download` and extracted with `dpkg-deb -x`.

| Capability | Result |
|---|---|
| `xrandr --query` | 1366x768, single primary `eDP-1` |
| `xdotool getdisplaygeometry` | `1366 768` |
| `xdotool mousemove` + `getmouselocation` | cursor moved to exactly (100, 200) and read back |
| `xdotool key` | dispatched |
| `xdotool search` / `getwindowname` / `getwindowgeometry --shell` | returned a real window |
| screen capture | **blocked** — `X_GetImage` returns `BadMatch` |

The capture failure is an environment limit, not a bug. Under Wayland with a
compositor that does not grant screen capture to arbitrary clients, `import`
and `xwd` both fail on `X_GetImage`. It matters for the autonomy goal: the
"see the screen" capability has no working path here yet, and neither
ImageMagick nor xwd can supply it. On a plain X11 session, or with a
compositor running, `import -window root` works — that is the path the adapter
targets. Portal-based capture (`xdg-desktop-portal` `ScreenCast`) is the
Wayland-correct answer and is not implemented.

### One bug this found

A tool that *runs and then fails* was leaking a raw exec error, while only
`ENOENT` became a `ComputerControlError`. To the model those looked identical:
an `X_GetImage` `BadMatch` from a compositor that forbids capture reported
itself the same way as a bad argument. `classifyToolFailure` now maps tool
output onto the nine action-failure classes, so recovery has something to
branch on.

## Enabling

Off by default. The feature is assembled only when the flag is on, so a machine
with no display pays nothing:

```sh
OMNICODE_EXPERIMENTAL_COMPUTER_USE=1 omnicode
```

Tools: `ComputerScreenshot`, `ComputerClick`, `ComputerType`, `ComputerKey`,
`ComputerApplication` — all five are in the `agent` profile allowlist.

## Testing note

`computerController.test.ts` drives a fake backend, so coordinate validation,
failure classification, action records and loop detection are all proven without
a display. `ubuntuBackend.test.ts` pins the parsers to captured real output.

One test detail worth keeping: the click tests assert that a rejected
coordinate never reaches the backend (`expect(backend.calls).toHaveLength(0)`).
Validation that runs but still dispatches would defeat the point.

## Current status (2026-11-26)

Both items this page originally listed under "Not built here" now exist:

- **Browser control** shipped as the DOM-mode half —
  `packages/engine/src/features/computerUse/browser/`; see
  [`browser-control.md`](./browser-control.md).
- **The supervisory loop above the turn** shipped as
  `runSupervisor.ts`, wired into the goal feature's continuation path — see
  [`run-supervisor.md`](./run-supervisor.md).
---

**Related:** [Manual index](../index.md) · [Features](../../../FEATURES.md) · [Roadmap](../../../ROADMAP.md) · [Repository](https://github.com/Hilbras/OmniCode)
