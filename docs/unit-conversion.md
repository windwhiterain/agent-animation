# Unit conversion for character assets

The importer (`agent-usd`) works in a USD stage's own units and ignores
`metersPerUnit`. Two assets from different sources can therefore store the
same person at coordinates 100x apart: a Khronos humanoid is authored in
metres (`metersPerUnit = 1`), while Fox, Rocketbox and `HumanFemale` are
authored in centimetres (`metersPerUnit = 0.01`). An `import` + `merge` of two
such assets keeps each character's stored coordinates as they are, so one
character appears 100 times larger than the other.

The daemon's `units` command (exposed by `python/agent_animation.py`) rewrites a
**copy** of an asset into one chosen unit so both characters can be merged at
the same world scale. The source asset is never modified.

## Command

```python
import agent_animation
client = agent_animation.connect()

client.units(asset="asset.usdc")                       # report units
client.units(asset="asset.usdc", out="copy.usdc", to="m")
```

From a shell, the same command travels through the JSON shim:
`python3 python/agent_animation_cli.py '{"name":"units","args":{"asset":"asset.usdc","out":"copy.usdc","to":"m"}}'`.

- `--out <copy>` — the file to write. It must differ from `<asset>`; parent
  directories are created.
- `--to <unit>` — the target unit. Accepted names (case-insensitive):
  `m`/`meters`/`metres`, `cm`/`centimeters`/`centimetres`,
  `mm`/`millimeters`, `km`, `in`/`inches`, `ft`/`feet`, `yd`/`yards`, or a
  positive number giving the target `metersPerUnit` directly.
- `--meters-per-unit <number>` — alias for `--to <number>`.
- `--json` — machine-readable report.

Without `--out`, `units` only reports what the asset says:

```text
>>> agent_animation.connect().units(asset="assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc")
{'source': 'assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc',
 'metersPerUnit': 0.01, 'authored': True, 'unit': 'centimetres (cm)', 'upAxis': 'Z'}
```

An asset that authors no `metersPerUnit` is read as the USD default `0.01`
(centimetres), and the report says so (`[USD default; not authored]`).

Converting:

```text
>>> agent_animation.connect().units(
...     asset="assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc",
...     out=".dev/rocketbox_m.usdc", to="m")
{'source': 'assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc',
 'out': '.dev/rocketbox_m.usdc',
 'metersPerUnit': {'from': 0.01, 'to': 1.0, 'scale': 0.01, 'authored': True},
 'attributesScaled': 183, 'valuesScaled': 183, 'upAxis': 'Z', ...}
```

The conversion factor is `source_metersPerUnit / target_metersPerUnit`.

## What is converted

Every length-valued number is multiplied by the same factor:

- skeleton `bindTransforms` and `restTransforms` — translation part only;
- `SkelAnimation.translations` — the default value and every time sample;
- mesh `points`, `extent`, `primvars:skel:geomBindTransform` (and
  `skel:geomBindTransform`) translation;
- blend shape target `offsets`;
- any Xformable's `xformOp:translate*` and `xformOp:transform` translation.

The stage's root `metersPerUnit` metadata is set to the target. Everything
structural stays as it was:

- joint names, hierarchy, parent indices, clip joint order;
- rest pose and bind pose relations (all three spaces — local joint, skeleton,
  mesh — are scaled together, so `world * inverse(bind)` and
  `geomBindTransform` keep skinning `dimensionless`);
- the static rest-pose clip, its key times and its `rotations` / `scales`;
- blend shape channel names, target `pointIndices`, weights and
  `blendShapeWeights`;
- normals (directions are not lengths);
- the asset's sidecar `*.axes.json` (axis rules and face aliases): the
  converter copies it beside the output as `<copy>.axes.json`.

A conversion that scales lengths (and any copy to another extension) is
written from a flattened copy of the source stage, so any
references/sublayers/variants are resolved and the converted copy stands alone.
Converting to the unit the asset already uses with the same extension is a
byte copy (plus authored `metersPerUnit` if it was missing, and texture
relocation if the output is in another directory).

Material base-colour image maps referenced by the stage are copied into a
`textures/` folder beside the output and their asset paths are rewritten to be
relative to the output directory, so the converted copy (and any later
`run --out` merge) finds its textures from any working directory. The same
relocation runs for `copy_asset` and `append_asset` when merging characters.

### Verification: heights follow the unit

Before/after on Rocketbox (`describe` prints world positions in stage units):

```text
>>> agent_animation.connect().describe(asset="assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc")
Bip01_Spine    rest world (-0.16, 0.00, 12.03)  bone 12.03
...
>>> agent_animation.connect().describe(asset=".dev/rocketbox_m.usdc")
Bip01_Spine    rest world (-0.00, 0.00, 0.12)   bone 0.12
...
```

The full skeleton span goes from ~152 cm to ~1.52 m — the same scale as
CesiumMan (~1.14 m of joint span) and the other metre assets. The source
stage's blend shape data is still 175 targets / 328,701 sparse offsets; the
importer's material-subset split duplicates the 26 points shared by two
subsets, so the three imported render meshes together see 329,513 offsets and
the clip keeps all 175 channel names and weights.

Converting back (`--to cm` from the metre copy) restores the original
coordinates; converting to the unit the asset already uses is a pass-through
(`rewrote 0 attributes`).

## Merging two assets with different units

Convert the centimetre asset to metres (or both to the same unit), then merge:

```json
{
  "times": { "start": 1, "end": 12, "step": 1 },
  "nodes": [
    { "id": "a", "type": "import", "asset": "assets/khronos/CesiumMan/CesiumMan.usdc" },
    { "id": "b", "type": "import", "asset": "rocketbox_m.usdc" },
    { "id": "ha", "type": "freeze", "input": "a", "at": 1 },
    { "id": "hb", "type": "freeze", "input": "b", "at": 1 },
    { "id": "both", "type": "merge", "inputs": ["ha", "hb"] }
  ]
}
```

An `import` asset path is resolved in two steps: first as written (the
repository-relative form), and if that file does not exist, relative to the
directory holding the `graph.json`. That is what lets the answer keep a
converted copy **inside the source directory** and import it by its bare file
name, without knowing where the harness will mount the source:

```python
import agent_animation
client = agent_animation.connect()
client.units(asset="assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc",
             out="<source>/rocketbox_m.usdc", to="m")
```

```json
{ "id": "b", "type": "import", "asset": "rocketbox_m.usdc" }
```

The default build recipe (`run --graph {source}/graph.json --out
{work}/animation.usdc`) then reads the converted copy from beside `graph.json`
in both the authoring container and the harness build container. The converted
file is part of the source; keep it there rather than in `/tmp`.

## Units in `assets/`

| Asset | `metersPerUnit` | Unit |
| --- | --- | --- |
| `examples/HumanFemale.*.usdc` | 0.01 (USD default, unauthored) | centimetres |
| `assets/khronos/Fox/Fox.walk.usdc` | 0.01 | centimetres |
| `assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc` | 0.01 | centimetres |
| `assets/khronos/CesiumMan/CesiumMan.usdc` | 1 | metres |
| `assets/khronos/RiggedFigure/RiggedFigure.usdc` | 1 | metres |
| `assets/quaternius/Superhero_*.usdc` | 1 | metres |
| `assets/kaykit/*/*.usdc` | 1 | metres |
| `assets/vrm/Seed-san/Seed-san.usdc` | 1 | metres |

## Limitations

- Only uniform unit changes are supported; no axis-conversion (all stage
  assets are `upAxis = "Z"` already).
- Length attributes are recognised by their standard names (the list above).
  A custom attribute storing lengths under another name is left untouched and,
  if its name happens to look like a known one with an unexpected value type,
  reported in `skipped` in the JSON report.
- The converter does not change the `upAxis`, time rate, or pose; it only
  scales lengths and updates `metersPerUnit`.
- Converting a centimetre asset to metres and back introduces normal f32
  rounding (`~1e-7` relative) in the stored float arrays; `f64` matrices
  return exactly.
- `metersPerUnit` in USD is metadata; our renderer/importer works in the
  stage's units, so the converted copy's coordinates themselves are in the
  target unit. Do not simply edit `metersPerUnit` by hand — the geometry would
  not match the header in either this pipeline or a USD viewer.
