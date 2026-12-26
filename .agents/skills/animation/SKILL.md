---
name: animation
description: Python API for the agent-animation project — catalogue the character assets and make a casting sheet for storyboard selection, describe and measure an asset, compose/bake an animation graph, add camera bones to an asset, and render a frame or a clip. Use this instead of project command lines; benchmark matrix control is the separate animation-benchmark skill.
---

# agent-animation project API

This package is a thin wrapper around the flat Python IPC client
`python/agent_animation.py`, which talks to the long-lived
`agent-animation-daemon` and starts it on demand. The daemon owns the animation
engine, scenes and GPU renderer; the client exposes its commands
(`describe`, `measure`, `jumps`, `layers`, `paths`, `frame`, `run_graph`, `units`,
`camera_add`, `camera_info`, `render_still`, `render_clip`) as Python methods.
The skill adds catalogue/casting helpers and returns Python data; there is no
command-line implementation behind it.
Benchmark control (`plan`, `start`, `status`, `logs`, `stop`, `verify`) is in
the `animation-benchmark` skill, not here.

## Character survey and casting

### `catalog(paths=None)`

List every `.usd` / `.usda` / `.usdc` / `.usdz` under `paths` (default
`["assets"]`) as a list of dicts, each condensed from `describe`:

- `asset`, `skeleton`, `joints`, `meshes`, `points`, `meters_per_unit`
  (`0.01` = centimetres, `1` = metres; the character's own unit)
- `clips`: `path`, `joints`, `key_times`, `playback_range`, `channels`,
  `resting_channels`
- `blend_shape_channels`, `blend_shape_targets`, `face_aliases`
- `time_codes_per_second`, `time_range`, `rest_bounds` (`[[min], [max]]` of the
  skeleton's rest joint positions in stage units), `license`, `diagnostics`
- `error` instead of the facts when the asset cannot be opened

### `casting_sheet(paths=None, out="assets", size=360, force=False, per_page=0, columns=0)`

Run `catalog(paths)`, render one thumbnail per asset with `render_still` (the
middle of its first clip, framed on its rest bounds), and write `CASTING.md`
under `out`. With `per_page=0` it writes one `casting-sheet.png` (3 columns
wide by default). With `per_page=N` it writes pages
`<out>/casting/sheet-01.png` … holding N thumbnails each (`columns` wide,
default 4) and `CASTING.md` names the page and cell holding each asset — use
that for a large set, because one sheet of 100+ assets is thousands of pixels
tall and unreadable as an image. Thumbnails are cached in
`.agents/skills/animation/.cache/casting/` by asset size/mtime (a temporary
directory when the checkout is read-only); `force=True` re-renders. Returns
`{"sheet", "markdown", "assets"}` (or `"sheets"` as a list of page paths when
paged).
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
- `run_graph(graph, out=None, skeleton=None, node=None, from_time=None, to_time=None, step=None, cache=None)` → compose a graph and, with `out`, bake it into a copy of its imported
  asset. `graph` is a dict, JSON text or a path; `node` names the node to read
  the graph only as far as — only the nodes it reads are composed, and with
  `out` it is that node's clip that is baked. Returns the `run --json` report
  (`times`, `range`, `layers`, `controllers`, `bake`, `cache`).
- `layers(graph, layer=None, at_time=None, from_time=None, to_time=None, step=None, skeleton=None, node=None)` → per-layer summary and residuals; `node` reads the graph only as far as that node. `at_time` answers one time on its own: only the nodes and sampled times that time needs are solved — a pointwise node once, an `ik_general` with `warm_start` over the chain of sampled times up to it — and each layer of the answer carries `solved`, how many sampled times it was solved at. (Needs `step` on the graph's `times`; without it the whole clock is composed.)
- `paths(graph, joint=None, controller=None, layer=None, view=None, out_png=None, from_time=None, to_time=None, step=None, skeleton=None, node=None, cache=None)` →
  trajectories as JSON, or draws them to `out_png` when given; `node` traces
  that node's clip instead of the graph's last one.
- `frame(graph=None, asset=None, time=None, node=None, joint=None, channel=None, skeleton=None, skinning=False, cache=None)` → the whole evaluation of one frame: every joint's local pose and world transform, every blend shape weight, the clip's `range` and the cache counters. `graph` (with `node`) composes at `time` on demand, as a still does; `asset` evaluates the asset's clip; `joint` / `channel` narrow the answer. The answer is a frame dict with reading helpers (below).
- `layers`, `paths`, `frame`, `run_graph`, `render_still` and `clip_video` answer a graph
  from the daemon's node cache: a node is kept by its configuration, the flows
  it reads and the times it is applied at, so an edited graph reuses every node
  the edit did not touch. Each layer of `layers` / `run_graph` carries `cached`
  and each answer a `cache: {hits, misses}`; pass `cache=False` to compose from
  scratch.
- `camera_add(asset, out, eye=None, target=None, yaw=None, pitch=None, distance=None, start=None, end=None)` → seed a camera bone into a copy; returns a
  report with `skeleton`, `clip`, `keyed_at`, `eye`.
- `camera_info(asset)` → a report of the camera bone an asset has
  (`has_camera`, and its `skeleton`, `joint`, `clip`, `key_times`, `plays`).
- `units(asset, out=None, to=None, meters_per_unit=None)` → report an asset's
  stage units, or convert a copy to `m` / `cm` / `mm` / `km` / `in` / `ft` /
  `yd` (or an explicit `meters_per_unit`). Returns the units report.

### `frame(...)` — reading one evaluated frame

`frame` answers the pose rather than a picture. The frame's `skeleton` holds
`joints` — each with `name`, `short`, `part` / `qualified` for a merged graph,
`parent`, `local` (`translation`, `rotation` as `(w, x, y, z)`, `scale`) and
`world` (`translation`, `rotation`, `scale`, `basis` — its three columns, the
form an `orientation` target's `world` takes) — and `blend_shapes`, each
`{name, weight}`. `skinning=True` adds the renderer's `world * inverse(bind)`
matrices; `joint` and `channel` narrow the answer to what was asked for.

The frame reads its values by any joint name the rig answers to (a path, a
short name, `<import id>:<short>`):

```python
f = animation.frame(graph=g, time=84)
f.position("a:hand_r")            # world position
f.basis("b:hand_r")               # world basis, three columns
f.axis("b:hand_r", "y")           # one column of that basis
f.local("b:hand_r")               # local translation / rotation / scale
f.weight("JawOpen")               # a blend shape weight
f.distance("a:hand_r", "b:hand_r")
f.direction("b:hand_r", "b:middle_01_r")
```

The same readers are in `agent_animation_frame` (which the skill puts on
`sys.path`) for a plain dict — `joint`, `parent`, `local`, `position`,
`rotation`, `basis`, `axis`, `weight`, `weights`, `distance`, `direction` — and
`agent_animation_frame.Frame(data)` wraps the dict with them as methods.

### `graph(start=None, end=None, step=None)`

A graph in Python is the document itself — `{"times": {...}, "nodes": [...]}`, a plain `dict` — so
`graph(...)` starts that dict and nodes are appended, patched and generated with Python's own list
and dict operations. `agent_animation_graph` (on `sys.path` beside the client) holds the vocabulary
a node's fields are written in and helpers over the document; it builds nothing that has to be
passed back through it.

```python
import animation
import agent_animation_graph as ag

g = animation.graph(start=101, end=173, step=1)
g["nodes"] += [
    {"id": "char", "type": "import", "asset": "examples/HumanFemale.walk.usdc"},
    {"id": "hold", "type": "freeze", "input": "char", "at": 101},
    {"id": "foot", "type": "move", "input": "hold", "joint": "LFoot",
     "to": [6.5, 0.4, 10.5], "emit": "foot.L"},
    {"id": "leg", "type": "ik_2bone", "input": "foot",
     "root": "LLeg", "middle": "LKnee", "end": "LFoot",
     "target": ag.controller("foot.L"), "pole": ag.direction([-0.7, -0.7, 0.0])},
]
ag.check(g)                                      # ids, inputs, cycles
animation.run_graph(g, out="baked.usdc")         # a dict goes where a path does
ag.save(g, "graph.json"); g2 = ag.load("graph.json")
```

A node's fields are the JSON ones `docs/animation-graph.md` writes: `import` names its `asset`,
`merge` and `mix` name their `inputs`, every other node takes one `input`. A `bone` node is a
skeleton the graph authors itself — no asset behind it: `{"id": "t", "type": "bone", "joint":
"Target", "at": [0.1, 0.0, 1.2]}` (or `{"id": "t", **ag.bone("Target", at=[0.1, 0.0, 1.2])}`) is a
source flow like an `import`'s; for several joints write `"joints": [{...}]` (or
`ag.bone(joints=[ag.bone_joint("Wrist", at=...), ag.bone_joint("Pole", parent="Wrist", at=...)])`),
each with an optional `parent` and optional `translation`/`rotation`/`scale` key lists — the clip
curves it moves on. Merge it with a character's and its joints are `t:Wrist`, `t:Pole` — moved,
turned, pinned, solved toward and named as an `orientation`'s target bone like any other joint.
The vocabulary is `bone`, `bone_joint`, `point`, `path`, `joint`, `frame`, `controller`,
`reference`, `world`, `local`, `direction`,
`toward`, `track`, `clip`, `parameter`, `chain`, `position_target`, `orientation_target`,
`position_constraint`, `orientation_constraint`, `bone_constraint`, `axes_limit`,
`swing_twist_limit` — each returns the JSON value its field takes (`ag.point(1, 2, 3)` →
`{"point": [1.0, 2.0, 3.0]}`, `ag.track((0, 0.0), (24, 1.0))` → `[[0.0, 0.0], [24.0, 1.0]]`), and
`ag.clip("reach", from_=140, to=168, at=132, blend=[132, 140])` builds one `mix` cut. `mix` is the
editor: cuts of clips of one rig placed on one clock and blended into one clip.

Over the document: `ag.check(g)` refuses a duplicate id, a read naming no node, a cycle and a mix
cut that is not one of the mix's inputs (the daemon settles field names and values and names the
node it refused); `ag.node(g, id)` is that node's dict, `ag.ancestors(g, id)` the ids it reads,
`ag.until(g, id)` the graph cut down to them, and `ag.to_json`/`ag.save`/`ag.load` the file form.

To look at one node's clip rather than the graph's last one: `render_node(g, "leg",
out="leg.mp4")` renders it straight from the composed animation (no USD written), and
`run_graph(g, node="leg", out="node.usdc")` bakes it to a copy if a file is what you want.

## Rendering and assets
- `render_still(asset=None, out=None, time=None, width=960, height=720, yaw=None, pitch=None, no_camera=False, eye=None, target=None, skeleton=None, curves=None, graph=None, node=None)` → render one frame to a
  PNG through the daemon's warm renderer and return `{"out", "time", "width", "height", "camera_bone", "diagnostics"}` (plus `"skeleton"` / `"curves"` when those overlays were asked for).
  `graph` (with `node`, one of its nodes) renders the graph's own animation —
  **nothing is baked to USD** — and with `time` only what that time needs is
  solved; `asset` renders an asset's clip.
- `clip_video(asset=None, out=None, start=None, end=None, fps=None, step=None, width=960, height=720, yaw=None, pitch=None, no_camera=False, eye=None, target=None, skeleton=None, curves=None, graph=None, node=None)` → render a clip to an H.264 mp4 and return `{"out", "frames", "width", "height", "fps", ...}`; `graph` plays the graph's composed animation (start/end default to its range), `asset` the asset's clip. `eye`
  and `target` are `[x, y, z]` or `"x,y,z"` and come together (a face close-up,
  for example).
- `render_node(graph, node, out, time=None, **shot)` → render one graph node's
  clip (or, with `time`, one frame of it) to `out`, straight from the composed
  animation (no USD written): `render_still` with `time`, `clip_video` without,
  and their shot arguments (`start`, `end`, `fps`, `step`, `width`, `height`,
  `yaw`, `pitch`, `no_camera`, `eye`, `target`, `skeleton`). The way to look at
  an intermediate node — a limb solve, a `mix` cut, the animation before a
  merge — without disturbing the graph.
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

1. `casting_sheet()` — read `assets/CASTING.md` (the catalogue of every
   asset's facts) and look at the contact-sheet pages
   `assets/casting/sheet-*.png` (or `assets/casting-sheet.png` for a small
   set) with the multimodal skill.2. Filter `catalog()` in Python by the facts you need (e.g. an asset with
   `blend_shape_channels > 0`, or a clip whose `key_times` is long enough).
3. `describe(asset)` and `measure(asset, ...)` on the shortlist.
4. `thumbnail(asset, out, time=...)` or `clip_video(asset, out)` to look at it.
5. Author a shot with `run_graph(graph, out=...)` and render the baked copy.

The skill is a Python package. Public functions are the names in `__all__`;
helpers are private. For direct scripting, import `agent_animation` from
`python/` (add `python/` to `PYTHONPATH`): `client = agent_animation.connect()`,
then call any published command as `client.describe(asset=...)` or
`client.call("run_graph", graph=..., out=...)`.