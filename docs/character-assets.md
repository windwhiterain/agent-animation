# Character assets, and how a face is made keyable

`docs/facial-animation.md` records the face machine: blend shape channels on
the clip, the `blendshape` node, the ARKit alias table in the sidecar, the
morph in the renderer. That work used one asset, the license-restricted
Behavior-1K `HumanFemale`. This file records two things: the open-licence
character assets now in `assets/`, and how to obtain more — in particular a
character whose **face can be keyed** the same way.

## What an asset has to be

The importer (`agent-usd`) reads a USD stage with:

- a `Skeleton` (`joints`, `bindTransforms`, `restTransforms`) and a skinned
  mesh (`points`, faces, `primvars:skel:jointIndices/Weights`,
  `primvars:skel:geomBindTransform`, `skel:skeleton`);
- one `SkelAnimation` bound as `skel:animationSource`: the joint's
  `translations` / `rotations` / `scales` tracks, and — for a face — the
  channel list (`blendShapeChannels`, or `blendShapes` as Blender writes it)
  with a `blendShapeWeights` sample array;
- per mesh, `skel:blendShapes` (names) and `skel:blendShapeTargets` (one
  `BlendShape` prim each, with `pointIndices` + `offsets`).

A face can be keyed two ways. With **shapes**, a channel's weight is written by
the `blendshape` node under the channel name the clip gives it (on Rocketbox,
`AK_25_JawOpen`). If the asset's owner ships a sidecar with a `face.aliases`
table (`examples/HumanFemale.walk.axes.json` does), a shorter name can be keyed
instead; an asset that ships no sidecar is keyed by its own channel names —
nothing is renamed or given an alias table here. With **face bones** (a jaw,
lids, brows), the joint tracks are keyed like any other bone. Do not put both
on the same vertices (see the note in `docs/facial-animation.md`); pick the
layer the asset was authored in.

The library ignores `metersPerUnit`: work in the stage's own units. The
existing HumanFemale/Fox/Rocketbox stages are centimetres (`0.01`), the two
Khronos humanoids metres (`1`).

## What is in `assets/` now

All four came from pinned open-source sources and were converted by
`scripts/fetch_open_assets.py` (Blender 5.1 → USD, then sparsify for the face).
Each directory has its `LICENSE.md` and a `README.md` with the URL, sha256,
conversion details, and what `describe` prints.

| Asset | Licence | Rig / mesh | Motion | Face |
| --- | --- | --- | --- | --- |
| Fox (`khronos/Fox/`) | model CC0 1.0 (PixelMannen); rig & animation CC-BY 4.0 (tomkranis, @AsoboStudio, @scurest) | 24 joints, 1,728 pts | Walk, Run, Survey (one file each) | — |
| CesiumMan (`khronos/CesiumMan/`) | CC-BY 4.0 © 2017 Cesium | 19 joints, 3,273 pts | `Anim_0` (walk) | — |
| RiggedFigure (`khronos/RiggedFigure/`) | CC-BY 4.0 © 2017 Cesium | 19 joints, 370 pts | `Anim_0` (rotations only) | — |
| Rocketbox `Female_Adult_13` (`rocketbox/Female_Adult_13/`) | MIT © 2020 Microsoft | 80 joints (body + face bones), 4,734 pts | held A-pose, frames 1..2 | 175 blend shape channels in the source's own names (`AK_*`, `AA_VI_*`, `AU_*`, `HB_*`, `SR_*`); no sidecar |

The Rocketbox avatar is the working open face asset: a graph keyed on its own
channel names (`AK_09_EyeBlinkLeft`, `AK_25_JawOpen`, …) bakes them,
`measure --channel` reads the weights back, and a 720×720 `clip_video`
close-up shows the blink and the mouth opening. The demo graph and the exact
commands are in `assets/rocketbox/Female_Adult_13/README.md`.

Where the open assets themselves come from:

- **Khronos glTF-Sample-Assets** —
  <https://github.com/KhronosGroup/glTF-Sample-Assets>. A per-model licence
  file; Fox is CC0 model + CC-BY rig, CesiumMan and RiggedFigure are CC-BY 4.0
  Cesium, and **BrainStem is under the Poser EULA**, not open. Rigged and
  animated bodies, but no facial shapes.
- **Microsoft Rocketbox** —
  <https://github.com/microsoft/Microsoft-Rocketbox>. 115 rigged human
  avatars (adults, children, professions), MIT since November 2020, last
  updated in 2022 and since archived read-only. Its README records the 2022
  update as facial blendshapes (15 visemes, 48 FACS, 30 for the Vive tracker)
  and an ARKit-compatible set. Each avatar has a `*_facial.fbx` under
  `Assets/Avatars/<category>/<name>/Export/`; `Assets/Animations/` has 417
  clips on the shared `Bip01` skeleton. This is the quickest route to a face
  that can be keyed: the shapes are already there and named (in the FBX:
  `AK_01_BrowDownLeft` .. `AK_52_TongueOut`, `AA_VI_*`, `AU_*`, `HB_*`,
  `SR_*`), all avatars share one skeleton. The ARKit label is upstream's; the
  names are what the file carries. Textures are large TGAs (not needed here;
  the renderer does not read image maps) and there is no motion in the avatar
  FBX unless you pair it with an animation FBX.

## Where a face comes from

Ordered by how little work stands between the source and a keyed face channel:

1. **A Rocketbox avatar** (MIT). Carries 175 blend shapes in its own names
   (the upstream ARKit-compatible set, visemes and FACS); see above. Use this
   for the face-keying path unless you need a specific identity or style.
2. **MakeHuman / MPFB + face units** (CC0 assets). MakeHuman's core assets —
   base mesh, targets, skins, expressions — are **CC0**; the code (MPFB for
   Blender, MakeHuman) is GPL/AGPL. The MakeHuman asset packs **Faceunits 01**
   (52 ARKit-style face units, contributed by Mika Suominen) and **Visemes 02**
   (15 visemes) are CC0 as well. You build a character from sliders in MPFB
   (it can run headless), load the face-unit targets onto the HM08 topology,
   fit a skeleton, and export. Good for a custom identity or body; the shape
   names are the pack's own and are keyed as such.
   `static.makehumancommunity.org/assets/assetpacks/faceunits01.html`,
   `.../visemes02.html`.
3. **ICT-FaceKit** (MIT, USC Institute for Creative Technologies) —
   <https://github.com/ICT-VGL/ICT-FaceKit>. The *Face Model Light* is a
   neutral head (26,719 vertices, 26,384 faces) with 52 ARKit-named expression
   meshes on the same topology, plus FACS shapes, landmarks and rigid/
   morphable vertex labels. Its main use here is **deformation transfer**:
   fit the neutral template to any head with non-rigid ICP, then transfer each
   expression's per-vertex displacement through the template triangles
   (Sumner & Popović deformation transfer — no ML, deterministic). That gives
   an arbitrary static head (a CC0 body pack, a scan, a sketch) the 52 ARKit
   shapes while keeping its own topology. Open implementations exist to copy
   the steps from: QtMeshEditor's `FaceRig` (its `docs/FACE_RIG_SPIKE.md`),
   `three.ws`'s `blendshapes.py`, and SculptForge.
   Caveats: the head must be a clean, mostly connected skin; separate eye
   sockets, teeth, tongue and eyelashes need per-part handling (a 2026 paper
   on disconnected-part anime faces is one reference); and the *full* ICT
   model tier has a separate USC licence — the MIT release is the light one.
4. **Blender Studio characters** (CC-BY 4.0, attribution required) —
   <https://studio.blender.org/characters/>. *Rain*, *Snow*, *Storm*, *Phil*
   and the open-movie characters ship production face rigs: shape keys,
   ribbons and lattice deformers, a facial pose library (Storm requires
   Blender 5.0; Rain 4.1). They are `.blend` files, so the work is baking the
   face rig to shape keys (or bones) and exporting USD; they are the best
   reference for what a good hand-built face rig is, and usable directly
   under CC-BY if you bake them.
5. **VRM / VRoid** (CC0 samples and per-model licences). The official VRM 1.0
   sample *Seed-san* (`vrm-c/vrm-specification/samples/Seed-san`, CC0, ~11 MB)
   has expression presets (happy/angry/sad/relaxed/surprised, blink, the five
   vowels) and lookAt, not ARKit 52. VRoid Studio sample models A/B/C have
   conditions of use; VRoid Hub models are per-creator, often no
   redistribution; the 2020 VRM 0.x sample *AliciaSolid* has character-use
   terms. A VRM is glTF plus an extension, so Blender's glTF importer reads
   meshes, skin and morph targets; the expression presets live in the VRM
   extension JSON and are not morph target names. Good for stylised/anime
   style.
6. **MetaHuman (Epic)**. What the `HumanFemale` example is: 536 channels in a
   MetaHuman rig vocabulary, free to use, but the licence restricts
   redistribution — keep it local (fetch it with
   `scripts/fetch_character_snapshot.py`), do not commit it. Use it to
   validate a graph and to see what a production face vocabulary looks like.
7. **CC0 body packs** — KayKit (CC0, many animation clips), Quaternius (CC0),
   Kenney (CC0), and small CC0 pack releases such as
   `founden-bot/free-rigged-game-characters`. Rigged, often animated, no
   facial shapes; a good source of meshes to give ICT-FaceKit shapes to.
   **QtMeshEditor's motion corpus** on Hugging Face is a per-asset CC0/CC-BY
   corpus of rigged humanoids with clips.
8. **Marketplaces and generators** — Sketchfab CC0/CC-BY (per model, download
   needs an account), Poly Pizza, and AI generators (Avaturn, Tripo, Meshy,
   …). Each is a per-asset licence question, quality varies, and unless the
   output carries named face shapes it still needs the ICT-FaceKit transfer.

Explicitly **not** usable for a shared asset library: **Ready Player Me**
(service wound down in January 2026 after the acquisition; its avatars are
CC BY-NC 4.0), **Mixamo** (Adobe account; its licence does not allow
redistributing the assets as a library), **BrainStem** from the Khronos
samples (Poser EULA), and **MetaHuman** exports (free use, but no
redistribution). Check the licence file, not the README badge.

## The pipeline, as built

`scripts/fetch_open_assets.py` — called by the project skill as
`animation.fetch_open_assets()` — is the reproducible path for the committed
assets; the same steps apply to any new source.

1. **Get the source** (glb/gltf or fbx) at a pinned commit, with a sha256.
2. **Blender 5.1 headless** (`scripts/blender_export_usd.py`):
   `bpy.ops.wm.usd_export(export_animation=True, export_armatures=True,
   export_shapekeys=True, export_materials=False, convert_scene_units=...)`.
   Verified output against this importer:
   - `SkelRoot` / `Skeleton` with `bindTransforms` and `restTransforms`;
   - a `SkelAnimation` with joint tracks **and**, when the mesh has shape
     keys, `uniform token[] blendShapes` + `float[] blendShapeWeights` with a
     sample at every exported frame;
   - the mesh with `skel:blendShapes`, `skel:blendShapeTargets`, skinning
     primvars and one `BlendShape` prim per shape (`offsets` — dense, one per
     point).
   Blender exports **one action per armature**; a source with several clips
   becomes one USD file per clip (Fox Walk/Run/Survey). The glTF importer adds
   an `Icosphere` bone-shape helper mesh (unskinned); the script drops it,
   else the import reports it. Set the scene frame range to the action's range
   before export, otherwise the clip gets hundreds of held samples.
3. **Sparsify** (Rocketbox): Blender's offsets are 175 × 4,734 = 828,450
   entries; only 328,701 move a point (≈ 40 %). Adding `pointIndices` and
   compacting `offsets` took the stage from 10.8 MB to 4.9 MB. The importer
   reads both forms.
4. **Units and pose facts** are recorded in the asset's README: cm (`0.01`)
   or m (`1`), the facing axis (Rocketbox faces +X, up +Z), the rest
   expression's weights (Rocketbox: all zero; HumanFemale: 59 nonzero
   channels).
5. **Names stay as the source has them.** Shape keys export with their own
   names (Rocketbox: `AK_09_EyeBlinkLeft`, `AA_VI_01_PP`, …) and the clip's
   channel list carries those names; `scripts/fetch_open_assets.py` writes no
   sidecar and renames nothing. A sidecar is read only when the asset itself
   ships one (`examples/HumanFemale.walk.axes.json` is that asset's own table,
   not a template to copy onto others).
6. **Check** it in the library: `animation.describe(asset)` must show the
   expected joints, clip range, `blend shapes: N targets, ... offsets`, and
   the clip's face channels, with no `BlendShapeSkipped` diagnostics; key a few
   of those channels by name with a `blendshape` graph (`run`), read them back
   with `measure --channel`, and shoot a close-up with
   `clip_video --eye/--target`.

What does not survive the conversion: in-between shapes (`IBT_0`),
`normalOffsets` (the source has none, and the renderer recomputes normals from
the morphed triangles), blend shape *animation* from the source (a static face
pose is keyed in the graph — Rocketbox's `_facial.fbx` has no face animation),
and materials/textures (`describe` and the renderer use the mesh's material
colour; the upstream TGAs are not shipped). A face that already has a bone
rig plus shapes (Rocketbox does) carries both, but the graph should key one
layer — the shapes — so the same vertices are not moved twice.
