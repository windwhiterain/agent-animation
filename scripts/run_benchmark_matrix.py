#!/usr/bin/env python3
"""Run the model x topic benchmark matrix through gongga sessions.

A model session only authors source. After it becomes idle, this runner invokes
animation_benchmark.py with the Docker executor and records the matrix outcome.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import time
from urllib.parse import urlparse

from animation_benchmark import Benchmark, BenchmarkError, write_json
import isolated_authoring


def gongga_client():
    home = Path(os.environ.get("GONGGA_HOME", str(Path.home() / ".gongga")))
    candidates = [
        home / "ship" / "skills" / "gongga",
        home / "ship" / "skills" / "harness-python",
    ]
    for library in candidates:
        if (library / "gongga.py").is_file():
            sys.path.insert(0, str(library))
            import gongga
            return gongga
    raise BenchmarkError(
        "gongga Python client not found under "
        + " or ".join(str(path) for path in candidates)
    )


def connect_gongga(gongga):
    home = Path(os.environ.get("GONGGA_HOME", str(Path.home() / ".gongga")))
    endpoint = key = None
    try:
        endpoint = (home / "server.http").read_text(encoding="utf-8").strip() or None
    except OSError:
        pass
    try:
        key = (home / "server.key").read_text(encoding="utf-8").strip() or None
    except OSError:
        pass
    if endpoint:
        return gongga.connect(endpoint=endpoint, key=key)
    return gongga.connect()


def notify_session(session: str | None, text: str) -> None:
    """Send a completion/failure message to the calling gongga session."""
    if not session:
        return
    try:
        gongga = gongga_client()
        server = connect_gongga(gongga)
        server.send_message(session=session, message=text).raise_for_status()
        server.close()
    except Exception as error:
        print(f"notification failed: {error}", file=sys.stderr, flush=True)


def sync_slot(benchmark: Benchmark, model: str, topic: str, workspace: str) -> None:
    machine, path = remote_parts(workspace)
    if not machine:
        benchmark.refresh()
        return
    local = benchmark.slot(model, topic)
    remote = f"{path}/benchmark/models/{model}/topics/{topic}"
    if local.exists():
        shutil.rmtree(local)
    local.mkdir(parents=True, exist_ok=True)
    for item in ("source", "video"):
        subprocess.run(["scp", "-q", "-r", f"{machine}:{remote}/{item}", str(local / item)], check=True)
    subprocess.run(["scp", "-q", f"{machine}:{remote}/result.json", str(local / "result.json")], check=True)
    benchmark.refresh()


def session_rows(server, prefix: str) -> list[dict]:
    reply = server.ls_session(path=prefix)
    reply.raise_for_status()
    return json.loads(reply.message)


def remote_parts(workspace: str) -> tuple[str | None, str]:
    if workspace.startswith("remote://"):
        parsed = urlparse(workspace)
        if not parsed.netloc or not parsed.path:
            raise BenchmarkError(f"invalid remote workspace: {workspace}")
        return parsed.netloc, "/" + parsed.path.lstrip("/")
    return None, workspace


def benchmark_command(benchmark: Benchmark, model: str, topic: str) -> tuple[list[str], str, str | None]:
    harness = benchmark.config.get("harness", {})
    workspace = harness.get("workspace", str(benchmark.workspace))
    machine, path = remote_parts(workspace)
    executor = harness.get("executor", "host")
    arguments = [
        sys.executable if not machine else "python3",
        "scripts/animation_benchmark.py",
    ]
    if executor != "host":
        arguments.extend(["--executor", executor])
    arguments.extend(["run", "--use-submitted-video", "--model", model, "--topic", topic])
    cwd = Path(path) if not machine else None
    if machine:
        script = "cd " + shlex.quote(path) + " && " + shlex.join(arguments) + "\n"
        return ["ssh", "-o", "BatchMode=yes", machine, "bash", "-s"], "", script
    return arguments, str(cwd), None


def storyboard_reference(benchmark: Benchmark, topic: str, session_cwd: str | None) -> str | None:
    relative_path = benchmark.topics[topic].get("storyboard")
    if not relative_path:
        return None
    root = session_cwd or str(benchmark.workspace)
    suffix = "/benchmark/" + relative_path.lstrip("/")
    if root.startswith("remote://"):
        return root.rstrip("/") + suffix
    return "remote://local/" + Path(root).resolve().as_posix().rstrip("/") + suffix


def render_hint(benchmark: Benchmark, model: str, topic: str, video_path: str) -> str:
    graph = f"benchmark/models/{model}/topics/{topic}/source/graph.json"
    command = benchmark.render_command(model, topic, Path(graph), Path(video_path))
    text = shlex.join(command)
    for key, value in {
        "{workspace}": "/workspace",
        "{root}": "/workspace",
        "{python}": "python3",
        "{animation_cli}": "python/agent_animation_cli.py",
        "{graph}": graph,
        "{asset}": "<asset>",
        "{video}": video_path,
        "{model}": model,
        "{topic}": topic,
        "{run}": "<run>",
    }.items():
        text = text.replace(key, value)
    return text


def render_prompt(template: str, benchmark: Benchmark, model: str, topic: str,
                  session_cwd: str | None = None) -> str:
    source = Path("benchmark") / "models" / model / "topics" / topic / "source"
    video_path = f"benchmark/models/{model}/topics/{topic}/video/animation.mp4"
    asset = benchmark.topics[topic].get("asset") or "choose from the library's character assets"
    values = {
        "model": model,
        "topic": topic,
        "task": benchmark.topics[topic]["prompt"],
        "source": source.as_posix(),
        "video_path": video_path,
        "render": render_hint(benchmark, model, topic, video_path),
        "asset": asset,
        "workspace": str(benchmark.workspace),
        "work": "{work}",
        "video": "{video}",
        "root": "{root}",
        "run": "{run}",
    }
    result = template
    for key, value in values.items():
        result = result.replace("{" + key + "}", value)
    storyboard = storyboard_reference(benchmark, topic, session_cwd)
    if storyboard:
        result += f"\n\nStoryboard image: @multimodal({storyboard})\n"
    return result


def plan(benchmark: Benchmark, model: str | None, topic: str | None) -> list[tuple[str, str]]:
    pairs = []
    for model_id, entry in benchmark.models.items():
        if model and model_id != model:
            continue
        if not entry.get("model"):
            continue
        for topic_id in benchmark.topics:
            if topic and topic_id != topic:
                continue
            pairs.append((model_id, topic_id))
    if not pairs:
        raise BenchmarkError("no runnable model/topic pairs; add a provider/model to the model registry")
    return pairs


def run_pair(gongga, benchmark: Benchmark, template: str, model: str, topic: str,
             run_id: str, timeout: int, keep_session: bool) -> dict:
    harness = benchmark.config.get("harness", {})
    model_config = benchmark.models[model]
    workspace = harness.get("workspace", str(benchmark.workspace))
    prefix = harness.get("session_prefix", "agent-animation/benchmark/matrix").rstrip("/")
    session = f"{prefix}/{run_id}/{model}/{topic}"
    result = {
        "model": model, "topic": topic, "session": session,
        "status": "starting", "started_at": dt.datetime.now(dt.timezone.utc).isoformat(),
    }
    isolation = {}
    remote_added = False
    server = connect_gongga(gongga)
    config = {
        "model_config": {
            "model": model_config["model"],
            "thinking": model_config.get("thinking", "high"),
        },
        "workspace": {"cwd": workspace},
    }
    try:
        if harness.get("authoring_isolation", {}).get("enabled"):
            isolation = isolated_authoring.prepare(benchmark, model, topic, run_id)
            if not isolation.get("host_runner_swap"):
                isolated_authoring.add_remote(isolation, server)
                remote_added = True
                server.update_remotes().raise_for_status()
            workspace = isolation["session_cwd"]
            config["workspace"]["cwd"] = workspace
            # harness_control stays on: the PTC skill refuses run_code without
            # it, and the candidate authoring a graph in Python is the point.
            result["authoring_container"] = isolation
        prompt = render_prompt(template, benchmark, model, topic, workspace)
        server.new_session(id=session, config=config).raise_for_status()
        server.send_message(session=session, message=prompt).raise_for_status()
        result["status"] = "authoring"
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            try:
                rows = session_rows(server, session)
            except Exception:
                try:
                    server.close()
                except Exception:
                    pass
                try:
                    server = connect_gongga(gongga)
                except Exception:
                    time.sleep(2)
                    continue
                time.sleep(2)
                continue
            row = next((row for row in rows if row["name"] == session), None)
            if row and row.get("status") == "Idle":
                break
            time.sleep(5)
        else:
            server.interrupt_session(id=session)
            raise BenchmarkError(f"model session timed out after {timeout}s")
        result["authoring_finished_at"] = dt.datetime.now(dt.timezone.utc).isoformat()
        isolated_authoring.collect(benchmark, isolation, model, topic)
        copies = isolated_authoring.reference_copies(benchmark, isolation, model, topic)
        if copies:
            result["status"] = "invalid_reference_copy"
            result["reference_copies"] = copies
            raise BenchmarkError(f"source exactly matches repository reference code: {copies}")
        result["status"] = "building"
        command, cwd, remote_script = benchmark_command(benchmark, model, topic)
        result["benchmark_command"] = command
        log = benchmark.directory / "runs" / f"matrix-{run_id}-{model}-{topic}.log"
        log.parent.mkdir(parents=True, exist_ok=True)
        with log.open("w", encoding="utf-8", newline="\n") as stream:
            completed = subprocess.run(command, cwd=cwd or None,
                                       input=remote_script.encode("utf-8") if remote_script else None,
                                       stdout=stream, stderr=subprocess.STDOUT, check=False)
        result["benchmark_exit"] = completed.returncode
        result["log"] = str(log)
        if completed.returncode:
            raise BenchmarkError(f"benchmark command exited {completed.returncode}; see {log}")
        result["status"] = "complete"
        result["video"] = str(benchmark.slot(model, topic) / "video" / "animation.mp4")
        try:
            sync_slot(benchmark, model, topic,
                      harness.get("workspace", str(benchmark.workspace)))
        except Exception as error:
            result["sync_error"] = str(error)
    except Exception as error:
        if result.get("status") != "invalid_reference_copy":
            result["status"] = "failed"
        result["error"] = str(error)
    finally:
        result["finished_at"] = dt.datetime.now(dt.timezone.utc).isoformat()
        # Candidate sessions are never deleted here: a timeout interrupts the
        # turn but keeps the session and its trajectory for inspection.
        if remote_added:
            try:
                isolated_authoring.remove_remote(isolation, server)
                server.update_remotes().raise_for_status()
            except Exception:
                pass
        if isolation and result.get("status") != "complete":
            try:
                result["partial_source"] = isolated_authoring.preserve_source(
                    isolation, f"{run_id}-{model}-{topic}-partial"
                )
            except Exception as error:
                result["preserve_error"] = str(error)
        try:
            isolated_authoring.cleanup(isolation)
        except Exception as error:
            result["cleanup_error"] = str(error)
        try:
            server.close()
        except Exception:
            pass
    return result


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--config", type=Path)
    parser.add_argument("--model")
    parser.add_argument("--topic")
    parser.add_argument("--timeout", type=int, help="seconds allowed for each model authoring session")
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--keep-sessions", action="store_true")
    parser.add_argument("--notify-session", default=os.environ.get("GONGGA_SESSION"),
                        help="gongga session to notify when the matrix finishes")
    args = parser.parse_args(argv)
    if not args.dry_run and not args.notify_session:
        parser.error("--notify-session is required (GONGGA_SESSION is not set)")
    run_id: str | None = None
    try:
        benchmark = Benchmark(args.root, args.config)
        pairs = plan(benchmark, args.model, args.topic)
        harness = benchmark.config.get("harness", {})
        timeout = args.timeout or int(harness.get("timeout_seconds", 1800))
        run_id = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%S")
        template = (benchmark.directory / "HARNESS_PROMPT.md").read_text(encoding="utf-8")
        if args.dry_run:
            for model, topic in pairs:
                command, cwd, remote_script = benchmark_command(benchmark, model, topic)
                print(f"{model}/{topic}\n  session: {harness.get('session_prefix', 'agent-animation/benchmark/matrix')}/{run_id}/{model}/{topic}")
                print(f"  workspace: {harness.get('workspace', str(benchmark.workspace))}")
                if harness.get("authoring_isolation", {}).get("enabled"):
                    print("  authoring: dedicated container + sanitized read-only checkout + private source mount")
                print(f"  benchmark: {shlex.join(command)} (cwd={cwd})")
                if remote_script:
                    print(f"  remote script: {remote_script.strip()}")
            return 0
        gongga = gongga_client()
        results = []
        for model, topic in pairs:
            print(f"=== {model}/{topic} ===", flush=True)
            result = run_pair(gongga, benchmark, template, model, topic, run_id,
                              timeout, args.keep_sessions)
            results.append(result)
            print(f"{result['status']}: {result.get('video', result.get('error', ''))}", flush=True)
        report = benchmark.directory / "runs" / f"matrix-{run_id}.json"
        write_json(report, {"run_id": run_id, "results": results})
        print(f"Matrix report: {report}")
        summary = ", ".join(
            f"{item['model']}/{item['topic']}: {item['status']}"
            + (f" ({item['error']})" if item.get("error") else "")
            for item in results
        )
        notify_session(args.notify_session,
                       f"Animation benchmark matrix {run_id} finished: {summary}\nReport: {report}")
        return 0 if all(result["status"] == "complete" for result in results) else 1
    except (BenchmarkError, OSError, KeyError, ImportError) as error:
        print(f"error: {error}", file=sys.stderr)
        notify_session(args.notify_session,
                       f"Animation benchmark matrix {run_id or 'unknown'} failed: {error}")
        return 2

if __name__ == "__main__":
    raise SystemExit(main())
