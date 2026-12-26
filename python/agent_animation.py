"""Client for the agent-animation daemon.

The animation engine is a long-lived process (``agent-animation-daemon``) that
owns USD scenes, animation graphs, GPU resources and the renderer. This module
speaks its JSON-line protocol and turns the command catalog it publishes into
methods, the way an agent-renderer or gongga client does::

    import agent_animation
    client = agent_animation.connect()            # starts the daemon if needed
    description = client.describe(asset="examples/HumanFemale.static.usdc").data
    client.render_still(asset="baked.usdc", out="shot.png", time=48)

``connect()`` reads the rendezvous file (``$AGENT_ANIMATION_RENDEZVOUS`` or
``<tempdir>/agent-animation-daemon.json``) and, when no daemon answers, starts
the prebuilt ``agent-animation-daemon`` binary on demand. The same client is
used by the ``animation`` skill and by the thin command shim
``agent_animation_cli.py``; there is no separate command-line implementation.

A graph argument — ``run_graph``, ``layers``, ``paths`` — is a path, JSON text
or a JSON object; ``python/agent_animation_graph.py`` holds the vocabulary the
object's fields are written in (anchors, tracks, mix cuts, targets) and the
helpers over the document itself, so a graph written in Python is that plain
dict and goes in where a path would. ``run_graph``, ``layers`` and ``paths``
also take ``node``: the id of the node to read the graph only as far as.
"""

from __future__ import annotations

import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any

PROTOCOL = 1
DEFAULT_TIMEOUT = 600.0
STARTUP_TIMEOUT = 30.0

__all__ = [
    "PROTOCOL",
    "AnimationError",
    "Unreachable",
    "Reply",
    "Client",
    "connect",
    "rendezvous_path",
    "daemon_binary",
]


class AnimationError(RuntimeError):
    """The daemon answered, and the answer was no."""

    def __init__(self, message: str, reply: "Reply | None" = None):
        super().__init__(message)
        self.reply = reply


class Unreachable(AnimationError):
    """No daemon answered and one could not be started."""


class Reply:
    """What one command answered: ``ok``, the message, and any data it carried."""

    def __init__(self, ok: bool, message: str, data: Any = None):
        self.ok = ok
        self.message = message
        self.data = data

    def __bool__(self) -> bool:
        return self.ok

    def __str__(self) -> str:
        return self.message

    def __repr__(self) -> str:
        return f"Reply(ok={self.ok}, message={self.message!r})"

    def raise_for_status(self) -> "Reply":
        if not self.ok:
            raise AnimationError(self.message, self)
        return self


class Client:
    """One connection to the animation daemon: a greeting, then commands by name."""

    def __init__(self, endpoint: str, timeout: float = DEFAULT_TIMEOUT):
        self.endpoint = endpoint
        self.timeout = timeout
        self.catalog: list[dict[str, Any]] = []
        self._greeted = False

    def connect(self) -> "Client":
        if self._greeted:
            return self
        reply = self.call("hello")
        if not reply.ok:
            raise AnimationError(reply.message, reply)
        data = reply.data or {}
        if isinstance(data.get("commands"), list):
            self.catalog = data["commands"]
        self._greeted = True
        return self

    def close(self) -> None:
        self._greeted = False

    def __enter__(self) -> "Client":
        return self.connect()

    def __exit__(self, *_: Any) -> None:
        self.close()

    def call(self, command: str, /, **arguments: Any) -> Reply:
        """Ask for one command and answer with its ``Reply``, refused or not."""
        if not isinstance(command, str) or not command:
            raise ValueError("a command name must be a non-empty string")
        payload = {"name": command, "args": arguments}
        host, port = _split_endpoint(self.endpoint)
        try:
            with socket.create_connection((host, port), timeout=self.timeout) as stream:
                stream.sendall(
                    json.dumps(payload, separators=(",", ":")).encode("utf-8") + b"\n"
                )
                with stream.makefile("rb") as reader:
                    line = reader.readline()
        except OSError as unreachable:
            self._greeted = False
            raise Unreachable(f"{self.endpoint} did not answer: {unreachable}") from None
        if not line:
            self._greeted = False
            raise Unreachable(f"{self.endpoint} closed without a response")
        try:
            response = json.loads(line.decode("utf-8"))
        except (UnicodeDecodeError, ValueError) as malformed:
            raise AnimationError(f"{self.endpoint} returned malformed JSON: {malformed}") from None
        if not isinstance(response, dict):
            raise AnimationError(f"{self.endpoint} returned no JSON object")
        return Reply(
            bool(response.get("ok", False)),
            str(response.get("message", "")),
            response.get("data"),
        )

    def __getattr__(self, name: str) -> Any:
        if name.startswith("_"):
            raise AttributeError(name)
        if self._greeted and name not in {row.get("name") for row in self.catalog}:
            published = ", ".join(str(row.get("name")) for row in self.catalog)
            raise AttributeError(
                f"this daemon publishes no {name!r}; it publishes: {published}"
            )

        def command(**arguments: Any) -> Reply:
            return self.call(name, **arguments).raise_for_status()

        command.__name__ = name
        command.__doc__ = next(
            (row.get("description") for row in self.catalog if row.get("name") == name),
            None,
        )
        return command


def _split_endpoint(endpoint: str) -> tuple[str, int]:
    host, separator, port = endpoint.rpartition(":")
    if not separator or not host:
        raise AnimationError(f"endpoint is not host:port: {endpoint!r}")
    try:
        return host.strip("[]"), int(port)
    except ValueError:
        raise AnimationError(f"endpoint is not host:port: {endpoint!r}") from None


def rendezvous_path(path: str | os.PathLike[str] | None = None) -> Path:
    if path is not None:
        return Path(path)
    environment = os.environ.get("AGENT_ANIMATION_RENDEZVOUS")
    if environment:
        return Path(environment)
    return Path(tempfile.gettempdir()) / "agent-animation-daemon.json"


def daemon_binary() -> str | None:
    """The prebuilt daemon executable, or None when nothing names one."""
    override = os.environ.get("AGENT_ANIMATION_DAEMON")
    if override:
        return override
    suffix = ".exe" if os.name == "nt" else ""
    name = "agent-animation-daemon" + suffix
    roots: list[Path] = []
    for variable in ("AGENT_ANIMATION_TARGET_DIR", "CARGO_TARGET_DIR"):
        value = os.environ.get(variable)
        if value:
            roots.append(Path(value))
    here = Path(__file__).resolve()
    # The module lives at <repo>/python/agent_animation.py.
    repo = here.parents[1] if len(here.parents) > 1 else here.parent
    roots += [repo / "target", repo / ".dev" / "target"]
    candidates: list[Path] = []
    for root in roots:
        candidates.append(root / "release" / name)
    candidates.append(Path("/opt/target/release") / name)
    for candidate in candidates:
        if candidate.is_file():
            return str(candidate)
    found = shutil.which("agent-animation-daemon")
    return found


def _read_endpoint(path: Path) -> str | None:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    endpoint = data.get("endpoint") if isinstance(data, dict) else None
    return endpoint if isinstance(endpoint, str) else None


def _repo_root() -> Path:
    here = Path(__file__).resolve()
    return here.parents[1] if len(here.parents) > 1 else Path.cwd()


def _start_daemon(path: Path, binary: str) -> subprocess.Popen:
    path.parent.mkdir(parents=True, exist_ok=True)
    log_path = path.with_suffix(".log")
    log = open(log_path, "ab", buffering=0)
    arguments = [binary, "--rendezvous", str(path), "--bind", "127.0.0.1:0"]
    workspace = _repo_root()
    if workspace.is_dir():
        arguments += ["--workspace", str(workspace)]
    options: dict[str, Any] = {
        "stdin": subprocess.DEVNULL,
        "stdout": log,
        "stderr": subprocess.STDOUT,
        "cwd": str(workspace) if workspace.is_dir() else os.getcwd(),
    }
    if os.name == "nt":
        options["creationflags"] = (
            getattr(subprocess, "DETACHED_PROCESS", 0)
            | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
        )
    else:
        options["start_new_session"] = True
    try:
        return subprocess.Popen(arguments, **options)
    except OSError as error:
        raise Unreachable(f"could not start {binary}: {error}") from None


def connect(
    rendezvous: str | os.PathLike[str] | None = None,
    endpoint: str | None = None,
    auto_start: bool = True,
    timeout: float = DEFAULT_TIMEOUT,
    startup_timeout: float = STARTUP_TIMEOUT,
) -> Client:
    """Connect to the animation daemon, starting it when needed."""
    if endpoint is None and os.environ.get("AGENT_ANIMATION_ENDPOINT"):
        endpoint = os.environ["AGENT_ANIMATION_ENDPOINT"]
    path = rendezvous_path(rendezvous)
    if endpoint:
        client = Client(endpoint, timeout)
        try:
            return client.connect()
        except (Unreachable, AnimationError):
            if not auto_start:
                raise
    elif path.is_file():
        existing = _read_endpoint(path)
        if existing:
            client = Client(existing, timeout)
            try:
                return client.connect()
            except (Unreachable, AnimationError):
                # A stale rendezvous file from a dead daemon.
                if not auto_start:
                    raise
                try:
                    path.unlink()
                except OSError:
                    pass
    if not auto_start:
        raise Unreachable(f"no animation daemon at {path}")
    binary = daemon_binary()
    if not binary:
        raise Unreachable(
            "no agent-animation-daemon binary found; build it with "
            "`cargo build --release -p agent-animation-daemon` or set "
            "AGENT_ANIMATION_DAEMON"
        )
    process = _start_daemon(path, binary)
    deadline = time.monotonic() + startup_timeout
    last_error: Exception | None = None
    while time.monotonic() < deadline:
        if process.poll() is not None:
            log_path = path.with_suffix(".log")
            tail = ""
            try:
                tail = log_path.read_text(encoding="utf-8", errors="replace")[-2000:]
            except OSError:
                pass
            raise Unreachable(
                f"agent-animation-daemon exited with {process.returncode} before listening"
                + (f":\n{tail}" if tail else "")
            )
        endpoint_now = _read_endpoint(path)
        if endpoint_now:
            client = Client(endpoint_now, timeout)
            try:
                return client.connect()
            except (Unreachable, AnimationError) as error:
                last_error = error
        time.sleep(0.05)
    raise Unreachable(
        f"agent-animation-daemon did not answer within {startup_timeout}s"
        + (f": {last_error}" if last_error else "")
    )


def main(argv: list[str] | None = None) -> int:
    """Convenience module entry: print the connected daemon's command catalog."""
    arguments = list(sys.argv[1:] if argv is None else argv)
    path = arguments[0] if arguments else None
    client = connect(rendezvous=path)
    for row in client.catalog:
        print(f"{row.get('name')}: {row.get('description', '')}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
