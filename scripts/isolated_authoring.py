"""Per-pair authoring containers and gongga remote runners."""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import tempfile

from animation_benchmark import BenchmarkError


def _ssh(machine: str, script: str, timeout: int = 180) -> str:
    completed = subprocess.run(
        ["ssh", "-o", "BatchMode=yes", machine, "bash", "-s"],
        input=script.encode("utf-8"), stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, timeout=timeout, check=False,
    )
    output = completed.stdout.decode("utf-8", errors="replace")
    if completed.returncode:
        raise BenchmarkError(f"remote isolation command exited {completed.returncode}: {output.strip()}")
    return output


def _safe(value: str) -> str:
    return re.sub(r"[^A-Za-z0-9_.-]+", "-", value).strip("-") or "bench"


def _remote_section(name: str) -> tuple[str, str]:
    path = Path(os.environ.get("GONGGA_AGENTS_HOME", str(Path.home() / ".agents"))) / "remotes.toml"
    text = path.read_text(encoding="utf-8") if path.is_file() else ""
    pattern = re.compile(rf"(?ms)^\[remotes\.{re.escape(name)}\]\n.*?(?=^\[|\Z)")
    return path, pattern.sub("", text).rstrip() + "\n"


def _write_remotes(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=".remotes-", suffix=".toml", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as stream:
            stream.write(text)
        os.replace(temporary, path)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def add_remote(state: dict, server=None) -> None:
    path, text = _remote_section(state["remote"])
    identity = state["identity"]
    runner = state["wrapper"]
    text += f'\n[remotes.{state["remote"]}]\nhost = {json.dumps(state["host"])}\nidentity = {json.dumps(identity)}\nrunner = {json.dumps(runner)}\n'
    if server is not None:
        server.write(path=str(path), content=text).raise_for_status()
    else:
        _write_remotes(path, text)


def remove_remote(state: dict, server=None) -> None:
    path, text = _remote_section(state["remote"])
    if state.get("replace_existing"):
        text += f'\n[remotes.{state["remote"]}]\nhost = {json.dumps(state["host"])}\nidentity = {json.dumps(state["identity"])}\nrunner = {json.dumps(state["original_runner"])}\n'
    if server is not None:
        server.write(path=str(path), content=text).raise_for_status()
    else:
        _write_remotes(path, text)


def prepare(benchmark, model: str, topic: str, run_id: str) -> dict:
    harness = benchmark.config.get("harness", {})
    isolation = harness.get("authoring_isolation", {})
    if not isolation.get("enabled"):
        return {}
    workspace = harness.get("workspace", "")
    if not workspace.startswith("remote://"):
        raise BenchmarkError("authoring isolation currently requires a remote workspace")
    from urllib.parse import urlparse
    parsed = urlparse(workspace)
    machine = parsed.netloc
    base = "/" + parsed.path.lstrip("/")
    identifier = f"bench-{_safe(run_id)}-{_safe(model)}-{_safe(topic)}".lower()
    root = isolation.get("root", "/home/whting/animation-benchmark-isolated").rstrip("/")
    pair_root = f"{root}/{_safe(run_id)}/{_safe(model)}/{_safe(topic)}"
    isolated_workspace = f"{pair_root}/workspace"
    source = f"{pair_root}/source"
    video = f"{pair_root}/video"
    wrapper_root = isolation.get("wrapper_root", "/home/whting/bench-runners").rstrip("/")
    wrapper = f"{wrapper_root}/{identifier}"
    payload = isolation.get("runner_payload", "/home/whting/.gongga/payload/55fd5abc83e5a289")
    runner_path = isolation.get("runner_path", payload + "/gongga-runner")
    runner_bin = f"{wrapper_root}/runner-bin/{identifier}"
    image = isolation.get("image", "animation-benchmark:2026-12-22")
    siblings = base.rsplit("/", 1)[0]
    remove = isolation.get("remove", ["crates/agent-animation-graph/examples"])
    source_relative = f"benchmark/models/{model}/topics/{topic}/source"
    video_relative = f"benchmark/models/{model}/topics/{topic}/video"
    script = f"""set -euo pipefail
base={shlex.quote(base)}
root={shlex.quote(pair_root)}
workspace={shlex.quote(isolated_workspace)}
source={shlex.quote(source)}
video={shlex.quote(video)}
wrapper={shlex.quote(wrapper)}
container={shlex.quote(identifier)}
rm -rf "$root"
mkdir -p "$root" "$source" "$video" "$root/channels"
chown 1000:1000 "$root/channels"
cp -a "$base/benchmark/models/{model}/topics/{topic}/source/." "$source/"
mkdir -p "$workspace"
cp -a "$base/." "$workspace/"
rm -rf "$workspace/.git" "$workspace/.dev" "$workspace/.agents" "$workspace/target" "$workspace/benchmark"
mkdir -p "$workspace/benchmark/storyboards"
if [ -d "$base/benchmark/storyboards" ]; then cp -a "$base/benchmark/storyboards/." "$workspace/benchmark/storyboards/"; fi
rm -f "$workspace/scripts/animation_benchmark.py" "$workspace/scripts/run_benchmark_matrix.py"
"""
    for path in remove:
        script += f"rm -rf {shlex.quote(isolated_workspace + '/' + path)}\n"
    script += f"""mkdir -p "$workspace/{source_relative}"
mkdir -p "$workspace/{video_relative}"
mkdir -p "$root/target" "$root/cargo"
docker run --rm -v "$root:/out" {shlex.quote(image)} sh -c 'cp -a /opt/target/. /out/target/ && cp -a /opt/cargo/. /out/cargo/ && chown -R 1000:1000 /out' >/dev/null
mkdir -p {shlex.quote(runner_bin)}
cp {shlex.quote(runner_path)} {shlex.quote(runner_bin + '/gongga-runner')}
if [ -f {shlex.quote(payload + '/gongga-relay')} ]; then
  cp {shlex.quote(payload + '/gongga-relay')} {shlex.quote(runner_bin + '/gongga-relay')}
fi
docker run -d --name "$container" \
  --network none --read-only --cap-drop ALL \
  --security-opt no-new-privileges --pids-limit 512 \
  --memory 8g --cpus 4 --tmpfs /tmp:rw,noexec,nosuid,size=1g \
  --user 1000:1000 \
  --env CARGO_NET_OFFLINE=true \
  --env XDG_CACHE_HOME=/tmp \
  -v "$workspace:/workspace:ro" \
  -v "$source:/workspace/{source_relative}:rw" \
  -v "$video:/workspace/{video_relative}:rw" \
  -v {shlex.quote(siblings + '/agent-editor')}:/agent-editor:ro \
  -v {shlex.quote(siblings + '/agent-renderer')}:/agent-renderer:ro \
  -v {shlex.quote(siblings + '/Rusd')}:/Rusd:ro \
  -v "$root/target:/opt/target:rw" \
  -v "$root/cargo:/opt/cargo:rw" \
  -v "$root/channels:/home/ubuntu/.gongga/channels:rw" \
  -v {shlex.quote(runner_bin)}:/opt/gongga:ro \
  -w /workspace {shlex.quote(image)} sleep infinity
mkdir -p {shlex.quote(wrapper_root)}
cat > "$wrapper" <<'EOF'
#!/bin/sh
exec docker exec -i -w /workspace {shlex.quote(identifier)} /opt/gongga/gongga-runner runner
EOF
chmod 0755 "$wrapper"
pkill -f 'gongga-runner runner' 2>/dev/null || true
if [ ! -e {shlex.quote(runner_path + '.bench-original')} ]; then
  mv {shlex.quote(runner_path)} {shlex.quote(runner_path + '.bench-original')}
fi
rm -f {shlex.quote(runner_path)}
cat > {shlex.quote(runner_path)} <<'EOF'
#!/bin/sh
exec docker exec -i -w /workspace {shlex.quote(identifier)} /opt/gongga/gongga-runner runner
EOF
chmod 0755 {shlex.quote(runner_path)}
printf '%s\\n' "$container"
"""
    _ssh(machine, script)
    host = harness.get("host", f"whting@192.168.1.3")
    return {
        "remote": machine,
        "replace_existing": True,
        "original_runner": isolation.get("original_runner", "/home/whting/.gongga/payload/55fd5abc83e5a289/gongga-runner runner"),
        "host": host,
        "identity": isolation.get("identity", "C:/Users/17124/.ssh/id_ed25519"),
        "wrapper": wrapper,
        "host_runner_swap": True,
        "runner_path": runner_path,
        "runner_bin": runner_bin,
        "container": identifier,
        "machine": machine,
        "base": base,
        "root": pair_root,
        "workspace": isolated_workspace,
        "source": source,
        "source_relative": source_relative,
        "video": video,
        "video_relative": video_relative,
        "session_cwd": f"remote://{machine}//workspace",
    }


def collect(benchmark, state: dict, model: str, topic: str) -> None:
    if not state:
        return
    source_destination = f"{state['base']}/benchmark/models/{model}/topics/{topic}/source"
    video_destination = f"{state['base']}/benchmark/models/{model}/topics/{topic}/video"
    script = f"""set -euo pipefail
rm -rf {shlex.quote(source_destination)} {shlex.quote(video_destination)}
mkdir -p {shlex.quote(source_destination)} {shlex.quote(video_destination)}
cp -a {shlex.quote(state['source'])}/. {shlex.quote(source_destination)}/
if [ -d {shlex.quote(state['video'])} ]; then cp -a {shlex.quote(state['video'])}/. {shlex.quote(video_destination)}/; fi
if [ ! -s {shlex.quote(video_destination + '/animation.mp4')} ]; then
  echo "authoring session did not deliver video/animation.mp4" >&2
  exit 3
fi
"""
    _ssh(state["machine"], script)


def reference_copies(benchmark, state: dict, model: str, topic: str) -> list[str]:
    if not state:
        return []
    program = r'''
import hashlib, json, pathlib, sys
source = pathlib.Path(sys.argv[1])
base = pathlib.Path(sys.argv[2])
def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
references = {}
for root in (base / "crates", base / "examples"):
    if root.exists():
        for path in root.rglob("*.rs"):
            references.setdefault(digest(path), []).append(str(path.relative_to(base)))
hits = []
for path in source.rglob("*"):
    if path.is_file() and path.suffix in {".rs", ".py", ".json"}:
        same = references.get(digest(path))
        if same:
            hits.append({"source": str(path.relative_to(source)), "references": same})
print(json.dumps(hits))
'''
    output = _ssh(state["machine"], "python3 - " + shlex.quote(state["source"]) + " " + shlex.quote(state["base"]) + " <<'PY'\n" + program + "\nPY\n")
    return json.loads(output.strip().splitlines()[-1])


def cleanup(state: dict) -> None:
    if not state:
        return
    script = f"""set -euo pipefail
docker rm -f {shlex.quote(state['container'])} >/dev/null 2>&1 || true
if [ -e {shlex.quote(state['runner_path'] + '.bench-original')} ]; then
  mv {shlex.quote(state['runner_path'] + '.bench-original')} {shlex.quote(state['runner_path'])}
fi
rm -rf {shlex.quote(state['root'])} {shlex.quote(state['wrapper'])} {shlex.quote(state['runner_bin'])}
"""
    _ssh(state["machine"], script, timeout=60)
