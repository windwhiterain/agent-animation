# Casting: surveying the characters before a storyboard

An agent that plans a storyboard needs to pick a character for a shot before it
writes a graph. Doing that one asset at a time — opening a USD, reading
`describe`, imagining what it looks like — is slow. The project's agent-facing
API is the Python package at `.agents/skills/animation` (skill name `animation`);
benchmark matrix control stays in `.agents/skills/animation-benchmark`. Two of
its functions make the survey one step: a **catalog** of every asset's facts,
and a **casting sheet** that puts one rendered frame of each beside those facts.

The skill is a thin wrapper over `python/agent_animation.py`, which talks to the
long-lived `agent-animation-daemon` over local IPC; nothing here is an agent
command line.

## 1. `animation.catalog(paths=None)`

```python
from animation import catalog

entries = catalog()                 # default: ["assets"]
entries = catalog(["assets", "examples"])
```

`catalog` walks the paths it is given for `.usd` / `.usda` / `.usdc` / `.usdz`
and returns one dict per asset, condensed from `describe`:

| Field | Meaning |
| --- | --- |
| `asset` | the asset path (relative to the repository root when under it) |
| `skeleton`, `joints` | the skeleton the graph would use and its joint count |
| `meshes`, `points` | skinned meshes and their total point count |
| `meters_per_unit` | the stage's own unit: `0.01` = centimetres (Fox, Rocketbox), `1` = metres (the rest) |
| `clips` | each clip's `path`, `joints`, `key_times` count, `playback_range`, `channels`, `resting_channels` |
| `blend_shape_channels` | blend shape channels over all clips |
| `blend_shape_targets` | blend shape targets over all meshes |
| `face_aliases` | aliases in the asset's own sidecar, if it ships one |
| `time_codes_per_second`, `time_range` | stage rate and stage range |
| `rest_bounds` | `[[min], [max]]` of the skeleton's rest joint positions, in stage units |
| `license` | the adjacent licence file, if one names the asset or is a `LICENSE*` file of the directory |
| `diagnostics` | the import diagnostics `describe` reports |

An asset that fails to open appears with `error` rather than aborting the list.
No roles or tags are invented; the fields are what `describe` reports.

Filtering is ordinary Python:

```python
from animation import catalog

shortlist = [
    entry for entry in catalog()
    if entry.get("blend_shape_channels")
    and any(clip["key_times"] > 1 for clip in entry["clips"])
]
```

## 2. The casting sheet

```python
from animation import casting_sheet

casting_sheet()                              # one assets/casting-sheet.png
casting_sheet(per_page=12, columns=4)        # assets/casting/sheet-01.png ...
```

`casting_sheet(paths=None, out="assets", size=360, force=False, per_page=0,
columns=0)` runs `catalog(paths)`, renders one `size`×`size` frame per asset
(the middle of its first clip, framed on its rest bounds at yaw 0.65 /
pitch 0.25) with `render_still`, and writes `CASTING.md` under `out`.

- `per_page=0` writes one `casting-sheet.png` (`columns` wide, default 3). That
  is fine for a handful of assets; a sheet of the 125 committed assets is one
  image ~1500×18000 pixels, far too tall for whatever resolution a model reads
  an image at.
- `per_page=N` writes pages `casting/sheet-01.png` … holding N thumbnails each
  (`columns` wide, default 4) and `CASTING.md` names the page and cell (`3 #7`)
  holding each asset. The pages are each ≈1480×1300 with 360 px thumbnails at
  `size=360`, `per_page=12`, `columns=4` — labelled with asset name, joints /
  meshes / points, face counts and clip. That is the form the committed assets
  use: eleven pages under `assets/casting/`.

The title and two fact lines sit under each picture in the sheet. Thumbnails
are cached in `.agents/skills/animation/.cache/casting/`, keyed by the asset's
size, mtime and pixel size; `force=True` re-renders. `thumbnail(asset, out,
time=..., width=..., height=..., eye=..., target=...)` renders a single frame
to a PNG.

Filter `CASTING.md` / `catalog()` first and open only the page that holds your
shortlist. The asset names are the source's own and are already descriptive
for Rocketbox (`Female_Adult_*`, `Male_Adult_*`, `Business_Male_*`,
`Police_Female_*`, `*_Child_*`); the families are `rocketbox/` (115 avatars,
one 80-joint `Bip01` skeleton on 111 of them), `quaternius/`, `kaykit/`,
`khronos/` and `vrm/`.

The sheet is how the look is shortlisted — the Khronos samples, the Rocketbox
and Seed-san face avatars, the Quaternius and KayKit humanoids are
distinguishable at a glance — while `CASTING.md` / the PNG carry the numbers
`describe` reports. The sheet classifies nothing and adds no aliases.

## 3. From shortlist to shot

1. **Survey**: `catalog()` / `CASTING.md` for the facts, then the contact-sheet
   page that holds the shortlist (`assets/casting/sheet-NN.png`, open it with
   the multimodal skill) or `thumbnail(asset, out)` for one candidate. Shortlist
   by the facts: joints/points, units (`meters_per_unit`), clip ranges, face
   channel count, the licence file, and the picture. Filtering is ordinary
   Python, e.g. `[e for e in catalog() if "Female" in e["asset"] and e["joints"] == 80]`.
2. **Inspect the shortlist**:
   - `describe(asset, skeleton=None)` → the full `describe` data: every joint,
     its rest world position and rest basis, bone length and stick, clip key
     times, channels.
   - `measure(asset, height=["Hips:0"], between=["A:B"], channel=[...], ...)` →
     numbers over a stretch of the clip.
   - `jumps(asset, ...)` → abrupt speed changes in a clip.
3. **Look at the motion**: `clip_video(asset, out, ...)` renders the selected
   clip (or `run_graph(graph, out=...)` first and render the baked copy), where
   a still cannot show the arc, the foot contact or the timing. `thumbnail`
   gives one frame when that is enough.
4. **Key the shot**: `run_graph(graph, out=...)` composes a graph (a dict, JSON
   text or a path) and bakes a copy; a graph's `import` node takes the chosen
   path, a `blendshape` node keys that asset's own channel names (on Rocketbox,
   `AK_09_EyeBlinkLeft`, `AK_25_JawOpen`, …). `layers(graph, ...)` and
   `paths(graph, ...)` read a graph's layers and trajectories; `camera_add` /
   `camera_info` handle camera bones.
5. **Refresh the open assets** with `fetch_open_assets(only=None, force=False)`
   when `assets/` needs to be rebuilt.

What the catalog does not do: it does not say what an asset is for (biped or
quadruped, hero or crowd — that is in the picture and the joint names), it does
not read image textures (each mesh draws in its authored `primvars:displayColor`),
and it shows one frame per asset; motion review is still `clip_video` on the
chosen clip.
