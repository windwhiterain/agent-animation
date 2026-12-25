# Fox (Khronos glTF sample)

A low-poly fox with 24 joints and three animation cycles. The Khronos glTF
sample is the canonical small animated skin: one mesh (`fox1`, 1,728 points)
on a 24-joint skeleton (`_rootJoint`, `b_Root_00`, spine, head, four legs,
tail), with `Walk`, `Run` and `Survey` as three animations.

- Source: `KhronosGroup/glTF-Sample-Assets` at
  `6927e3f720516e33929f0361d564a2c075f4b3d2`,
  `Models/Fox/glTF-Binary/Fox.glb`
  (sha256 `d97044e701822bac5a62696459b27d7b375aada5de8574ed4362edbba94771f7`).
- Licence (see `LICENSE.md`):
  - model: CC0 1.0 Universal — **PixelMannen**;
  - rigging & animation: CC-BY 4.0 — **tomkranis**;
  - glTF conversion: CC-BY 4.0 — **@AsoboStudio and @scurest**.
- Attribution: keep the three credits above when redistributing these files.

The glTF has three actions on one armature; Blender's USD exporter writes one
`SkelAnimation` per export, so the script exports one file per cycle:

| File | Clip | Range | Key times |
| --- | --- | --- | --- |
| `Fox.walk.usdc` | `/root/Armature/Walk` | 0..17 | 18 |
| `Fox.run.usdc` | `/root/Armature/Run` | 0..28 | 29 |
| `Fox.survey.usdc` | `/root/Armature/Survey` | 0..82 | 83 |

`describe` on `Fox.walk.usdc`:

```
rate: 24 time codes per second; the stage's animation is 0..17
meshes: 1
skeleton /root/Armature (clip /root/Armature/Walk)
clip /root/Armature/Walk: 24 joints, 18 key times 0..17, plays Some((0.0, 17.0))
```

No blend shapes. The stage is authored in centimetres (`metersPerUnit = 0.01`;
the fox is ~79 cm tall). `scripts/blender_export_usd.py` drops the glTF
importer's `Icosphere` bone-shape helper (an unskinned mesh), which the
importer would otherwise report with a diagnostic.
