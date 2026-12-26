#!/usr/bin/env python3
"""Build the Linux agent-animation-daemon binary on the host with Docker.

The runtime benchmark image carries only the OS/runtime; the daemon binary and
the repository are shared host files mounted read-only into containers. This
script compiles the daemon in the separate builder image, with the source and
Cargo cache mounted from the host, and leaves the executable at:

    <workspace>/target/release/agent-animation-daemon

which every runtime container mounts as /opt/animation-tools/agent-animation-daemon.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import shutil
import subprocess
import sys

DEFAULT_IMAGE = "animation-benchmark-builder:2026-12-22"
CRATES_CONFIG = """[source.crates-io]
replace-with = "rsproxy-sparse"

[source.rsproxy-sparse]
registry = "sparse+https://rsproxy.cn/index/"
"""


def repository_root() -> Path:
    return Path(__file__).resolve().parents[1]


def run(command: list[str], capture: bool = False) -> str:
    print("$", " ".join(str(part) for part in command), flush=True)
    completed = subprocess.run(
        [str(part) for part in command],
        capture_output=capture,
        text=True,
    )
    if completed.returncode:
        if capture:
            sys.stderr.write(completed.stdout or "")
            sys.stderr.write(completed.stderr or "")
        raise SystemExit(f"command exited {completed.returncode}")
    return completed.stdout if capture else ""


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workspace", default=str(repository_root()))
    parser.add_argument("--image", default=DEFAULT_IMAGE)
    parser.add_argument("--cargo-cache", default=None)
    parser.add_argument("--target-dir", default=None)
    parser.add_argument("--no-build-image", action="store_true")
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args(argv)

    workspace = Path(args.workspace).resolve()
    siblings = workspace.parent
    cargo_cache = Path(args.cargo_cache) if args.cargo_cache else siblings / "agent-animation-cargo"
    target_dir = Path(args.target_dir) if args.target_dir else workspace / "target"
    context = workspace / "benchmark" / "images"
    dockerfile = context / "Dockerfile.builder"
    if not dockerfile.is_file():
        raise SystemExit(f"missing builder Dockerfile: {dockerfile}")
    if shutil.which("docker") is None:
        raise SystemExit("docker is not on PATH")

    if not args.no_build_image:
        run(["docker", "build", "-f", str(dockerfile), "-t", args.image, str(context)])

    cargo_cache.mkdir(parents=True, exist_ok=True)
    config = cargo_cache / "config.toml"
    if not config.exists():
        config.write_text(CRATES_CONFIG, encoding="utf-8")
    target_dir.mkdir(parents=True, exist_ok=True)

    command = [
        "docker", "run", "--rm",
        "--mount", f"type=bind,source={workspace},target=/workspace/agent-animation,readonly",
        "--mount", f"type=bind,source={target_dir},target=/workspace/agent-animation/target",
        "--mount", f"type=bind,source={cargo_cache},target=/cargo-cache",
        "--env", "CARGO_HOME=/cargo-cache",
        "--env", "CARGO_TARGET_DIR=/workspace/agent-animation/target",
        "--env", "CARGO_NET_OFFLINE=true" if args.offline else "CARGO_NET_OFFLINE=false",
        "--workdir", "/workspace/agent-animation",
    ]
    for sibling in ("agent-editor", "agent-renderer", "Rusd"):
        path = siblings / sibling
        if path.is_dir():
            command += [
                "--mount",
                f"type=bind,source={path},target=/workspace/{sibling},readonly",
            ]
    command += [
        args.image,
        "cargo", "build", "--release", "--locked", "-p", "agent-animation-daemon",
    ]
    run(command)

    binary = target_dir / "release" / "agent-animation-daemon"
    if not binary.is_file():
        raise SystemExit(f"cargo finished but {binary} is missing")
    size = binary.stat().st_size
    print(f"built {binary} ({size} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
