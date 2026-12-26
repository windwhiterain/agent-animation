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
  `BlendShape` prim each, with `pointIndices` + `offsets`);
- per mesh, optional `primvars:displayColor`: the first colour is the flat
  fallback the importer hands the renderer. Materials are read from the
  inherited `material:binding` (or `GeomSubset` children for multi-material
  meshes): a `UsdPreviewSurface`'s `diffuseColor`/`baseColor` is read as a
  constant `baseColorFactor` or as a `UsdUVTexture` base-colour map (file,
  `st` primvar, scale/bias, wrapS/T, `sourceColorSpace`), with per-point
  `primvars:st` (including indexed UV primvars). Normal, roughness, metallic
  and opacity maps are not read. A multi-material mesh imports as one render
  submesh per material subset.
A face can be keyed two ways. With **shapes**, a channel's weight is written by
the `blendshape` node under the channel name the clip gives it (on Rocketbox,
`AK_25_JawOpen`). If the asset's owner ships a sidecar with a `face.aliases`
table (`examples/HumanFemale.walk.axes.json` does), a shorter name can be keyed
instead; an asset that ships no sidecar is keyed by its own channel names —
nothing is renamed or given an alias table here. With **face bones** (a jaw,
lids, brows), the joint tracks are keyed like any other bone. Do not put both
on the same vertices (see the note in `docs/facial-animation.md`); pick the
layer the asset was authored in.

The library ignores `metersPerUnit`: work in the stage's own units.
HumanFemale, Fox and Rocketbox are centimetres (`0.01`); the Khronos
humanoids, Quaternius, KayKit and Seed-san stages are metres (`1`).
## What is in `assets/` now

All assets came from pinned open-source sources and were converted by
`scripts/fetch_open_assets.py` (Blender 5.1 → USD, then sparsify where the face
is dense, then strip the motion to a static rest-pose clip with
`scripts/strip_asset_animation.py`). Each directory has its `LICENSE.md` and a
`README.md` with the URL or pinned zip sha256, conversion details, attribution
and what `describe` prints. (Seed-san's `LICENSE.md` is the full VRM Public
License 1.0 with the required credit; KayKit/Quaternius are CC0.)
| Asset | Licence | Rig / mesh | Motion | Face |
| --- | --- | --- | --- | --- |
| Fox (`khronos/Fox/`) | model CC0 1.0 (PixelMannen); rig & animation CC-BY 4.0 (tomkranis, @AsoboStudio, @scurest) | 24 joints, 1,728 pts | rest pose only (source clips: Walk, Run, Survey) | — |
| CesiumMan (`khronos/CesiumMan/`) | CC-BY 4.0 © 2017 Cesium | 19 joints, 3,273 pts | rest pose only (source clip: `Anim_0` walk) | — |
| RiggedFigure (`khronos/RiggedFigure/`) | CC-BY 4.0 © 2017 Cesium | 19 joints, 370 pts | rest pose only (source clip: `Anim_0` rotations) | — |
| Rocketbox, all 115 avatars (`rocketbox/<Name>/`) | MIT © 2020 Microsoft | each avatar is one mesh, 2,204–7,928 pts, on the shared `Bip01` skeleton: 80 joints on 111 avatars, 64 on `Police_Female_01`/`Police_Male_02`, 53 on `Female_Adult_16`; one `GeomSubset` material per map (body, head, opacity, and helmet/tools/pistol/equipment/… on the profession avatars) | rest pose only (A-pose source, motion stripped) | 175 blend shape channels each in the source's own names (`AK_*`, `AA_VI_*`, `AU_*`, `HB_*`, `SR_*`); no sidecar |
| Quaternius `Superhero_Male` / `Superhero_Female` (`quaternius/`) | CC0 1.0 (Quaternius; free Standard zip, sha256-pinned) | 65 joints; 4 skinned meshes each (body, eyes, eyebrows, hair), 9,240 / 11,924 pts | rest pose only (no clips in source) | — |
| KayKit `Knight` / `Mage` / `Rogue` / `Barbarian` (`kaykit/`) | CC0 1.0 (Kay Lousberg, commit `672074b`) | 41 joints; 7–8 skinned meshes each (body, head, arms, legs, hat/helmet, cape), 3,567–4,276 pts | rest pose only (source glbs carry 76 clips, stripped) | — |
| VRM 1.0 `Seed-san` (`vrm/Seed-san/`) | **VRM Public License 1.0** © VirtualCast, Inc. — attribution required, *not* CC/MIT | 132 joints, 5 source meshes (head, hair, hair_tail, robo_arm, wear) split by `GeomSubset` materials into 21 render meshes, 34,059 pts | rest pose only (source has no clips) | 43 blend shape channels in the source's own names (`blink_L`, `eye_smile`, `face_happy`, `lip_a`, …); 32,095 sparse offsets; no sidecar |
Each textured asset now carries its `UsdPreviewSurface` materials and a
`textures/` folder beside the USD stage: Fox and CesiumMan have their glTF
base-colour map, Quaternius its body/eye/hair maps, KayKit its 1024² gradient
atlas, Seed-san its embedded VRM base-colour maps, and every Rocketbox avatar
its `*_color*` TGAs (body, head, opacity and the prop maps the source has)
converted to PNG. Each mesh also keeps one flat linear-RGB
`primvars:displayColor` fallback, used when no texture or UV set can be read:
Fox orange (0.701, 0.242, 0.022), CesiumMan light blue-grey (0.739, 0.805,
0.832), RiggedFigure blue-grey (0.500, 0.560, 0.640), Rocketbox warm skin tone
(0.580, 0.350, 0.250). `scripts/set_asset_display_color.py` holds that map and
is called by `fetch_open_assets.py` after the strip step. RiggedFigure keeps
only the flat colour (its source has no base-colour image).
The Rocketbox avatar is the working open face asset: a graph keyed on its own
channel names (`AK_09_EyeBlinkLeft`, `AK_25_JawOpen`, …) bakes them,
`measure --channel` reads the weights back, and a 720×720 `clip_video`
close-up shows the blink and the mouth opening. The demo graph and the exact
commands are in `assets/rocketbox/Female_Adult_13/README.md`. `Seed-san` is a
second open face asset with 43 channels in its own names (`blink_L`,
`face_happy`, `lip_a`, …); the `blendshape` node keys them the same way (see
`assets/vrm/Seed-san/README.md`).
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
  names are what the file carries. Its base-colour maps are large TGAs under
  `Assets/Avatars/Adults/Female_Adult_13/Textures/` (pinned and downloaded by
  `fetch_open_assets.py`, converted to PNG in the asset's `textures/` folder;
  normal/specular maps are still not read) and there is no motion in the
  avatar FBX unless you pair it with an animation FBX. All 115 avatars are
  committed under `assets/rocketbox/`; the other 114 are pinned in
  `scripts/rocketbox_assets.py` (each `_facial.fbx` and every `*_color*.tga`).

- **Quaternius Universal Base Characters** —
  <https://quaternius.com/packs/universalbasecharacters.html>, free Standard zip
  via <https://quaternius.itch.io/universal-base-characters> (CC0 1.0,
  sha256-pinned in `scripts/fetch_open_assets.py`). The Standard tier has the
  Superhero male/female bodies, eyes, eyebrows and separate hair meshes; the
  paid Source tier adds Regular/Teen proportions and more hair. The two
  committed stages merge a separate hair glTF into the 65-joint body armature.
- **KayKit Adventurers** —
  <https://github.com/KayKit-Game-Assets/KayKit-Character-Pack-Adventures-1.0>
  (CC0 1.0, commit `672074b`). Four chibi classes on one 41-joint rig, each
  source glb carrying 76 clips and all weapons/shields; the committed stages
  keep only each class's own meshes (helmet/hat/cape are skinned rigidly to one
  bone so the USD importer reads them) and strip the motion. Source clips:
  `1H_Melee_Attack_Chop/Slice_Diagonal/Slice_Horizontal/Stab`,
  `1H_Ranged_Aiming/Reload/Shoot/Shooting`, `2H_Melee_Attack_Chop/Slice/Spin/Spinning/Stab`,
  `2H_Melee_Idle`, `2H_Ranged_Aiming/Reload/Shoot/Shooting`, `Block`,
  `Block_Attack`, `Block_Hit`, `Blocking`, `Cheer`, `Death_A`, `Death_A_Pose`,
  `Death_B`, `Death_B_Pose`, `Dodge_Backward/Forward/Left/Right`,
  `Dualwield_Melee_Attack_Chop/Slice/Stab`, `Hit_A`, `Hit_B`, `Idle`, `Interact`,
  `Jump_Full_Long/Short`, `Jump_Idle`, `Jump_Land`, `Jump_Start`, `Lie_Down`,
  `Lie_Idle`, `Lie_Pose`, `Lie_StandUp`, `PickUp`, `Running_A/B`,
  `Running_Strafe_Left/Right`, `Sit_Chair_Down/Idle/Pose/StandUp`,
  `Sit_Floor_Down/Idle/Pose/StandUp`, `Spellcast_Long/Raise/Shoot`,
  `Spellcasting`, `T-Pose`, `Throw`, `Unarmed_Idle`,
  `Unarmed_Melee_Attack_Kick/Punch_A/Punch_B`, `Unarmed_Pose`, `Use_Item`,
  `Walking_A/B/Backwards/C`.
- **VRM 1.0 sample Seed-san** —
  <https://github.com/vrm-c/vrm-specification/tree/master/samples/Seed-san>
  (commit `94e82dd`, 10.9 MB; **VRM Public License 1.0**, not CC/MIT:
  attribution to VirtualCast, Inc. required, redistribution and modification
  allowed by its settings). The `.vrm` is a binary glTF container, so Blender's
  built-in imported it without a VRM add-on; the 43 shape keys on the head are
  the source's own names. `assets/vrm/Seed-san/` keeps all 43 channels, with
  the offsets sparsified (264,106 dense offsets → 32,095 non-zero).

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
5. **VRM / VRoid** (per-model licences). The official VRM 1.0 sample
   *Seed-san* (`vrm-c/vrm-specification/samples/Seed-san`, commit `94e82dd`,
   10.9 MB, **VRM Public License 1.0 — not CC0/MIT**; attribution to
   VirtualCast, Inc. required) is now in `assets/vrm/Seed-san/`. Its 43 shape
   keys are the source's own names (blink, eyes/mouth/look, face_happy/sad/
   angry/surprise/relax, `lip_a/e/i/o/u`, …), not ARKit 52; the VRM expression
   presets group those channels and the groups are not imported as USD
   channels. VRoid Studio sample models A/B/C have conditions of use; VRoid
   Hub models are per-creator, often no redistribution; the 2020 VRM 0.x
   sample *AliciaSolid* has character-use terms (individuals only, no
   sublicense). A VRM is glTF plus an extension, so Blender's built-in glTF
   importer reads meshes, skin and morph targets without a VRM add-on; the
   expression presets live in the VRM extension JSON. Good for stylised/anime
   style.6. **MetaHuman (Epic)**. What the `HumanFemale` example is: 536 channels in a
   MetaHuman rig vocabulary, free to use, but the licence restricts
   redistribution — keep it local (fetch it with
   `scripts/fetch_character_snapshot.py`), do not commit it. Use it to
   validate a graph and to see what a production face vocabulary looks like.
7. **CC0 body packs** — KayKit (CC0, many animation clips; Knight/Mage/Rogue/
   Barbarian are now in `assets/kaykit/`), Quaternius (CC0; `Superhero_Male` /
   `Superhero_Female` are in `assets/quaternius/`), Kenney (CC0), and small CC0
   pack releases such as `founden-bot/free-rigged-game-characters` (Orc Cook /
   War Boar candidates, not committed). Rigged, often animated, no facial
   shapes; a good source of meshes to give ICT-FaceKit shapes to.   **QtMeshEditor's motion corpus** on Hugging Face is a per-asset CC0/CC-BY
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

1. **Get the source** (glb/gltf/vrm or fbx) at a pinned commit, with a sha256;
   a zip-only release (Quaternius) is pinned by its zip sha256 and fetched
   through itch.io's free-download flow. Sources are cached under
   `.dev/open-asset-cache/` (`.dev/` is gitignored).
2. **Blender 5.1 headless** (`scripts/blender_export_usd.py`):
   `bpy.ops.wm.usd_export(export_animation=True, export_armatures=True,
   export_shapekeys=True, export_materials=True, export_uvmaps=True,
   export_textures_mode="NEW", convert_scene_units=...)`. Materials are written
   as `UsdPreviewSurface` + `UsdUVTexture` with image maps copied into the
   stage's `textures/` folder; VRM/MToon Emission materials are normalized to
   Principled BSDF first, and FBX absolute TGA references are remapped from
   `--texture-dir` (and converted to PNG). `GeomSubset` material bindings are
   written for multi-material meshes and split into render submeshes by the
   importer.
   Extra switches used by the newer sources: `--append` merges extra glTF files
   that share the armature's joints (Quaternius hair), `--keep-prefix` /
   `--drop-prefix` select the character's own meshes from a pack glb (KayKit
   drops weapons/shields/`Barbarian_Round_Shield`), `--action none` exports a
   clean rest pose instead of one of a glb's clips, and `--rotate-z 90` turns
   the character to face +X with the rotation baked into armature/mesh data.
   Bone-parented rigid attachments (KayKit helmet/hat/cape) are converted to
   single-bone skinned meshes (weight 1) because the USD importer skips meshes
   without joint influences. Points no face uses and no bone weights (a few
   Rocketbox `_facial.fbx` files leave some: `Construction_Male_07`,
   `Construction_Male_08`, `Female_Adult_04`, `Female_Party_02`,
   `Sports_Female_01`) are bound to the root `Bip01 Pelvis` bone; the importer
   rejects a mesh whose influence weights sum to zero on any point.
   Verified output against this importer:   - `SkelRoot` / `Skeleton` with `bindTransforms` and `restTransforms`;
   - a `SkelAnimation` with joint tracks **and**, when the mesh has shape
     keys, `uniform token[] blendShapes` + `float[] blendShapeWeights` with a
     sample at every exported frame;
   - the mesh with `skel:blendShapes`, `skel:blendShapeTargets`, skinning
     primvars and one `BlendShape` prim per shape (`offsets` — dense, one per
     point).
   Blender exports **one action per armature**; a source with several clips
   would become one USD file per clip. Only one Fox file is committed (`Walk`);
   once the motion is stripped all three Fox actions are the same rest pose.
   The glTF importer adds an `Icosphere` bone-shape helper mesh (unskinned); the script drops it,
   else the import reports it. Set the scene frame range to the action's range
   before export, otherwise the clip gets hundreds of held samples. A `.vrm`
   is a binary glTF container: Blender's glTF importer reads it directly (no VRM
   add-on); the VRM extension JSON (expression groups, spring bones) is ignored.
3. **Sparsify** (Rocketbox and Seed-san): Blender's offsets are dense, one per
   mesh point. Rocketbox's 175 × 4,734 = 828,450 entries sparsify to 328,701
   (≈ 40 %, 10.8 MB → 4.9 MB); Seed-san's 43 × 6,142 = 264,106 offsets
   sparsify to 32,095 non-zero displacements. Adding `pointIndices` and
   compacting `offsets` keeps the importer's either-form read working.
4. **Units, colour/textures and pose facts** are recorded in the asset's
   README: cm (`0.01`) or m (`1`), the facing axis (Rocketbox and the newer
   humanoids face +X, up +Z), the rest expression's weights (Rocketbox: all
   zero; Seed-san: all zero; HumanFemale: 59 nonzero channels), and the
   per-mesh flat linear-RGB `primvars:displayColor` fallback.
   `scripts/set_asset_display_color.py` is the single fallback-colour map: one
   colour per stage for single-mesh assets, and a per-mesh palette (`default`
   plus mesh-name entries, matched by mesh prim name then parent prim name)
   for multi-mesh characters. It writes the fallback after the strip step
   (and `fetch_open_assets.py` calls it); the exporter also writes
   `UsdPreviewSurface` materials and copies base-colour textures into
   `textures/` beside each stage (relative asset paths). Quaternius/KayKit/
   Seed-san fallback colours are the mean sRGB of the source base-colour
   texture sampled at the mesh's UVs (sRGB→linear), adjusted where each README
   notes (dark brown for Quaternius' neutral hair map; Seed-san's pale
   skin/blue outfit deepened for contrast).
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
and materials/textures beyond `UsdPreviewSurface`'s baseColor map (the flat
`primvars:displayColor` remains as fallback; normal, roughness, metallic and
opacity maps and PBR lighting are not implemented). A face that already has a
bone rig plus shapes (Rocketbox does) carries both, but the graph should key
one layer — the shapes — so the same vertices are not moved twice.