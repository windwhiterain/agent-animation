# CesiumMan (Khronos glTF sample)

A textured, skinned humanoid: 19 joints (`Skeleton_torso_joint_1` through the
neck, arms and legs) on a 3,273-point mesh, with one looping walk animation
(`Anim_0`).

- Source: `KhronosGroup/glTF-Sample-Assets` at
  `6927e3f720516e33929f0361d564a2c075f4b3d2`,
  `Models/CesiumMan/glTF-Binary/CesiumMan.glb`
  (sha256 `b7001eaeea8254bd44773bcd247e78696d94169388fbb2a1800fc69434e777d9`).
- Licence (see `LICENSE.md`): CC-BY 4.0, © 2017 **Cesium** ("Cesium for
  Everything"). The Cesium logo is a trademark (non-copyrightable mark).
- Attribution: credit Cesium; do not use the Cesium logo as a trademark.

`describe`:

```
rate: 24 time codes per second; the stage's animation is 1..48
meshes: 1
skeleton /Z_UP/Armature/Armature (clip /Z_UP/Armature/Armature/Anim_0)
clip /Z_UP/Armature/Armature/Anim_0: 19 joints, 48 key times 1..48, plays Some((1.0, 48.0))
diagnostic: mesh /Z_UP/Armature/Cesium_Man/Cesium_Man normals were computed
```

No blend shapes. Authored in metres (`metersPerUnit = 1`; about 1.5 m tall).
Blender exports normals as `faceVarying` while the importer reads per-point
`normals`, so the importer computes them (the one diagnostic above); that is
the same normal rule the importer applies to any asset without usable normals.
Textures are not exported: the renderer draws the mesh with its material
uniform, not the glTF's base-colour map.
