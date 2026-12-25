---
name: animation
description: Python API for the agent-animation project — catalogue the character assets and make a casting sheet for storyboard selection, describe and measure an asset, compose/bake an animation graph, add camera bones to an asset, and render a frame or a clip. Use this instead of project command lines; benchmark matrix control is the separate animation-benchmark skill.
---

# agent-animation project API

This package is the project-facing Python API. The agent calls these functions;
they drive the project's own `agent-animation-tool` and `clip_video` binaries
from Python (building them on first use) and return Python data. Nothing here is
exposed as a shell command, and nothing produces or invents alias tables: the
channel names are the asset's own.

Benchmark control (`plan`, `start`, `status`, `logs`, `stop`, `verify`) is in
the `animation-benchmark` skill, not here.

## Character survey and casting

### `catalog(paths=None)`

List every `.usd` / `.usda` / `.usdc` / `.usdz` under `paths` (default
`["assets"]`) as a list of dicts, each condensed from `describe`:

- `asset`, `skeleton`, `joints`, `meshes`, `points`
- `clips`: `path`, `joints`, `key_times`, `playback_range`, `channels`,
  `resting_channels`
- `blend_shape_channels`, `blend_shape_targets`, `face_aliases`
- `time_codes_per_second`, `time_range`, `rest_bounds` (`[[min], [max]]` of the
  skeleton's rest joint positions in stage units), `license`, `diagnostics`
- `error` instead of the facts when the asset cannot be opened

### `casting_sheet(paths=None, out="assets", size=360, force=False)`

Run `catalog(paths)`, render one thumbnail per asset with `clip_video` (the
middle of its first clip, framed on its rest bounds), and write
`casting-sheet.png` plus `CASTING.md` under `out`. Thumbnails are cached in
`.agents/skills/animation/.cache/casting/` by asset size/mtime; `force=True`
re-renders. Returns
`{"sheet", "markdown", "assets"}`.

### `thumbnail(asset, out, time=None, width=360, height=360, eye=None, target=None)`

Render one frame of `asset` to a PNG. Without `time`, uses the middle of the
first clip; without `eye`/`target`, frames the skeleton's rest bounds. Returns
`{"out", "time"}`.

## Inspection and authoring

- `describe(asset, skeleton=None)` → the asset's `describe` JSON: every joint
  (parent, rest world, bone length, stick), the clips, key times, playback range
  and blend shape channels.
- `measure(asset, distance=None, height=None, between=None, angle=None, channel=None, skeleton=None, from_time=None, to_time=None, step=None)` → list of
  measurements. Each entry is in the tool's own text form, e.g.
  `height=["Hips:0"]`, `angle=["LLeg:LKnee:LFoot"]`, `channel=["AK_25_JawOpen"]`.
- `jumps(asset, skeleton=None, from_time=None, to_time=None, step=None, threshold=None)` → joints whose speed changes abruptly.
- `run_graph(graph, out=None, skeleton=None, from_time=None, to_time=None, step=None)` → compose a graph and, with `out`, bake it into a copy of its imported
  asset. `graph` is a dict, JSON text, or a path; returns the `run --json`
  report (`times`, `range`, `layers`, `controllers`, `bake`).
- `layers(graph, layer=None, at_time=None, from_time=None, to_time=None, step=None, skeleton=None)` → per-layer summary and residuals.
- `paths(graph, joint=None, controller=None, layer=None, view=None, out_png=None, from_time=None, to_time=None, step=None, skeleton=None)` →
  trajectories as JSON, or draws them to `out_png` when given.
- `camera_add(asset, out, eye=None, target=None, yaw=None, pitch=None, distance=None, start=None, end=None)` → seed a camera bone into a copy; returns the
  tool's report text.
- `camera_info(asset)` → the camera bone an asset has, as text.

## Rendering and assets

- `clip_video(asset, out, start=None, end=None, fps=None, step=None, width=960, height=720, yaw=None, pitch=None, no_camera=False, eye=None, target=None)` → render a clip to an H.264 mp4 and return `{"out", "output"}`. `eye`
  and `target` are `[x, y, z]` or `"x,y,z"` and come together (a face close-up,
  for example).
- `fetch_open_assets(only=None, force=False)` → re-download and reconvert the
  open assets in `assets/` (needs Blender and `usd-core`); returns the script's
  output text.

## Typical flow for a storyboard creator

1. `casting_sheet()` — look at `assets/casting-sheet.png` and read
   `assets/CASTING.md` (`assets/` holds the current collection).
2. Filter `catalog()` in Python by the facts you need (e.g. an asset with
   `blend_shape_channels > 0`, or a clip whose `key_times` is long enough).
3. `describe(asset)` and `measure(asset, ...)` on the shortlist.
4. `thumbnail(asset, out, time=...)` or `clip_video(asset, out)` to look at it.
5. Author a shot with `run_graph(graph, out=...)` and render the baked copy.

The skill is a Python package. Public functions are the names in `__all__`;
helpers are private.
