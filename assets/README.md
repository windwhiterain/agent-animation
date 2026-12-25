# Open character assets

Character assets the animation library can load, under licences that allow
sharing. Every file here is a USD stage produced from a pinned open-source
source by `scripts/fetch_open_assets.py`; each directory carries its source
provenance, its licence text, and what `describe` reports.

The default example (`examples/HumanFemale.walk.usdc`) is the Behavior-1K
MetaHuman character and is licence-restricted, so its binary is gitignored.
This folder is what can be committed and redistributed.

Quick overview for casting: `CASTING.md` and `casting-sheet.png` (one labelled
thumbnail and the catalog facts per asset), regenerated from the project skill
(`animation.casting_sheet(out="assets")` at `.agents/skills/animation`); the
same facts come from `animation.catalog()`.

| Asset | File | Licence | Rig | Clip | Face |
| --- | --- | --- | --- | --- | --- |
| Fox (Khronos sample) | `khronos/Fox/Fox.walk.usdc`, `Fox.run.usdc`, `Fox.survey.usdc` | model CC0 1.0; rig & animation CC-BY 4.0 | 24 joints, 1,728 pts | Walk 0..17, Run 0..28, Survey 0..82 | — |
| CesiumMan (Khronos sample) | `khronos/CesiumMan/CesiumMan.usdc` | CC-BY 4.0 © 2017 Cesium | 19 joints, 3,273 pts | `Anim_0` 1..48 | — |
| RiggedFigure (Khronos sample) | `khronos/RiggedFigure/RiggedFigure.usdc` | CC-BY 4.0 © 2017 Cesium | 19 joints, 370 pts | `Anim_0` 0..30 | — |
| Microsoft Rocketbox `Female_Adult_13` | `rocketbox/Female_Adult_13/Female_Adult_13.usdc` | MIT © 2020 Microsoft | 80 joints (Bip01 + face bones), 4,734 pts | held pose 1..2 | 175 blend shape channels in the source's own names (`AK_*`, `AA_VI_*`, `AU_*`, `HB_*`, `SR_*`); no sidecar |

Each directory has `LICENSE.md` (the upstream licence text) and `README.md`
(source URL and sha256, conversion, what the import prints). CC-BY rows need
the attribution written in their README.

The Fox and Rocketbox stages are authored in centimetres
(`metersPerUnit = 0.01`), the two Khronos humanoids in metres
(`metersPerUnit = 1`). This importer ignores `metersPerUnit` and works in the
stage's own units, so `describe` prints centimetres for one and metres for the
other; set your targets in the same units the asset uses.

## Use

```powershell
# what a graph has to be written against
cargo run -p agent-animation-tool -- describe assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc

# key the face's channels and bake a copy
cargo run -p agent-animation-tool -- run --graph assets/rocketbox/Female_Adult_13/face-demo.graph.json --out .dev/face.usdc

# read the weights back
cargo run -p agent-animation-tool -- measure .dev/face.usdc --from 1 --to 12 --step 1 `
  --channel AK_09_EyeBlinkLeft --channel AK_25_JawOpen

# a 720x720 face close-up (the Rocketbox avatar faces +X, up +Z, in cm)
cargo run -p agent-animation-host --example clip_video -- .dev/face.usdc --out .dev/face.mp4 `
  --start 1 --end 12 --step 1 --fps 12 --width 720 --height 720 --eye 80,0,66 --target 0,0,64
```

The sample graph is in `rocketbox/Female_Adult_13/face-demo.graph.json`.
`docs/character-assets.md` is the record of where open characters come from,
how the face is made keyable, and what the conversion does.

## Regenerate

From the project skill:

```python
from animation import fetch_open_assets
fetch_open_assets()             # or fetch_open_assets(only=["rocketbox"], force=True)
```

The project skill at `.agents/skills/animation` runs
`scripts/fetch_open_assets.py` behind that call. Needs Blender 5.x (`blender`
on PATH, `$BLENDER`, or `C:\SoftWare\Blender\blender.exe`) and the USD Python
API (`usd-core`, installed in the skill's environment). Sources are cached
under `.agents/skills/animation/.cache/source/` and verified by sha256;
`force=True` re-downloads them. The script writes the USD stages and sparsifies Rocketbox's
blend-shape offsets; it does not rename channels or write an alias sidecar.
