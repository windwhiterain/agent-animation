"""Agent-facing control plane for the animation benchmark.

The functions here never wait for a model authoring session or a Docker build.
`start` launches the matrix runner in the background and returns a run id; the
agent can inspect it with `status`, `logs`, and `verify`, and stop it with `stop`.
"""

from __future__ import annotations

import datetime as dt
import json
import os
from pathlib import Path as _Path
import shlex
import signal
import subprocess
import sys
from urllib.parse import urlparse as _urlparse

def _repository_root() -> _Path:
    """The checkout this skill works in.

    The skill is used where it lives (``.agents/skills/animation-benchmark``
    inside the checkout) or as a copy a harness made in its own skill set;
    either way the checkout is found by its files — the benchmark config and the
    crate workspace — looking from this file out, then from the working
    directory out.
    """
    here = _Path(__file__).resolve()
    working = _Path.cwd().resolve()
    for parent in (*here.parents, working, *working.parents):
        if (parent / "benchmark" / "config.json").is_file() and (parent / "Cargo.toml").is_file():
            return parent
    return here.parents[3] if len(here.parents) > 3 else here.parent


_ROOT = _repository_root()
_STATE = _ROOT / "benchmark" / "runs" / "plugin"

def _config() -> dict:
    return json.loads((_ROOT / "benchmark" / "config.json").read_text(encoding="utf-8"))


def _remote() -> tuple[str | None, str]:
    workspace = _config().get("harness", {}).get("workspace", str(_ROOT))
    if not workspace.startswith("remote://"):
        return None, workspace
    parsed = _urlparse(workspace)
    if not parsed.netloc or not parsed.path:
        raise ValueError(f"invalid remote workspace: {workspace}")
    return parsed.netloc, "/" + parsed.path.lstrip("/")


def _run(command: list[str], cwd: Path | None = None, timeout: int = 30,
         input_text: str | None = None) -> str:
    completed = subprocess.run(command, cwd=cwd,
                               input=input_text.encode("utf-8") if input_text is not None else None,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                               timeout=timeout, check=False)
    output = completed.stdout.decode("utf-8", errors="replace")
    if completed.returncode:
        raise RuntimeError(f"command exited {completed.returncode}: {output.strip()}")
    return output


def _remote_script(script: str, timeout: int = 30) -> str:
    machine, path = _remote()
    if not machine:
        return _run([sys.executable, str(_ROOT / "scripts" / script)], cwd=_ROOT, timeout=timeout)
    command = "cd " + shlex.quote(path) + " && python3 scripts/" + shlex.quote(script) + "\n"
    return _run(["ssh", "-o", "BatchMode=yes", machine, "bash", "-s"], input_text=command, timeout=timeout)


def _benchmark(arguments: list[str], timeout: int = 3600) -> str:
    machine, path = _remote()
    if machine:
        command = "cd " + shlex.quote(path) + " && python3 scripts/animation_benchmark.py " + shlex.join(arguments) + "\n"
        return _run(["ssh", "-o", "BatchMode=yes", machine, "bash", "-s"],
                    input_text=command, timeout=timeout)
    return _run([sys.executable, str(_ROOT / "scripts" / "animation_benchmark.py"), *arguments],
                cwd=_ROOT, timeout=timeout)


def _pair_args(model: str | None, topic: str | None) -> list[str]:
    args = []
    if model:
        args.extend(["--model", model])
    if topic:
        args.extend(["--topic", topic])
    return args


def plan(model: str | None = None, topic: str | None = None) -> dict:
    """Preview the model x topic matrix without starting a model session."""
    command = [sys.executable, str(_ROOT / "scripts" / "run_benchmark_matrix.py"), "--dry-run"]
    command.extend(_pair_args(model, topic))
    return {"output": _run(command, cwd=_ROOT)}


def status(model: str | None = None, topic: str | None = None) -> dict:
    """Return the latest published benchmark videos and their status."""
    args = _pair_args(model, topic)
    suffix = " " + shlex.join(args) if args else ""
    machine, path = _remote()
    if machine:
        command = "cd " + shlex.quote(path) + " && python3 scripts/animation_benchmark.py latest" + suffix + "\n"
        output = _run(["ssh", "-o", "BatchMode=yes", machine, "bash", "-s"], input_text=command)
    else:
        output = _run([sys.executable, str(_ROOT / "scripts" / "animation_benchmark.py"), "latest", *args],
                      cwd=_ROOT)
    entries = []
    for line in output.splitlines():
        fields = line.split("\t")
        if len(fields) == 3:
            entries.append({"pair": fields[0], "status": fields[1], "video": fields[2]})
    return {"entries": entries}


def start(model: str | None = None, topic: str | None = None,
          keep_sessions: bool = False, timeout: int | None = None) -> dict:
    """Start the matrix runner in the background and return its run id and log path."""
    run_id = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ")
    notify_session = os.environ.get("GONGGA_SESSION")
    if not notify_session:
        raise RuntimeError("GONGGA_SESSION is not set; the matrix could not report completion")
    _STATE.mkdir(parents=True, exist_ok=True)
    log = _STATE / f"{run_id}.log"
    command = [sys.executable, str(_ROOT / "scripts" / "run_benchmark_matrix.py")]
    command.extend(_pair_args(model, topic))
    command += ["--notify-session", notify_session]
    if keep_sessions:
        command.append("--keep-sessions")
    if timeout is not None:
        command += ["--timeout", str(timeout)]
    kwargs = {}
    if os.name == "nt":
        kwargs["creationflags"] = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0x00000200) | 0x00000008
    else:
        kwargs["start_new_session"] = True
    with log.open("w", encoding="utf-8", newline="\n") as stream:
        process = subprocess.Popen(command, cwd=_ROOT, stdout=stream,
                                   stderr=subprocess.STDOUT, **kwargs)
    state = {
        "run_id": run_id, "pid": process.pid, "command": command,
        "log": str(log), "model": model, "topic": topic,
        "notify_session": notify_session,
        "started_at": dt.datetime.now(dt.timezone.utc).isoformat(),    }
    (_STATE / f"{run_id}.json").write_text(json.dumps(state, indent=2) + "\n", encoding="utf-8")
    return state


def logs(run_id: str | None = None, lines: int = 80) -> str:
    """Read the tail of a background matrix run's log."""
    states = sorted(_STATE.glob("*.json"))
    if run_id:
        path = _STATE / f"{run_id}.json"
    else:
        path = states[-1] if states else None
    if path is None or not path.is_file():
        raise ValueError("no benchmark plugin run found")
    state = json.loads(path.read_text(encoding="utf-8"))
    log = _Path(state["log"])
    if not log.is_file():
        return ""
    content = log.read_text(encoding="utf-8", errors="replace").splitlines()
    return "\n".join(content[-max(1, lines):])


def stop(run_id: str | None = None) -> dict:
    """Stop a background matrix run and its child processes."""
    states = sorted(_STATE.glob("*.json"))
    if run_id:
        path = _STATE / f"{run_id}.json"
    else:
        path = states[-1] if states else None
    if path is None or not path.is_file():
        raise ValueError("no benchmark plugin run found")
    state = json.loads(path.read_text(encoding="utf-8"))
    pid = int(state["pid"])
    if os.name == "nt":
        subprocess.run(["taskkill", "/PID", str(pid), "/T", "/F"], check=False,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    else:
        try:
            os.killpg(pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
    return {"run_id": state["run_id"], "pid": pid, "stopped": True}


def new(model: str, topic: str, force: bool = False) -> dict:
    """Create the default graph.json source bundle for one model/topic pair."""
    arguments = ["new", "--model", model, "--topic", topic]
    if force:
        arguments.append("--force")
    return {"output": _benchmark(arguments, timeout=180)}


def run(model: str, topic: str, use_submitted_video: bool = False,
        executor: str | None = None) -> dict:
    """Build and render one model/topic pair on the benchmark worker."""
    arguments: list[str] = []
    if executor:
        arguments += ["--executor", executor]
    arguments += ["run", "--model", model, "--topic", topic]
    if use_submitted_video:
        arguments.append("--use-submitted-video")
    return {"output": _benchmark(arguments, timeout=3600)}


def latest(model: str | None = None, topic: str | None = None) -> dict:
    """List the latest published video for each matching model/topic pair."""
    arguments = ["latest", *_pair_args(model, topic)]
    output = _benchmark(arguments, timeout=120)
    entries = []
    for line in output.splitlines():
        fields = line.split("\t")
        if len(fields) == 3:
            entries.append({"pair": fields[0], "status": fields[1], "video": fields[2]})
    return {"entries": entries}


def refresh() -> dict:
    """Regenerate the benchmark gallery index."""
    return {"output": _benchmark(["refresh"], timeout=120)}


def adopt(model: str, topic: str, source: str, video: str) -> dict:
    """Register an existing source directory and video as an imported result."""
    arguments = ["adopt", "--model", model, "--topic", topic,
                 "--source", str(source), "--video", str(video)]
    return {"output": _benchmark(arguments, timeout=300)}


def verify(model: str | None = None, topic: str | None = None) -> dict:
    """Verify published source and video hashes on the benchmark worker."""
    machine, path = _remote()
    args = _pair_args(model, topic)
    command = "cd " + shlex.quote(path) + " && python3 scripts/animation_benchmark.py verify"
    if args:
        command += " " + shlex.join(args)
    command += "\n"
    if machine:
        output = _run(["ssh", "-o", "BatchMode=yes", machine, "bash", "-s"], input_text=command)
    else:
        output = _run([sys.executable, str(_ROOT / "scripts" / "animation_benchmark.py"), "verify", *args],
                      cwd=_ROOT)
    return {"output": output}


# Read-only controls remain available to restricted sessions.
HARNESS_CONTROL = {"plan": False, "status": False, "latest": False, "logs": False, "verify": False}
