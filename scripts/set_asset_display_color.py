"""Author the visible colour (`primvars:displayColor`) of the open assets.

`agent-usd` reads the first entry of `primvars:displayColor` into
`MaterialHint::display_color`, and `agent-animation-render` uses it as the
mesh's flat fallback colour when its `UsdPreviewSurface` base-colour texture is
missing, unreadable, or the mesh has no UVs (falling back to a placeholder tint
when it is missing too). Blender now exports the materials, UVs and base-colour
texture files as well, so `primvars:displayColor` is the fallback palette.

This module is the one place the fallback colours live. `fetch_open_assets.py`
calls `apply_display_color` after the export, sparsify and motion strip steps,
and running this script re-applies the same map to the committed stages:

    .agents/skills/animation/.venv/Scripts/python.exe scripts/set_asset_display_color.py
    .agents/skills/animation/.venv/Scripts/python.exe scripts/set_asset_display_color.py --only fox

Values are linear RGB, the space `primvars:displayColor` is defined in and the
shader consumes (the renderer encodes its output to sRGB). They are written as
a one-element `color3f[]` with `constant` interpolation, matching
`examples/HumanFemale.static.usdc`.

An entry may be one colour for the whole stage (an older single-mesh avatar) or
a mapping with a `default` plus per-mesh-name colours. A mesh is matched by its
own prim name, then the name of its parent prim (the Blender object name, e.g.
`Knight_Body`, `head`, `Hair_Long`); an unknown mesh falls back to `default`.
The sheet has one flat colour per mesh, so the multi-mesh characters keep a
per-part palette rather than one tint for skin, clothes and eyes alike.

Where each colour comes from:

* **Fox** (`Fox.walk.usdc`): the glTF base-colour texture's dominant fur orange,
  `#da8729` (218, 135, 41) sRGB -> (0.701, 0.242, 0.022) linear. The whole
  atlas averages paler because it also carries the white belly/tail tip and
  dark paws; the orange is the colour the fox reads as.
* **CesiumMan** (`CesiumMan.usdc`): the area-weighted average of the glTF
  base-colour texture sampled at the mesh's own UV centroids (the atlas is
  mostly white, with blue and green patches), (0.739, 0.805, 0.832) linear.
* **RiggedFigure** (`RiggedFigure.usdc`): the glTF material is a neutral
  `baseColorFactor` of 0.8; a cooler, darker blue-grey is chosen here so the
  two Khronos humanoids read apart in the casting sheet.
* **Rocketbox `Female_Adult_13`**: the FBX carries three materials
  (`f019_body`, `f019_head`, `f019_opacity`) whose color maps are the pinned
  upstream 2048-square TGAs (downloaded and converted to PNG in `textures/`);
  a warm medium skin tone stands in as the fallback colour for the whole
  avatar's single source mesh.
* **Quaternius `Superhero_Male` / `Superhero_Female`**: the body colour is the
  mean sRGB of the glTF `T_Superhero_*` base-colour texture sampled at the
  mesh's own TEXCOORD_0 UVs (sRGB -> linear). The hair/eyebrow files share the
  neutral `T_Hair_1_BaseColor` map, so a dark brown is authored for them; the
  whole eyeball mesh (sclera + brown iris) gets one pale warm grey so the eyes
  stay readable at casting-sheet size.
* **KayKit `Knight` / `Mage` / `Rogue` / `Barbarian`**: each mesh's colour is
  the mean sRGB of the character's 1024-square gradient atlas sampled at that
  mesh's own UVs (sRGB -> linear). The whole pack uses one atlas, so this is
  what separates skin, tunic, metal and cape in the flat renderer.
* **VRM `Seed-san`**: the mean sRGB of the VRM's base-colour textures sampled
  at each mesh's UVs (sRGB -> linear); the nearly black hair and the dark
  average of the white/blue outfit and grey arm are lightened so each part
  reads against the dark casting-sheet background.
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
from typing import Any

from pxr import Gf, Sdf, Usd, UsdGeom, Vt

ROOT = Path(__file__).resolve().parent.parent


def _mesh_map(default, **meshes):
    return {"default": default, "meshes": meshes}


# Linear-RGB colours keyed by the stage path relative to the repository root.
# A value is either one (r, g, b) for every mesh or {"default": ..., "meshes":
# {name: colour}} resolved per mesh. Keep this map the single source of truth:
# fetch_open_assets.py consults it too. A Rocketbox avatar with no row of its
# own falls back to `ROCKETBOX_DISPLAY_COLOR` (see `color_for`).
DISPLAY_COLORS: dict[str, Any] = {
    "assets/khronos/Fox/Fox.walk.usdc": (0.701, 0.242, 0.022),
    "assets/khronos/CesiumMan/CesiumMan.usdc": (0.739, 0.805, 0.832),
    "assets/khronos/RiggedFigure/RiggedFigure.usdc": (0.500, 0.560, 0.640),
    "assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc": (0.580, 0.350, 0.250),
    "assets/quaternius/Superhero_Male/Superhero_Male.usdc": _mesh_map(
        (0.354, 0.158, 0.076),
        SuperHero_Male=(0.354, 0.158, 0.076),
        Eyebrows=(0.110, 0.065, 0.038),
        Hair_SimpleParted=(0.110, 0.065, 0.038),
        Eyes=(0.420, 0.320, 0.260),
    ),
    "assets/quaternius/Superhero_Female/Superhero_Female.usdc": _mesh_map(
        (0.369, 0.166, 0.080),
        Superhero_Female=(0.369, 0.166, 0.080),
        Eyebrows=(0.130, 0.075, 0.042),
        Hair_Long=(0.130, 0.075, 0.042),
        Eyes=(0.420, 0.320, 0.260),
    ),
    "assets/kaykit/Knight/Knight.usdc": _mesh_map(
        (0.234, 0.174, 0.182),
        Knight_Body=(0.234, 0.174, 0.182),
        Knight_Head=(0.650, 0.400, 0.233),
        Knight_ArmLeft=(0.203, 0.207, 0.214),
        Knight_ArmRight=(0.203, 0.207, 0.214),
        Knight_LegLeft=(0.178, 0.166, 0.166),
        Knight_LegRight=(0.178, 0.166, 0.166),
        Knight_Helmet=(0.198, 0.234, 0.253),
        Knight_Cape=(0.593, 0.042, 0.058),
    ),
    "assets/kaykit/Mage/Mage.usdc": _mesh_map(
        (0.165, 0.140, 0.169),
        Mage_Body=(0.165, 0.140, 0.169),
        Mage_Head=(0.142, 0.091, 0.074),
        Mage_ArmLeft=(0.212, 0.177, 0.229),
        Mage_ArmRight=(0.212, 0.177, 0.229),
        Mage_LegLeft=(0.217, 0.071, 0.051),
        Mage_LegRight=(0.217, 0.071, 0.051),
        Mage_Hat=(0.150, 0.110, 0.169),
        Mage_Cape=(0.385, 0.010, 0.104),
    ),
    "assets/kaykit/Rogue/Rogue.usdc": _mesh_map(
        (0.106, 0.164, 0.108),
        Rogue_Body=(0.106, 0.164, 0.108),
        Rogue_Head=(0.383, 0.179, 0.116),
        Rogue_ArmLeft=(0.125, 0.150, 0.079),
        Rogue_ArmRight=(0.125, 0.150, 0.079),
        Rogue_LegLeft=(0.420, 0.151, 0.081),
        Rogue_LegRight=(0.420, 0.151, 0.081),
        Rogue_Cape=(0.000, 0.236, 0.088),
    ),
    "assets/kaykit/Barbarian/Barbarian.usdc": _mesh_map(
        (0.263, 0.206, 0.195),
        Barbarian_Body=(0.263, 0.206, 0.195),
        Barbarian_Head=(0.444, 0.294, 0.213),
        Barbarian_ArmLeft=(0.261, 0.183, 0.168),
        Barbarian_ArmRight=(0.243, 0.205, 0.204),
        Barbarian_LegLeft=(0.253, 0.222, 0.201),
        Barbarian_LegRight=(0.263, 0.193, 0.165),
        Barbarian_Hat=(0.151, 0.143, 0.135),
        Barbarian_Cape=(0.153, 0.113, 0.090),
    ),
    "assets/vrm/Seed-san/Seed-san.usdc": _mesh_map(
        (0.430, 0.270, 0.190),
        head=(0.430, 0.270, 0.190),
        hair=(0.030, 0.030, 0.040),
        hair_tail=(0.030, 0.030, 0.040),
        robo_arm=(0.140, 0.155, 0.180),
        wear=(0.170, 0.270, 0.390),
    ),
}


def _relative_key(path: Path) -> str:
    resolved = path.resolve()
    try:
        return resolved.relative_to(ROOT.resolve()).as_posix()
    except ValueError:
        return resolved.as_posix()


# Every Microsoft Rocketbox avatar has the same fallback: its body/head colour
# is the PNG pair under its `textures/`, and a mesh whose map cannot be read
# shows this warm skin tone (the same value as Female_Adult_13's row above).
ROCKETBOX_DISPLAY_COLOR = (0.580, 0.350, 0.250)


def color_for(path: Path) -> Any:
    key = _relative_key(path)
    if key in DISPLAY_COLORS:
        return DISPLAY_COLORS[key]
    if key.startswith("assets/rocketbox/") and key.endswith(".usdc"):
        return ROCKETBOX_DISPLAY_COLOR
    raise SystemExit(
        f"no display colour is configured for {key}; "
        "add it to DISPLAY_COLORS in scripts/set_asset_display_color.py"
    )


def _color_for_mesh(prim, spec: Any) -> tuple[float, float, float]:
    if isinstance(spec, dict):
        meshes = spec.get("meshes", {})
        candidates = [prim.GetName()]
        parent = prim.GetParent()
        while parent and parent.GetPath() != Sdf.Path.absoluteRootPath:
            candidates.append(parent.GetName())
            parent = parent.GetParent()
        for name in candidates:
            if name in meshes:
                return tuple(meshes[name])  # type: ignore[arg-type]
        if "default" in spec:
            return tuple(spec["default"])  # type: ignore[arg-type]
        raise SystemExit(f"no default colour for mesh {prim.GetPath()}")
    return tuple(spec)  # type: ignore[arg-type]


def set_display_color(path: Path, spec: Any) -> int:
    """Write `primvars:displayColor` on every Mesh of `path`; returns the count."""
    stage = Usd.Stage.Open(str(path))
    if stage is None:
        raise SystemExit(f"could not open {path}")
    meshes = [prim for prim in stage.Traverse() if prim.GetTypeName() == "Mesh"]
    if not meshes:
        raise SystemExit(f"{path} has no Mesh prim to colour")
    used: dict[tuple[float, float, float], int] = {}
    for prim in meshes:
        color = _color_for_mesh(prim, spec)
        used[color] = used.get(color, 0) + 1
        value = Vt.Vec3fArray([Gf.Vec3f(float(color[0]), float(color[1]), float(color[2]))])
        attribute = prim.GetAttribute("primvars:displayColor")
        if not attribute:
            primvar = UsdGeom.PrimvarsAPI(prim).CreatePrimvar(
                "displayColor", Sdf.ValueTypeNames.Color3fArray, UsdGeom.Tokens.constant
            )
            attribute = primvar.GetAttr()
        else:
            UsdGeom.PrimvarsAPI(prim).GetPrimvar("displayColor").SetInterpolation(
                UsdGeom.Tokens.constant
            )
        for time in attribute.GetTimeSamples():
            attribute.ClearAtTime(time)
        attribute.Set(value)
    temporary = Path(str(path) + ".tmp.usdc")
    stage.GetRootLayer().Export(str(temporary))
    os.replace(temporary, path)
    return len(meshes)


def apply_display_color(path: Path) -> Any:
    """Colour `path` with its configured entry and return the colour spec used."""
    path = Path(path)
    spec = color_for(path)
    count = set_display_color(path, spec)
    if isinstance(spec, dict):
        summary = f"default {spec['default']} + {len(spec.get('meshes', {}))} mesh colour(s)"
    else:
        summary = str(spec)
    print(f"displayColor {path}: {summary} on {count} mesh(es)")
    return spec


def main() -> None:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "paths",
        nargs="*",
        help="stage paths to colour (default: every configured stage that exists)",
    )
    parser.add_argument(
        "--only",
        action="append",
        metavar="NAME",
        help="restrict the default set to these asset families (fox, cesiumman, riggedfigure, "
             "rocketbox, quaternius, kaykit, seed)",
    )
    args = parser.parse_args()

    names = {
        "fox": "assets/khronos/Fox/",
        "cesiumman": "assets/khronos/CesiumMan/",
        "riggedfigure": "assets/khronos/RiggedFigure/",
        "rocketbox": "assets/rocketbox/",
        "quaternius": "assets/quaternius/",
        "kaykit": "assets/kaykit/",
        "seed": "assets/vrm/Seed-san/",
    }
    unknown = [name for name in (args.only or []) if name not in names]
    if unknown:
        parser.error(f"unknown asset name(s): {', '.join(unknown)}")

    if args.paths:
        targets = [Path(path) for path in args.paths]
    else:
        targets = [ROOT / relative for relative in DISPLAY_COLORS]
        if args.only:
            prefixes = [names[name] for name in args.only]
            targets = [path for path in targets if any(
                path.relative_to(ROOT).as_posix().startswith(prefix) for prefix in prefixes
            )]
    missing = [str(path) for path in targets if not path.exists()]
    if missing:
        raise SystemExit("missing stage(s): " + ", ".join(missing))
    for path in targets:
        apply_display_color(path)


if __name__ == "__main__":
    main()
