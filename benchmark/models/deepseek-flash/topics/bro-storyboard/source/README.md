# deepseek-flash / bro-storyboard

Task: Recreate the attached storyboard image as one continuous character animation clip, following the image. The storyboard shows two characters, 甲 (A) and 乙 (B); use a different character asset for each. Shoot it through an animated camera bone — the camera moves with the action, not a fixed frame — and solve the contact poses (the grabbed wrist, the hand on the shoulder, feet planted) with ik_general nodes.

Put the model-authored source here, including `graph.json` for the default recipe.
The library's Python client is under `python/` (`import agent_animation`).
Edit `build.json` when the answer uses another program. The output must be
`{work}/animation.usdc`. Do not hand-edit generated videos or result manifests.

## What is in this directory

| file | what it is |
| --- | --- |
| `graph.json` | the answer: the merged two-character + camera animation graph (21 nodes, 99 sampled times, 0..196 at step 2) |
| `authoring.py` | the program that wrote `graph.json`. The choreography is readable here — pelvis/yaw tracks, footfalls, arm targets, camera eye/target — instead of as 220 KB of numbers. `python3 authoring.py graph.json` rewrites the graph; `--diagnose` prints the limb reach and body gap it asks for |
| `build.py` | the build program `build.json` runs: seed the camera bone, bake the graph, render the clip |
| `build.json` | the recipe: `{python} {source}/build.py --source {source} --work {work} --video {video} --root {root}` |

## Casting

| role | asset | why |
| --- | --- | --- |
| 甲 (A) | `assets/quaternius/Superhero_Male/Superhero_Male.usdc` | short-haired male, 65-joint humanoid, metres, +Z up |
| 乙 (B) | `assets/quaternius/Superhero_Female/Superhero_Female.usdc` | long-haired female from the same pack: same rig, same units and up axis, so the two merge into one stage without conversion |

The camera bone is seeded into a copy of A's asset by `build.py`, so `graph.json`
names `{work}/cam_base.usdc`; `build.py` substitutes the path where it wrote the
copy. The graph imports that copy twice — once for the character (skeleton
`/Armature/Armature`), once for the camera rig (`/CameraRig/Camera`) — and B from
her own asset, then merges the three flows.

## The shot (24 fps, times 0..196)

| frames | beat | what is solved |
| --- | --- | --- |
| 0–28 | 甲乙相见，互相招手 | both stand at 2.1 m facing each other and wave with the near hand (A's right, B's right); feet planted from the first frame |
| 24–60 | approach | three steps each (`fwd` footfalls), pelvis bob and arm swing; every foot is a 3-point `ik_general` constraint (ankle, ball, toe tip) between swings |
| 60–76 | 甲乙击掌 | both right hands rise to the same point between them — A's wrist to (−0.07, 0.00, 1.53), B's to (+0.06, −0.05, 1.48), 15 cm apart at 68–72 so the palms meet |
| 76–108 | 擦肩而过 | they walk through each other's ground, 0.36 m apart in depth, the right shoulders passing |
| 100–124 | B turns | 180° pivot in three steps (feet land on the circle of the turn) |
| 124–140 | B closes in | two steps to arm's length |
| 140–168 | 乙趁势把甲拽住 | `ik_general` **constraint**: B's palm (`b:middle_01_r`) on A's right wrist (`a:hand_r`), active 140–168; A is dragged back 0.47 m over three backward steps while both turn to face the camera, and his waist leans back 0.28 rad (`turn` on `a:spine_01`) |
| 168–180 | hand travels | a weighted `ik_general` target carries B's palm from A's wrist up to his shoulder |
| 180–196 | 乙将手搭在甲的肩上 | `ik_general` **constraint**: B's palm on A's clavicle (rests on his shoulder), held to the end |

The camera is one bone: `move` to the eye track, `turn` about world +Y by the
pitch, `turn` about world +Z by the yaw, all from the eye/target keys in
`authoring.py`. It starts wide (4.2 m, both in frame), pushes in to 2.8 m as
they meet, follows them through the pass, swings with B's turn, and settles
into the final two-shot at 2.42 m.

## How the contacts are solved

* **Feet planted** — `legs_a` / `legs_b`, `ik_general` over the six leg
  rotations: for every planted span, three position constraints per foot
  (ankle `foot_*`, `ball_*`, `ball_leaf_*`) hold the foot exactly on its mark
  and flat, with `active: [[t0, t1]]` spans. During a swing the constraints
  are absent and an ankle + ball path target (weight 1) carries the foot along
  its arc. A knee target on the knee's circle (weight 0.25) picks the fold
  direction. Measured on the bake, a planted ankle sits within 10 µm of its
  mark; `jumps` reports no corner anywhere in the clip.
* **The grabbed wrist** — `grab`, `ik_general` over B's right upper arm, forearm
  and hand: a position **constraint** anchoring her palm joint to A's wrist
  joint, so the hold follows A wherever the drag puts him.
* **The hand on the shoulder** — the same `grab` node, its second constraint
  (active 180..196) anchoring her palm to A's clavicle joint.
* The arms outside those contacts are `ik_2bone` nodes with body-relative
  targets and elbow-pole points, so a keyed reach travels with the body.
* The pelvis is placed by `move` and turned by `turn` (world +Z) tracks; the
  legs are solved after them.

## Build

```bash
python3 benchmark/models/deepseek-flash/topics/bro-storyboard/source/build.py \
    --source benchmark/models/deepseek-flash/topics/bro-storyboard/source \
    --work /tmp/bro-work \
    --video benchmark/models/deepseek-flash/topics/bro-storyboard/video/animation.mp4 \
    --root .
```

which is what `build.json` spells with placeholders. Outputs:
`{work}/cam_base.usdc` (A + camera bone), `{work}/animation.usdc` (the bake,
three skeletons: A, B, camera) and `{video}/animation.mp4` (197 frames,
960×720, 24 fps).

## Known limitations

* Contact is positional: fingers stay in their rest pose, so the grip on A's
  wrist and the hand on his shoulder read as a flat palm rather than closed
  fingers.
* Apart from A's waist lean during the yank, the torso, neck and head keep
  their rest pose: no head turns toward the other character, no shoulder
  shrug, no breathing.
* The turn, the drag and the final pose are authored against the two rigs'
  rest dimensions; a different asset pair would need the footfalls and the arm
  targets re-derived (the `--diagnose` pass in `authoring.py` reports the limb
  reach and body gap that the current numbers satisfy).
