# Animation request

You are working in an animation library repository: its source, docs, character
assets, Python client and daemon are in this workspace. A user has asked for an
animation.

## Request

{task}

- Character asset: {asset}

## Character assets

`assets/` holds 125 character stages. When the request leaves the choice open,
pick from this catalogue:

- `assets/CASTING.md` — one row per asset: joints, meshes, points, units, clip,
  face channels, licence, and the contact-sheet page cell.
- `assets/casting/sheet-01.png` … `sheet-11.png` — labelled contact sheets, 12
  thumbnails each; open the page you need with the multimodal skill.
- `animation.catalog()` returns the same facts as a Python list (filter by the
  `asset` path name, `joints`, `blend_shape_channels`, `meters_per_unit`, …);
  `animation.thumbnail(asset, out)` renders one candidate.

The 115 `assets/rocketbox/<Name>/<Name>.usdc` avatars are named
`<Role>_<Gender>_<NN>` (`Female_Adult_*`, `Male_Adult_*`, `Business_Male_*`,
`Police_Female_*`, `*_Child_*`, …) and share the `Bip01` skeleton (80 joints on
111 of them, 64 or 53 on three), so a graph written for one fits the others.
Rocketbox stages (and Fox) are centimetres (`metersPerUnit = 0.01`); the other
families are metres (`1`) — use `units` to convert a copy when two chosen
characters differ in unit or rig.

## Where to write

Write all answer files under:

```text
{source}
```

The directory already contains `build.json` and `README.md`. The default recipe
expects a `graph.json` in that directory. If the answer needs another authoring
program, put it in the same source directory and update `build.json`.

A graph is `{"times": {...}, "nodes": [...]}`. An `import` node brings in an
asset and names it with `asset`; every other node names its `input` (and a
`merge` names `inputs`). A `bone` node authors a skeleton the graph owns itself
— `{"id": "t", "type": "bone", "joint": "Target", "at": [x, y, z]}` is a
one-joint skeleton with no asset behind it (or `"joints": [...]` for several,
each with an optional `parent` and optional `translation`/`rotation`/`scale`
keys), merged in like a character and addressed as `t:Target`. The build runs with the repository root as its working
directory, so asset paths in the graph are repository-relative, for example:

```json
{ "id": "char", "type": "import", "asset": "assets/<your-chosen-character>.usdc" }
```

An `import` asset path is also resolved relative to the directory holding
`graph.json` when the path as written does not exist, so a copy you write beside
`graph.json` (in `{source}`) can be imported by its bare file name:
`{ "id": "b", "type": "import", "asset": "rocketbox_m.usdc" }`.

## Deliverable

Deliver the source files in:

```text
{source}
```

and the final rendered video at:

```text
{video_path}
```

The library's Python client lives in `python/agent_animation.py` (add `python/`
to `PYTHONPATH`). It talks to the `agent-animation-daemon` over local IPC and
starts the daemon automatically when needed:

```python
import agent_animation

client = agent_animation.connect()
client.run_graph(graph="benchmark/.../graph.json")
client.render_clip(graph="benchmark/.../graph.json", out=".../animation.mp4")
```

The video is rendered from the graph itself: `import` nodes read the character assets' USD, and
the animation the graph composes is what the renderer takes frame by frame — nothing is baked to a
USD file. `render_still(graph=..., time=t)` / `render_clip(graph=..., start=..., end=...)` render a
graph, with `node=<id>` to render one node's clip; `render_still(asset=...)` /
`render_clip(asset=...)` still render an asset's own clip. A still at one time solves only what
that time needs. `frame(graph=..., time=t)` (or `frame(asset=...)`) answers that same frame's
whole evaluation instead of a picture: every joint's local pose and world transform — translation,
rotation, scale and `basis`, its three columns — and every blend shape weight, with `joint=` /
`channel=` to narrow it. `python/agent_animation_frame.py` reads those values by joint name
(`position`, `basis`, `axis`, `local`, `weight`, `distance`, `direction`).

A graph is JSON, and in Python it is that same plain dict — `{"times": ..., "nodes": [...]}` —
so a graph can be written as a literal, generated in a loop, or loaded, patched and run with
ordinary dict and list operations: `client.run_graph(graph=graph)`.
`python/agent_animation_graph.py` holds the vocabulary a node's fields are written in (`point`,
`track`, `clip`, `controller`, `position_target`, `axes_limit` …) plus `check`, `node`,
`ancestors`, `until`, `save` and `load` over the document. `layers`, `paths`, `run_graph` and the
render commands take `node=<id>`: the graph is read only as far as that node, which is how one
node of the graph is looked at on its own. The daemon also caches each node's answer by its
configuration, its inputs and the times it is applied at, so a graph edited near its end composes
only what changed: `layers` and `run_graph` mark each layer `cached` and count `cache: {hits,
misses}` (`cache: false` composes from scratch).

From a shell, `python3 python/agent_animation_cli.py '{"name":"describe","args":{"asset":"..."}}'`
sends one JSON command to the same daemon. The topic's render command is:

```text
{render}
```

Both `run_graph` and `render_still` / `render_clip` run through the daemon, which
keeps the last opened asset and GPU state warm between calls. The animation
skill (`.agents/skills/animation/SKILL.md`) is a thin wrapper around the same
Python client if you prefer its named helpers — its functions can be called as a
skill, and in a `ptc` cell `import animation` works (as does `animation.graph(...)`,
which returns the graph builder above).

You may render preview frames or contact sheets to `/tmp` and inspect them with
the multimodal skill (below). `render_still` and `render_clip` take two overlay
arguments, both selecting joints the same way (`True`, a joint name or list of
names, or a dict with `joints` and `skeleton` / `skeletons`): `skeleton` draws
those bones' topology over the frame (plus `lines`, `dots`, `color`, `width`,
`radius`, `alpha`), and `curves` draws their trajectory curves with their key
and time nodes (plus `translation`, `rotation`, `twist`, `markers`, `nodes`,
`time_nodes`, `width`, `node_radius`, `alpha`).
`skeleton=["LFoot", "RFoot"]` is the quickest way to see where a joint actually
is. Keep the final video at `{video_path}`; do not put the video inside
`{source}`.

## Notes

- Write answer files only under `{source}`; the rest of the repository is read-only.
- Read `SPEC.md`, the docs and the crate APIs; the Python client's commands
  (`describe`, `measure`, `jumps`, `layers`, `paths`, `frame`, `run_graph`,
  `units`, `camera_add`, `camera_info`, `render_still`, `render_clip`) are the
  library's authoring surface.
- The answer is the graph: `graph.json` in `{source}` is what the harness renders
  (`render_clip(graph=..., out=...)`), so the build command must succeed and leave
  it there — nothing is baked to a USD file. Build placeholders are
  `{workspace}`, `{root}`, `{source}`, `{work}`, `{video}`, `{asset}`, `{model}`,
  `{topic}`, `{python}`, `{animation_cli}`, and `{run}`; the render command's
  graph is `{graph}`.
- The daemon binary is prebuilt and mounted read-only; do not rebuild the
  library with cargo (the Rust source is not part of your answer).
- Do not run Docker. You may and should run the Python client and renderer
  yourself to produce the delivered video at `{video_path}`; temporary previews
  can be written to `/tmp`.
- Keep the answer self-contained in `{source}`. Finish with a short summary of
  the files you wrote and any known limitations.

## Tools available to you

The authoring container has Python 3 and a read-only mount of the prebuilt
daemon binary at `/opt/animation-tools/agent-animation-daemon` (the client finds
it through `AGENT_ANIMATION_DAEMON`; outside the container it also looks in
`CARGO_TARGET_DIR` and `<repo>/target/release`). The daemon's rendezvous file
defaults to `<tempdir>/agent-animation-daemon.json` (override with
`AGENT_ANIMATION_RENDEZVOUS`).

You may put a prepared copy of an asset (a unit-converted one, say) in your
source directory, but remove temporary outputs before finishing. The final
source must contain only the authoring files and `build.json` needed to
reproduce the answer, while the final video lives at `{video_path}`.

## Media

If the task attaches a storyboard image, it is already in your input: inspect it
directly. To attach or inspect another image, video or audio file, use the
multimodal skill:

@skill(multimodal)

## Online resources

The authoring container has network access. When an answer depends on something
you cannot check inside the checkout — a character asset, a library release, a
reference — look it up with the web-search skill:

@skill(web-search) (remote://local/C:\Users\17124\.agents\skills/web-search/SKILL.md)
