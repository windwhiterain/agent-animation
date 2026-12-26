# deepseek-flash / bro-storyboard

The storyboard is four beats in one shot:

| frames | beat | what the graph does |
| --- | --- | --- |
| 0–38 | 甲乙相见，互相招手 | they stand ~2 m apart, face to face, and each waves the right hand (up by the head, swinging, then down) |
| 38–78 | approach | two steps each toward the middle, pelvis bobbing, arms swinging |
| 78–92 | 甲乙击掌 | both right wrists come to the same point between them and hold there for the slap |
| 92–146 | 擦肩而过 | 甲 walks on past 乙's shoulder while 乙 steps aside; they pass 0.5 m apart in depth, 乙 nearer the camera so 甲 disappears behind her and comes out the other side |
| 142–176 | 乙趁势把甲拽住 | 乙's right palm closes on 甲's **right wrist** (`ik_general`); she backs off along the line between them and he is dragged 0.9 m back, leaning against the pull (`turn` on `spine_01`) and turning to face the camera |
| 176–206 | hand travels | she lets go, steps round behind him, and her hand slides up from his wrist to his shoulder |
| 206–228 | 乙将手搭在甲的肩上 | her right palm rests on 甲's **left shoulder** (`ik_general`), both facing the camera; 甲's arms are folded in front of him |

24 fps, by itself one clip: `render_clip` renders the graph's 229 frames.

## What is in this directory

| file | what it is |
| --- | --- |
| `graph.json` | the answer: the merged two-character + camera graph — 20 nodes, 115 sampled times (0..228 at step 2) |
| `authoring.py` | the program that wrote `graph.json`. The choreography is readable here — body placements, footsteps, arm targets, camera eye/target — instead of as 90 KB of numbers. `python3 authoring.py graph.json` rewrites the graph; `--diagnose` prints the limb reach it asks for; `--seed` re-seeds the camera base below with `camera_add` |
| `build.py` | the build program `build.json` runs: compose the graph, print what each `ik_general` layer met, render the clip |
| `build.json` | the recipe: `{python} {source}/build.py --source {source} --work {work} --video {video} --root {root}` |
| `cam_base.usdc` | 甲's asset with the one-joint camera rig (`/CameraRig/Camera`) seeded into it by `camera_add`. The graph imports it twice — once for the character, once for the camera — so the shot is a bone in the same stage as the two characters |

## Casting

| role | asset | why |
| --- | --- | --- |
| 甲 (A) | `assets/quaternius/Superhero_Male/Superhero_Male.usdc` | short-haired male, 65 joints, metres, +Z up |
| 乙 (B) | `assets/quaternius/Superhero_Female/Superhero_Female.usdc` | long-haired female from the same pack: same rig, same units, same up axis, so the two merge into one stage with no conversion |

## The graph

```
a, cam, b  import            A, the camera bone out of cam_base.usdc, B
m1, rig    merge             one stage: A + camera, then B
hold       freeze            the rest pose, held at time 0
place_a    move  a:pelvis    the `by` track of A's placement (walk, drag, stumble)
face_a     turn  a:pelvis    A's yaw about world +Z (0 -> -80)
place_b    move  b:pelvis    B's placement (step aside, back off, step round)
face_b     turn  b:pelvis    B's yaw about world +Z (180 -> 265)
lean_a     turn  a:spine_01  he leans back against the pull (about his own left-right axis)
legs_a     ik_general        A's two legs: ankles constrained, knees on their circles
legs_b     ik_general        B's two legs: the same
arm_a_r    ik_2bone          A's right arm (waves, high-fives, is held, folds in)
arm_a_l    ik_2bone          A's left arm
arm_b_r    ik_general        B's right arm: waves, high-fives, grabs, rests on his shoulder
arm_b_l    ik_2bone          B's left arm
cam_move   move  cam:Camera  the eye track
cam_pitch  turn  cam:Camera  pitch about world +X
cam_yaw    turn  cam:Camera  yaw about world +Z
```

Joint names are `<import id>:<joint>`; the `frame` anchors and the poles are
written in each body's own pelvis frame, so they turn with the character.

## How the contacts are solved

* **Feet planted** — `legs_a` / `legs_b` are `ik_general` over the six leg
  rotations (thigh, calf, foot, per side). For every sampled time each ankle is
  *constrained* to a world **path**: the footstep planner (`plan_steps`) steps a
  foot when its planted leg would come within 18 mm of its full length, so the
  path holds still where the foot is planted and swings on a lifted arc between
  marks; the planner's worst case leaves 8.8 mm of slack on 甲 and 12.7 mm on 乙,
  so no sampled time asks a leg for more than it has. Each foot's orientation
  is constrained to the orientation its own trend gives it, so the sole stays
  flat and turns with the body. A knee target at weight 0.25 lifts each knee
  onto the circle its two bones leave it on, toward the way the character
  faces; the solve meets it to within 2.1 mm and the ankle constraints to
  within the 1 mm tolerance.
* **The grabbed wrist** — `arm_b_r` is `ik_general` over 乙's right upper arm,
  forearm and hand. Her palm joint (`b:middle_01_r`) is drawn onto 甲's right
  wrist (`{"joint": "a:hand_r"}`) at weight 300, fading in over frames 130–140
  and out over 170–182; her wrist follows an authored track with the
  complementary weight (1 → 0 → 1), so the hand arrives at his wrist on its own
  path and the contact takes over exactly there. `layers` reports the palm
  0.24 mm from his wrist at the weight the contact is held at.
* **The hand on the shoulder** — the same node, its third target: her palm on
  `{"joint": "a:upperarm_l"}`, weight 300 from frame 206 to the end, her wrist
  track fading to 0 as the contact comes in. 0.16 mm worst over the hold.
* **The elbow and the rest of the arms** — an elbow target at weight 0.05 keeps
  her elbow folding on the right side of the arm (the pole swings from "out and
  down" while she reaches for him to "down" while she rests on his shoulder);
  the other three arms are `ik_2bone` chains with targets that follow the body
  and a pole in the pelvis frame.

The contacts are weighted targets inside the `ik_general` nodes rather than
`constraints`, because a `constraint` holds at every sampled time of the node it
sits in: a contact that is only in force for part of the clip needs the node cut
down to that stretch with a `mix`, and a `mix` whose cut does not cover a time
makes the single-time path (`render_still(graph=..., time=t)`, `layers --at`)
refuse the graph. Weighing the contact at 300 against the arm's other terms
meets it to a quarter of a millimetre while keeping the graph composable at any
one time.

The one offset that is legible in the build log and needs explaining: her
`hand_r` target shows up to ~5 cm short at the moments her arm swings fastest
(frames 12–16, 46–50, 180) — the wrist track is a hint at those frames and the
elbow target trades against it; the palm, where it is a contact, does not.

## The camera

`cam_base.usdc`'s camera bone is seeded level along +Y at the graph's first eye
position; `cam_move` adds the eye track (offset from that seed) and
`cam_pitch` / `cam_yaw` turn it about world +X and +Z by the pitch and yaw of
the eye → target line. `authoring.py` holds the eye/target keys:

| frames | shot |
| --- | --- |
| 0–38 | wide (4.35 m), both in frame, drifting in and left with them |
| 38–84 | pushes in to 2.8 m and centres the high five |
| 84–146 | pans right and follows them through the pass |
| 146–176 | drops to 1.55 m and swings with the drag |
| 176–228 | settles into the final two-shot at 2.4 m |

The shot is one continuous move: the camera bone is keyed at every sampled time
and there is no cut.

## Build

```bash
python3 benchmark/models/deepseek-flash/topics/bro-storyboard/source/build.py \
    --source benchmark/models/deepseek-flash/topics/bro-storyboard/source \
    --work /tmp/bro-work \
    --video benchmark/models/deepseek-flash/topics/bro-storyboard/video/animation.mp4 \
    --root .
```

which is what `build.json` spells with placeholders. It prints each
`ik_general` layer's worst target error and renders the clip:
229 frames, 960×720, 24 fps, through the animated camera bone. Nothing is baked
to a USD file — the renderer takes the graph's composed animation frame by
frame.

## Known limitations

* Contact is positional: fingers keep their rest pose, so the grip on 甲's wrist
  and the hand on his shoulder read as a flat palm rather than closed fingers.
* The torso, neck and head keep their rest pose apart from 甲's waist lean: no
  head turns toward the other character, no breathing.
* There is no foot roll (heel lift / toe-off): a planted foot stays flat and a
  stepping foot translates on a lifted arc, which reads as a rather careful
  walk.
* The two characters do not collide (no self-contact avoidance): their
  separation is authored by hand, and at frames 128–140 and 186–196 乙 passes in
  front of 甲 and hides him for a few frames.
* The camera's and the bodies' numbers are authored against these two rigs; a
  different asset pair would need the footfalls, arm targets and camera keys
  re-derived (`authoring.py --diagnose` reports the limb reach the numbers ask
  for).
