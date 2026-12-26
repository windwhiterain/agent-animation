# Camera bone

A **camera bone** is a one-joint skeleton whose world transform is a camera.
Because it is a bone, every tool that edits a bone edits it: its switch shows
its {T, R} curves, a key-point drag writes a USD key, its time curves retime it,
and an animation graph can move, turn and pivot it. A video rendered through it
carries the camerawork its keys animate — 运镜 — instead of a fixed frame.

## Why a bone

The editor never owns a transform hierarchy; it edits world-space key points and
hands joint-local keys back to the animation layer (see `README.md`, *Data
flow*). Making the camera a skeleton means none of that machinery is special-
cased: import, evaluation, key authoring, save, the time curves and the graph
all treat it exactly as they treat a character's rig. The camera is not a joint
*of* the character — it is its own rig beside it, so the character's skeleton,
skin bindings and clip are untouched.

A camera bone is recognised by convention: a skeleton with a single joint whose
last path component is `Camera`. The rig also carries an `agent:camera` marker on
the skeleton for tools that read the stage directly, but detection does not
depend on it.

## The camera frame

The bone's local frame is the camera's own: `+X` right, `+Y` up, `-Z` the
direction it looks — the convention a right-handed perspective projection
expects. The view matrix is the inverse of the bone's world transform, and a
perspective projection composed with it is what the renderer draws through
(`agent-animation`'s `camera` module: `view`, `view_projection`,
`world_from_look_at`). The bone is rigid (scale 1), so the inverse is exact.

`agent-usd` stays camera-agnostic: its `camera` module only *authors* the rig
(a `SkelRoot` holding a single-joint `Skeleton` and a `SkelAnimation`); turning
the bone into a view lives above it, the way the rest of the rendering does.

## Layout

`camera add` (and the host's `K`) lay down, under `/CameraRig`:

```text
/CameraRig            SkelRoot, SkelBindingAPI, skel:animationSource -> CameraAnim
/CameraRig/Camera     Skeleton, joints = ["Camera"], identity bind/rest, agent:camera = true
/CameraRig/CameraAnim SkelAnimation, joints = ["Camera"], translations/rotations keyed, scales = 1
```

The skeleton sits at the identity, so the bone's clip keys *are* its world
transform. `skel:animationSource` on the root binds the clip; the importer binds
it the way it binds any rig.

## Editing it

### In the viewport (`agent-animation-host`)

- `K` — add a camera bone seeded from the current view and edit it. If one
  already exists, `K` just selects it. The bone's switch, key points and curves
  are the ones every other bone has: click its switch, drag a key point to write
  a translation or rotation key, `Tab` for the time curves.
- `B` — switch editing between the camera bone and the character. The camera is
  a skeleton like any other, so selecting it puts its joint on screen; selecting
  the character puts the character's back.
- `V` — look through the camera bone (preview the shot), or back to the free
  orbit. While the shot is on screen the view is the bone's and nothing edits or
  turns the camera; the bone's keys are edited in the free orbit, and `V` watches
  the result. Playback and scrubbing still work during the preview.
- `Ctrl+S` — save. The camera bone's keys go to the USD clip like any other
  bone's; its time curves go to the sidecar.

### As an agent (Python IPC client)

```python
import agent_animation  # python/agent_animation.py

client = agent_animation.connect()   # starts agent-animation-daemon on demand

# Seed a still shot, framed on the motion (or placed with eye/target).
client.camera_add(asset="asset.usdc", out="shot.usdc")
#   eye=..., target=... | yaw=0.65, pitch=0.25, distance=8
client.camera_info(asset="shot.usdc")

# Animate the bone with a graph: it is a skeleton, so move/turn/pivot drive it.
client.run_graph(graph="camera.json", skeleton="/CameraRig/Camera", out="shot.usdc")
# Or import the character and the camera bone from the same copy in one graph
# (two `import` nodes naming the same asset, one per skeleton, then `merge`):
# both are keyed into one baked copy, at their own skeleton paths, and
# `render_clip` / `render_still` shoot the result through the animated camera bone.

# Read it like any rig.
client.describe(asset="shot.usdc", skeleton="/CameraRig/Camera")
```

A graph that orbits the camera about the character (a classic 运镜):

```json
{
  "times": { "start": 0, "end": 10, "step": 1 },
  "nodes": [
    { "id": "cam", "type": "import", "asset": "shot.usdc", "skeleton": "/CameraRig/Camera" },
    { "id": "orbit", "type": "pivot", "input": "cam", "joint": "Camera",
      "about": { "point": [0, 0, 1] }, "axis": [0, 0, 1], "angle": [[0, 0], [10, 0.9]] }
  ]
}
```

`pivot` turns the bone's whole world transform about a point, so the camera
revolves at a fixed radius while keeping its aim; `move` dollies it and `turn`
rolls/yaws it in place. The camera joint has no child bone, so its default stick
is undefined — `aim` needs an explicit axis rule for `Camera` (e.g. a fixed
`[0, 0, -1]`), while `move`, `turn` and `pivot` need none.

## Rendering it

The daemon's `render_clip` / `render_still` shoot through the camera bone when
the asset has one: each frame's view is the bone's transform at that clip time,
so the camerawork plays. Without a camera bone — or with `no_camera=True` — the
camera is fixed on the whole motion as before. The far plane is sized from the
motion's bounds (the camera bone's own joints excluded), so a shot framed on
the motion is not clipped.

```python
client.render_clip(asset="shot.usdc", out="shot.mp4")
client.render_clip(asset="shot.usdc", out="fixed.mp4", no_camera=True)
```

## What is where

- `agent-usd::camera` — authors the rig (`create`), recognises it (`is_camera`,
  `find`). USD only; no view math.
- `agent-animation::camera` — the view math (`view`, `view_projection`,
  `world_from_look_at`) and `Character`'s camera helpers (`camera_bone`,
  `camera_world`, `camera_view`, `camera_view_projection`, `select_camera_bone`,
  `add_camera_bone`, `editing_camera`). `camera_world` reads the bone through its
  own time curves whether or not it is the skeleton being edited, so a shot plays
  back while the character's bones are on screen.
- `agent-animation-host` — `K`/`B`/`V` and the look-through preview.
- `agent-animation-daemon` — `camera_add` / `camera_info` commands, and
  `render_clip` / `render_still` shoot through the bone; a graph drives it via
  the `skeleton` argument of `run_graph`.
