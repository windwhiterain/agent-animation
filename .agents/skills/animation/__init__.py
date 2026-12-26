"""Project Python API for agent-animation.

Everything an agent needs to survey the character assets, pick a cast, inspect
or author an animation graph, and render a frame or a clip is a function here.
The benchmark matrix is a separate skill (``animation-benchmark``).

All animation work goes through the agent-animation daemon over its Python IPC
client (``python/agent_animation.py``). This skill is a thin convenience layer:
it adds catalogue/casting helpers and maps the client's data into Python
values; it does not spawn command-line tools or reimplement animation logic.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any, Iterable, Sequence

def _repository_root() -> Path:
    """The checkout this skill works in.

    The skill is used where it lives (``.agents/skills/animation`` inside the
    checkout) or as a copy a harness made in its own skill set; either way the
    checkout is found by its files — the Python client and the crate workspace —
    looking from this file out, then from the working directory out.
    """
    here = Path(__file__).resolve()
    working = Path.cwd().resolve()
    for parent in (*here.parents, working, *working.parents):
        if (parent / "python" / "agent_animation.py").is_file() and (parent / "Cargo.toml").is_file():
            return parent
    return here.parents[3] if len(here.parents) > 3 else here.parent


_ROOT = _repository_root()
# The skill runner executes this package at a low integrity level on Windows,
# which cannot write under `.dev`; its own directory is writable. A benchmark
# container mounts the checkout read-only, so the cache falls back to the
# temporary directory.
_CACHE = _ROOT / ".agents" / "skills" / "animation" / ".cache" / "casting"
_TEMP_CACHE = Path(tempfile.gettempdir()) / "agent-animation-casting"


def _writable(directory: Path) -> Path | None:
    try:
        directory.mkdir(parents=True, exist_ok=True)
    except OSError:
        return None
    return directory if os.access(directory, os.W_OK) else None


def _cache_dir() -> Path:
    """A writable thumbnail cache: the checkout's, or one in the temp directory."""
    return _writable(_CACHE) or _writable(_TEMP_CACHE) or Path(tempfile.gettempdir())

if str(_ROOT / "python") not in sys.path:
    sys.path.insert(0, str(_ROOT / "python"))
import agent_animation as _ipc  # noqa: E402
import agent_animation_frame as _frame_values  # noqa: E402
import agent_animation_graph as _graph_document  # noqa: E402

__all__ = [
    "catalog",
    "casting_sheet",
    "thumbnail",
    "describe",
    "measure",
    "jumps",
    "graph",
    "layers",
    "paths",
    "frame",
    "run_graph",
    "render_still",
    "clip_video",
    "render_node",
    "camera_add",
    "camera_info",
    "units",
    "fetch_open_assets",
    "strip_animation",
    "set_display_color",
]

# The yaw/pitch and vertical field of view `clip_video` frames with by default;
# the sheet passes an explicit eye/target so a mesh taller than its top joint
# still fits.
_YAW = 0.65
_PITCH = 0.25
_FOV_Y = math.pi / 4


# --- paths and client -------------------------------------------------------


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


_client_cache: _ipc.Client | None = None


def _client() -> _ipc.Client:
    global _client_cache
    if _client_cache is None:
        _client_cache = _ipc.connect()
    return _client_cache


def _call(name: str, **arguments: Any) -> Any:
    global _client_cache
    try:
        return _client().call(name, **arguments).raise_for_status().data
    except _ipc.Unreachable:
        # The daemon may have stopped between calls; connect starts a new one.
        _client_cache = _ipc.connect()
        return _client_cache.call(name, **arguments).raise_for_status().data


def _window(
    from_time: float | None = None,
    to_time: float | None = None,
    step: float | None = None,
    at_time: float | None = None,
) -> dict[str, Any]:
    arguments: dict[str, Any] = {}
    if at_time is not None:
        arguments["at"] = at_time
    if from_time is not None:
        arguments["from"] = from_time
    if to_time is not None:
        arguments["to"] = to_time
    if step is not None:
        arguments["step"] = step
    return arguments


def _list(value: Any) -> list[Any]:
    if value is None:
        return []
    if isinstance(value, (str, bytes)):
        return [value]
    return list(value)


def _point_csv(value: Any) -> str:
    if isinstance(value, str):
        return value
    parts = [float(part) for part in value]
    if len(parts) != 3:
        raise ValueError(f"a point needs three numbers, got {value!r}")
    return ",".join(f"{part:.6g}" for part in parts)


def _graph_value(graph: Any) -> Any:
    """A graph argument the daemon understands: a path, JSON text or an object."""
    if isinstance(graph, (dict, list)):
        return graph
    text = str(graph)
    candidate = Path(text)
    if candidate.is_file():
        return str(candidate)
    root_candidate = _ROOT / text
    if root_candidate.is_file():
        return str(root_candidate)
    if text.lstrip().startswith(("{", "[")):
        return text
    return text


def _run(command: Sequence[str]) -> str:
    completed = subprocess.run(
        [str(part) for part in command],
        cwd=_ROOT,
        capture_output=True,
        text=True,
    )
    if completed.returncode:
        raise RuntimeError(
            f"{Path(str(command[0])).name} exited {completed.returncode}: "
            + (completed.stdout + completed.stderr)[-4000:]
        )
    return completed.stdout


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


def _geometry_of(path: Path) -> tuple[int | None, float | None]:
    """Return (skinned points, stage meters-per-unit) read straight from the USD."""
    try:
        from pxr import Usd, UsdGeom
    except Exception:
        return None, None
    stage = Usd.Stage.Open(str(path))
    if stage is None:
        return None, None
    total = 0
    for prim in stage.Traverse():
        if not prim.IsA(UsdGeom.Mesh):
            continue
        attribute = prim.GetAttribute("primvars:skel:jointIndices")
        if attribute is None or attribute.Get() is None:
            continue
        points = UsdGeom.Mesh(prim).GetPointsAttr().Get()
        total += len(points or [])
    return total, UsdGeom.GetStageMetersPerUnit(stage)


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
    points, meters_per_unit = _geometry_of(path)
    return {
        "asset": asset,
        "skeleton": skeleton.get("path") if skeleton else None,
        "joints": len(joints),
        "meshes": description.get("meshes", 0),
        "points": points,
        "meters_per_unit": meters_per_unit,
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
    raw = f"framed-v3|{asset.resolve()}|{stat.st_size}|{stat.st_mtime_ns}|{size}"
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
    time = _preview_time(entry)
    camera = _framing(entry)
    options: dict[str, Any] = {
        "asset": _display(asset),
        "out": str(png),
        "time": time,
        "width": size,
        "height": size,
    }
    if camera:
        options["eye"] = camera[0]
        options["target"] = camera[1]
    render_still(**options)
    return png


def _clips_text(entry: dict[str, Any]) -> str:
    if not entry.get("clips"):
        return "-"
    parts = []
    for clip in entry["clips"]:
        name = str(clip["path"]).rsplit("/", 1)[-1]
        span = clip.get("playback_range")
        if not clip["key_times"]:
            parts.append(f"{name} rest pose (no motion keys)")
        elif span:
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


def _compose_sheet(rows: list[tuple[dict[str, Any], Path]], size: int, out_png: Path,
                   columns: int = 3) -> None:
    from PIL import Image, ImageDraw

    label_height = 62
    columns = max(1, columns)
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


def _units_text(entry: dict[str, Any]) -> str:
    meters = entry.get("meters_per_unit")
    if meters is None:
        return "-"
    if abs(meters - 1.0) < 1e-9:
        return "m"
    if abs(meters - 0.01) < 1e-9:
        return "cm"
    return f"{meters:g} m"


def casting_sheet(
    paths: Sequence[str] | str | None = None,
    out: str = "assets",
    size: int = 360,
    force: bool = False,
    per_page: int = 0,
    columns: int = 0,
) -> dict[str, Any]:
    """Write labelled contact sheet(s) and their markdown table for the assets.

    Runs `catalog(paths)`, renders one thumbnail per asset with `render_still`
    (the middle of its first clip, framed on the skeleton's rest bounds), and
    writes ``CASTING.md`` under `out`.

    With ``per_page=0`` it writes one ``casting-sheet.png`` (``columns`` wide,
    default 3), the form for a small set. With ``per_page=N`` it writes pages
    under ``<out>/casting/sheet-01.png`` … holding N thumbnails each
    (``columns`` wide, default 4) and `CASTING.md` names the page that holds
    each asset — the form to read for a large set, where one sheet would be
    thousands of pixels tall and unreadable as an image.

    Thumbnails are cached in ``.agents/skills/animation/.cache/casting/`` keyed
    by size and mtime; `force` renders again. Returns ``sheet`` (or ``sheets``
    for pages), ``markdown`` and the entries that were drawn.
    """
    entries = catalog(paths)
    out_dir = _writable(_resolve(out))
    if out_dir is None:
        out_dir = _writable(Path(tempfile.gettempdir()) / "casting") or Path(tempfile.gettempdir())
    cache = _cache_dir()
    rows: list[tuple[dict[str, Any], Path]] = []
    for entry in entries:
        if entry.get("error"):
            continue
        asset = _resolve(entry["asset"])
        rows.append((entry, _render_thumbnail(asset, entry, size, cache, force)))

    markdown = out_dir / "CASTING.md"
    drawn = {entry["asset"] for entry, _ in rows}
    facts_legend = (
        "Facts are what `describe` reports. `face` is blend shape channels / targets / "
        "sidecar aliases; a dash means the asset carries no blend shape channels. "
        "`units` is the stage's own unit (`cm` = `metersPerUnit` 0.01, `m` = 1)."
    )
    footer = [
        "",
        "The thumbnail of each asset is one frame at the middle of its first clip "
        "(or of its stage range when the clip has no keys), rendered at "
        f"{size}×{size} by `render_still`, framed on the skeleton's rest bounds at "
        "yaw 0.65 / pitch 0.25.",
        "",
    ]
    if per_page > 0:
        page_dir = out_dir / "casting"
        page_dir.mkdir(parents=True, exist_ok=True)
        page_paths: list[Path] = []
        page_of: dict[str, tuple[int, int]] = {}
        for page_index, start in enumerate(range(0, len(rows), per_page), start=1):
            chunk = rows[start:start + per_page]
            page_path = page_dir / f"sheet-{page_index:02d}.png"
            _compose_sheet(chunk, size, page_path, columns or 4)
            page_paths.append(page_path)
            for cell, (entry, _) in enumerate(chunk):
                page_of[entry["asset"]] = (page_index, cell)
        links = " · ".join(
            f"[{index}]({page.relative_to(out_dir).as_posix()})"
            for index, page in enumerate(page_paths, start=1)
        )
        lines = [
            "# Casting sheet",
            "",
            f"Contact sheets: {links}",
            "",
            "Generated by the project skill `animation.casting_sheet()` from `animation.catalog()`.",
            "",
            facts_legend + " `page #cell` names the page and the cell on it (cells left to "
            "right, top to bottom).",
            "",
            "| Page #cell | Asset | Joints | Meshes | Points | Units | Clip | Face (ch / tgt / aliases) | Licence |",
            "| --- | --- | ---: | ---: | ---: | --- | --- | --- | --- |",
        ]
        for entry in entries:
            if entry["asset"] not in drawn:
                continue
            page, cell = page_of[entry["asset"]]
            license_name = Path(entry["license"]).name if entry.get("license") else "-"
            lines.append(
                f"| {page} #{cell + 1} | `{entry['asset']}` | {entry['joints']} | "
                f"{entry['meshes']} | {entry['points']} | {_units_text(entry)} | "
                f"{_clips_text(entry)} | {_face_text(entry)} | {license_name} |"
            )
        for entry in entries:
            if entry.get("error"):
                lines.append(
                    f"| — | `{entry['asset']}` | — | — | — | — | error: {entry['error']} | — | — |"
                )
        lines += footer
        markdown.write_text("\n".join(lines), encoding="utf-8")
        return {
            "sheets": [_display(page) for page in page_paths],
            "markdown": _display(markdown),
            "assets": [entry["asset"] for entry, _ in rows],
        }

    sheet_png = out_dir / "casting-sheet.png"
    _compose_sheet(rows, size, sheet_png, columns or 3)
    lines = [
        "# Casting sheet",
        "",
        f"![casting sheet]({sheet_png.name})",
        "",
        "Generated by the project skill `animation.casting_sheet()` from `animation.catalog()`.",
        "",
        facts_legend,
        "",
        "| Asset | Joints | Meshes | Points | Units | Clip | Face (ch / tgt / aliases) | Licence |",
        "| --- | ---: | ---: | ---: | --- | --- | --- | --- |",
    ]
    for entry in entries:
        if entry["asset"] not in drawn:
            continue
        license_name = Path(entry["license"]).name if entry.get("license") else "-"
        lines.append(
            f"| `{entry['asset']}` | {entry['joints']} | {entry['meshes']} | "
            f"{entry['points']} | {_units_text(entry)} | {_clips_text(entry)} | "
            f"{_face_text(entry)} | {license_name} |"
        )
    for entry in entries:
        if entry.get("error"):
            lines.append(
                f"| `{entry['asset']}` | — | — | — | — | error: {entry['error']} | — | — |"
            )
    lines += footer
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
    options: dict[str, Any] = {
        "asset": _display(asset),
        "out": str(output_png),
        "time": time,
        "width": width,
        "height": height,
    }
    if eye is not None and target is not None:
        options["eye"] = list(eye) if not isinstance(eye, str) else eye
        options["target"] = list(target) if not isinstance(target, str) else target
    render_still(**options)
    return {"out": _display(output_png), "time": time}


# --- project commands as Python ---------------------------------------------


def describe(asset: str, skeleton: str | None = None) -> dict[str, Any]:
    """What a graph has to be written against: joints, clips, channels, aliases."""
    arguments: dict[str, Any] = {"asset": _display(asset)}
    if skeleton:
        arguments["skeleton"] = skeleton
    return _call("describe", **arguments)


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
    arguments: dict[str, Any] = {"asset": _display(asset), **_window(from_time, to_time, step)}
    if skeleton:
        arguments["skeleton"] = skeleton
    for name, values in (
        ("distance", distance),
        ("height", height),
        ("between", between),
        ("angle", angle),
        ("channel", channel),
    ):
        items = [str(value) for value in _list(values)]
        if items:
            arguments[name] = items
    return _call("measure", **arguments)


def jumps(
    asset: str,
    skeleton: str | None = None,
    from_time: float | None = None,
    to_time: float | None = None,
    step: float | None = None,
    threshold: float | None = None,
) -> list[dict[str, Any]]:
    """Joints whose speed changes abruptly between two steps."""
    arguments: dict[str, Any] = {"asset": _display(asset), **_window(from_time, to_time, step)}
    if skeleton:
        arguments["skeleton"] = skeleton
    if threshold is not None:
        arguments["threshold"] = threshold
    return _call("jumps", **arguments)


def layers(
    graph: Any,
    layer: int | None = None,
    at_time: float | None = None,
    from_time: float | None = None,
    to_time: float | None = None,
    step: float | None = None,
    skeleton: str | None = None,
    node: str | None = None,
    cache: bool | None = None,
) -> dict[str, Any]:
    """What each layer of a graph wrote, moved, turned and asked for.

    `node` reads the graph only as far as that node: the layers are the ones it
    reads, and the residuals are that node's. `at_time` answers one sampled time
    on its own: only what that time needs is solved (an `ik_general` with
    `warm_start` pulls the sampled times before it), and each layer carries
    `solved`, how many sampled times it was solved at.
    """
    arguments: dict[str, Any] = {
        "graph": _graph_value(graph),
        **_window(from_time, to_time, step, at_time=at_time),
    }
    if layer is not None:
        arguments["layer"] = layer
    if skeleton:
        arguments["skeleton"] = skeleton
    if node is not None:
        arguments["node"] = str(node)
    if cache is not None:
        arguments["cache"] = bool(cache)
    return _call("layers", **arguments)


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
    node: str | None = None,
    cache: bool | None = None,
) -> Any:
    """Where a joint or controller is at every sampled time; optionally a PNG.

    `node` reads the graph only as far as that node: the trajectories are that
    node's. `layer` names a layer index instead, which is what `paths` traces
    before the layer — the node names are the stable handle.
    """
    joints = [str(value) for value in _list(joint)]
    controllers = [str(value) for value in _list(controller)]
    if not joints and not controllers:
        raise ValueError("paths wants at least one of joint, controller")
    arguments: dict[str, Any] = {
        "graph": _graph_value(graph),
        **_window(from_time, to_time, step),
    }
    if layer is not None:
        arguments["layer"] = layer
    if node is not None:
        arguments["node"] = str(node)
    if view:
        arguments["view"] = view
    if skeleton:
        arguments["skeleton"] = skeleton
    if joints:
        arguments["joint"] = joints
    if controllers:
        arguments["controller"] = controllers
    if cache is not None:
        arguments["cache"] = bool(cache)
    output_png = _resolve(out_png) if out_png else None
    if output_png:
        output_png.parent.mkdir(parents=True, exist_ok=True)
        arguments["out"] = str(output_png)
    result = _call("paths", **arguments)
    if output_png:
        return {"out": _display(output_png), "output": result}
    return result


def frame(
    graph: Any = None,
    asset: str | None = None,
    time: float | None = None,
    node: str | None = None,
    joint: str | Sequence[str] | None = None,
    channel: str | Sequence[str] | None = None,
    skeleton: str | None = None,
    skinning: bool = False,
    cache: bool | None = None,
) -> dict[str, Any]:
    """Evaluate one frame: every joint's local and world pose, every weight.

    `graph` (with `node`, one of its nodes) is composed at `time` — only the
    times that time reads are solved — and `asset` evaluates the asset's own
    clip. `joint` and `channel` narrow the answer to those joints / blend shape
    channels, named the way the rig names them (`hand_r`, `a:hand_r`, a joint's
    path). `skinning` is off unless asked; `cache: false` composes from scratch.

    The answer is the frame dict with reading helpers, so values are one call
    away: `f.position("a:hand_r")`, `f.basis("b:hand_r")`, `f.axis("b:hand_r",
    "y")`, `f.local("b:hand_r")`, `f.weight("JawOpen")`, `f.distance(a, b)`,
    `f.direction(a, b)` (see `agent_animation_frame`).
    """
    if (asset is None) == (graph is None):
        raise ValueError("frame wants asset or graph, not both")
    arguments: dict[str, Any] = {}
    if graph is not None:
        arguments["graph"] = _graph_value(graph)
        if node is not None:
            arguments["node"] = str(node)
    else:
        arguments["asset"] = _display(asset)
    if time is not None:
        arguments["time"] = time
    joints = [str(value) for value in _list(joint)]
    if joints:
        arguments["joint"] = joints
    channels = [str(value) for value in _list(channel)]
    if channels:
        arguments["channel"] = channels
    if skeleton:
        arguments["skeleton"] = skeleton
    if skinning:
        arguments["skinning"] = True
    if cache is not None:
        arguments["cache"] = bool(cache)
    return _frame_values.Frame(_call("frame", **arguments))


def graph(
    start: float | None = None,
    end: float | None = None,
    step: float | None = None,
) -> dict[str, Any]:
    """A new graph: `{"times": {...}, "nodes": []}`, a plain dict to fill in.

    `g = graph(start=0, end=48, step=1)`, then `g["nodes"].append({...})`: a
    node is its JSON object (`id`, `type`, its fields), and the whole graph is
    the document `run_graph`, `layers` and `paths` read. The vocabulary a node
    is written in — `track`, `point`, `joint`, `controller`, `world`, `clip`,
    `parameter`, `position_target`, `axes_limit` … — and the helpers over the
    document (`check`, `node`, `ancestors`, `until`, `save`, `load`) are in
    `agent_animation_graph`, which this package puts on `sys.path`:
    `import agent_animation_graph as ag`.
    """
    return _graph_document.graph(start, end, step)


def run_graph(
    graph: Any,
    out: str | None = None,
    skeleton: str | None = None,
    node: str | None = None,
    from_time: float | None = None,
    to_time: float | None = None,
    step: float | None = None,
    cache: bool | None = None,
) -> dict[str, Any]:
    """Compose a graph (a dict, JSON text, or file path) and optionally bake a copy.

    `node` names the node whose clip to answer: only the nodes that node reads
    are composed, and with `out` it is that node's animation that is baked into
    the copy — the way to look at one node of a graph on its own.
    """
    arguments: dict[str, Any] = {
        "graph": _graph_value(graph),
        **_window(from_time, to_time, step),
    }
    if node is not None:
        arguments["node"] = str(node)
    if out is not None:
        output = _resolve(out)
        output.parent.mkdir(parents=True, exist_ok=True)
        arguments["out"] = str(output)
    if skeleton:
        arguments["skeleton"] = skeleton
    if cache is not None:
        arguments["cache"] = bool(cache)
    return _call("run_graph", **arguments)


def render_node(
    graph: Any,
    node: str,
    out: str,
    time: float | None = None,
    **shot: Any,
) -> dict[str, Any]:
    """Render one node's clip — or, with `time`, one frame of it — to `out`.

    The node and what it reads are composed and rendered straight from the
    composed animation: no USD is written. With `time` only the times that
    time needs are solved (an `ik_general` warm start pulls its chain). Shot
    arguments are `render_still`'s / `clip_video`'s: `start`/`end`/`fps`/
    `step`, `width`/`height`/`yaw`/`pitch`/`no_camera`, `eye`/`target`,
    `skeleton`.
    """
    if time is not None:
        if shot.pop("time", None) is not None:
            raise ValueError("render_node takes one time, not one twice")
        result = render_still(graph=graph, node=node, out=out, time=time, **shot)
    else:
        result = clip_video(graph=graph, node=node, out=out, **shot)
    result["node"] = str(node)
    return result


def render_still(
    asset: str | None = None,
    out: str | None = None,
    time: float | None = None,
    width: int = 960,
    height: int = 720,
    yaw: float | None = None,
    pitch: float | None = None,
    no_camera: bool = False,
    eye: Sequence[float] | str | None = None,
    target: Sequence[float] | str | None = None,
    skeleton: bool | dict[str, Any] | None = None,
    curves: bool | str | Sequence[str] | dict[str, Any] | None = None,
    graph: Any = None,
    node: str | None = None,
    cache: bool | None = None,
) -> dict[str, Any]:
    """Render one frame to a PNG at `out`: of `asset`, or of `graph`.

    With `graph` (and `node`, one of its nodes) the frame is composed and
    evaluated straight from the graph — nothing is baked to USD — and with
    `time` only the times that time needs are solved (a warm-started
    `ik_general` pulls the sampled times before it). Without `time` the middle
    of the clip is rendered. `asset` renders an asset's own clip, the way it
    always has.

    `skeleton` draws the evaluated skeleton's topology (a point at every joint
    and a line from each parent to its child) over the frame, and `curves`
    draws joint trajectory curves (assets only). Both select joints the same
    way: `True` for everything, a joint name or list of names for those
    joints, or a dict with `joints` and `skeleton` / `skeletons`. `skeleton`
    also takes `lines`, `dots`, `color`, `width`, `radius`, `alpha`; `curves`
    also takes `translation`, `rotation`, `twist`, `markers`, `nodes`
    (key-point handles), `time_nodes` (time-curve control-point rings), `width`,
    `node_radius`, `alpha`.
    """
    if (eye is None) != (target is None):
        raise ValueError("eye and target come together")
    if out is None:
        raise ValueError("render_still wants out")
    if (asset is None) == (graph is None):
        raise ValueError("render_still wants asset or graph, not both")
    output = _resolve(out)
    output.parent.mkdir(parents=True, exist_ok=True)
    arguments: dict[str, Any] = {
        "out": str(output),
        "width": width,
        "height": height,
    }
    if graph is not None:
        arguments["graph"] = _graph_value(graph)
        if node is not None:
            arguments["node"] = str(node)
    else:
        arguments["asset"] = _display(asset)
    if time is not None:
        arguments["time"] = time
    if yaw is not None:
        arguments["yaw"] = yaw
    if pitch is not None:
        arguments["pitch"] = pitch
    if no_camera:
        arguments["no_camera"] = True
    if eye is not None and target is not None:
        arguments["eye"] = eye if isinstance(eye, str) else list(eye)
        arguments["target"] = target if isinstance(target, str) else list(target)
    if skeleton is not None and skeleton is not False:
        arguments["skeleton"] = skeleton
    if curves is not None and curves is not False:
        arguments["curves"] = curves if isinstance(curves, (dict, str, bool)) else list(curves)
    if cache is not None:
        arguments["cache"] = bool(cache)
    result = _call("render_still", **arguments)
    result["out"] = _display(output)
    return result


def clip_video(
    asset: str | None = None,
    out: str | None = None,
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
    skeleton: bool | dict[str, Any] | None = None,
    curves: bool | str | Sequence[str] | dict[str, Any] | None = None,
    graph: Any = None,
    node: str | None = None,
    cache: bool | None = None,
) -> dict[str, Any]:
    """Render a clip to an H.264 mp4: of `asset`, or of `graph`.

    With `graph` (and `node`, one of its nodes) the clip is composed and
    rendered straight from the graph — nothing is baked to USD — and `start`/
    `end` default to the clip's own range. With `asset` it renders the asset's
    clip, the way it always has. `skeleton=True` (or an options dict) draws the
    skeleton topology over every frame, and `curves` the joint trajectory curves
    (assets only), the same options `render_still` takes.
    """
    if (eye is None) != (target is None):
        raise ValueError("eye and target come together")
    if start is not None or end is not None:
        if start is None or end is None:
            raise ValueError("start and end come together")
    if out is None:
        raise ValueError("clip_video wants out")
    if (asset is None) == (graph is None):
        raise ValueError("clip_video wants asset or graph, not both")
    output = _resolve(out)
    output.parent.mkdir(parents=True, exist_ok=True)
    arguments: dict[str, Any] = {
        "out": str(output),
        "width": width,
        "height": height,
    }
    if graph is not None:
        arguments["graph"] = _graph_value(graph)
        if node is not None:
            arguments["node"] = str(node)
    else:
        arguments["asset"] = _display(asset)
    if start is not None:
        arguments["start"] = start
        arguments["end"] = end
    if fps is not None:
        arguments["fps"] = fps
    if step is not None:
        arguments["step"] = step
    if yaw is not None:
        arguments["yaw"] = yaw
    if pitch is not None:
        arguments["pitch"] = pitch
    if no_camera:
        arguments["no_camera"] = True
    if eye is not None and target is not None:
        arguments["eye"] = eye if isinstance(eye, str) else list(eye)
        arguments["target"] = target if isinstance(target, str) else list(target)
    if skeleton is not None and skeleton is not False:
        arguments["skeleton"] = skeleton
    if curves is not None and curves is not False:
        arguments["curves"] = curves if isinstance(curves, (dict, str, bool)) else list(curves)
    if cache is not None:
        arguments["cache"] = bool(cache)
    result = _call("render_clip", **arguments)
    result["out"] = _display(output)
    result["output"] = json.dumps(result, ensure_ascii=False)
    return result


def units(
    asset: str,
    out: str | None = None,
    to: str | None = None,
    meters_per_unit: float | None = None,
) -> dict[str, Any]:
    """Report an asset's units, or convert a copy to another unit (m, cm, ...)."""
    if to is not None and meters_per_unit is not None:
        raise ValueError("give to or meters_per_unit, not both")
    arguments: dict[str, Any] = {"asset": _display(asset)}
    if out is not None:
        output = _resolve(out)
        output.parent.mkdir(parents=True, exist_ok=True)
        arguments["out"] = str(output)
    if to is not None:
        arguments["to"] = str(to)
    if meters_per_unit is not None:
        arguments["meters_per_unit"] = meters_per_unit
    return _call("units", **arguments)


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
) -> dict[str, Any]:
    """Seed a camera bone into a copy of `asset`; returns the daemon's report."""
    if (eye is None) != (target is None):
        raise ValueError("eye and target come together")
    output = _resolve(out)
    output.parent.mkdir(parents=True, exist_ok=True)
    arguments: dict[str, Any] = {"asset": _display(asset), "out": str(output)}
    if eye is not None and target is not None:
        arguments["eye"] = eye if isinstance(eye, str) else list(eye)
        arguments["target"] = target if isinstance(target, str) else list(target)
    if yaw is not None:
        arguments["yaw"] = yaw
    if pitch is not None:
        arguments["pitch"] = pitch
    if distance is not None:
        arguments["distance"] = distance
    if start is not None:
        arguments["start"] = start
    if end is not None:
        arguments["end"] = end
    return _call("camera_add", **arguments)


def camera_info(asset: str) -> dict[str, Any]:
    """Report the camera bone an asset has."""
    return _call("camera_info", asset=_display(asset))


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


def strip_animation(
    paths: Sequence[str] | str,
    output: str | None = None,
) -> str:
    """Strip built-in motion from USD asset(s), leaving a static rest-pose clip."""
    arguments: list[Any] = [
        sys.executable,
        str(_ROOT / "scripts" / "strip_asset_animation.py"),
    ]
    for path in _list(paths):
        arguments.append(_display(path))
    if output is not None:
        arguments += ["--output", str(_resolve(output))]
    return _run(arguments)


def set_display_color(
    paths: Sequence[str] | str | None = None,
    only: Sequence[str] | str | None = None,
) -> str:
    """Apply the configured per-asset displayColor palette to USD stage(s)."""
    arguments: list[Any] = [
        sys.executable,
        str(_ROOT / "scripts" / "set_asset_display_color.py"),
    ]
    for path in _list(paths):
        arguments.append(_display(path))
    for name in _list(only):
        arguments += ["--only", str(name)]
    return _run(arguments)
