---
name: animation
description: Python API for the agent-animation project — catalogue the character assets and make a casting sheet for storyboard selection, describe and measure an asset, compose/bake an animation graph, add camera bones to an asset, and render a frame or a clip. Use this instead of project command lines; benchmark matrix control is the separate animation-benchmark skill.
---

# agent-animation project API

This package is a thin wrapper around the flat Python IPC client
`python/agent_animation.py`, which talks to the long-lived
`agent-animation-daemon` and starts it on demand. The daemon owns the animation
engine, scenes and GPU renderer; the client exposes its commands
(`describe`, `measure`, `jumps`, `layers`, `paths`, `run_graph`, `units`,
`camera_add`, `camera_info`, `render_still`, `render_clip`) as Python methods.
The skill adds catalogue/casting helpers and returns Python data; there is no
command-line implementation behind it.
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

Run `catalog(paths)`, render one thumbnail per asset with `render_still` (the
middle of its first clip, framed on its rest bounds), and write`casting-sheet.png` plus `CASTING.md` under `out`. Thumbnails are cached in
`.agents/skills/animation/.cache/casting/` by asset size/mtime (a temporary
directory when the checkout is read-only); `force=True` re-renders. Returns`{"sheet", "markdown", "assets"}`.

### `thumbnail(asset, out, time=None, width=360, height=360, eye=None, target=None)`

Render one frame of `asset` to a PNG. Without `time`, uses the middle of the
first clip; without `eye`/`target`, frames the skeleton's rest bounds. Returns
`{"out", "time"}`.

## Inspection and authoring

- `describe(asset, skeleton=None)` → the asset's `describe` JSON: every joint
  (parent, rest world, rest basis — its rest world orientation as three
  columns, the form an `orientation` target's `world` takes — bone length,
  stick), the clips, key times, playback range and blend shape channels.- `measure(asset, distance=None, height=None, between=None, angle=None, channel=None, skeleton=None, from_time=None, to_time=None, step=None)` → list of
  measurements. Each entry is in the tool's own text form, e.g.
  `height=["Hips:0"]`, `angle=["LLeg:LKnee:LFoot"]`, `channel=["AK_25_JawOpen"]`.
- `jumps(asset, skeleton=None, from_time=None, to_time=None, step=None, threshold=None)` → joints whose speed changes abruptly.
- `run_graph(graph, out=None, skeleton=None, from_time=None, to_time=None, step=None)` → compose a graph and, with `out`, bake it into a copy of its imported
  asset. `graph` is a dict, JSON text, a path, or a `Graph` from the graph
  builder below; returns the `run --json` report (`times`, `range`, `layers`,
  `controllers`, `bake`).- `layers(graph, layer=None, at_time=None, from_time=None, to_time=None, step=None, skeleton=None)` → per-layer summary and residuals.
- `paths(graph, joint=None, controller=None, layer=None, view=None, out_png=None, from_time=None, to_time=None, step=None, skeleton=None)` →
  trajectories as JSON, or draws them to `out_png` when given.
- `camera_add(asset, out, eye=None, target=None, yaw=None, pitch=None, distance=None, start=None, end=None)` → seed a camera bone into a copy; returns a
  report with `skeleton`, `clip`, `keyed_at`, `eye`.
- `camera_info(asset)` → a report of the camera bone an asset has
  (`has_camera`, and its `skeleton`, `joint`, `clip`, `key_times`, `plays`).
- `units(asset, out=None, to=None, meters_per_unit=None)` → report an asset's
  stage units, or convert a copy to `m` / `cm` / `mm` / `km` / `in` / `ft` /
  `yd` (or an explicit `meters_per_unit`). Returns the units report.

### `graph(start=None, end=None, step=None)`

Start a graph as Python instead of as JSON: returns a `Graph` — the dict `run_graph`, `layers`
and `paths` read, so it goes where a path would — with one method per node kind. Every method
returns the node's id, which is what the next node's `input` names; `g.save(path)` writes the JSON
document and `Graph.load(path)` reads one back.

```python
import animation
import agent_animation_graph as ag

graph = animation.graph(start=101, end=173, step=1)
char = graph.import_asset("examples/HumanFemale.walk.usdc")
hold = graph.freeze(char, at=101)
foot = graph.move(hold, "LFoot", to=[6.5, 0.4, 10.5], emit="foot.L")
leg = graph.ik_2bone(foot, "LLeg", "LKnee", "LFoot",
                     target=ag.controller("foot.L"), pole=[-0.7, -0.7, 0.0])
animation.run_graph(graph, out="baked.usdc")      # a Graph goes where a path does
```

Node methods: `import_asset`, `merge`, `mix`, `freeze`, `move`, `turn`, `pivot`, `pin`, `aim`,
`ik_2bone`, `ik_general`, `blendshape`; `graph.add({...})` adds any other node as its JSON. `mix`
is the editor: cuts of clips of one rig placed on one clock and blended into one clip
(`ag.clip("reach", from_=140, to=168, at=132, blend=[132, 140])` is one cut). The
vocabulary the fields are written in is `agent_animation_graph` (on `sys.path` beside the client):
`point`, `path`, `joint`, `frame`, `controller`, `reference`, `world`, `local`, `direction`,
`toward`, `track`, `clip`, `parameter`, `chain`, `position_target`, `orientation_target`,
`position_constraint`, `orientation_constraint`, `bone_constraint`, `axes_limit`,
`swing_twist_limit` — and bare values work too: `[x, y, z]` is a fixed point, a name is a joint, a
number or vector is a constant track, `[[time, value], ...]` a track through its keys. Nodes are
checked as they are added: a duplicate id, an `input` naming no earlier node, a bad track or a pin
with no position raises in Python, not from the daemon.

## Rendering and assets
- `render_still(asset, out, time=None, width=960, height=720, yaw=None, pitch=None, no_camera=False, eye=None, target=None, skeleton=None, curves=None)` → render one frame to a
  PNG through the daemon's warm renderer and return `{"out", "time", "width", "height", "camera_bone", "diagnostics"}` (plus `"skeleton"` / `"curves"` when those overlays were asked for).
- `clip_video(asset, out, start=None, end=None, fps=None, step=None, width=960, height=720, yaw=None, pitch=None, no_camera=False, eye=None, target=None, skeleton=None, curves=None)` → render a clip to an H.264 mp4 and return `{"out", "frames", "width", "height", "fps", ...}`. `eye`
  and `target` are `[x, y, z]` or `"x,y,z"` and come together (a face close-up,
  for example).
- `skeleton` draws the evaluated skeleton's topology over the frame — a dot at
  every joint and a line from each parent to its child, projected with the
  frame's own camera — so the bones sit on top of the mesh they drive. It takes
  the same selector forms as `curves`: `skeleton=True` draws every joint of
  every skeleton in the configured default (amber, 2 px lines, 3 px dots); a
  joint name or a list of names draws just those joints' topology (each named
  joint gets its point and the bone from its parent); and a dict sets `joints`
  and `skeleton` / `skeletons` (which skeletons to draw), `lines` / `dots`
  (segments / points), and `color` (`#rrggbb` or `[r, g, b]` in 0–255 or 0–1),
  `width`, `radius`, `alpha`. Names are joint or skeleton paths or their last
  component (`"Hand"`, `"/Armature/Armature"`); an unknown name is an error.
- `curves` draws joint trajectory curves over the frame, the same layer the
  viewport draws for an open joint: the translation curve (cyan), the swing
  curve of its stick (amber), the twist trail (red/white/blue by angle), the
  sticks at each rotation key, and the curve's nodes — the position nodes (a
  filled cyan handle at the joint's position on every key time, `nodes`) and the
  time nodes (a purple ring at each time-curve control point, `time_nodes`; when
  a seeded identity time curve puts it on a key, it rings that handle). It takes
  the same selector forms: `curves=True` draws every joint of the selected
  skeleton, a name (or list of names) draws just those joints, and a dict sets
  `joints`, `skeleton` / `skeletons` (which skeleton's clip; one skeleton, since
  a joint's curves belong to its clip), which parts are drawn (`translation`,
  `rotation`, `twist`, `markers`, `nodes`, `time_nodes`; all on by default), and
  `width`, `node_radius` / `alpha`. Curve joints are the selected skeleton's
  joints, matched by path or last component; an unknown name is an error.
- `fetch_open_assets(only=None, force=False)` → re-download and reconvert the
  open assets in `assets/` (needs Blender and `usd-core`); returns the script's
  output text.
- `strip_animation(paths, output=None)` → strip built-in motion from USD
  asset(s), leaving a static rest-pose clip; returns the script's output text.
- `set_display_color(paths=None, only=None)` → apply the configured per-asset
  `primvars:displayColor` palette to stage(s); returns the script's output text.

## Typical flow for a storyboard creator

1. `casting_sheet()` — look at `assets/casting-sheet.png` and read
   `assets/CASTING.md` (`assets/` holds the current collection).
2. Filter `catalog()` in Python by the facts you need (e.g. an asset with
   `blend_shape_channels > 0`, or a clip whose `key_times` is long enough).
3. `describe(asset)` and `measure(asset, ...)` on the shortlist.
4. `thumbnail(asset, out, time=...)` or `clip_video(asset, out)` to look at it.
5. Author a shot with `run_graph(graph, out=...)` and render the baked copy.

The skill is a Python package. Public functions are the names in `__all__`;
helpers are private. For direct scripting, import `agent_animation` from
`python/` (add `python/` to `PYTHONPATH`): `client = agent_animation.connect()`,
then call any published command as `client.describe(asset=...)` or
`client.call("run_graph", graph=..., out=...)`.