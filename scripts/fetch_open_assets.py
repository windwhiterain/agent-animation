"""Download and convert the open-licence character assets in `assets/`.

Each asset is fetched from a pinned upstream commit (checked by sha256), converted
to USD with Blender's exporter (armature, animation, shape keys), and written next
to its licence and provenance. Name and channel vocabulary are left as the source
has them: no renaming and no alias table is made. The Rocketbox avatar's blend
shape targets are then sparsified (Blender writes a displacement for every mesh
point).

Needs Blender 5.x on PATH (or `--blender` / `$BLENDER`) and the USD Python API:

    uv run --with usd-core python scripts/fetch_open_assets.py
    uv run --with usd-core python scripts/fetch_open_assets.py --only rocketbox

Sources are cached under `.dev/open-asset-cache/`; `--force` re-downloads them.
See `assets/README.md` for what each file is and `docs/character-assets.md` for
where open character assets come from and how a face is made keyable.
"""

import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BLENDER_SCRIPT = ROOT / "scripts" / "blender_export_usd.py"

KHRONOS = "KhronosGroup/glTF-Sample-Assets"
KHRONOS_COMMIT = "6927e3f720516e33929f0361d564a2c075f4b3d2"
ROCKETBOX = "microsoft/Microsoft-Rocketbox"
ROCKETBOX_COMMIT = "0943055db6ec570bcef9f2c8b41c9e5467c808f9"


def github_raw(repo, commit, path):
    return f"https://raw.githubusercontent.com/{repo}/{commit}/{path}"


def jsdelivr(repo, commit, path):
    return f"https://cdn.jsdelivr.net/gh/{repo}@{commit}/{path}"


def urls_for(repo, commit, path):
    """The canonical GitHub URL first, jsDelivr as a mirror (raw./jsDelivr may throttle)."""
    return [github_raw(repo, commit, path), jsdelivr(repo, commit, path)]


ASSETS = [
    {
        "name": "fox",
        "source": {
            "path": "Models/Fox/glTF-Binary/Fox.glb",
            "sha256": "d97044e701822bac5a62696459b27d7b375aada5de8574ed4362edbba94771f7",
            "urls": urls_for(KHRONOS, KHRONOS_COMMIT, "Models/Fox/glTF-Binary/Fox.glb"),
        },
        "license": {
            "urls": urls_for(KHRONOS, KHRONOS_COMMIT, "Models/Fox/LICENSE.md"),
            "to": "assets/khronos/Fox/LICENSE.md",
        },
        "units": "CENTIMETERS",
        "clips": [
            ("Walk", "assets/khronos/Fox/Fox.walk.usdc"),
            ("Run", "assets/khronos/Fox/Fox.run.usdc"),
            ("Survey", "assets/khronos/Fox/Fox.survey.usdc"),
        ],
    },
    {
        "name": "cesiumman",
        "source": {
            "path": "Models/CesiumMan/glTF-Binary/CesiumMan.glb",
            "sha256": "b7001eaeea8254bd44773bcd247e78696d94169388fbb2a1800fc69434e777d9",
            "urls": urls_for(KHRONOS, KHRONOS_COMMIT, "Models/CesiumMan/glTF-Binary/CesiumMan.glb"),
        },
        "license": {
            "urls": urls_for(KHRONOS, KHRONOS_COMMIT, "Models/CesiumMan/LICENSE.md"),
            "to": "assets/khronos/CesiumMan/LICENSE.md",
        },
        "units": "METERS",
        "clips": [(None, "assets/khronos/CesiumMan/CesiumMan.usdc")],
    },
    {
        "name": "riggedfigure",
        "source": {
            "path": "Models/RiggedFigure/glTF-Binary/RiggedFigure.glb",
            "sha256": "d6be85417d3e256861ee733eea6916093a7af7c79c16366181fd8abcaeb38cf5",
            "urls": urls_for(KHRONOS, KHRONOS_COMMIT, "Models/RiggedFigure/glTF-Binary/RiggedFigure.glb"),
        },
        "license": {
            "urls": urls_for(KHRONOS, KHRONOS_COMMIT, "Models/RiggedFigure/LICENSE.md"),
            "to": "assets/khronos/RiggedFigure/LICENSE.md",
        },
        "units": "METERS",
        "clips": [(None, "assets/khronos/RiggedFigure/RiggedFigure.usdc")],
    },
    {
        "name": "rocketbox",
        "source": {
            "path": "Assets/Avatars/Adults/Female_Adult_13/Export/Female_Adult_13_facial.fbx",
            "sha256": "fd3aabfd6e34ada38d3d7137075e4955701234cfc0f40613eae07f3750a36983",
            "urls": urls_for(
                ROCKETBOX,
                ROCKETBOX_COMMIT,
                "Assets/Avatars/Adults/Female_Adult_13/Export/Female_Adult_13_facial.fbx",
            ),
        },
        "license": {
            "urls": urls_for(ROCKETBOX, ROCKETBOX_COMMIT, "LICENSE.md"),
            "to": "assets/rocketbox/Female_Adult_13/LICENSE.md",
        },
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc")],
        "sparsify": True,
    },
]


def sha256_of(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def download(urls, destination, expected_sha256=None, force=False):
    destination = Path(destination)
    if destination.exists() and not force:
        if expected_sha256 is None or sha256_of(destination) == expected_sha256:
            print(f"cached {destination}")
            return
        print(f"cached {destination} has the wrong sha256; downloading again")

    destination.parent.mkdir(parents=True, exist_ok=True)
    last_error = None
    for url in urls:
        for attempt in range(4):
            try:
                print(f"downloading {url}")
                request = urllib.request.Request(url, headers={"User-Agent": "agent-animation-open-assets"})
                with urllib.request.urlopen(request, timeout=120) as response:
                    data = response.read()
                temporary = destination.with_suffix(destination.suffix + ".part")
                temporary.write_bytes(data)
                if expected_sha256 is not None and sha256_of(temporary) != expected_sha256:
                    temporary.unlink()
                    raise ValueError(f"sha256 mismatch for {url}")
                os.replace(temporary, destination)
                print(f"saved {destination} ({len(data)} bytes)")
                return
            except Exception as error:  # try the next mirror after retries
                last_error = error
                print(f"  attempt {attempt + 1} failed: {error}")
                time.sleep(1.5 * (attempt + 1))
    raise SystemExit(f"could not download {urls[0]}: {last_error}")


def find_blender(explicit):
    if explicit:
        return explicit
    environment = os.environ.get("BLENDER")
    if environment:
        return environment
    found = shutil.which("blender")
    if found:
        return found
    windows = Path(r"C:\SoftWare\Blender\blender.exe")
    if windows.exists():
        return str(windows)
    raise SystemExit("no Blender found; pass --blender or set BLENDER")


def blender_export(blender, source, destination, action, units):
    command = [
        blender, "--background", "--factory-startup",
        "--python", str(BLENDER_SCRIPT), "--",
        str(source), str(destination),
        "--units", units,
    ]
    if action is not None:
        command += ["--action", action]
    print(" ".join(command))
    result = subprocess.run(command, capture_output=True, text=True)
    if result.returncode != 0:
        sys.stderr.write(result.stdout[-4000:])
        sys.stderr.write(result.stderr[-4000:])
        raise SystemExit(f"Blender export failed for {destination}")
    for line in result.stdout.splitlines():
        if line.startswith(("armature ", "mesh ", "action ", "exported ")):
            print("  " + line)


def sparsify_blend_shapes(source, destination):
    """Keep only the points a target moves; Blender writes one offset per mesh point."""
    from pxr import Sdf, Usd, Vt

    stage = Usd.Stage.Open(str(source))
    kept = total = 0
    for prim in stage.Traverse():
        if prim.GetTypeName() != "BlendShape":
            continue
        offsets = prim.GetAttribute("offsets").Get()
        if offsets is None:
            continue
        indices = []
        values = []
        for index, value in enumerate(offsets):
            if abs(value[0]) > 1e-9 or abs(value[1]) > 1e-9 or abs(value[2]) > 1e-9:
                indices.append(index)
                values.append(tuple(value))
        total += len(offsets)
        kept += len(values)
        attribute = prim.GetAttribute("pointIndices")
        if not attribute:
            attribute = prim.CreateAttribute("pointIndices", Sdf.ValueTypeNames.IntArray)
        attribute.Set(Vt.IntArray(indices))
        prim.GetAttribute("offsets").Set(Vt.Vec3fArray(values))
    print(f"sparsified blend shapes: {total} -> {kept} offsets")
    stage.GetRootLayer().Export(str(destination))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--only", action="append", choices=[asset["name"] for asset in ASSETS],
                        help="fetch only this asset (repeatable)")
    parser.add_argument("--cache", default=str(ROOT / ".dev" / "open-asset-cache"))
    parser.add_argument("--blender", default=None)
    parser.add_argument("--force", action="store_true", help="download again even if cached")
    args = parser.parse_args()

    try:
        import pxr  # noqa: F401
    except ImportError:
        raise SystemExit(
            "this script needs the USD Python API; run it as:\n"
            "  uv run --with usd-core python scripts/fetch_open_assets.py")

    blender = find_blender(args.blender)
    cache = Path(args.cache)
    selected = [asset for asset in ASSETS if not args.only or asset["name"] in args.only]
    for asset in selected:
        print(f"== {asset['name']}")
        source = cache / Path(asset["source"]["path"]).name
        download(asset["source"]["urls"], source, asset["source"]["sha256"], args.force)
        if asset.get("license"):
            license_path = ROOT / asset["license"]["to"]
            if not license_path.exists() or args.force:
                download(asset["license"]["urls"], license_path, None, args.force)

        clips = asset["clips"]
        temporary = None
        for index, (action, relative) in enumerate(clips):
            destination = ROOT / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            if asset.get("sparsify"):
                temporary = destination.with_name(destination.stem + ".dense.usdc")
                blender_export(blender, source, temporary, action, asset["units"])
                sparsify_blend_shapes(temporary, destination)
                temporary.unlink()
            else:
                blender_export(blender, source, destination, action, asset["units"])


if __name__ == "__main__":
    main()
