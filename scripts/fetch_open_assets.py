"""Download and convert the open-licence character assets in `assets/`.

Each asset is fetched from a pinned upstream commit (checked by sha256), converted
to USD with Blender's exporter (armature, animation, shape keys, materials, UVs
and base-colour textures), and written next to its licence and provenance. Name
and channel vocabulary are left as the source has them: no renaming and no alias
table is made. Blender writes `UsdPreviewSurface` materials and copies their
image maps into a `textures/` folder beside each stage; non-PNG/JPEG source maps
(the Rocketbox FBX's TGA textures) are converted to PNG. The Rocketbox avatar's
blend shape targets are then sparsified (Blender writes a displacement for every
mesh point). Each stage keeps a per-mesh linear `primvars:displayColor` fallback
from `scripts/set_asset_display_color.py` for a mesh whose texture cannot be read.

Needs Blender 5.x on PATH (or `--blender` / `$BLENDER`) and the USD Python API:

    uv run --with usd-core python scripts/fetch_open_assets.py
    uv run --with usd-core python scripts/fetch_open_assets.py --only rocketbox
    uv run --with usd-core python scripts/fetch_open_assets.py --only quaternius_male

Sources are cached under `.dev/open-asset-cache/`; `--force` re-downloads them.
Quaternius' free pack is distributed through itch.io's free-download flow (the
page's "No thanks, just take me to the downloads" path); the downloaded zip is
pinned by sha256 there too. See `assets/README.md` for what each file is and
`docs/character-assets.md` for where open character assets come from and how a
face is made keyable.
"""

import argparse
import hashlib
import http.cookiejar
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BLENDER_SCRIPT = ROOT / "scripts" / "blender_export_usd.py"

KHRONOS = "KhronosGroup/glTF-Sample-Assets"
KHRONOS_COMMIT = "6927e3f720516e33929f0361d564a2c075f4b3d2"
ROCKETBOX = "microsoft/Microsoft-Rocketbox"
ROCKETBOX_COMMIT = "0943055db6ec570bcef9f2c8b41c9e5467c808f9"
KAYKIT = "KayKit-Game-Assets/KayKit-Character-Pack-Adventures-1.0"
KAYKIT_COMMIT = "672074b73ba276876a19e8816ecdc5241817ab47"
VRM_SPEC = "vrm-c/vrm-specification"
VRM_SPEC_COMMIT = "94e82dd346fa6cf0337c4421728640e5252dd38e"
QUATERNIUS_PACK_SHA256 = (
    "fdbf1804c90dfc1ea03e992bff7da2dfd1a79318e13270a660180f9308455f40"
)

from rocketbox_assets import ROCKETBOX_ASSETS


def github_raw(repo, commit, path):
    return f"https://raw.githubusercontent.com/{repo}/{commit}/{path}"


def jsdelivr(repo, commit, path):
    return f"https://cdn.jsdelivr.net/gh/{repo}@{commit}/{path}"


def urls_for(repo, commit, path):
    """The CDN mirror first, GitHub raw as the fallback (raw is often slow)."""
    return [jsdelivr(repo, commit, path), github_raw(repo, commit, path)]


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
        "textures": [
            {
                "path": "Assets/Avatars/Adults/Female_Adult_13/Textures/f019_body_color.tga",
                "sha256": "15ec15cfa5abcafec97012d2db2d7edcb2b5a627ae04618999d412dad72cad75",
                "urls": urls_for(ROCKETBOX, ROCKETBOX_COMMIT,
                                 "Assets/Avatars/Adults/Female_Adult_13/Textures/f019_body_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_13/Textures/f019_head_color.tga",
                "sha256": "b2443eb8a3c247021dec33c12ff87960904c35196c31e0dfd94adab1caacc8c4",
                "urls": urls_for(ROCKETBOX, ROCKETBOX_COMMIT,
                                 "Assets/Avatars/Adults/Female_Adult_13/Textures/f019_head_color.tga"),
            },
            {
                "path": "Assets/Avatars/Adults/Female_Adult_13/Textures/f019_opacity_color.tga",
                "sha256": "c01fb95dab617aed3b8ff67b9ecf4b16bc5fe6bb6518245b0a5aacffec39087a",
                "urls": urls_for(ROCKETBOX, ROCKETBOX_COMMIT,
                                 "Assets/Avatars/Adults/Female_Adult_13/Textures/f019_opacity_color.tga"),
            },
        ],
        "units": "CENTIMETERS",
        "clips": [(None, "assets/rocketbox/Female_Adult_13/Female_Adult_13.usdc")],
        "sparsify": True,
    },
    {
        "name": "quaternius_male",
        "source": {
            "kind": "zip",
            "path": "UniversalBaseCharacters_Standard.zip",
            "sha256": QUATERNIUS_PACK_SHA256,
            "urls": ["itch://quaternius/universal-base-characters"],
            "extract_to": "quaternius_standard",
            "member": "Universal Base Characters[Standard]/Base Characters/Godot - UE/Superhero_Male_FullBody.gltf",
        },
        "append": [
            "Universal Base Characters[Standard]/Hairstyles/Rigged to Head Bone/glTF (Godot -Unreal)/Hair_SimpleParted.gltf",
        ],
        "license": {
            "from_member": "Universal Base Characters[Standard]/License_Standard.txt",
            "to": "assets/quaternius/Superhero_Male/LICENSE.md",
        },
        "units": "METERS",
        "rotate_z": 90.0,
        "clips": [(None, "assets/quaternius/Superhero_Male/Superhero_Male.usdc")],
    },
    {
        "name": "quaternius_female",
        "source": {
            "kind": "zip",
            "path": "UniversalBaseCharacters_Standard.zip",
            "sha256": QUATERNIUS_PACK_SHA256,
            "urls": ["itch://quaternius/universal-base-characters"],
            "extract_to": "quaternius_standard",
            "member": "Universal Base Characters[Standard]/Base Characters/Godot - UE/Superhero_Female_FullBody.gltf",
        },
        "append": [
            "Universal Base Characters[Standard]/Hairstyles/Rigged to Head Bone/glTF (Godot -Unreal)/Hair_Long.gltf",
        ],
        "license": {
            "from_member": "Universal Base Characters[Standard]/License_Standard.txt",
            "to": "assets/quaternius/Superhero_Female/LICENSE.md",
        },
        "units": "METERS",
        "rotate_z": 90.0,
        "clips": [(None, "assets/quaternius/Superhero_Female/Superhero_Female.usdc")],
    },
    {
        "name": "kaykit_knight",
        "source": {
            "path": "addons/kaykit_character_pack_adventures/Characters/gltf/Knight.glb",
            "sha256": "60428e3abc09ba83e595d256e3af8c5c976b46cdae599f0802fc82b4a3445168",
            "urls": urls_for(
                KAYKIT, KAYKIT_COMMIT,
                "addons/kaykit_character_pack_adventures/Characters/gltf/Knight.glb",
            ),
        },
        "license": {
            "urls": urls_for(KAYKIT, KAYKIT_COMMIT, "LICENSE.txt"),
            "to": "assets/kaykit/Knight/LICENSE.md",
        },
        "units": "METERS",
        "rotate_z": 90.0,
        "keep_prefix": ["Knight_"],
        "clips": [("none", "assets/kaykit/Knight/Knight.usdc")],
    },
    {
        "name": "kaykit_mage",
        "source": {
            "path": "addons/kaykit_character_pack_adventures/Characters/gltf/Mage.glb",
            "sha256": "cf898585da33fab50c724d31605fb931eb2912e6d2280092141e98ca81ad507d",
            "urls": urls_for(
                KAYKIT, KAYKIT_COMMIT,
                "addons/kaykit_character_pack_adventures/Characters/gltf/Mage.glb",
            ),
        },
        "license": {
            "urls": urls_for(KAYKIT, KAYKIT_COMMIT, "LICENSE.txt"),
            "to": "assets/kaykit/Mage/LICENSE.md",
        },
        "units": "METERS",
        "rotate_z": 90.0,
        "keep_prefix": ["Mage_"],
        "clips": [("none", "assets/kaykit/Mage/Mage.usdc")],
    },
    {
        "name": "kaykit_rogue",
        "source": {
            "path": "addons/kaykit_character_pack_adventures/Characters/gltf/Rogue.glb",
            "sha256": "e825437cd4d2ee9c1960b517a74a69101e33eb409ae7fa8cedc7134a998fbb7d",
            "urls": urls_for(
                KAYKIT, KAYKIT_COMMIT,
                "addons/kaykit_character_pack_adventures/Characters/gltf/Rogue.glb",
            ),
        },
        "license": {
            "urls": urls_for(KAYKIT, KAYKIT_COMMIT, "LICENSE.txt"),
            "to": "assets/kaykit/Rogue/LICENSE.md",
        },
        "units": "METERS",
        "rotate_z": 90.0,
        "keep_prefix": ["Rogue_"],
        "clips": [("none", "assets/kaykit/Rogue/Rogue.usdc")],
    },
    {
        "name": "kaykit_barbarian",
        "source": {
            "path": "addons/kaykit_character_pack_adventures/Characters/gltf/Barbarian.glb",
            "sha256": "cefc311a0e10c7858b6141f5ada7e33268727564fb8ac1347aab97d000669cc6",
            "urls": urls_for(
                KAYKIT, KAYKIT_COMMIT,
                "addons/kaykit_character_pack_adventures/Characters/gltf/Barbarian.glb",
            ),
        },
        "license": {
            "urls": urls_for(KAYKIT, KAYKIT_COMMIT, "LICENSE.txt"),
            "to": "assets/kaykit/Barbarian/LICENSE.md",
        },
        "units": "METERS",
        "rotate_z": 90.0,
        "keep_prefix": ["Barbarian_"],
        "drop_prefix": ["Barbarian_Round_Shield"],
        "clips": [("none", "assets/kaykit/Barbarian/Barbarian.usdc")],
    },
    {
        "name": "seed_san",
        "source": {
            "path": "samples/Seed-san/vrm/Seed-san.vrm",
            "sha256": "624d0d554bc205bbdc33e22a68a2c3c20edebb3e573011ead8878a65e5329b23",
            "urls": urls_for(VRM_SPEC, VRM_SPEC_COMMIT, "samples/Seed-san/vrm/Seed-san.vrm"),
        },
        "units": "METERS",
        "rotate_z": 90.0,
        "sparsify": True,
        "clips": [(None, "assets/vrm/Seed-san/Seed-san.usdc")],
    },
] + ROCKETBOX_ASSETS


def sha256_of(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def itch_download(user, slug, temporary):
    """Fetch a free itch.io pack via its free-download flow into `temporary`.

    This is the request sequence a browser makes when the user clicks "No
    thanks, just take me to the downloads": the purchase page's csrf token, a
    POST to `/download_url`, the free upload id on the resulting page, then its
    signed file URL. Only the free (Standard) upload is listed without payment.
    """
    base = f"https://{user}.itch.io/{slug}"
    jar = http.cookiejar.CookieJar()
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
    opener.addheaders = [("User-Agent", "Mozilla/5.0 (agent-animation-open-assets)")]

    def text(url, data=None, referer=None):
        headers = {"X-Requested-With": "XMLHttpRequest"}
        if referer:
            headers["Referer"] = referer
        request = urllib.request.Request(url, data=data, headers=headers)
        return opener.open(request, timeout=120).read().decode("utf-8", "replace")

    purchase = text(base + "/purchase")
    csrf = re.search(r'name="csrf_token" value="([^"]+)"', purchase).group(1)
    payload = json.loads(text(
        base + "/download_url",
        data=urllib.parse.urlencode({"csrf_token": csrf}).encode(),
        referer=base + "/purchase",
    ))
    download_page = opener.open(payload["url"], timeout=120).read().decode("utf-8", "replace")
    csrf2 = re.search(r'name="csrf_token" value="([^"]+)"', download_page).group(1)
    uploads = sorted(set(re.findall(r'data-upload_id="([0-9]+)"', download_page)))
    if not uploads:
        raise SystemExit(f"no free upload found on {base}")
    upload_id = uploads[0]
    file_url = json.loads(text(
        f"{base}/file/{upload_id}?source=game_download",
        data=urllib.parse.urlencode({"csrf_token": csrf2}).encode(),
        referer=payload["url"],
    ))["url"]
    print(f"downloading itch.io {user}/{slug} upload {upload_id}")
    with opener.open(file_url, timeout=300) as response, open(temporary, "wb") as handle:
        shutil.copyfileobj(response, handle, 1 << 20)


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
            temporary = destination.with_suffix(destination.suffix + ".part")
            try:
                if url.startswith("itch://"):
                    user, slug = url[len("itch://"):].split("/", 1)
                    itch_download(user, slug, temporary)
                else:
                    print(f"downloading {url}")
                    request = urllib.request.Request(
                        url, headers={"User-Agent": "agent-animation-open-assets"}
                    )
                    with urllib.request.urlopen(request, timeout=120) as response, \
                            open(temporary, "wb") as handle:
                        shutil.copyfileobj(response, handle, 1 << 20)
                if expected_sha256 is not None and sha256_of(temporary) != expected_sha256:
                    temporary.unlink(missing_ok=True)
                    raise ValueError(f"sha256 mismatch for {url}")
                os.replace(temporary, destination)
                print(f"saved {destination} ({destination.stat().st_size} bytes)")
                return
            except Exception as error:  # try the next mirror after retries
                last_error = error
                temporary.unlink(missing_ok=True)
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


def blender_export(blender, source, destination, action, units, append=(), keep_prefix=(),
                   drop_prefix=(), rotate_z=0.0, texture_dir=None):
    command = [
        blender, "--background", "--factory-startup",
        "--python", str(BLENDER_SCRIPT), "--",
        str(source), str(destination),
        "--units", units,
    ]
    if action is not None:
        command += ["--action", action]
    for path in append:
        command += ["--append", str(path)]
    for prefix in keep_prefix:
        command += ["--keep-prefix", prefix]
    for prefix in drop_prefix:
        command += ["--drop-prefix", prefix]
    if abs(rotate_z) > 1e-9:
        command += ["--rotate-z", f"{rotate_z:g}"]
    if texture_dir is not None:
        command += ["--texture-dir", str(texture_dir)]
    print(" ".join(command))
    result = subprocess.run(command, capture_output=True, text=True)
    if result.returncode != 0:
        sys.stderr.write(result.stdout[-4000:])
        sys.stderr.write(result.stderr[-4000:])
        raise SystemExit(f"Blender export failed for {destination}")
    for line in result.stdout.splitlines():
        if line.startswith(("armature ", "mesh ", "action ", "append", "drop",
                            "skinned ", "rotated ", "exported ", "remapped ",
                            "converted ", "normalized ", "bound ")):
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


def prepare_source(asset, cache, force):
    """Download (if needed) and return (source_path, extracted_root_or_None)."""
    source = asset["source"]
    if source.get("kind") == "zip":
        archive = cache / source["path"]
        download(source["urls"], archive, source["sha256"], force)
        extracted = cache / source["extract_to"]
        if force or not extracted.exists():
            if extracted.exists():
                shutil.rmtree(extracted)
            with zipfile.ZipFile(archive) as bundle:
                bundle.extractall(extracted)
            print(f"extracted {archive.name} -> {extracted}")
        else:
            print(f"cached {extracted}")
        return extracted / source["member"], extracted
    path = cache / Path(source["path"]).name
    download(source["urls"], path, source.get("sha256"), force)
    return path, None


def prepare_license(asset, extracted_root, force):
    licence = asset.get("license")
    if not licence:
        return
    destination = ROOT / licence["to"]
    if destination.exists() and not force:
        return
    if "from_member" in licence:
        if extracted_root is None:
            raise SystemExit(f"{asset['name']}: from_member licence needs a zip source")
        source = extracted_root / licence["from_member"]
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, destination)
        print(f"wrote licence {destination}")
    else:
        download(licence["urls"], destination, licence.get("sha256"), force)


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
    from set_asset_display_color import apply_display_color
    from strip_asset_animation import strip_animation

    blender = find_blender(args.blender)
    cache = Path(args.cache)
    selected = [asset for asset in ASSETS if not args.only or asset["name"] in args.only]
    for asset in selected:
        print(f"== {asset['name']}")
        source, extracted = prepare_source(asset, cache, args.force)
        prepare_license(asset, extracted, args.force)
        texture_dir = None
        if asset.get("textures"):
            texture_dir = cache / f"{asset['name']}_textures"
            texture_dir.mkdir(parents=True, exist_ok=True)
            for texture in asset["textures"]:
                destination = texture_dir / Path(texture["path"]).name
                download(
                    texture["urls"],
                    destination,
                    texture.get("sha256"),
                    args.force,
                )

        append = [extracted / member for member in asset.get("append", [])] if extracted else asset.get("append", [])
        clips = asset["clips"]
        temporary = None
        for index, (action, relative) in enumerate(clips):
            destination = ROOT / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            if asset.get("sparsify"):
                temporary = destination.with_name(destination.stem + ".dense.usdc")
                blender_export(
                    blender, source, temporary, action, asset["units"],
                    append=append, keep_prefix=asset.get("keep_prefix", []),
                    drop_prefix=asset.get("drop_prefix", []),
                    rotate_z=asset.get("rotate_z", 0.0),
                    texture_dir=texture_dir,
                )
                sparsify_blend_shapes(temporary, destination)
                temporary.unlink()
            else:
                blender_export(
                    blender, source, destination, action, asset["units"],
                    append=append, keep_prefix=asset.get("keep_prefix", []),
                    drop_prefix=asset.get("drop_prefix", []),
                    rotate_z=asset.get("rotate_z", 0.0),
                    texture_dir=texture_dir,
                )
            # The benchmark wants characters, not ready-made motion: keep the
            # clip as a static rest pose so an author has to key every move.
            strip_animation(destination)
            print(f"  stripped built-in motion from {destination}")
            apply_display_color(destination)


if __name__ == "__main__":
    main()
