# What an agent needs to edit animation

Notes from authoring a "squat down and pick something up" clip through the crates, without a
window (2026-12-09). The clip is `examples/HumanFemale.squat_pick.usdc`, written at the time by
`crates/agent-animation/examples/squat_pick.rs` and reviewed through
`crates/agent-animation-host/examples/clip_video.rs`. This file records what that took and what
the editor would have to offer for an agent to do it by asking instead of solving.

Since then (2026-12-10) the ad-hoc path has been replaced: the clip is written by
`crates/agent-animation-graph/examples/squat_pick.rs` as a graph, and
`crates/agent-animation-daemon` with the Python client `python/agent_animation.py` is the entry
point an agent uses to read a rig, measure a clip and run a graph (the old `clip_video` example was
replaced by the daemon's `render_clip` / `render_still` commands). `docs/animation-graph.md` records that shape; the proposals below are marked with what
became of them.

## What worked

- `CharacterScene::set_key` and `save` round-trip through a fresh import: what the example
  solved is what the reopened file evaluates, at 73 time codes.
- `evaluate` is cheap (0.02 ms), so a tool can sample a whole clip to measure it before writing
  anything.
- The world-frame controller context of `docs/controller-frames.md` is the right basis for
  constraints: a target is a world position, not a joint angle.

## What the agent had to do itself

- **Learn the rig.** Joint names, parents, rest and stand positions, each joint's local axes,
  the scale chain (the right arm and right leg are mirrored), the clip's keys and playback
  range, the stage's time-code rate: none of it is exposed as text or JSON. A scratch example
  was written to dump it, read, and thrown away.
- **Write a solver.** Nothing keeps a foot planted or puts a hand on a point. The example
  carries a two-bone IK and the convention that makes a mirrored joint no special case (each
  joint's world rotation kept apart from the uniform scale its chain carries) — about 300 lines
  before the first key.
- **Measure.** How far the arm fell short of its target, how far the balls of the feet slipped,
  how high the hips and the fingertips were: printed by the example, not offered by the library.
  The arm's shortfall is what showed the reach was 2.8 cm short at the grasp, and the shoulder
  girdle had to go forward and down with the arm to close it.
- **See the motion.** Stills only, until `clip_video`: one video per check is read in one go,
  where a contact sheet of frames costs a dozen images.

## Friction

1. **No agent-facing entry point.** The editor is a winit window; the only programmatic path is
   `set_key` with joint-local `JointPose`s. Every convention between a world-space intention
   and that call is knowledge the caller has to have.
2. **No constraints.** Foot plant, reach, look-at: each is a solver the caller writes, in its
   own frame convention. Two agents will write two.
3. **Feedback is pixels.** Reach, contact and slip are numbers an agent can act on; the host
   offers a picture.
4. **Authoring granularity.** `set_key` writes the whole joint array (109 joints × three
   components) at a time, so a clean clip is a full-body key on every frame. A component no
   edit changes is not written at all, so a held pose has no keys of its own and the curve
   between the keys around it is not flat — 0.09 cm at the feet in the middle of this clip's
   hold. The crate cannot create a clip prim or set the stage's time range either: the example
   reached for `stage.inner()`.
5. **No props.** The thing being picked up cannot be shown: the renderer draws the asset's
   skinned meshes and nothing else, so the clip ends with a closed hand around nothing.
6. **Playback ignores the stage's rate.** `playback_tick` advances one time code per wall-clock
   second (`crates/agent-animation-host/src/app.rs`), and the asset says 24 time codes per
   second: the host plays it 24 times too slow. `clip_video` plays at the asset's rate.

## Proposals, in the order they pay

1. **Describe.** A command that prints the rig as text or JSON: joints and parents, rest and
   current world positions, bone lengths, stick axes, the clip's key times and playback range,
   the stage's rate. Small, and it removes the scratch dump every agent starts with.
   *Done: `describe`; the scratch dump it replaced has been removed.*
2. **Measure.** A handful of numbers over a time range: foot slip against a planted position,
   reach shortfall against a target, joint height above the ground, the distance between two
   joints. The example's report is a first draft.
   *Done: `measure`.*
3. **Video.** Done at the tool layer: `VideoWriter` plus `clip_video`, nothing linked into the
   renderer. A contact sheet is one `ffmpeg` call away from it.
4. **Constraints in `agent-animation`.** Two-bone IK with a pole, a planted foot or hand, a
   look-at — expressed in the same world-frame context the controllers already use, so that an
   agent asks for "hand here, feet planted" and the crate writes the keys.
   *Done, in a new crate rather than in `agent-animation`: `agent-animation-graph` keeps the
   controllers `agent-editor` already defines and adds the nodes — `ik_2bone`, `pin`, `pivot`,
   `aim` — that write keys from them. `docs/animation-graph.md`.*
5. **Clip-level authoring.** Create a clip, set the stage's time range, key a set of joints at
   a time, bake a range — so that a tool does not reach past the crate for `stage.inner()`.
   *Done for what this clip needs: `Stage::set_time_range`, `Stage::time_range` and `bake` in
   `agent-animation-graph`; a clip prim still cannot be created.*
6. **Props.** A static mesh attached to a joint or standing in the world, if only for previews.
   *Open.*

Items 1 to 3 are tool-layer work and do not touch the editor's invariants. Item 4 changes what
a controller context means, so it belongs in the migration `docs/controller-frames.md` describes.
