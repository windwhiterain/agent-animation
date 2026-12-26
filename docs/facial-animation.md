# Facial animation

This file records the face: what the asset already carries, what a keys-writer
has to write against, and where each piece plugs into the graph.

Like the rest of the library it is a **keyframing** machine: the face is
authored as curves on named channels — a `blendshape` node in a graph, baked
and drawn — and nothing here captures a performance or runs a model to guess
one. A face is keyed the way a hand keys a joint, only with more channels and
short names for them.

**Done**: the import (`BlendShapeDef` on each mesh, the clip's 536 channels and
their weights), writing weights back (`set_channel_weights`), the `blendshape`
node — by channel path or by alias, and from a file of more tracks — `bake`,
`describe`, `measure --channel`, the morph in the renderer, the alias table in
the sidecar (all 52 ARKit names, each row rendered and looked at), the fixed
close-up shot in `clip_video` (`--eye`/`--target`), and the `face-hello`
benchmark topic with its reference graph. **Not done**: the correctives — the
`inbetweens:IBT_0` shapes, `normalOffsets` (none are authored; the renderer
recomputes normals from the morphed triangles) and the `Auto*` channels.

## What the asset already carries

Measured on `examples/HumanFemale.walk.usdc` with
`crates/agent-usd/examples/blendshape_probe.rs` (run it on an asset to see the
numbers again, or list the rest channels).

- **The clip speaks 536 channels.** `/HumanFemale_Group/SkelAnim` carries
  `blendShapes` (536 token names, in a MetaHuman rig's vocabulary: `HumanFemale:Anim:Face:Mouth:JawDrop`,
  `...Eyes:LEye:Lids:BLidUD`, `...Cheeks:LCheek:PuffUD`, `...Mouth:Tongue:TipUD`)
  and `blendShapeWeights` (536 floats), sampled **once**, at time 101.
- **The rest sample is an expression, not zeros.** 59 of the 536 weights are
  nonzero, from −0.72 to +1.05. The lids are **open** at rest:
  `LEye:Lids:TLidInnUD` +1.05 (and `TLidMidUD` +0.895, `TLidOutUD` +0.61) lift
  the upper lid and `BLidUD` −0.72 (`BLidOutUD` −0.464) lowers the lower lid,
  so driving the same channels to 0 shuts the eye to a slit — a single-frame
  render shows it. The lips are a little squetched and one side a little
  higher (`RMouthUD` +0.465, `RSide` +0.35). A channel nobody keys must stay at
  that value, the way a joint nobody keys stays at its rest pose — and the
  range is signed and wider than [0, 1], so a name that speaks [0, 1] needs a
  **base** (the channel's value at 0, its rest weight) and a **scale** (what a
  weight of 1 adds) per channel.
- **28 meshes point at blend shapes.** The body (`Body_sbdv`, 342 targets) and
  27 face parts: tongue 41, lower gum 39, upper gum 35, each tooth 30–35. 1229
  targets in all.
- **Each mesh names its own subset, in its own order.** `skel:blendShapes` on a
  mesh is its list of channel names and `skel:blendShapeTargets` is parallel to
  it; the weights are indexed by the *animation's* list. A mesh's channel
  therefore finds its weight **by name**, never by index: the body's 342 names
  are the 536's in another order.
- **Targets are sparse.** Each target is `pointIndices` + `offsets` (a vec3 per
  index), not a full-length array: 515,298 offsets over everything, 6.2 MB at 12
  bytes each — small enough for the GPU. `normalOffsets` is not authored, and
  some targets carry an `inbetweens:IBT_0` (a corrective shape that engages
  between weights).
- **There is no jaw bone.** The skeleton is 66 joints — Head, LEye, REye under
  Neck — so the whole face is blendshapes, gaze included: `Eyes:LEye:UD` and
  `Eyes:LEye:LR` move the eye (the `EyeTracker` controls beside them have no
  targets of their own). The eye carries no painted iris, so a gaze change is
  not visible in the render.

So no new character asset is needed. What is missing is a **vocabulary** to key
against, and the render support.

## The vocabulary: short names over the asset's 536 channels

A rig of 536 MetaHuman channels — `HumanFemale:Anim:Face:Mouth:Lips:LoLip:MidSquetch`
and 535 more — is not something to write a keyframe against by hand, and not
something to remember either. The industry's smallest shared set of facial
controls is Apple's **ARKit 52** (`ARFaceAnchor.BlendShapeLocation`: `jawOpen`,
`eyeBlinkLeft`, `mouthSmileRight`, `browInnerUp`, …): fifty-two names that mean
one thing each, which is about what a faceboard gives an animator. They are the
names a rig's aliases are written in — not because anything here reads a face
off a camera, but because a name like `jawOpen` is what a curve is keyed
*against*.

Note that the 52 are named after ARKit but are not this rig: the rest sample's
weights run from −0.72 to +1.05, so a name has to be given the channels it
drives, the value each sits at when the name is 0 (its **base**), and the
**scale** a weight of 1 adds. That is the table.

So the plan is two layers with a table between them:

- **Authoring layer**: the 52 ARKit names, weights in [0, 1].
- **Asset layer**: the 536 channels, signed, beyond 1, with a nonzero rest.
- **The table** lives in the asset's sidecar (`name.axes.json`), which already
  holds the other things USD has no place for — the axis rules and the time
  curves. `agent-animation`'s `face` module reads it
  (`FaceAliases::from_sidecar`); `axes` and `time` read past a section they do
  not own:

```json
{
  "version": 1,
  "face": { "aliases": {
    "jawOpen": [{ "channel": "HumanFemale:Anim:Face:Mouth:JawDrop", "scale": 1.0 }],
    "eyeBlinkLeft": [
      { "channel": "HumanFemale:Anim:Face:Eyes:LEye:Lids:TLidInnUD",
        "base": 1.05, "scale": -1.3 },
      { "channel": "HumanFemale:Anim:Face:Eyes:LEye:Lids:BLidInnUD",
        "base": -0.7214, "scale": 0.9714 }
    ]
  } }
}
```

A row is one channel at `base` — where it sits when the alias is 0, its rest
weight — plus `scale` times the weight. At 1 that eye blink drives `TLidInnUD`
from +1.05 to −0.25 and `BLidInnUD` from −0.72 to +0.25. Both come from the
clip's rest sample: a channel nobody keys keeps its rest weight, so an alias at
0 has to as well, and [0, 1] on the ARKit name is a delta from the rest
expression. A row without `base` sits at 0 (the `jawOpen` row, whose channel
rests at 0). Two names that share a channel **add** their weights on it — a
blink and a squint on the same lid both count — because each is a delta from
the same base.

`examples/HumanFemale.walk.axes.json` carries all 52 rows: the whole
`ARFaceAnchor.BlendShapeLocation` set. Every row names leaf channels that move
a mesh — a channel with no target (a control like `Lips:UpLip:UD` or
`EyeTracker:EyesUD` that MetaHuman's RigLogic would resolve) does nothing in
this asset — and every `base` is that channel's rest weight. A test in
`crates/agent-animation-graph/tests/blendshape.rs` asserts all three (52 names,
a channel the clip has, a target that moves a mesh, the base a rest weight).
The rows were chosen by the channel names and the geometry each target moves
(`crates/agent-usd/examples/face_probe.rs` prints the box, mean and peak
offset of any channel), then each alias was rendered at weight 1 through the
fixed face camera — one frame per alias plus a neutral frame, which the bases
make the rest expression, with the body held at the first frame by a `freeze`
node so only the face moves — and looked at (each frame differs from the
neutral one; the mean luma change is smallest for the gaze and the outer-brow
rows, ~0.02–0.03 over the frame). What that showed:

- the lids: 0 on the lid channels is a nearly shut eye, so a blink is the
  target above, not zero; `TLid*UD` positive lifts the upper lid and
  `BLid*UD` positive raises the lower lid; `eyeWide` is the opposite, and
  `eyeSquint`/`cheekSquint` share the `SquintIn/Mid/Out` lower-lid shapes;
- the brows (`*Brow:Inn/Mid/OutUD`), cheeks (`*Cheek:Puff`, the `Squint*`
  lower lid), nose (`Nose:LSneer`/`RSneer`), jaw (`JawDrop`, `JawJut`,
  `JawLR`) and the 22 mouth names each move the region their name says:
  `LSide` pulls the corner out and back, `LMouthUD` lifts it, `LIn` pulls it
  in, the lip `*UD`/`*Squetch`/`*ThickIn`/`*Pull`/`*Pinch` rows raise, press,
  roll, push forward and purse; `Tongue:Extend` at 0.05 (its offsets are ~49
  units at 1) puts the tongue between the lips;
- the gaze (`LEye:UD`/`LR`) was mapped by name and geometry only: the eye
  surface rolls by about 0.16 units at weight 1 and the asset has no iris, so
  no render can show which way the eye looks. That is a limit of the asset.

The 536 divide by region as the asset names them: eyes 168 (68 of them lids),
brows 40, mouth 225, ears 56, and 18 `Auto*` channels (`AutoLSquint`,
`AutoLLidsBrow` — computed by MetaHuman from other controls). The 52 names
reach the lids, the brows, the cheeks, the nose, the jaw, the tongue tip
(`tongueOut`) and the lips; the gums, the uvula, the teeth's sculpt channels
and the `Auto*` channels stay at rest — gaze's lid follow (`AutoLLidsEyeUD`)
is one of those and does not happen.

## What a key is

One f32 track per channel over the times the graph samples: a `blendshape`
node's `channels` map, written the way `turn` takes an angle track.

```json
{ "type": "blendshape", "id": "jaw", "input": "char",
  "channels": { "jawOpen": [[101, 0.0], [115, 0.6], [129, 0.0]] } }
```

The name is looked up in the sidecar's face table: which channels `jawOpen` is
made of, where each sits at 0 and the scale it takes, is the table's business,
not the graph's. Tracks on names that share a channel add on it.

A blink, a smile, a gaze, an eyebrow is a handful of tracks like that; that is
the whole of what this library asks of a face. A longer list of keys — a
shot's worth of hand-written curves, or a performance somebody else measured —
can be kept in a file instead of in the graph JSON, and `from` names it:
a JSON object of the same `{name: [[time, value], …]}` tracks, written by
whatever produced the numbers. The graph is the same either way, and what
`channels` names is written after the file, so the graph wins.

Nothing in this library measures a face: no camera, no audio, no model. A file
of keys is a file of keys, whoever wrote it.

## Where it plugs in

### `agent-usd` — import and author (done)

`import.rs` reads the targets instead of counting them: `pointIndices` +
`offsets` into a `BlendShapeDef` on `MeshDef`, and the animation's
`blendShapes` + `blendShapeWeights` into `ClipDef` (`channels: Vec<String>`,
`channel_weights: Vec<Keys<f32>>`, one track per channel, read at the times the
array authored). A mesh's channel list is resolved against the clip's by name.
`Diagnostic::BlendShapesIgnored` is gone; in its place
`BlendShapeNamesMismatch`, `BlendShapeSkipped`, `BlendShapeChannelUnknown`,
`BlendShapeInbetweens` (the body has 207 targets with an `IBT_0`),
`BlendShapeNormalsMissing` and `ClipChannelWeights`. `crates/agent-usd/tests/assets.rs`
asserts the 536 channels, the 59 rest weights, the 1229 targets and the 515,298
offsets, and that each target's name resolves.

`author.rs` writes one `JointPose` component at a time (`Component`:
`translations`, `rotations`, `scales`). A weight is not a component of a joint:
`blendShapeWeights` at a time is one array of 536 floats, so
`CharacterScene::set_channel_weights` writes the whole array — the channels
named at their new values, every other channel as the clip holds it at that
time. `spline::weight` is the linear read of a weight track, held outside its
keys.

### `agent-animation-graph` — channels, the node, the bake (done)

- `animation.rs`: `Animation.channels: Vec<Keys<f32>>`, one track per channel of
  the clip, taken from the clip's own weights, so an unkeyed channel is its rest
  expression; `Animation::channel(channel, time)`. `key_times_in` and `apply`
  see the channel keys; `Pose` stays joint-shaped.
- `delta.rs`: `Delta.channels: BTreeMap<usize, Keys<f32>>` and `key_channel`;
  `is_empty`, `key_count` and `span` see it — a second map beside `joints`, not
  fake joints.
- `rig.rs`: `Rig` carries the clip's channel names (`with_channels`, `channel`,
  `channel_name`); `import` and `merge` build it, the merge taking the union of
  the two channel lists.
- `config.rs` + `nodes/blendshape.rs`: `{"type": "blendshape", "id": …,
  "input": …, "channels": {"<channel path or alias>": <track>, …},
  "from": "face_tracks.json"}`. A name is a channel of the rig's clip or an
  alias of the sidecar's table — an alias drives one channel or several, each
  with its own `base` and `scale` — and what `channels` names is written after
  the file, so the graph wins over the file. The names are resolved per
  channel: the channel sits at the base and every name that drives it adds its
  scale times its track, so aliases that share a channel (a blink and a squint,
  a funnel and a pucker) add; two names that would put one channel at two
  different bases are a config error. The node writes the result at the sampled
  times and returns no residual (it asks for nothing). A name neither the rig
  nor the table has is `GraphError::UnknownChannel`, and its message names the
  nearest channels and aliases the rig does have. `describe` prints the alias
  names and `--json` says what each drives, base and scale.
- `bake.rs`: the channel tracks are written into `blendShapeWeights` beside the
  joints; `BakeReport` counts `channel_keys` and lists `skipped_channels`.
- `describe` and the tool: `ClipDescription.channels` is every channel with the
  weight it rests at, `Description.blend_shapes` is the meshes and their target
  counts (text prints the summary, `--json` the whole list); `measure --channel
  NAME` reads a weight back.

`agent-animation`'s `face` module holds the table (`FaceAliases`, each
`AliasTarget` a channel, a `base` and a `scale`), `Rig` carries it beside the
channel list, and `merge` takes the union of two inputs' tables the way it
unions their channels.

### `agent-animation-render` — the morph, on the GPU (done)

A blend shape is a displacement **in the mesh's own point space**, before
`geom_bind`:

```
p = p0 + Σ_c w_c · d_c(p0)          then   p_skel = geom_bind · p
```

The sum runs in the vertex shader. That needed a resource-model change in
`agent-renderer`, which until now bound uniform buffers only: a uniform cannot
hold the 515,298 displacements (6 MB), and a fixed-size per-vertex list is
worse — the body's worst point is moved by **64 channels**, and 64 channels at
16 bytes is a kilobyte of vertex format on each of its 32,890 points.

`agent-renderer` now carries read-only storage buffers:

- `BufferUsage::storage` (`STORAGE`), and `BufferBindingType` on
  `BindGroupLayoutEntry` (`Uniform` or `Storage { read_only }`), with
  `validate` checking the declared kind against the buffer's usage. The wgpu
  backend maps the usage to `BufferUsages::STORAGE` and the layout entry to
  `BufferBindingType::Storage { read_only }`; a binding still uses the same
  `UniformBinding` byte-range shape, and the bind-group cache key is unchanged.
- A read-only storage binding visible to the vertex stage needs wgpu's
  `VERTEX_STORAGE` downlevel flag. `agent-renderer-wgpu` has a GPU test that
  renders a triangle whose vertex stage reads a storage buffer and reads the
  green texel back; `agent-animation-render` has one that compiles the real
  skinned/morphed pipeline and renders two weights.
- The IPC wire layout changed (`SetState` carries the graph and resources), so
  `PROTOCOL_VERSION` is 6.

`sync`, per mesh with resolved targets, builds and uploads three static storage
buffers (a mesh with no resolved target binds one small dummy buffer and its
material keeps the morph flag off):

- **entries** — one 16-byte `{ offset: vec3<f32>, channel: u32 }` per
  (channel, point) a target moves, grouped into a contiguous run per point;
- **vertices** — one 32-byte `{ entries: vec2<u32>, triangles: vec2<u32>,
  position: vec4<f32> }` per point: its entry range, its incident-triangle
  range, and its base position;
- **incident** — the triangle indices each point is incident to.

The mesh's index buffer is registered with storage usage too, so the shader
can read a triangle's three corner indices. `normalOffsets` is not authored,
so a morphed normal is not known: `sync` records the triangle incidence and the
vertex shader recomputes the normal from the morphed triangles with the
importer's own rule (area-weighted face normals, normalised), exactly what the
CPU path did.

`update_pose` now writes only per-skeleton data: the pose uniform, and a weight
storage buffer holding the skeleton's clip channels (`Evaluation.weights`, in
the clip's channel order) when the weights moved since the last frame. No
vertex buffer is rewritten, and the graph and every buffer identity stay as
`sync` left them. The rest expression is in the weights like any other key, so
59 channels of the body are summed whenever the weights move; all 536 channels
at once is 515,298 weighted adds, done by the vertex stage from the static
tables.

The `inbetweens:IBT_0` are ignored still: a channel between its keys would
want the corrective.

The check that it reaches the picture: the same asset with `JawDrop` at 0.6 at
time 115 against one with it held at 0 — rendered through a camera bone at the
face (`camera add --eye 0.6,-50,117 --target 0.6,0,115.5`), the two frames are
**identical at 101** (where the weight is 0 in both) and differ at 115 with the
difference boxed at the mouth (x 146..531, y 356..669 of 720×720). Single-frame
renders, so the codec's rate control is not part of the number.

### The tool and the host

`describe` needs no new verb: it prints the face and the
alias names, `run` composes a graph that has a `blendshape` node, `measure
--channel` reads a weight back. What the face does need is a **framing**: the
benchmark render is a whole-body 960×720 shot at yaw 0.65, and a 536-channel
face at that size is a few pixels of mouth. In this clip the eyes sit at
(2.7, 0.4, 116.6) and the character faces −Y, so `clip_video` takes a fixed
shot of the head — `--eye 0.6,-50,117 --target 0.6,0,115.5`, the same numbers
a camera bone would be seeded with by `camera add` — over the yaw/pitch
framing and any camera bone. `benchmark/config.json`'s `face-hello` topic uses
it: 720×720, the head framed, the prompt "look at the camera, blink, smile,
and mouth a short phrase" — a graph the body cannot fake. Its reference answer
(`benchmark/models/current-system/topics/face-hello/source/graph.json`) holds
the body still with a `freeze` node and keys the blink, the smile, a phrase's
jaw and lip shapes and a brow lift through the alias names; the render was
watched: the eyes shut at 106 and open again, the smile rises from 110, the
jaw and lips move 112..125, and the rest is the rest expression.

The host draws the skinned mesh, so it shows the face as the renderer does;
adding weight drags to the editor is not part of this.

## Order of work

1. **Data — done.** Import targets and the weight sample; `describe` prints the
   face; a graph keys one channel and the round trip through `save` → reopen
   preserves it. Tests: 536 channels, 342 on the body, 6.2 MB of offsets, a mesh
   channel resolved by name (`crates/agent-usd/tests/assets.rs`); a graph that
   keys a channel, bakes it and reads it back out of a reopened file
   (`crates/agent-animation-graph/tests/blendshape.rs`).
   `crates/agent-usd/examples/blendshape_probe.rs` prints the face an asset
   has; `crates/agent-usd/examples/face_probe.rs` prints what a channel moves.
2. **Picture — done.** The morph in the renderer, and `clip_video` of a face
   close-up (`--eye`/`--target`). This is the first point at which "the alias
   is right" is a thing one can see.
3. **Keys — done.** The sidecar alias table (`agent-animation`'s `face`
   module, `Rig::face`), the node's alias and `from` resolution with base,
   scale, shared-channel addition and nearest-name errors; all 52 rows in
   `examples/HumanFemale.walk.axes.json`, each rendered at weight 1 and
   looked at (limits above); the `face-hello` benchmark topic and its reference
   answer.
4. **Correctives — not done.** In-betweens, normal offsets, the `Auto*`
   channels.

## What this does not do

- No facial bones: no jaw, no lids, no tongue bone. The asset has none and its
  deformations are authored as shapes; adding bones would put a second way to
  move the same vertices beside the one the asset ships.
- No capture and no inferring: no camera, no audio, no model. A face here is
  keyed; a file of keys can come from anywhere outside, and the graph cannot
  tell the difference.
- No claim that a row of the alias table is correct because it is written down.
  Each row was rendered at weight 1, one frame per alias, and looked at; the
  gaze rows are the exception — the asset's eyes have no iris, so their
  direction is taken from the channel name and the roll of the eye geometry,
  not from a picture.
- The example character is licence-restricted (`examples/HumanFemale.LICENSE.txt`);
  the channel machinery is the reusable part, the asset is not. An MIT
  Rocketbox avatar with 175 face blend shape channels under the source's own
  names (no sidecar) is in `assets/rocketbox/Female_Adult_13/`; a VRM 1.0
  sample `Seed-san` with 43 face blend shape channels under its own names is in
  `assets/vrm/Seed-san/` (VRM Public License 1.0 — attribution to VirtualCast,
  Inc. required, not CC/MIT); see `docs/character-assets.md`.
