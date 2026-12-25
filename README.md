# agent-animation

USD skinned character loading, animation editing through `agent-editor`, and GPU linear-blend skinning through `agent-renderer`.

## Crates

- `agent-usd`: the USD importer. Opens a stage with OpenUSD, imports skeletons, clips and skinned meshes once into plain data, evaluates joint poses and skinning matrices per frame from that data, and writes edited joint keys back to USD. Its `camera` module authors a *camera bone* — a one-joint skeleton whose world transform is a camera — as ordinary USD prims; it stays camera-agnostic otherwise (no view math).
- `agent-animation`: maps one evaluated skeleton into `agent-editor` points without giving the editor a transform hierarchy: every joint gets a world position and every controller gets its own context, and every joint the clip keys carries a switch whose group holds that joint's key points. Its `camera` module turns a camera bone's world transform into a view, and `Character` can grow one, select it for editing and look through it (`camera_bone`, `add_camera_bone`, `camera_view_projection`). See `docs/camera-bone.md`.
- `agent-animation-render`: packs imported meshes into `agent-renderer` resources. Static geometry, joint influences, material uniforms and each mesh's sparse blend shape tables are uploaded once; one pose uniform and one weight storage buffer per skeleton are rewritten in place every frame. The vertex shader performs linear-blend skinning and evaluates the blend shapes on the GPU — the weighted displacement and the normals recomputed from the morphed triangles — reading the static tables from read-only storage buffers.
- `agent-animation-graph`: an animation graph. A node reads the animation composed so far, its own configuration and the controllers the nodes before it handed on, and answers a sparse delta — the keys it changes, and nothing else — with the handles it hands on; a graph is a stack of such nodes, and composing it gives the animation they add up to. `bake` writes that into the clip it came from. `docs/animation-graph.md` records the shape and the reasons for it.
- `agent-animation-tool`: the command line behind the project skill's Python API — `describe` a rig, `measure` a clip, `run` a graph written as JSON, `camera add`/`info` a camera bone. Agents call the Python functions in `.agents/skills/animation` (the project skill); benchmark control lives in `.agents/skills/animation-benchmark`.
- `agent-animation-host`: winit host combining the skinned mesh pass, editor gizmos, ID-texture picking, playback, and USD save. `K` adds a camera bone from the current view, `B` switches editing between it and the character, and `V` looks through it to preview the shot. `VideoWriter` pipes rendered frames to `ffmpeg` as a video file; it lives here, beside the tools that drive the renderer, so no encoder is linked into the renderer. `clip_video` shoots through a camera bone when the asset has one.

## Run

```powershell
cargo run -p agent-animation-host -- examples/HumanFemale.walk.usdc
```

Smoke:

```powershell
cargo run -p agent-animation-host -- examples/HumanFemale.walk.usdc --smoke
```

Controls:

- Left click on a joint's dot: that joint's switch (a filled dot on the joint, a ring around it once it is open). It turns over, and the joint's {T, R} curves and their key points come on screen; clicking it again puts them away. `agent-editor` owns the switch; the host follows the set of switches it has on. A joint is never a handle: it is the switch and nothing else, so the only thing that can be picked or dragged on its curves is its key points. Every switch is its own — opening a second joint's leaves the first's on screen, and several joints' curves can be up at once.
- Left drag: edit the controller under the cursor — one of the key points on the curves on screen, and nothing else: a joint is its switch, so dragging a joint edits nothing and writes no key. A press that does not carry the cursor more than four pixels from where it went down is a click and edits nothing.
- `Tab`: on a key point, switch between R3 translation and SO3 rotation; on a time control point, between R3 (the parameter) and R1 (the time); on a joint's switch, between its key points and its time curves' control points — the ring turns purple for those.
- No key: swing; `Q`: twist.
- A joint's switch on: its {T, R} curves are on screen, and stay until another switch is clicked. Cyan is where the joint is over the clip (T); yellow is the trail of the stick arrow `agent-editor` draws for the joint (R) — the same arrow the controller puts along its stick, at the same length (`GizmoStyle::arrow_length`, which the host sizes in pixels, so the curve follows the zoom the way the arrow does). Every key is one point at the joint's own position (cyan; `Tab` gives the rotation at that key, which is what writes that rotation key). The rotation of each rotation key is drawn beside its point the way the SO3 gizmo draws it: a yellow line to its swing marker — the arrow's tip, on the R curve — and a red/white/blue line to its twist marker on the dial, coloured by the twist sign — and the twist markers are trailed over the clip in the same colours, so the roll of the joint is a curve beside the other two. The markers are drawing, not handles: only the point is clickable.
- `C`: put every joint's curves away, or bring back the joints that had them.
- A joint's switch on, time control points showing (`Tab` on the switch): every key of each curve is a control point of that curve's time curve, standing on the curve at the parameter it reads — purple, one per key of T on the cyan curve and one per key of R on the yellow one. Drag one (R3) and it slides along the curve: the handle is free under the cursor, and where it lands on the curve's neighbourhood becomes the parameter the curve is read at. `Tab` it to the clock (R1) and drag up or down: that is when in the clip it applies, kept between the control points on either side. The joint is then posed where its curves say at the times its time curves name — slowed, held, run backwards or skipped, T and R apart — and the curve as remapped is drawn bright over the authored one, which goes faint. A control point nobody touched writes nothing, and putting the joint's curves away keeps its time curves.
- Right drag / wheel: orbit / zoom. The wheel adds to the distance's exponent (0.12 per line, about 11%), so a notch is the same fraction of the way near and far.
- Middle drag: pan. The model follows the cursor at the target's depth — a pixel of drag is a pixel of picture — and yaw, pitch and distance keep the values the orbit and the wheel left.
- `Space`: tap to play or pause. Playback follows the wall clock — one time code a second — so a slow frame skips rather than playing in slow motion.
- Hold `Space` and drag: scrub the clip's time by the vertical drag, a quarter of a time code per pixel, down is forward. The clip's ends stop it, a scrub pauses playback, and while `Space` is held no controller or camera gesture runs.
- `Ctrl+S`: save edited USD animation layers, and the time curves into the asset's sidecar.
- `K`: add a **camera bone** — a one-joint skeleton whose world transform is a camera — seeded from the current view, and edit it. Its switch, key points and {T, R} curves are the ones every other bone has; a key-point drag writes a camera key. If one already exists, `K` selects it. See `docs/camera-bone.md`.
- `B`: switch editing between the camera bone and the character. The camera is a skeleton like any other, so selecting it puts its joint's switch and keys on screen.
- `V`: look through the camera bone (preview the shot), or back to the free orbit. While the shot is on screen the view is the bone's and nothing edits or turns the camera; edit the bone's keys in the free orbit and press `V` to watch the camerawork. Playback and scrubbing still work during the preview.
- `Esc`: exit.

## Data flow

1. `agent-usd` opens the stage and imports it once: skeleton topology, bind and rest transforms, the clip's samples and the stage's own time-code range, and every skinned mesh (positions, normals, topology, joint influences, `geomBindTransform`, `displayColor`). Nothing is read from USD afterwards, except when a key is authored.
2. Each frame, `agent-animation` evaluates one pose per skeleton (`world = skeletonToWorld · chain`, `skinning = world · inverse(bind)`) — each joint's translation and rotation read at the time its own time curve names for the clip's time, which is the clip's own time until a time curve is edited — and `agent-animation-render` rewrites that skeleton's uniform through `Resources::write_buffer`.
3. `agent-animation` creates one editor point per joint, at the joint's world translation, and one group per joint at that same translation - the group is what draws and owns the switch. The groups are independent: each keeps its own `open`, and the app samples one pose curve per open joint. The joint's own point is data only (`handle = false`): nothing of it is drawn. The group holds two groups of points, and `Tab` on the switch turns between them: the joint's key points - one per key of either curve, each holding the controller that edits that key - and the control points of its two time curves - one per key of each curve, each holding the controllers that edit that control point. They are built only for the joint whose switch is on.
4. Each joint has independent controller contexts:
   - R3 context is the parent joint's current world isometry; edited data is parent-frame translation.
   - SO3 context is the joint's bind/rest world rotation; edited data is the absolute current world rotation.
5. Dragging a key point mutates editor data, and the host commits it as a joint-local USD key at that key's time, preserving scale. Dragging a time control point mutates editor data, and the host commits it into that curve's time curve - the R3 handle's projection onto the curve for the parameter, the R1 clock for the time. A joint's own point authors nothing: it is the switch that shows the keys. Several joints may be open at once; their curves are all drawn, in the same layer.
6. The vertex shader computes linear-blend skinned positions and inverse-transpose-skinned normals.

The editor never owns a skeleton transform hierarchy. Rest/current skeletal transforms and USD authoring remain in the downstream animation layer.

## Animation curves

A clip stores the three components of each joint-local transform — `translations`, `rotations`, `scales` — as three arrays with their own sample times, and `agent-usd`'s `spline` module is the curve through each component's own keys. Every joint of an animated track is evaluated on it.

- Translation is a cubic Hermite spline whose tangent at a key is the slope of the line through its two neighbours.
- Rotation is the algebraic Hermite quaternion curve of Kim, Kim & Shin, *A General Construction Scheme for Unit Quaternion Curves with Simple High Order Derivatives* (SIGGRAPH 1995): a product of primitive curves `exp(ω · β(u))` over the cumulative Bernstein basis, built from the cubic Bézier control quaternions the Hermite data defines. It is C¹ through every key, and its derivative is the product rule.
- Scale is linear.

`spline::rate` gives the velocity of the curve.

Each of a joint's two curves also has a time curve on top of it: an R → R Catmull-Rom spline from clip time into that curve's own parameter space, the same non-uniform Catmull-Rom the translation keys are joined with, held outside its control points. It starts as the identity — one control point per key of the curve, each at its own time — and the joint is then posed at the parameter the time curve names: `CharacterScene::evaluate_with` reads a joint's translation and rotation at a time each, and its scale at the clip's own. T and R have a time curve each, so they can be retimed apart. A control point is an editor point standing on the curve at its parameter, with two controllers: R3 for the parameter — the handle is free in the world while it is dragged, and its projection onto the neighbourhood of the curve (a tenth of the curve's parameter span either side, refined on the curve itself and not on a chord) is the new parameter — and R1 for the time, a clock over the played range that the cursor's vertical drag turns, kept between the control points on either side so the time curve stays a function. The curve as remapped is sampled at the control points' times and drawn beside the authored one. `Ctrl+S` writes the time curves into the asset's sidecar — the `name.axes.json` beside it that holds the axis rules — under `time.clips`, keyed first by clip path and then by joint path, with each control point as `[time, parameter]`; a curve that is the identity is not written. Every clip keeps its own table, so switching clips restores that clip's remaps instead of inheriting or clearing another's. Only the joints whose curves have been on screen this session are rewritten in that file: the axis rules, other clips and every other joint's entry are left as they are, and an asset that shipped no sidecar gets one. Older sidecars with an unpartitioned `time` table are still read and are migrated into the initially selected clip on save.

The joint whose curves are on screen has them drawn in the world, where a controller can be dragged: T as the joint's world position over the clip, R as the trail of the stick arrow the SO3 controller draws — the same stick (`docs/controller-frames.md`), sampled over the clip — and the twist as the trail of the dial's marker, coloured red/white/blue by which way it rolls. One point per key sits at the joint's position at that key's time; it carries both of the joint's controllers read at that time, so an R3 drag writes that translation key and an SO3 drag that rotation key, and a controller the drag did not touch writes nothing. Each rotation key's swing and twist are drawn from its point — the arrow's tip and the dial's marker, the way the gizmo draws them — as lines, not as handles. The samples come from `CharacterScene::joint_world`, which composes only the chain from the skeleton's root to that joint and is bit for bit the matrix `evaluate` holds for it. A translation segment is cut into eight steps, a rotation segment into a tenth of a radian per step, so a swing reads as an arc. The lines are a layer of their own (`agent-animation-host/src/curves.rs`, namespace 4) that is not pickable; the nodes are ordinary editor points - the points of the joint's group - so once the joint's switch is on they are picked, outlined and dragged like any joint.

A clip plays — and is drawn — over the stretch the stage says its animation is, `startTimeCode`..`endTimeCode` cut down to the keys it has; a stage that names no range plays its keys' own range. The example walk needs that: its `translations` and `rotations` are keyed at frame 0 and then at `101..129`, and the stage's animation is `101..129`. The frame-0 sample is a rest pose 101 frames before the walk — it is in the clip, but it is not played, and it is not a node on any curve.

USD is a file format here, not an evaluator. Import reads each array at the times it was authored at, so no value is interpolated on the way in; evaluation reads only the imported keys; and `set_key` writes the joints an edit does not name as the curve shows them at that time, into the component the edit changed and no other.

The host is single-threaded because the OpenUSD `Stage` is `Rc`-backed. The GPU pipeline supports classic linear skinning with 4, 8 or 16 influences per vertex (one pipeline per tier, chosen per mesh) and 256 joints per skeleton. Dual-quaternion skinning is rejected with a diagnostic; a mesh with more than 16 influences keeps the 16 heaviest, renormalised, with a diagnostic.

## Animation benchmark

Each model's answer to each topic has a fixed home: model-authored source in
`benchmark/models/<model>/topics/<topic>/source/`, and the latest successful
render in the adjacent `video/animation.mp4`. `benchmark/index.html` is the
generated review gallery; `python scripts/animation_benchmark.py latest` prints
the absolute video paths. See [benchmark/README.md](benchmark/README.md) for the
source contract, rendering workflow and import command.

```powershell
python scripts/animation_benchmark.py new --model current-system --topic squat-pick
python scripts/animation_benchmark.py run --model current-system --topic squat-pick
python scripts/animation_benchmark.py latest
```

## Reference

The project depends on `openusd` (patched to `../Rusd/vendor/openusd`) and `openusd-schemas`. It no longer depends on the `rusd-*` crates; `C:/resource/Rusd` is kept as a reference implementation only. `DESIGN.md` records the architecture, the decisions behind it, and the measured results.

The default `examples/HumanFemale.walk.usdc` is a flattened snapshot of the real Behavior-1K HumanFemale character from `whiting_main`, fetched through Rusd's base64 `stage_snapshot` service. It contains 66 joints and 89 skinned meshes. The original license is in `examples/HumanFemale.LICENSE.txt`; it restricts redistribution, so the USD binary is gitignored.

To fetch it again from a machine running `rusd serve`:

```powershell
python scripts/fetch_character_snapshot.py --host 192.168.1.3 --port 18765
```

Open-licence characters that can be committed live in `assets/`: a Microsoft Rocketbox avatar (MIT) with 175 face blend shape channels under the source's own names, plus the Khronos CC0/CC-BY rigged samples (Fox, CesiumMan, RiggedFigure), all converted to USD by `scripts/fetch_open_assets.py`. `assets/CASTING.md` (with `assets/casting-sheet.png`) is a one-page casting sheet of them, generated by the project skill's `animation.casting_sheet()`; `assets/README.md` lists them and their use; `docs/character-assets.md` records where open characters come from and how a character's face is made keyable.

Validation includes USD import/evaluate, animated skin-matrix changes, editor key authoring, save/reopen, GPU graph validation, per-frame profiling, offscreen golden renders, and a real winit/wgpu smoke frame with ID-texture picking:

```powershell
cargo run --release -p agent-animation-host --example profile
cargo run --release -p agent-animation-host --example render_check
cargo run -p agent-animation-host --example curve_check
```

`clip_video` renders a clip to an H.264 file, one frame per clip time, and needs `ffmpeg` on the PATH. When the asset carries a camera bone the video is shot through it, so the camerawork its keys animate is what plays; without one (or with `--no-camera`) the camera is fixed on the whole motion, so a foot that slides shows. It is how a motion is reviewed without a window:

```powershell
cargo run -p agent-animation-host --example clip_video -- examples/HumanFemale.walk.usdc --out .dev/clip.mp4
```

`squat_pick` authors a clip as an animation graph. It copies an asset, reads the stance from it, composes a graph of 36 nodes — the feet are planted and turned out, the hips descend, each leg is solved to its planted foot, the right arm reaches the ground and the fingers close — bakes the composed animation into the copy, sets the stage's time range to the keys, saves it, and reads it back to report what it did. `--json` prints the same graph for `agent-animation-tool run`:

```powershell
cargo run -p agent-animation-graph --example squat_pick
```

Agents call the project skill at `.agents/skills/animation` (Python package `animation`): `catalog` and `casting_sheet` for the character survey, `describe`/`measure`/`jumps` for reading a rig and clip, `run_graph`/`layers`/`paths` for authoring, `clip_video`/`thumbnail` for rendering, `camera_add`/`camera_info` for camera bones. The command line below is what the skill drives, and what a developer can run directly:

```powershell
cargo run -p agent-animation-tool -- describe examples/HumanFemale.walk.usdc
cargo run -p agent-animation-tool -- measure examples/HumanFemale.squat_pick.usdc --height Hips:0 --angle LLeg:LKnee:LFoot
cargo run -p agent-animation-tool -- run --graph squat.json --out copy.usdc
```

A multi-character graph imports two or more assets, `merge`s them, addresses each character's
joints as `<import id>:<joint>` (for example `b:torso_joint_1`), and `run --out` writes one USD
holding every character's skeleton, clip and mesh with its own baked animation. The extra
characters are copied under top-level prims named after their import ids (`/b/...`); `describe`
lists them, `measure --skeleton <path>` reads one, and `clip_video` frames and renders them all.
`docs/animation-graph.md` ("More than one character") records the staging, the names and the
limits.

`camera add` seeds a camera bone into a copy of an asset — framed on the motion, or placed with `--eye`/`--target` — which a graph then animates (`run --skeleton /CameraRig/Camera`) and `clip_video` shoots through; `clip_video` also takes `--eye`/`--target` itself for a fixed shot the motion does not frame, such as a face close-up (the benchmark's `face-hello` topic). `camera info` reports the bone an asset has:

```powershell
cargo run -p agent-animation-tool -- camera add examples/HumanFemale.walk.usdc --out shot.usdc
cargo run -p agent-animation-tool -- run --graph camera.json --skeleton /CameraRig/Camera --out shot.usdc
cargo run -p agent-animation-host --example clip_video -- shot.usdc --out shot.mp4
cargo run -p agent-animation-tool -- camera info shot.usdc
```

`docs/animation-graph.md` records the graph's shape and the reasons for it; `docs/agent-editing.md` records what authoring this clip took before it, and what the editor would have to offer for an agent to do it by asking instead of solving. `docs/camera-bone.md` records the camera bone: why it is a bone, its frame, how it is edited and how a video is shot through it. `docs/facial-animation.md` records the face: the 536 blend shape channels the character's clip carries, the `blendshape` node that keys them (by channel or by the 52 ARKit aliases in the asset's sidecar), the morph that draws them, and what is still to build (the correctives). `docs/character-assets.md` records the open character assets in `assets/` and how to obtain more, including faces that can be keyed. `docs/casting.md` records how an agent surveys all characters for a storyboard through the project skill: `animation.catalog()`, `animation.casting_sheet()`, and going from a shortlist to a shot. Benchmark control is the separate `.agents/skills/animation-benchmark` skill.

`curve_check` clicks a joint's switch the way a hand would: it asks for a pick at the pixel the switch is drawn at, asserts the ID texture answers with that switch rather than with the joint, presses, and checks the joint's key points came out of its group. Then it writes the viewport with the curves and the nodes into `.dev/curve_<joint>.png`, through the host's own frame.
