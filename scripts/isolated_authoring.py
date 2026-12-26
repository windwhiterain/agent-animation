"""Per-pair authoring containers and gongga remote runners."""

from __future__ import annotations

import base64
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
    payload = isolation.get("runner_payload")
    if not payload:
        raise BenchmarkError("authoring isolation needs runner_payload")
    runner_path = isolation.get("runner_path", payload + "/gongga-runner")
    runner_bin = f"{wrapper_root}/runner-bin/{identifier}"
    image = isolation.get("image", "animation-benchmark:2026-12-22")
    siblings = base.rsplit("/", 1)[0]
    tools = isolation.get("tools_dir", base.rstrip("/") + "/target/release")
    # The container's network: `none` keeps the authoring session offline; the
    # benchmark configures `bridge` so a candidate can look things up. Either
    # way the skill environment gongga builds inside the box comes from the
    # warm uv cache on the host, with the uv binary carried into the session's
    # own `.gongga`.
    network = isolation.get("network", "none")
    uv_root = isolation.get("uv_root", "/home/whting/animation-benchmark-uv").rstrip("/")
    remove = isolation.get("remove", ["crates/agent-animation-graph/examples"])
    source_relative = f"benchmark/models/{model}/topics/{topic}/source"
    video_relative = f"benchmark/models/{model}/topics/{topic}/video"
    recipe, readme = benchmark.default_source(model, topic)
    build_b64 = base64.b64encode(
        (json.dumps(recipe, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    ).decode("ascii")
    readme_b64 = base64.b64encode(readme.encode("utf-8")).decode("ascii")
    script = f"""set -euo pipefail
base={shlex.quote(base)}
root={shlex.quote(pair_root)}
workspace={shlex.quote(isolated_workspace)}
source={shlex.quote(source)}
video={shlex.quote(video)}
wrapper={shlex.quote(wrapper)}
container={shlex.quote(identifier)}
rm -rf "$root"
mkdir -p "$root" "$source" "$video" "$root/channels" "$root/gongga-home/bin"
chown 1000:1000 "$root/channels" "$root/gongga-home"
cp {shlex.quote(uv_root + '/bin/uv')} "$root/gongga-home/bin/uv"
chown 1000:1000 "$root/gongga-home/bin/uv"
seed="$base/benchmark/models/{model}/topics/{topic}/source"
if [ -d "$seed" ] && [ -n "$(ls -A "$seed")" ] && ! grep -q 'agent-animation-tool' "$seed/build.json" 2>/dev/null; then
  cp -a "$seed/." "$source/"
else
  printf '%s' {build_b64} | base64 -d > "$source/build.json"
  printf '%s' {readme_b64} | base64 -d > "$source/README.md"
fi
chown -R 1000:1000 "$source" "$video"
mkdir -p "$workspace"
( cd "$base" && tar --exclude=./.git --exclude=./.dev --exclude=./target --exclude=./benchmark --exclude=./.agents/skills/animation/.venv --exclude=./.agents/skills/animation/.cache -cf - . ) | tar -C "$workspace" -xf -
rm -rf "$workspace/.git" "$workspace/.dev" "$workspace/target" "$workspace/benchmark"
mkdir -p "$workspace/benchmark/storyboards"
if [ -d "$base/benchmark/storyboards" ]; then cp -a "$base/benchmark/storyboards/." "$workspace/benchmark/storyboards/"; fi
rm -f "$workspace/scripts/animation_benchmark.py" "$workspace/scripts/run_benchmark_matrix.py"
"""
    for path in remove:
        script += f"rm -rf {shlex.quote(isolated_workspace + '/' + path)}\n"
    script += f"""mkdir -p "$workspace/{source_relative}"
mkdir -p "$workspace/{video_relative}"
mkdir -p {shlex.quote(runner_bin)}
cp {shlex.quote(runner_path)} {shlex.quote(runner_bin + '/gongga-runner')}
if [ -f {shlex.quote(payload + '/gongga-relay')} ]; then
  cp {shlex.quote(payload + '/gongga-relay')} {shlex.quote(runner_bin + '/gongga-relay')}
fi
docker run -d --name "$container" \
  --network {shlex.quote(str(network))} --read-only --cap-drop ALL \
  --security-opt no-new-privileges --pids-limit 512 \
  --memory 8g --cpus 4 --tmpfs /tmp:rw,noexec,nosuid,size=1g \
  --user 1000:1000 \
  --env XDG_CACHE_HOME=/tmp \
  --env PYTHONPATH=/workspace/python \
  --env AGENT_ANIMATION_DAEMON=/opt/animation-tools/agent-animation-daemon \
  --env UV_OFFLINE=1 \
  --env UV_CACHE_DIR=/home/ubuntu/uv-cache \
  --env UV_LINK_MODE=copy \
  -v "$workspace:/workspace:ro" \
  -v "$source:/workspace/{source_relative}:rw" \
  -v "$video:/workspace/{video_relative}:rw" \
  -v {shlex.quote(siblings + '/agent-editor')}:/agent-editor:ro \
  -v {shlex.quote(siblings + '/agent-renderer')}:/agent-renderer:ro \
  -v {shlex.quote(siblings + '/Rusd')}:/Rusd:ro \
  -v {shlex.quote(tools + '/agent-animation-daemon')}:/opt/animation-tools/agent-animation-daemon:ro \
  -v "$root/gongga-home:/home/ubuntu/.gongga:rw" \
  -v {shlex.quote(uv_root + '/cache')}:/home/ubuntu/uv-cache:rw \
  -v "$root/channels:/home/ubuntu/.gongga/channels:rw" \
  -v {shlex.quote(runner_bin)}:/opt/gongga:ro \
  -w /workspace {shlex.quote(image)} sleep infinity
mkdir -p {shlex.quote(wrapper_root)}
cat > "$wrapper" <<'EOF'
#!/bin/sh
exec docker exec -i -w /workspace {shlex.quote(identifier)} /opt/gongga/gongga-runner runner
EOF
chmod 0755 "$wrapper"
pkill -f {shlex.quote(runner_path + ' runner')} 2>/dev/null || true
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
        "original_runner": isolation.get("original_runner", f"{payload}/gongga-runner runner"),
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


def preserve_source(state: dict, name: str) -> str:
    """Copy an isolated run's source to a persistent path before cleanup."""
    if not state:
        return ""
    destination = f"{state['base']}/benchmark/runs/{name}/source"
    script = f"""set -euo pipefail
rm -rf {shlex.quote(destination)}
mkdir -p {shlex.quote(destination)}
if [ -d {shlex.quote(state['source'])} ]; then cp -a {shlex.quote(state['source'])}/. {shlex.quote(destination)}/ || true; fi
"""
    _ssh(state["machine"], script)
    return destination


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
