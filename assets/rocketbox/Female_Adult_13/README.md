# Microsoft Rocketbox — Female_Adult_13

An MIT-licensed full-body avatar with a face: one 4,734-point mesh
(`f019_hipoly_81_bones_opacity`) on the shared 80-joint `Bip01` skeleton, with
175 blend shape channels on the mesh. Channel names, shape names and weights
are exactly what the source FBX carries — nothing is renamed, and no alias
table is added (there is no `Female_Adult_13.axes.json`).

- Source: `microsoft/Microsoft-Rocketbox` at
  `0943055db6ec570bcef9f2c8b41c9e5467c808f9`,
  `Assets/Avatars/Adults/Female_Adult_13/Export/Female_Adult_13_facial.fbx`
  (sha256 `fd3aabfd6e34ada38d3d7137075e4955701234cfc0f40613eae07f3750a36983`).
  The upstream folder also has `Female_Adult_13.fbx` (the same mesh and rig
  without the shape keys) and `Textures/` (seven 2048² TGAs, ~88 MB).
- Licence (see `LICENSE.md`): MIT, © 2020 Microsoft. The Rocketbox paper asks
  for a citation when the library is used for research:
  Gonzalez-Franco et al., *The Rocketbox library and the utility of freely
  available rigged avatars*, Frontiers in Virtual Reality, 2020,
  DOI 10.3389/frvir.2020.561558.
- Upstream's README calls the 2022 `_facial` release "facial blendshapes:
  15 visemes, 48 FACS, 30 for the Vive facial tracker" and (6/2022) "ARKit
  compatible blendshapes". The file's own shape names below are the whole of
  what the asset states; whether each shape's geometry matches any outside
  reference is upstream's claim.

## What the asset carries

```
rate: 24 time codes per second; the stage's animation is 1..2
meshes: 1
blend shapes: 1 meshes, 175 targets, 328701 offsets
skeleton /Bip01/Bip01 (clip /Bip01/Bip01/Bip01_Take_001_BaseLayer)
clip /Bip01/Bip01/Bip01_Take_001_BaseLayer: 80 joints, 2 key times 1..2, plays Some((1.0, 2.0))
  face: 175 blend shape channels, 0 carrying a rest weight (describe --json lists every channel and its weight)
diagnostic: mesh /Bip01/f019_hipoly_81_bones_opacity/Mesh normals were computed
diagnostic: mesh /Bip01/f019_hipoly_81_bones_opacity/Mesh has 175 blend shapes with no normalOffsets; its own normals are used
```

- **Skeleton**: 80 joints — `Bip01` body (pelvis, spine, neck, head, arms,
  legs, fingers) plus face bones the source carries (`Bip01_MJaw`,
  `Bip01_MBottomLip`, `Bip01_MTongue`, lips, masseters, eye-blink bones, brows,
  cheeks, `Bip01_MNose`, `Bip01_LEye`/`Bip01_REye`). The clip is a held A-pose
  (frames 1..2, 2 key times); the FBX has no motion in it.
- **Blend shape channels** (175, on the mesh's `skel:blendShapes` and the
  clip's `blendShapes` channels), in the source's own names:
  - `AK_01_BrowDownLeft` .. `AK_52_TongueOut` — the 52 shapes the upstream
    update labels ARKit-compatible;
  - `AA_VI_00_Sil` .. `AA_VI_14_U` — 15 visemes (Mika Suominen's set);
  - `AU_01_InnerBrowRaiser` .. `AU_64_EyesDown` — 48 FACS action units;
  - `HB_*` — 17 Headbox shapes;
  - `SR_*` — 42 shapes from the source's facial rig;
  - `_Neutral` — zero offsets (a no-op in this export), as is `AA_VI_00_Sil`.
- **Rest**: all 175 weights rest at 0 (the clip's `blendShapeWeights` sample is
  all zeros), so a channel nobody keys is closed / neutral. This differs from
  `examples/HumanFemale.walk.usdc`, whose rest sample is an expression.
- **No alias table**: `describe` lists the 175 channel names as they are
  (`face: 175 blend shape channels`). The graph keys them by those names or by
  a channel track written in `from`; `describe --json` lists every channel and
  its rest weight.

## Demo graph

`face-demo.graph.json` holds the body at time 1 (`freeze`) and keys the asset's
own channels: `AK_09_EyeBlinkLeft` / `AK_10_EyeBlinkRight` at 3..4,
`AK_44_MouthSmileLeft` / `AK_45_MouthSmileRight` from 6, `AK_25_JawOpen` at
7..10, `AK_03_BrowInnerUp` at 8..12.

```powershell
cargo run -p agent-animation-tool -- run --graph assets/rocketbox/Female_Adult_13/face-demo.graph.json --out .dev/face.usdc
cargo run -p agent-animation-tool -- measure .dev/face.usdc --from 1 --to 12 --step 1 --channel AK_09_EyeBlinkLeft --channel AK_44_MouthSmileLeft --channel AK_25_JawOpen
cargo run -p agent-animation-host --example clip_video -- .dev/face.usdc --out .dev/face.mp4 --start 1 --end 12 --step 1 --fps 12 --width 720 --height 720 --eye 80,0,66 --target 0,0,64
```

`measure` reads back the written weights: `AK_09_EyeBlinkLeft` = 1.0 at
3..4, `AK_44_MouthSmileLeft` rises 0 → 0.8, `AK_25_JawOpen` peaks at 0.5 at 8.
The 720×720 close-up shows the lids shut at 3..4 and the mouth open at 8. The
avatar faces **+X** (nose at x ≈ +6.8, head at x ≈ −5.6), up is +Z, and the
stage is in centimetres (`metersPerUnit = 0.01`) — hence the
`--eye 80,0,66 --target 0,0,64` shot.

## How this file was made

1. Blender 5.1 headless imports the `_facial.fbx` (80 bones, 4,734 points,
   175 shape keys; one action, frames 1..2).
2. `scripts/blender_export_usd.py` exports with `export_armatures`,
   `export_shapekeys`, `export_animation`, no materials, units
   `CENTIMETERS`: Blender writes `Skeleton`/`SkelAnimation` with `blendShapes`
   and `blendShapeWeights`, one `BlendShape` per target (`offsets` only — a full
   offset for every point), and `skel:blendShapes` / `skel:blendShapeTargets`
   on the mesh. Shape key names pass through unchanged.
3. Blender's dense offsets (175 × 4,734 = 828,450) are sparsified to the
   328,701 points that actually move (≈ 40%), adding `pointIndices` and
   shrinking the stage from 10.8 MB to 4.9 MB. The importer reads either form.
4. `metersPerUnit` is set to 0.01 (centimetres). No sidecar is written.

Not carried over: textures/materials (the renderer draws the mesh with its
material uniform, not image maps), `normalOffsets` (the source has none; the
renderer recomputes normals from the morphed triangles), in-between shapes,
and motion (the source is a pose — key it or use Rocketbox's separate
`Assets/Animations` FBX files, which share the `Bip01` bone names).
