# RiggedFigure (Khronos glTF sample)

A minimal skinned humanoid figure: 19 joints (`torso_joint_*`, `neck_joint_*`,
`arm_joint_*`, `leg_joint_*`) and a 370-point mesh, with one rotation-only
animation (`Anim_0`). Its small size makes it a handy fixture for tests that
only need a skinned, animated USD asset.

- Source: `KhronosGroup/glTF-Sample-Assets` at
  `6927e3f720516e33929f0361d564a2c075f4b3d2`,
  `Models/RiggedFigure/glTF-Binary/RiggedFigure.glb`
  (sha256 `d6be85417d3e256861ee733eea6916093a7af7c79c16366181fd8abcaeb38cf5`).
- Licence (see `LICENSE.md`): CC-BY 4.0, © 2017 **Cesium** ("Cesium for
  Everything").
- Attribution: credit Cesium.

`describe`:

```
rate: 24 time codes per second; the stage's animation is 0..30
meshes: 1
skeleton /Z_UP/Armature/Armature (clip /Z_UP/Armature/Armature/Anim_0)
clip /Z_UP/Armature/Armature/Anim_0: 19 joints, 31 key times 0..30, plays Some((0.0, 30.0))
diagnostic: mesh /Z_UP/Armature/Proxy/Proxy normals were computed
```

No blend shapes. Authored in metres (`metersPerUnit = 1`; about 1.45 m tall).
The animation carries rotations only (no translation tracks). Normals are
computed by the importer for the same reason as on CesiumMan.
