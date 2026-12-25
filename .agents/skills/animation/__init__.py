"""Project Python API for agent-animation.

Everything an agent needs to survey the character assets, pick a cast, inspect
or author an animation graph, and render a frame or a clip is a function here.
The benchmark matrix is a separate skill (``animation-benchmark``).

The functions drive the project's own binaries (``agent-animation-tool`` and the
``clip_video`` example, built on demand) from Python; no command line is the
agent-facing API. Paths are resolved against the repository root unless they are
absolute.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import shutil
import subprocess
import sys
import uuid
from pathlib import Path
from typing import Any, Iterable, Sequence

_ROOT = Path(__file__).resolve().parents[3]
# The skill runner executes this package at a low integrity level on Windows,
# which cannot write under `.dev`; its own directory is writable.
_CACHE = _ROOT / ".agents" / "skills" / "animation" / ".cache" / "casting"

__all__ = [
    "catalog",
    "casting_sheet",
    "thumbnail",
    "describe",
    "measure",
    "jumps",
    "layers",
    "paths",
    "run_graph",
    "clip_video",
    "camera_add",
    "camera_info",
    "fetch_open_assets",
]

# The yaw/pitch and vertical field of view `clip_video` frames with by default;
# the sheet passes an explicit eye/target so a mesh taller than its top joint
# still fits.
_YAW = 0.65
_PITCH = 0.25
_FOV_Y = math.pi / 4


# --- paths and binaries ----------------------------------------------------


def _resolve(path: str | os.PathLike[str]) -> Path:
    candidate = Path(path)
    if candidate.is_absolute():
        return candidate
    return _ROOT / candidate


def _display(path: str | os.PathLike[str]) -> str:
    resolved = _resolve(path)
    try:
        return resolved.resolve().relative_to(_ROOT.resolve()).as_posix()
    except Exception:
        return str(resolved)


def _release_dirs() -> list[Path]:
    dirs: list[Path] = []
    environment = os.environ.get("CARGO_TARGET_DIR")
    if environment:
        dirs.append(Path(environment) / "release")
    dirs.append(_ROOT / "target" / "release")
    dirs.append(_ROOT / ".dev" / "target" / "release")
    seen: set[str] = set()
    unique: list[Path] = []
    for directory in dirs:
        key = str(directory)
        if key not in seen:
            seen.add(key)
            unique.append(directory)
    return unique


def _build_env() -> dict[str, str]:
    environment = os.environ.copy()
    if "CARGO_TARGET_DIR" not in environment and (_ROOT / ".dev" / "target").is_dir():
        environment["CARGO_TARGET_DIR"] = str(_ROOT / ".dev" / "target")
    return environment


def _find_binary(name: str, example: bool = False) -> str:
    override = os.environ.get(
        "AGENT_ANIMATION_CLIP_VIDEO" if example else "AGENT_ANIMATION_TOOL"
    )
    if override:
        return override
    suffix = ".exe" if os.name == "nt" else ""
    for directory in _release_dirs():
        candidate = (directory / "examples" if example else directory) / (name + suffix)
        if candidate.is_file():
            return str(candidate)

    command = ["cargo", "build", "--release"]
    if example:
        command += ["-p", "agent-animation-host", "--example", name]
    else:
        command += ["-p", "agent-animation-tool"]
    completed = subprocess.run(
        command,
        cwd=_ROOT,
        env=_build_env(),
        capture_output=True,
        text=True,
    )
    if completed.returncode:
        raise RuntimeError(
            "cargo build failed: " + (completed.stdout + completed.stderr)[-4000:]
        )
    for directory in _release_dirs():
        candidate = (directory / "examples" if example else directory) / (name + suffix)
        if candidate.is_file():
            return str(candidate)
    raise RuntimeError(f"built {name} but could not find the binary")


def _run(
    command: Sequence[str],
    input_text: str | None = None,
    cwd: Path | None = None,
) -> str:
    completed = subprocess.run(
        [str(part) for part in command],
        cwd=cwd or _ROOT,
        input=input_text,
        capture_output=True,
        text=True,
    )
    if completed.returncode:
        raise RuntimeError(
            f"{Path(str(command[0])).name} exited {completed.returncode}: "
            + (completed.stdout + completed.stderr)[-4000:]
        )
    return completed.stdout


def _tool(*arguments: Any, input_text: str | None = None, json_output: bool = True) -> Any:
    output = _run(
        [_find_binary("agent-animation-tool"), *arguments],
        input_text=input_text,
    )
    return json.loads(output) if json_output else output


def _window_args(
    from_time: float | None = None,
    to_time: float | None = None,
    step: float | None = None,
    at_time: float | None = None,
) -> list[str]:
    arguments: list[str] = []
    if at_time is not None:
        arguments += ["--at", str(at_time)]
    if from_time is not None:
        arguments += ["--from", str(from_time)]
    if to_time is not None:
        arguments += ["--to", str(to_time)]
    if step is not None:
        arguments += ["--step", str(step)]
    return arguments


def _list(value: Any) -> list[Any]:
    if value is None:
        return []
    if isinstance(value, (str, bytes)):
        return [value]
    return list(value)


def _point(value: Any) -> str:
    if isinstance(value, str):
        return value
    parts = [float(part) for part in value]
    if len(parts) != 3:
        raise ValueError(f"a point needs three numbers, got {value!r}")
    return ",".join(f"{part:.6g}" for part in parts)


def _graph_arg(graph: Any) -> tuple[str, str | None]:
    """A `--graph` value and what to write to its stdin, if anything."""
    if isinstance(graph, (dict, list)):
        return "-", json.dumps(graph)
    text = str(graph)
    candidate = Path(text)
    if candidate.is_file():
        return str(candidate), None
    root_candidate = _ROOT / text
    if root_candidate.is_file():
        return str(root_candidate), None
    if text.lstrip().startswith(("{", "[")):
        return "-", text
    return text, None


# --- character catalog ------------------------------------------------------


def _usd_files(root: Path) -> list[Path]:
    if root.is_file():
        return [root] if root.suffix.lower() in {".usd", ".usda", ".usdc", ".usdz"} else []
    found: list[Path] = []
    for directory, names, files in os.walk(root):
        names[:] = [name for name in names if not name.startswith(".") and name != "target"]
        for name in files:
            path = Path(directory) / name
            if path.suffix.lower() in {".usd", ".usda", ".usdc", ".usdz"}:
                found.append(path)
    return found


def _license_of(asset: Path) -> str | None:
    directory = asset.parent
    if not directory.is_dir():
        return None
    stem = asset.stem.lower()
    base = stem.split(".")[0]
    candidates = sorted(
        path
        for path in directory.iterdir()
        if path.is_file()
        and ("license" in path.name.lower() or "licence" in path.name.lower())
    )
    named = next((p for p in candidates if base and base in p.name.lower()), None)
    generic = next(
        (
            p
            for p in candidates
            if p.name.lower().startswith(("license", "licence"))
        ),
        None,
    )
    chosen = named or generic
    return _display(chosen) if chosen else None


def _points_of(path: Path) -> int | None:
    try:
        from pxr import Usd, UsdGeom
    except Exception:
        return None
    stage = Usd.Stage.Open(str(path))
    if stage is None:
        return None
    total = 0
    for prim in stage.Traverse():
        if not prim.IsA(UsdGeom.Mesh):
            continue
        attribute = prim.GetAttribute("primvars:skel:jointIndices")
        if attribute is None or attribute.Get() is None:
            continue
        points = UsdGeom.Mesh(prim).GetPointsAttr().Get()
        total += len(points or [])
    return total


def _summarize(asset: str, path: Path, description: dict[str, Any]) -> dict[str, Any]:
    skeletons = description.get("skeletons") or []
    skeleton = skeletons[0] if skeletons else None
    joints = skeleton.get("joints", []) if skeleton else []
    rest_bounds = None
    if joints:
        points = [joint["rest_world"] for joint in joints]
        low = [min(point[axis] for point in points) for axis in range(3)]
        high = [max(point[axis] for point in points) for axis in range(3)]
        rest_bounds = [low, high]
    clips = []
    for clip in description.get("clips", []):
        channels = clip.get("channels", [])
        clips.append(
            {
                "path": clip["path"],
                "joints": clip["joints"],
                "key_times": len(clip.get("key_times", [])),
                "playback_range": clip.get("playback_range"),
                "channels": len(channels),
                "resting_channels": sum(
                    1 for channel in channels if channel.get("rest", 0.0) != 0.0
                ),
            }
        )
    return {
        "asset": asset,
        "skeleton": skeleton.get("path") if skeleton else None,
        "joints": len(joints),
        "meshes": description.get("meshes", 0),
        "points": _points_of(path),
        "clips": clips,
        "blend_shape_channels": sum(clip["channels"] for clip in clips),
        "blend_shape_targets": description.get("blend_shape_targets", 0),
        "face_aliases": len(description.get("face_aliases", [])),
        "time_codes_per_second": description.get("time_codes_per_second", 0.0),
        "time_range": description.get("time_range"),
        "rest_bounds": rest_bounds,
        "license": _license_of(path),
        "diagnostics": description.get("diagnostics", []),
    }


def catalog(paths: Sequence[str] | str | None = None) -> list[dict[str, Any]]:
    """List every character asset under `paths` (default: ``assets``) with its facts.

    Each entry is what `describe` reports, condensed: joints, meshes, points,
    clips (range and key count), blend shape channels / targets / sidecar
    aliases, time range and rate, rest bounds, the adjacent licence file and
    diagnostics. An asset that cannot be opened carries an ``error`` entry.
    """
    if paths is None:
        roots: list[str] = ["assets"]
    elif isinstance(paths, str):
        roots = [paths]
    else:
        roots = list(paths)
    files: list[Path] = []
    for root in roots:
        base = _resolve(root)
        if not base.exists():
            raise FileNotFoundError(str(base))
        files.extend(_usd_files(base))
    entries: list[dict[str, Any]] = []
    for path in sorted(set(files)):
        asset = _display(path)
        license_path = _license_of(path)
        try:
            description = describe(asset)
        except Exception as error:
            entries.append({"asset": asset, "error": str(error), "license": license_path})
            continue
        entries.append(_summarize(asset, path, description))
    return entries


# --- casting sheet ----------------------------------------------------------


def _preview_time(entry: dict[str, Any]) -> float:
    for clip in entry.get("clips", []):
        span = clip.get("playback_range")
        if span:
            return (float(span[0]) + float(span[1])) / 2.0
    time_range = entry.get("time_range") or [0.0, 0.0]
    return (float(time_range[0]) + float(time_range[1])) / 2.0


def _framing(entry: dict[str, Any]) -> tuple[list[float], list[float]] | None:
    bounds = entry.get("rest_bounds")
    if not bounds:
        return None
    low, high = bounds
    center = [(a + b) / 2.0 for a, b in zip(low, high)]
    radius = 0.5 * math.dist(low, high)
    if not math.isfinite(radius) or radius <= 0.0:
        return None
    distance = max(radius / math.tan(_FOV_Y / 2.0) * 1.4, 2.0)
    direction = [
        math.sin(_YAW) * math.cos(_PITCH),
        math.cos(_YAW) * math.cos(_PITCH),
        math.sin(_PITCH),
    ]
    eye = [c + d * distance for c, d in zip(center, direction)]
    return eye, center


def _thumbnail_key(asset: Path, size: int) -> str:
    stat = asset.stat()
    raw = f"framed-v2|{asset.resolve()}|{stat.st_size}|{stat.st_mtime_ns}|{size}"
    return hashlib.sha1(raw.encode()).hexdigest()[:16]


def _render_thumbnail(
    asset: Path,
    entry: dict[str, Any],
    size: int,
    cache_dir: Path,
    force: bool,
) -> Path:
    key = _thumbnail_key(asset, size)
    png = cache_dir / f"{key}.png"
    if png.exists() and not force:
        return png
    cache_dir.mkdir(parents=True, exist_ok=True)
    mp4 = cache_dir / f"{key}.mp4"
    time = _preview_time(entry)
    camera = _framing(entry)
    options: dict[str, Any] = {
        "asset": str(asset),
        "out": str(mp4),
        "start": time,
        "end": time,
        "fps": 1,
        "step": 1,
        "width": size,
        "height": size,
    }
    if camera:
        options["eye"] = camera[0]
        options["target"] = camera[1]
    clip_video(**options)
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        raise RuntimeError("ffmpeg is not on PATH")
    subprocess.run(
        [ffmpeg, "-y", "-loglevel", "error", "-i", str(mp4), "-frames:v", "1", str(png)],
        check=True,
    )
    return png


def _clips_text(entry: dict[str, Any]) -> str:
    if not entry.get("clips"):
        return "-"
    parts = []
    for clip in entry["clips"]:
        name = str(clip["path"]).rsplit("/", 1)[-1]
        span = clip.get("playback_range")
        if span:
            parts.append(f"{name} {span[0]:g}..{span[1]:g} [{clip['key_times']} keys]")
        else:
            parts.append(f"{name} [{clip['key_times']} keys]")
    return "; ".join(parts)


def _face_text(entry: dict[str, Any]) -> str:
    if not entry.get("blend_shape_channels") and not entry.get("blend_shape_targets"):
        return "-"
    return (
        f"{entry['blend_shape_channels']} / {entry['blend_shape_targets']} / "
        f"{entry.get('face_aliases', 0)}"
    )


def _load_font(size: int):
    from PIL import ImageFont

    for path in (
        "C:/Windows/Fonts/arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
    ):
        if os.path.exists(path):
            return ImageFont.truetype(path, size)
    return ImageFont.load_default()


def _compose_sheet(rows: list[tuple[dict[str, Any], Path]], size: int, out_png: Path) -> None:
    from PIL import Image, ImageDraw

    label_height = 62
    columns = 3
    rows_count = math.ceil(len(rows) / columns) or 1
    cell_w, cell_h, gap = size, size + label_height, 8
    sheet = Image.new(
        "RGB",
        (
            columns * cell_w + (columns + 1) * gap,
            rows_count * cell_h + (rows_count + 1) * gap,
        ),
        (34, 36, 42),
    )
    draw = ImageDraw.Draw(sheet)
    title_font = _load_font(14)
    body_font = _load_font(11)
    small_font = _load_font(10)
    for index, (entry, png) in enumerate(rows):
        column, row = index % columns, index // columns
        x = gap + column * (cell_w + gap)
        y = gap + row * (cell_h + gap)
        image = Image.open(png).convert("RGB").resize((size, size))
        sheet.paste(image, (x, y))
        draw.text(
            (x + 4, y + size + 3),
            Path(entry["asset"]).name,
            fill=(235, 235, 235),
            font=title_font,
        )
        body = (
            f"{entry['joints']}j  {entry['meshes']}m  {entry['points']}p  "
            f"face {_face_text(entry)}"
        )
        draw.text((x + 4, y + size + 23), body, fill=(190, 196, 206), font=body_font)
        clip = _clips_text(entry)
        if len(clip) > 54:
            clip = clip[:51] + "..."
        draw.text((x + 4, y + size + 41), clip, fill=(150, 156, 166), font=small_font)
    out_png.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(out_png)


def casting_sheet(
    paths: Sequence[str] | str | None = None,
    out: str = "assets",
    size: int = 360,
    force: bool = False,
) -> dict[str, Any]:
    """Write a labelled contact sheet and its markdown table for the assets.

    Runs `catalog(paths)`, renders one thumbnail per asset with `clip_video`
    (the middle of its first clip, framed on the skeleton's rest bounds), and
    writes ``casting-sheet.png`` and ``CASTING.md`` under `out`. Thumbnails are
    cached in ``.dev/casting-cache/`` keyed by size and mtime; `force` renders
    again. Returns the two paths and the entries that were drawn.
    """
    entries = catalog(paths)
    out_dir = _resolve(out)
    out_dir.mkdir(parents=True, exist_ok=True)
    rows: list[tuple[dict[str, Any], Path]] = []
    for entry in entries:
        if entry.get("error"):
            continue
        asset = _resolve(entry["asset"])
        rows.append((entry, _render_thumbnail(asset, entry, size, _CACHE, force)))

    sheet_png = out_dir / "casting-sheet.png"
    _compose_sheet(rows, size, sheet_png)
    markdown = out_dir / "CASTING.md"
    drawn = {entry["asset"] for entry, _ in rows}
    lines = [
        "# Casting sheet",
        "",
        f"![casting sheet]({sheet_png.name})",
        "",
        "Generated by the project skill `animation.casting_sheet()` from `animation.catalog()`.",
        "",
        "Facts are what `describe` reports. `face` is blend shape channels / targets / "
        "sidecar aliases; a dash means the asset carries no blend shape channels.",
        "",
        "| Asset | Joints | Meshes | Points | Clip | Face (ch / tgt / aliases) | Licence |",
        "| --- | ---: | ---: | ---: | --- | --- | --- |",
    ]
    for entry in entries:
        if entry["asset"] not in drawn:
            continue
        license_name = Path(entry["license"]).name if entry.get("license") else "-"
        lines.append(
            f"| `{entry['asset']}` | {entry['joints']} | {entry['meshes']} | "
            f"{entry['points']} | {_clips_text(entry)} | {_face_text(entry)} | {license_name} |"
        )
    for entry in entries:
        if entry.get("error"):
            lines.append(
                f"| `{entry['asset']}` | — | — | — | error: {entry['error']} | — | — |"
            )
    lines += [
        "",
        "The thumbnail of each asset is one frame at the middle of its first clip "
        "(or of its stage range when the clip has no keys), rendered at "
        f"{size}×{size} by `clip_video`, framed on the skeleton's rest bounds at "
        "yaw 0.65 / pitch 0.25.",
        "",
    ]
    markdown.write_text("\n".join(lines), encoding="utf-8")
    return {
        "sheet": _display(sheet_png),
        "markdown": _display(markdown),
        "assets": [entry["asset"] for entry, _ in rows],
    }


def thumbnail(
    asset: str,
    out: str,
    time: float | None = None,
    width: int = 360,
    height: int = 360,
    eye: Sequence[float] | str | None = None,
    target: Sequence[float] | str | None = None,
) -> dict[str, Any]:
    """Render one frame of `asset` to a PNG at `out` and return its time."""
    description = describe(asset)
    if time is None:
        clips = description.get("clips") or []
        if clips and clips[0].get("playback_range"):
            first, last = clips[0]["playback_range"]
            time = (float(first) + float(last)) / 2.0
        else:
            first, last = description.get("time_range", [0.0, 0.0])
            time = (float(first) + float(last)) / 2.0
    if (eye is None) != (target is None):
        raise ValueError("eye and target come together")
    if eye is None:
        skeletons = description.get("skeletons") or []
        joints = skeletons[0].get("joints", []) if skeletons else []
        if joints:
            points = [joint["rest_world"] for joint in joints]
            bounds = [
                [min(p[axis] for p in points) for axis in range(3)],
                [max(p[axis] for p in points) for axis in range(3)],
            ]
            camera = _framing({"rest_bounds": bounds})
            if camera:
                eye, target = camera
    output_png = _resolve(out)
    output_png.parent.mkdir(parents=True, exist_ok=True)
    handle = uuid.uuid4().hex
    mp4 = _CACHE / f"still-{handle}.mp4"
    options: dict[str, Any] = {
        "asset": asset,
        "out": str(mp4),
        "start": time,
        "end": time,
        "fps": 1,
        "step": 1,
        "width": width,
        "height": height,
    }
    if eye is not None and target is not None:
        options["eye"] = eye
        options["target"] = target
    clip_video(**options)
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        raise RuntimeError("ffmpeg is not on PATH")
    subprocess.run(
        [ffmpeg, "-y", "-loglevel", "error", "-i", str(mp4), "-frames:v", "1", str(output_png)],
        check=True,
    )
    mp4.unlink(missing_ok=True)
    return {"out": _display(output_png), "time": time}


# --- project tool commands as Python ---------------------------------------


def describe(asset: str, skeleton: str | None = None) -> dict[str, Any]:
    """What a graph has to be written against: joints, clips, channels, aliases."""
    arguments: list[Any] = ["describe", _display(asset), "--json"]
    if skeleton:
        arguments += ["--skeleton", skeleton]
    return _tool(*arguments)


def measure(
    asset: str,
    distance: Sequence[str] | str | None = None,
    height: Sequence[str] | str | None = None,
    between: Sequence[str] | str | None = None,
    angle: Sequence[str] | str | None = None,
    channel: Sequence[str] | str | None = None,
    skeleton: str | None = None,
    from_time: float | None = None,
    to_time: float | None = None,
    step: float | None = None,
) -> list[dict[str, Any]]:
    """Numbers over a stretch of a clip: distances, heights, angles, weights.

    Each measure is written in the tool's own text form, e.g.
    ``height=["Hips:0"]`` or ``channel=["AK_25_JawOpen"]``.
    """
    arguments: list[Any] = ["measure", _display(asset), "--json"]
    if skeleton:
        arguments += ["--skeleton", skeleton]
    arguments += _window_args(from_time, to_time, step)
    for value in _list(distance):
        arguments += ["--distance", str(value)]
    for value in _list(height):
        arguments += ["--height", str(value)]
    for value in _list(between):
        arguments += ["--between", str(value)]
    for value in _list(angle):
        arguments += ["--angle", str(value)]
    for value in _list(channel):
        arguments += ["--channel", str(value)]
    return _tool(*arguments)


def jumps(
    asset: str,
    skeleton: str | None = None,
    from_time: float | None = None,
    to_time: float | None = None,
    step: float | None = None,
    threshold: float | None = None,
) -> list[dict[str, Any]]:
    """Joints whose speed changes abruptly between two steps."""
    arguments: list[Any] = ["jumps", _display(asset), "--json"]
    if skeleton:
        arguments += ["--skeleton", skeleton]
    if threshold is not None:
        arguments += ["--threshold", str(threshold)]
    arguments += _window_args(from_time, to_time, step)
    return _tool(*arguments)


def layers(
    graph: Any,
    layer: int | None = None,
    at_time: float | None = None,
    from_time: float | None = None,
    to_time: float | None = None,
    step: float | None = None,
    skeleton: str | None = None,
) -> dict[str, Any]:
    """What each layer of a graph wrote, moved, turned and asked for."""
    graph_arg, stdin = _graph_arg(graph)
    arguments: list[Any] = ["layers", "--graph", graph_arg, "--json"]
    if layer is not None:
        arguments += ["--layer", str(layer)]
    if skeleton:
        arguments += ["--skeleton", skeleton]
    arguments += _window_args(from_time, to_time, step, at_time=at_time)
    return _tool(*arguments, input_text=stdin)


def paths(
    graph: Any,
    joint: Sequence[str] | str | None = None,
    controller: Sequence[str] | str | None = None,
    layer: int | None = None,
    view: str | None = None,
    out_png: str | None = None,
    from_time: float | None = None,
    to_time: float | None = None,
    step: float | None = None,
    skeleton: str | None = None,
) -> Any:
    """Where a joint or controller is at every sampled time; optionally a PNG."""
    graph_arg, stdin = _graph_arg(graph)
    joints = [str(value) for value in _list(joint)]
    controllers = [str(value) for value in _list(controller)]
    if not joints and not controllers:
        raise ValueError("paths wants at least one of joint, controller")
    arguments: list[Any] = ["paths", "--graph", graph_arg]
    if layer is not None:
        arguments += ["--layer", str(layer)]
    if view:
        arguments += ["--view", view]
    if skeleton:
        arguments += ["--skeleton", skeleton]
    output_png = _resolve(out_png) if out_png else None
    if output_png:
        output_png.parent.mkdir(parents=True, exist_ok=True)
        arguments += ["--out", str(output_png)]
    arguments += _window_args(from_time, to_time, step)
    for value in joints:
        arguments += ["--joint", value]
    for value in controllers:
        arguments += ["--controller", value]
    if output_png:
        return {
            "out": _display(output_png),
            "output": _tool(*arguments, input_text=stdin, json_output=False),
        }
    arguments.append("--json")
    return _tool(*arguments, input_text=stdin)


def run_graph(
    graph: Any,
    out: str | None = None,
    skeleton: str | None = None,
    from_time: float | None = None,
    to_time: float | None = None,
    step: float | None = None,
) -> dict[str, Any]:
    """Compose a graph (dict, JSON text, or file path) and optionally bake a copy."""
    graph_arg, stdin = _graph_arg(graph)
    arguments: list[Any] = ["run", "--graph", graph_arg, "--json"]
    if out is not None:
        output = _resolve(out)
        output.parent.mkdir(parents=True, exist_ok=True)
        arguments += ["--out", str(output)]
    if skeleton:
        arguments += ["--skeleton", skeleton]
    arguments += _window_args(from_time, to_time, step)
    return _tool(*arguments, input_text=stdin)


def clip_video(
    asset: str,
    out: str,
    start: float | None = None,
    end: float | None = None,
    fps: float | None = None,
    step: float | None = None,
    width: int = 960,
    height: int = 720,
    yaw: float | None = None,
    pitch: float | None = None,
    no_camera: bool = False,
    eye: Sequence[float] | str | None = None,
    target: Sequence[float] | str | None = None,
) -> dict[str, Any]:
    """Render a clip of `asset` to an H.264 mp4 with `clip_video`."""
    if (eye is None) != (target is None):
        raise ValueError("eye and target come together")
    arguments: list[Any] = [_find_binary("clip_video", example=True), _display(asset)]
    output = _resolve(out)
    arguments += ["--out", str(output), "--width", str(width), "--height", str(height)]
    if start is not None or end is not None:
        if start is None or end is None:
            raise ValueError("start and end come together")
        arguments += ["--start", str(start), "--end", str(end)]
    if fps is not None:
        arguments += ["--fps", str(fps)]
    if step is not None:
        arguments += ["--step", str(step)]
    if yaw is not None:
        arguments += ["--yaw", str(yaw)]
    if pitch is not None:
        arguments += ["--pitch", str(pitch)]
    if no_camera:
        arguments.append("--no-camera")
    if eye is not None and target is not None:
        arguments += ["--eye", _point(eye), "--target", _point(target)]
    text = _run(arguments)
    return {"out": _display(output), "output": text}


def camera_add(
    asset: str,
    out: str,
    eye: Sequence[float] | str | None = None,
    target: Sequence[float] | str | None = None,
    yaw: float | None = None,
    pitch: float | None = None,
    distance: float | None = None,
    start: float | None = None,
    end: float | None = None,
) -> str:
    """Seed a camera bone into a copy of `asset`; returns the tool's report."""
    if (eye is None) != (target is None):
        raise ValueError("eye and target come together")
    output = _resolve(out)
    arguments: list[Any] = ["camera", "add", _display(asset), "--out", str(output)]
    if eye is not None and target is not None:
        arguments += ["--eye", _point(eye), "--target", _point(target)]
    if yaw is not None:
        arguments += ["--yaw", str(yaw)]
    if pitch is not None:
        arguments += ["--pitch", str(pitch)]
    if distance is not None:
        arguments += ["--distance", str(distance)]
    if start is not None:
        arguments += ["--start", str(start)]
    if end is not None:
        arguments += ["--end", str(end)]
    return _tool(*arguments, json_output=False)


def camera_info(asset: str) -> str:
    """Report the camera bone an asset has, as text."""
    return _tool("camera", "info", _display(asset), json_output=False)


def fetch_open_assets(
    only: Sequence[str] | str | None = None,
    force: bool = False,
) -> str:
    """Re-download and reconvert the open assets into `assets/` (Blender + usd-core)."""
    cache = _ROOT / ".agents" / "skills" / "animation" / ".cache" / "source"
    arguments: list[Any] = [
        sys.executable,
        str(_ROOT / "scripts" / "fetch_open_assets.py"),
        "--cache",
        str(cache),
    ]
    for name in _list(only):
        arguments += ["--only", str(name)]
    if force:
        arguments.append("--force")
    return _run(arguments)
