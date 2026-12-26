#!/usr/bin/env python3
"""Store, build, render, and review animation benchmark results.

Only the Python standard library is required. The benchmark is configured by
benchmark/config.json; each model/topic source directory owns a build.json.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import html
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from urllib.parse import quote

SCHEMA = 1
NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*\Z")
LATEST_VIDEO = "animation.mp4"


class BenchmarkError(Exception):
    pass


def utc_now() -> str:
    return dt.datetime.now(dt.timezone.utc).isoformat(timespec="microseconds")


def name(value: str, kind: str) -> str:
    if not NAME.fullmatch(value) or value in {".", ".."}:
        raise BenchmarkError(f"invalid {kind} {value!r}; use letters, digits, '.', '_' or '-'")
    return value


def load_json(path: Path):
    try:
        return json.loads(path.read_text(encoding="utf-8-sig"))
    except FileNotFoundError as error:
        raise BenchmarkError(f"missing {path}") from error
    except json.JSONDecodeError as error:
        raise BenchmarkError(f"invalid JSON in {path}: {error}") from error


def write_json(path: Path, value) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as stream:
            json.dump(value, stream, ensure_ascii=False, indent=2)
            stream.write("\n")
        os.replace(temporary, path)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def file_hashes(directory: Path) -> dict[str, str]:
    return {
        path.relative_to(directory).as_posix(): sha256(path)
        for path in sorted(directory.rglob("*"))
        if path.is_file()
    }


def remove_tree(path: Path) -> None:
    """Remove a staging tree, including root-owned NVIDIA runtime sockets."""
    if not path.exists():
        return
    try:
        shutil.rmtree(path)
    except PermissionError:
        if os.name != "posix":
            raise
        subprocess.run(["sudo", "-n", "rm", "-rf", "--", str(path)], check=True)


def inside(directory: Path, value: str) -> Path:
    """Expand a recipe path and refuse to escape its designated directory."""
    path = Path(value)
    if not path.is_absolute():
        path = directory / path
    path = path.resolve()
    if not path.is_relative_to(directory.resolve()):
        raise BenchmarkError(f"path escapes {directory}: {value}")
    return path


def relative(path: Path, base: Path) -> str:
    return Path(os.path.relpath(path, base)).as_posix()


class Benchmark:
    def __init__(self, root: Path, config: Path | None = None):
        self.root = root.resolve()
        self.config_path = (config or self.root / "benchmark" / "config.json").resolve()
        self.config = load_json(self.config_path)
        if self.config.get("schema") != SCHEMA:
            raise BenchmarkError(f"config schema must be {SCHEMA}")
        self.directory = self.config_path.parent
        self.workspace = (self.root / self.config.get("workspace", ".")).resolve()
        if not self.workspace.is_dir():
            raise BenchmarkError(f"workspace does not exist: {self.workspace}")
        self.models = self._registry("models")
        self.topics = self._registry("topics")
        if not self.models or not self.topics:
            raise BenchmarkError("configure at least one model and one topic")

    def _registry(self, key: str) -> dict[str, dict]:
        entries = self.config.get(key)
        if not isinstance(entries, list):
            raise BenchmarkError(f"config {key} must be a list")
        result = {}
        for entry in entries:
            identifier = name(entry["id"], key[:-1])
            if identifier in result:
                raise BenchmarkError(f"duplicate {key[:-1]} {identifier}")
            result[identifier] = entry
        return result

    def pair(self, model: str | None, topic: str | None) -> tuple[str, str]:
        if model is None and topic is None:
            if len(self.models) != 1 and len(self.topics) != 1:
                raise BenchmarkError("choose --model and --topic (the registry is not a single pair)")
            model = model or next(iter(self.models))
            topic = topic or next(iter(self.topics))
        if model is None or topic is None:
            raise BenchmarkError("--model and --topic must be given together")
        name(model, "model")
        name(topic, "topic")
        if model not in self.models or topic not in self.topics:
            raise BenchmarkError(f"unknown model/topic pair: {model}/{topic}")
        return model, topic

    def slot(self, model: str, topic: str) -> Path:
        return self.directory / "models" / model / "topics" / topic

    def asset(self, topic: str) -> Path | None:
        configured = self.topics[topic].get("asset")
        if not configured:
            return None
        asset = (self.workspace / configured).resolve()
        if not asset.is_file():
            raise BenchmarkError(f"input asset does not exist: {asset}")
        return asset

    def default_source(self, model: str, topic: str) -> tuple[dict, str]:
        """The recipe and README a fresh source slot starts from."""
        model, topic = self.pair(model, topic)
        recipe = {
            "schema": SCHEMA,
            "description": f"Compose {model}'s answer to {topic} from graph.json.",
            "command": [
                "{python}",
                "{animation_cli}",
                json.dumps(
                    {
                        "name": "run_graph",
                        "args": {"graph": "{source}/graph.json"},
                    }
                ),
            ],
        }
        readme = (
            f"# {model} / {topic}\n\n"
            f"Task: {self.topics[topic]['prompt']}\n\n"
            "Put the model-authored source here, including `graph.json` for the default recipe.\n"
            "The library's Python client is under `python/` (`import agent_animation`).\n"
            "Edit `build.json` when the answer uses another program; the video is rendered from\n"
            "`graph.json` in this directory, so the build must leave it there. Nothing is baked\n"
            "to USD: `import` reads the assets' USD and the graph's animation is what is rendered.\n"
            "Do not hand-edit generated videos or result manifests.\n"
        )
        return recipe, readme

    def create(self, model: str, topic: str, force: bool = False) -> Path:
        model, topic = self.pair(model, topic)
        slot = self.slot(model, topic)
        source = slot / "source"
        if source.exists() and not force:
            raise BenchmarkError(f"source already exists: {source}; use --force to replace it")
        self.asset(topic)
        recipe, readme = self.default_source(model, topic)
        if source.exists():
            shutil.rmtree(source)
        source.mkdir(parents=True)
        write_json(source / "build.json", recipe)
        (source / "README.md").write_text(readme, encoding="utf-8")
        return source

    def adopt(self, model: str, topic: str, source: Path, video: Path) -> Path:
        """Register existing artifacts without claiming that they were rebuilt."""
        model, topic = self.pair(model, topic)
        source = source.resolve()
        video = video.resolve()
        if not source.is_dir():
            raise BenchmarkError(f"source is not a directory: {source}")
        if not video.is_file() or video.stat().st_size == 0:
            raise BenchmarkError(f"video is missing or empty: {video}")
        slot = self.slot(model, topic)
        run_id = dt.datetime.now(dt.timezone.utc).strftime("import-%Y%m%dT%H%M%S.%fZ")
        staging = self.directory / ".staging" / run_id
        staged_source = staging / "source"
        staged_video = staging / "video" / LATEST_VIDEO
        staged_source.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(source, staged_source)
        staged_video.parent.mkdir(parents=True)
        shutil.copy2(video, staged_video)
        manifest = self.manifest(
            model, topic, run_id, "imported", staged_source, staged_video,
            imported_from={"source": str(source), "video": str(video)},
        )
        write_json(staging / "result.json", manifest)
        self._commit(model, topic, staging, manifest)
        return slot / "video" / LATEST_VIDEO

    def render_command(self, model: str, topic: str, graph: Path, output: Path) -> list[str]:
        render = dict(self.config.get("render", {}))
        render.update(self.topics[topic].get("render", {}))
        render.update(self.models[model].get("render", {}))
        command = render.get("command")
        if command is None:
            arguments = {
                "graph": "{graph}",
                "out": "{video}",
                "width": render.get("width", 960),
                "height": render.get("height", 720),
                "yaw": render.get("yaw", 0.65),
                "pitch": render.get("pitch", 0.25),
            }
            for option in ("fps", "step", "start", "end"):
                if option in render:
                    arguments[option] = render[option]
            command = [
                "{python}",
                "{animation_cli}",
                json.dumps({"name": "render_clip", "args": arguments}),
            ]
        if not isinstance(command, list) or not command or not all(isinstance(x, str) for x in command):
            raise BenchmarkError("render command must be a non-empty list of strings")
        return command

    def expand(self, command: list[str], values: dict[str, Path | str]) -> list[str]:
        if not isinstance(command, list) or not command or not all(isinstance(x, str) for x in command):
            raise BenchmarkError("build command must be a non-empty list of strings")

        def substitute(text: str) -> str:
            for key, value in values.items():
                text = text.replace("{" + key + "}", str(value))
            unknown = re.search(r"\{[A-Za-z_][A-Za-z0-9_]*\}", text)
            if unknown:
                raise BenchmarkError(
                    f"unknown placeholder {unknown.group(0)} in command argument: {text}"
                )
            return text

        def substitute_value(value):
            if isinstance(value, str):
                return substitute(value)
            if isinstance(value, dict):
                return {key: substitute_value(item) for key, item in value.items()}
            if isinstance(value, list):
                return [substitute_value(item) for item in value]
            return value

        expanded = []
        for argument in command:
            # A command payload for the Python IPC shim is JSON; expand
            # placeholders inside it structurally and re-encode, so paths with
            # backslashes or quotes stay valid JSON.
            payload = None
            if argument.lstrip().startswith("{"):
                try:
                    candidate = json.loads(argument)
                except ValueError:
                    candidate = None
                if isinstance(candidate, dict) and isinstance(candidate.get("name"), str):
                    payload = candidate
            if payload is not None:
                expanded.append(
                    json.dumps(
                        substitute_value(payload),
                        ensure_ascii=False,
                        separators=(",", ":"),
                    )
                )
            else:
                expanded.append(substitute(argument))
        return expanded

    def run(self, model: str, topic: str, use_submitted_video: bool = False) -> Path:
        model, topic = self.pair(model, topic)
        source = self.slot(model, topic) / "source"
        if not source.is_dir():
            raise BenchmarkError(f"no source for {model}/{topic}; run 'new' or 'adopt' first")
        submitted_video = self.slot(model, topic) / "video" / LATEST_VIDEO
        if use_submitted_video and (
            not submitted_video.is_file() or submitted_video.stat().st_size == 0
        ):
            raise BenchmarkError(f"no submitted video at {submitted_video}")
        asset = self.asset(topic)
        executor = self.config.get("executor", {"type": "host"})
        if executor.get("type") not in {"host", "docker"}:
            raise BenchmarkError(f"unsupported executor: {executor.get('type')}")
        docker = executor if executor["type"] == "docker" else None
        run_id = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ")
        staging = self.directory / ".staging" / run_id
        staged_source = staging / "source"
        work = staging / "work"
        staged_video = staging / "video" / LATEST_VIDEO
        rendered_video = staging / "video" / ("rendered.mp4" if use_submitted_video else LATEST_VIDEO)
        staged_source.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(source, staged_source)
        recipe = load_json(staged_source / "build.json")
        if recipe.get("schema") != SCHEMA:
            raise BenchmarkError(f"build.json schema must be {SCHEMA}")
        values = {
            "workspace": self.workspace, "root": self.root, "source": staged_source,
            "work": work, "video": staged_video,
            "model": model, "topic": topic, "run": run_id,
        }
        values["python"] = sys.executable
        values["animation_cli"] = self.workspace / "python" / "agent_animation_cli.py"
        if asset is not None:
            values["asset"] = asset
        image_id = None
        if docker:
            if asset is not None:
                staged_asset = staging / "input" / "asset.usdc"
                staged_asset.parent.mkdir()
                shutil.copy2(asset, staged_asset)
            image_id = self._docker_image_id(docker)
            values.update({
                "workspace": Path("/workspace/agent-animation"),
                "root": Path("/workspace/agent-animation"),
                "source": Path("/run/source"), "work": Path("/run/work"),
                "video": Path(f"/run/video/{LATEST_VIDEO}"),
                "python": Path("/usr/bin/python3"),
                "animation_cli": Path("/workspace/agent-animation/python/agent_animation_cli.py"),
            })
            if asset is not None:
                values["asset"] = Path("/input/asset.usdc")
        build = self.expand(recipe.get("command"), values)
        render_values = dict(values)
        render_values["graph"] = (
            Path("/run/source/graph.json") if docker else staged_source / "graph.json"
        )
        if use_submitted_video:
            render_values["video"] = (
                Path("/run/video/rendered.mp4") if docker else rendered_video
            )
        render = self.expand(
            self.render_command(model, topic, staged_source / "graph.json", rendered_video),
            render_values,
        )
        work.mkdir()
        staged_video.parent.mkdir()
        logs = self.directory / "runs" / run_id
        logs.mkdir(parents=True)
        started = utc_now()
        try:
            self._execute(build, self.workspace, logs / "build.log", recipe.get("env", {}), values,
                          docker, staging, staged_source)
            # Nothing is baked to USD: the rendered answer is the graph in the
            # source, which the build may have (re)written there.
            graph_file = staged_source / "graph.json"
            if not graph_file.is_file() or graph_file.stat().st_size == 0:
                raise BenchmarkError(f"the source has no graph.json to render: {graph_file}")
            self._execute(render, self.workspace, logs / "render.log", {}, values,
                          docker, staging, staged_source)
            if not rendered_video.is_file() or rendered_video.stat().st_size == 0:
                raise BenchmarkError(f"render did not produce a non-empty {rendered_video}")
            if use_submitted_video:
                shutil.copy2(submitted_video, staged_video)
                if not staged_video.is_file() or staged_video.stat().st_size == 0:
                    raise BenchmarkError(f"submitted video is empty: {submitted_video}")
        except Exception as error:
            manifest = {
                "schema": SCHEMA, "run_id": run_id, "model": model, "topic": topic,
                "status": "failed", "started_at": started, "finished_at": utc_now(),
                "error": str(error),
            }
            write_json(logs / "result.json", manifest)
            remove_tree(staging)
            raise BenchmarkError(f"run {run_id} failed: {error}\nlogs: {logs}") from error
        manifest = self.manifest(model, topic, run_id, "complete", staged_source, staged_video)
        manifest.update(started_at=started, finished_at=utc_now())
        manifest["build_command"] = build
        manifest["render_command"] = render
        if use_submitted_video:
            manifest["submitted_video"] = True
            manifest["rendered_video"] = {
                "path": f"video/{rendered_video.name}",
                "bytes": rendered_video.stat().st_size,
                "sha256": sha256(rendered_video),
            }
        if asset is not None:
            manifest["input_asset"] = {"path": str(asset), "sha256": sha256(asset)}
        manifest["executor"] = executor
        if image_id:
            manifest["image_id"] = image_id
        write_json(staging / "result.json", manifest)
        write_json(logs / "result.json", manifest)
        self._commit(model, topic, staging, manifest)
        return self.slot(model, topic) / "video" / LATEST_VIDEO

    def _docker_image_id(self, executor: dict) -> str:
        image = executor.get("image")
        if not image:
            raise BenchmarkError("docker executor wants an image")
        completed = subprocess.run(
            ["docker", "image", "inspect", "--format", "{{.Id}}", image],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False,
        )
        if completed.returncode:
            raise BenchmarkError(f"docker image is not available: {image}\n{completed.stderr.strip()}")
        return completed.stdout.strip()

    def _docker_command(self, command, cwd, executor, staging, staged_source) -> list[str]:
        result = [
            "docker", "run", "--rm", "--gpus", str(executor.get("gpus", "all")),
            "--network", str(executor.get("network", "none")), "--read-only",
            "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
            "--pids-limit", str(executor.get("pids_limit", 512)),
            "--memory", str(executor.get("memory", "16g")),
            "--cpus", str(executor.get("cpus", 8)),
            "--tmpfs", "/tmp:rw,noexec,nosuid,size=1g",
            "--user", f"{getattr(os, 'getuid', lambda: 0)()}:{getattr(os, 'getgid', lambda: 0)()}",
            "--workdir", "/workspace/agent-animation",
            "--mount", f"type=bind,source={staging},target=/run",
            "--mount", f"type=bind,source={staged_source},target=/run/source,readonly",
        ]
        if (staging / "input" / "asset.usdc").is_file():
            result.extend([
                "--mount",
                f"type=bind,source={staging / 'input' / 'asset.usdc'},target=/input/asset.usdc,readonly",
            ])
        workspace = self.workspace
        result.extend(["--mount", f"type=bind,source={workspace},target=/workspace/agent-animation,readonly"])
        for sibling in ("agent-editor", "agent-renderer", "Rusd"):
            path = workspace.parent / sibling
            if path.is_dir():
                result.extend(["--mount", f"type=bind,source={path},target=/workspace/{sibling},readonly"])
        # The daemon binary is a shared host artifact, mounted read-only, not
        # baked into the runtime image; rebuilding it does not rebuild the image.
        tools = Path(executor.get("tools_dir") or (workspace / "target" / "release"))
        result.extend([
            "--mount",
            f"type=bind,source={tools / 'agent-animation-daemon'},"
            "target=/opt/animation-tools/agent-animation-daemon,readonly",
            "--env", "AGENT_ANIMATION_DAEMON=/opt/animation-tools/agent-animation-daemon",
            "--env", "PYTHONPATH=/workspace/agent-animation/python",
            executor["image"], "/usr/local/bin/benchmark-run", *command,
        ])
        return result

    def _execute(self, command, cwd, log, configured_env, values, docker=None, staging=None, staged_source=None) -> None:
        environment = os.environ.copy()
        for key, value in configured_env.items():
            if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", key):
                raise BenchmarkError(f"invalid environment variable name: {key}")
            environment[key] = self.expand([value], values)[0]
        actual = self._docker_command(command, cwd, docker, staging, staged_source) if docker else command
        with log.open("w", encoding="utf-8", newline="\n") as stream:
            stream.write("$ " + subprocess.list2cmdline(actual) + "\n\n")
            stream.flush()
            if docker:
                # Place environment overrides immediately before the image name.
                image_index = actual.index(docker["image"])
                for key, value in configured_env.items():
                    actual[image_index:image_index] = ["--env", f"{key}={environment[key]}"]
            completed = subprocess.run(actual, cwd=None if docker else cwd, env=environment,
                                       stdout=stream, stderr=subprocess.STDOUT, check=False)
        if completed.returncode:
            raise BenchmarkError(f"command exited {completed.returncode}; see {log}")

    def manifest(self, model, topic, run_id, status, source, video, **extra) -> dict:
        manifest = {
            "schema": SCHEMA, "run_id": run_id, "model": model, "topic": topic,
            "status": status, "created_at": utc_now(),
            "task": self.topics[topic]["prompt"],
            "source": {"path": "source", "sha256": file_hashes(source)},
            "video": {"path": f"video/{LATEST_VIDEO}", "bytes": video.stat().st_size,
                      "sha256": sha256(video)},
        }
        manifest.update(extra)
        return manifest

    def _commit(self, model: str, topic: str, staging: Path, manifest: dict) -> None:
        """Publish only complete artifacts; keep the previous slot on failure."""
        slot = self.slot(model, topic)
        slot.parent.mkdir(parents=True, exist_ok=True)
        backup = staging / "previous"
        backup.mkdir()
        moved = []
        installed = []
        try:
            for item in ("source", "video"):
                target = slot / item
                if target.exists():
                    os.replace(target, backup / item)
                    moved.append(item)
            for item in ("source", "video"):
                os.replace(staging / item, slot / item)
                installed.append(item)
            write_json(slot / "result.json", manifest)
        except Exception:
            for item in reversed(installed):
                target = slot / item
                if target.exists():
                    os.replace(target, staging / f"failed-{item}")
            for item in reversed(moved):
                os.replace(backup / item, slot / item)
            raise
        if backup.exists():
            remove_tree(backup)
        remove_tree(staging)

    def entries(self, model: str | None = None, topic: str | None = None) -> list[dict]:
        entries = []
        for model_id in self.models:
            for topic_id in self.topics:
                if model and model_id != model or topic and topic_id != topic:
                    continue
                slot = self.slot(model_id, topic_id)
                result = slot / "result.json"
                manifest = load_json(result) if result.is_file() else None
                video = slot / "video" / LATEST_VIDEO
                entry = {
                    "model": model_id, "topic": topic_id,
                    "task": self.topics[topic_id]["prompt"],
                    "source": f"models/{model_id}/topics/{topic_id}/source",
                    "video": f"models/{model_id}/topics/{topic_id}/video/{LATEST_VIDEO}",
                    "manifest": f"models/{model_id}/topics/{topic_id}/result.json",
                    "status": manifest.get("status", "missing") if manifest else "missing",
                    "run_id": manifest.get("run_id") if manifest else None,
                    "created_at": manifest.get("created_at") if manifest else None,
                }
                if video.is_file() and video.stat().st_size:
                    entry["video_bytes"] = video.stat().st_size
                    entry["video_sha256"] = sha256(video)
                else:
                    entry["status"] = "missing"
                entries.append(entry)
        return entries

    def verify(self, model=None, topic=None) -> list[str]:
        problems = []
        for entry in self.entries(model, topic):
            if entry["status"] == "missing":
                problems.append(f"{entry['model']}/{entry['topic']}: no rendered video")
                continue
            manifest = load_json(self.directory / entry["manifest"])
            for kind in ("source", "video"):
                expected = manifest[kind]["sha256"]
                actual = file_hashes(self.directory / entry[kind]) if kind == "source" else sha256(self.directory / entry[kind])
                if actual != expected:
                    problems.append(f"{entry['model']}/{entry['topic']}: {kind} hash differs from manifest")
        return problems

    def refresh(self) -> Path:
        entries = self.entries()
        index = {"schema": SCHEMA, "generated_at": utc_now(), "entries": entries}
        write_json(self.directory / "index.json", index)
        cards = []
        for entry in entries:
            video = quote(entry["video"], safe="/")
            source = quote(entry["source"], safe="/")
            label = html.escape(f"{entry['model']} / {entry['topic']}")
            if entry["status"] == "missing":
                media = "<p>No video yet.</p>"
            else:
                media = (f'<video controls preload="metadata" src="{video}"></video>'
                         f'<p><a href="{video}">Open latest video</a> · '
                         f'<a href="{source}/">Source directory</a> · '
                         f'<a href="{quote(entry["manifest"])}">Manifest</a></p>')
            cards.append(f'<article><h2>{label}</h2><p class="task">{html.escape(entry["task"])}</p>'
                         f'<p class="status">{html.escape(entry["status"])} · '
                         f'{html.escape(entry.get("run_id") or "—")}</p>{media}</article>')
        page = """<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>Animation benchmark</title>
<style>
body{font:16px system-ui,sans-serif;max-width:1200px;margin:2rem auto;padding:0 1rem;background:#111827;color:#e5e7eb}
h1{margin-bottom:.25rem}a{color:#7dd3fc}.task{color:#9ca3af}.status{font-family:monospace;font-size:.85rem}
article{border:1px solid #374151;border-radius:.5rem;padding:1rem;margin:1.5rem 0}video{width:100%;max-height:720px;background:#000}
</style><h1>Animation benchmark</h1>
<p>One canonical latest video per model and topic. Generated by <code>animation_benchmark.py refresh</code>.</p>
""" + "\n".join(cards) + "\n</html>\n"
        temporary = self.directory / ".index.html.tmp"
        temporary.write_text(page, encoding="utf-8", newline="\n")
        os.replace(temporary, self.directory / "index.html")
        return self.directory / "index.json"


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1],
                        help="workspace root (default: repository containing this script)")
    parser.add_argument("--config", type=Path, help="benchmark config (default: ROOT/benchmark/config.json)")
    parser.add_argument("--executor", choices=("host", "docker"), help="override the configured executor")
    subcommands = parser.add_subparsers(dest="command", required=True)
    for command in ("new", "run", "latest", "verify"):
        child = subcommands.add_parser(command)
        child.add_argument("--model")
        child.add_argument("--topic")
        if command == "new":
            child.add_argument("--force", action="store_true")
        if command == "run":
            child.add_argument("--use-submitted-video", action="store_true")
    adopt = subcommands.add_parser("adopt")
    adopt.add_argument("--model", required=True)
    adopt.add_argument("--topic", required=True)
    adopt.add_argument("--source", type=Path, required=True)
    adopt.add_argument("--video", type=Path, required=True)
    subcommands.add_parser("refresh")
    subcommands.add_parser("list")
    args = parser.parse_args(argv)
    try:
        benchmark = Benchmark(args.root, args.config)
        if args.executor:
            benchmark.config["executor"] = {
                "type": args.executor, "image": "animation-benchmark:2026-12-22",
                "gpus": "all", "network": "none", "memory": "16g", "cpus": 8,
            }
        if args.command == "new":
            print(benchmark.create(args.model, args.topic, args.force))
        elif args.command == "adopt":
            print(benchmark.adopt(args.model, args.topic, args.source, args.video))
        elif args.command == "run":
            video = benchmark.run(*benchmark.pair(args.model, args.topic),
                                  use_submitted_video=args.use_submitted_video)
            print(f"Latest video: {video.resolve()}")
            benchmark.refresh()
        elif args.command in {"latest", "list"}:
            entries = benchmark.entries(args.model, args.topic)
            if not entries:
                raise BenchmarkError("no matching entries")
            for entry in entries:
                video = benchmark.directory / entry["video"]
                print(f"{entry['model']}/{entry['topic']}\t{entry['status']}\t{video.resolve()}")
            benchmark.refresh()
        elif args.command == "verify":
            problems = benchmark.verify(args.model, args.topic)
            for problem in problems:
                print(problem, file=sys.stderr)
            if problems:
                return 1
            print("All benchmark artifacts match their manifests.")
        elif args.command == "refresh":
            print(benchmark.refresh())
        return 0
    except (BenchmarkError, OSError, KeyError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2


class BenchmarkTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        (self.root / "input.usdc").write_bytes(b"asset")
        directory = self.root / "benchmark"
        directory.mkdir()
        write_json(directory / "config.json", {
            "schema": 1, "models": [{"id": "model-a"}], "topics": [{"id": "walk", "prompt": "Walk.", "asset": "input.usdc"}],
            "render": {"command": [sys.executable, "-c", "from pathlib import Path; import sys; Path(sys.argv[1]).write_bytes(b'video')", "{video}"]},
        })
        self.benchmark = Benchmark(self.root)
        self.benchmark.create("model-a", "walk")
        slot_source = self.benchmark.slot("model-a", "walk") / "source"
        write_json(slot_source / "graph.json", {"times": {}, "nodes": []})
        recipe = {"schema": 1, "command": ["echo", "built"]}
        write_json(slot_source / "build.json", recipe)

    def test_run_publishes_and_verifies(self):
        video = self.benchmark.run("model-a", "walk")
        self.assertEqual(video.read_bytes(), b"video")
        self.assertEqual(self.benchmark.verify(), [])
        index = self.benchmark.refresh()
        self.assertEqual(load_json(index)["entries"][0]["status"], "complete")
        self.assertTrue((self.benchmark.directory / "index.html").is_file())

    def test_topic_without_asset(self):
        config_file = self.benchmark.directory / "config.json"
        config = load_json(config_file)
        config["topics"].append({"id": "free", "prompt": "Free."})
        write_json(config_file, config)
        benchmark = Benchmark(self.root)
        self.assertIsNone(benchmark.asset("free"))
        source = benchmark.create("model-a", "free")
        write_json(source / "graph.json", {"times": {}, "nodes": []})
        write_json(source / "build.json", {"schema": 1, "command": ["echo", "built"]})
        video = benchmark.run("model-a", "free")
        self.assertEqual(video.read_bytes(), b"video")
        self.assertNotIn("input_asset", load_json(benchmark.slot("model-a", "free") / "result.json"))
        write_json(source / "build.json", {"schema": 1, "command": ["echo", "{asset}"]})
        with self.assertRaises(BenchmarkError):
            benchmark.run("model-a", "free")

    def test_submitted_video_is_published_with_rendered_comparison(self):
        slot = self.benchmark.slot("model-a", "walk")
        (slot / "video").mkdir(parents=True, exist_ok=True)
        (slot / "video" / LATEST_VIDEO).write_bytes(b"submitted")
        video = self.benchmark.run("model-a", "walk", use_submitted_video=True)
        self.assertEqual(video.read_bytes(), b"submitted")
        self.assertEqual((slot / "video" / "rendered.mp4").read_bytes(), b"video")
        manifest = load_json(slot / "result.json")
        self.assertTrue(manifest["submitted_video"])
        self.assertEqual(manifest["video"]["bytes"], len(b"submitted"))
        self.assertIn("rendered_video", manifest)

    def test_render_reads_the_graph_from_the_source(self):
        source = self.benchmark.slot("model-a", "walk") / "source"
        (source / "graph.json").write_bytes(b"graph")
        self.benchmark.config["render"] = {
            "command": [sys.executable, "-c", "from pathlib import Path; import sys; Path(sys.argv[1]).write_bytes(Path(sys.argv[2]).read_bytes())", "{video}", "{graph}"]
        }
        video = self.benchmark.run("model-a", "walk")
        self.assertEqual(video.read_bytes(), b"graph")

    def test_a_source_without_a_graph_is_not_rendered(self):
        (self.benchmark.slot("model-a", "walk") / "source" / "graph.json").unlink()
        with self.assertRaises(BenchmarkError) as caught:
            self.benchmark.run("model-a", "walk")
        self.assertIn("graph.json", str(caught.exception))

    def test_failed_build_keeps_previous_result(self):
        self.benchmark.run("model-a", "walk")
        before = self.benchmark.entries()[0]["video_sha256"]
        build_file = self.benchmark.slot("model-a", "walk") / "source" / "build.json"
        original_recipe = build_file.read_bytes()
        recipe = {"schema": 1, "command": [sys.executable, "-c", "raise SystemExit(7)"]}
        write_json(build_file, recipe)
        with self.assertRaises(BenchmarkError):
            self.benchmark.run("model-a", "walk")
        self.assertEqual(self.benchmark.entries()[0]["video_sha256"], before)
        # The author's pending edit is not published by a failed run.
        build_file.write_bytes(original_recipe)
        self.assertEqual(self.benchmark.verify(), [])

    def test_verify_detects_tampering(self):
        self.benchmark.run("model-a", "walk")
        video = self.benchmark.slot("model-a", "walk") / "video" / LATEST_VIDEO
        video.write_bytes(b"changed")
        self.assertTrue(any("video hash" in problem for problem in self.benchmark.verify()))

    def test_adopt_copies_source_and_video(self):
        source = self.root / "answer"
        source.mkdir()
        (source / "graph.json").write_text("{}")
        video = self.root / "old.mp4"
        video.write_bytes(b"video")
        adopted = self.benchmark.adopt("model-a", "walk", source, video)
        self.assertEqual(adopted.read_bytes(), b"video")
        self.assertEqual(self.benchmark.entries()[0]["status"], "imported")

    def test_docker_command_is_isolated(self):
        staging = self.root / "staging"
        source = staging / "source"
        (staging / "input").mkdir(parents=True)
        source.mkdir()
        (staging / "input" / "asset.usdc").write_bytes(b"asset")
        executor = {"type": "docker", "image": "benchmark:test"}
        command = self.benchmark._docker_command(["cargo", "build"], source, executor, staging, source)
        self.assertIn("--network", command)
        self.assertEqual(command[command.index("--network") + 1], "none")
        self.assertIn("--read-only", command)
        self.assertEqual(command[command.index("--workdir") + 1], "/workspace/agent-animation")
        self.assertTrue(any("target=/run/source,readonly" in arg for arg in command))
        self.assertTrue(any("target=/input/asset.usdc,readonly" in arg for arg in command))
        # Only the daemon binary is shared with the container, not the whole
        # build directory it sits in.
        self.assertTrue(
            any("target=/opt/animation-tools/agent-animation-daemon,readonly" in arg for arg in command)
        )
        self.assertFalse(any("target=/opt/animation-tools,readonly" in arg for arg in command))
        self.assertEqual(command[-3:], ["/usr/local/bin/benchmark-run", "cargo", "build"])

    def test_authoring_prepare_seeds_a_source_slot(self):
        import isolated_authoring

        config_file = self.benchmark.directory / "config.json"
        config = load_json(config_file)
        config["harness"] = {
            "workspace": "remote://peer//tmp/base",
            "authoring_isolation": {"enabled": True, "runner_payload": "/tmp/payload"},
        }
        write_json(config_file, config)
        benchmark = Benchmark(self.root)
        captured = {}
        original = isolated_authoring._ssh
        isolated_authoring._ssh = (
            lambda machine, script, timeout=180: captured.setdefault("script", script)
        )
        self.addCleanup(setattr, isolated_authoring, "_ssh", original)
        state = isolated_authoring.prepare(benchmark, "model-a", "walk", "run-1")
        script = captured["script"]
        # A slot with no source of its own, or only a recipe from the removed
        # command-line tool, starts from the default recipe instead of failing.
        self.assertIn('base64 -d > "$source/build.json"', script)
        self.assertIn('base64 -d > "$source/README.md"', script)
        self.assertIn("agent-animation-tool", script)
        # The runner is copied into its own directory, not into a glued path.
        self.assertIn("\nmkdir -p " + state["runner_bin"] + "\ncp ", script)
        self.assertEqual(state["source"], state["root"] + "/source")

    def test_names_and_placeholders_are_validated(self):
        with self.assertRaises(BenchmarkError):
            name("../escape", "model")
        with self.assertRaises(BenchmarkError):
            self.benchmark.expand(["echo {unknown}"], {})


if __name__ == "__main__":
    if "--test" in sys.argv:
        unittest.main(argv=[sys.argv[0]])
    else:
        raise SystemExit(main())
