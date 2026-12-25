# Animation benchmark

The benchmark keeps each model's answer to each topic in two separate places:

```text
benchmark/
├── config.json                         # models, topics, input assets, render settings
├── index.html                          # generated gallery; open this to find videos
├── index.json                          # generated machine-readable gallery
├── storyboards/<topic>.png             # reference storyboard images for a topic
├── models/<model>/topics/<topic>/
│   ├── source/                         # model-authored source and build.json
│   ├── video/animation.mp4             # the one canonical latest successful render
│   └── result.json                     # manifest: run id, commands, hashes, input asset
└── runs/<run-id>/                      # build.log, render.log, result.json (audit trail)
```

`source/` and `video/` always describe the same successful run. A failed build or
render never replaces either one. Intermediate USD files stay in a temporary
staging directory and are removed after publication; only source and video are
published. Add a model or topic by editing `config.json`; do not create result
folders by hand.

## Daily use

From the repository root, with `ffmpeg` and Cargo on `PATH`:

```powershell
# Create the standard graph.json-based source bundle for one model/topic.
python scripts/animation_benchmark.py new --model current-system --topic squat-pick

# Put the model's graph/script/build.json in the printed source directory, then:
python scripts/animation_benchmark.py run --model current-system --topic squat-pick

# Show absolute paths to every latest video and refresh the gallery.
python scripts/animation_benchmark.py latest

# Check that source and video still match their manifests.
python scripts/animation_benchmark.py verify

# Open the generated gallery in a browser (Windows).
Start-Process benchmark/index.html
```

`latest` prints the exact video path, so the latest render is never inferred from
`.dev/` filenames. `benchmark/index.html` links directly to each video and source
folder. Generated MP4s, staging directories and run logs are gitignored; source,
configuration and manifests are not.

## Source contract

A source bundle contains a `build.json`:

```json
{
  "schema": 1,
  "description": "What this answer builds.",
  "command": [
    "{tool}", "run",
    "--graph", "{source}/graph.json", "--out", "{work}/animation.usdc"
  ],
  "env": {}
}
```

The command runs with the repository root as its working directory and must
write a non-empty USD file to `{work}/animation.usdc`. Asset paths inside a
graph's `import` node are therefore repository-relative (for example
`assets/khronos/CesiumMan/CesiumMan.usdc` or `examples/HumanFemale.walk.usdc`).
The framework then renders that file with `clip_video` into `{video}`. Commands
are argument lists, not shell strings. With `run --use-submitted-video`, the
video delivered by the authoring session at the topic's `video/animation.mp4` is
published as `{video}` while the harness render is kept as
`video/rendered.mp4` and its hash is recorded beside the submitted video's in
`result.json`. An optional `env` object adds or overrides environment variables; keep
secrets in the environment rather than in command arguments or source files.
Available placeholders are:

| Placeholder | Meaning |
| --- | --- |
| `{workspace}` | repository root |
| `{root}` | root passed to `--root` (normally the repository) |
| `{source}` | staged copy of this answer's source |
| `{work}` | private build directory for this run |
| `{video}` | staged `video/animation.mp4` |
| `{asset}` | the topic's configured input asset, if any |
| `{tool}` | prebuilt `agent-animation-tool` (`/opt/target/release/agent-animation-tool` in Docker) |
| `{clip_video}` | prebuilt `clip_video` (`/opt/target/release/examples/clip_video` in Docker) |
| `{model}`, `{topic}`, `{run}` | registry ids and UTC run id |

A topic may omit `asset` (then `{asset}` is absent from build commands and no
`/input/asset.usdc` is mounted); the task prompt then tells the candidate to
choose its cast from `assets/`. A topic with `storyboard` (a path under
`benchmark/storyboards/`) gets the image attached to the model prompt with
`@multimodal(...)`.

The default render command is the prebuilt `clip_video` example (`{clip_video}`).
Override `render` in `config.json`, a topic, or a model with a `command` argument
list using the same placeholders. More specific settings override less specific
ones. A custom render command must write a non-empty file to `{video}`.

The authoring container exposes the prebuilt binaries at
`/opt/target/release/agent-animation-tool` and
`/opt/target/release/examples/clip_video`; candidates invoke them directly and
do not compile Rust. The Rust sources are fixed and not part of an answer; a
source bundle contains graph data (`graph.json`) or another self-contained
recipe that drives those binaries. The framework does not copy arbitrary files
from outside the bundle at run time.

## Importing existing work

To preserve an existing source bundle and MP4 without claiming a fresh rebuild:

```powershell
python scripts/animation_benchmark.py adopt `
  --model current-system --topic squat-pick `
  --source .dev/some-source-directory --video .dev/some-video.mp4
```

The result is marked `imported` in its manifest. This is an archival operation,
not a new benchmark score. Imported recipes can be rerun later with `run` if they
satisfy the source contract.

## Comparison rules

- Compare models only on the same topic, input asset and render settings.
- Each slot holds the latest **successful** run; use `runs/` for history.
- `result.json` records the exact expanded commands and SHA-256 hashes of the
  source, input asset and video. `verify` detects edits after publication.
- Do not edit a published source bundle in place before `run`: the next run
  snapshots it, and an unsuccessful run leaves the published manifest intact.
- Human/AI quality scores are deliberately not invented by the framework. Add an
  explicit evaluation file or field to the topic/model configuration when a
  scoring rubric is agreed.

## Docker isolation on Linux

The fixed image is `benchmark/images/Dockerfile`. Build it from the directory
that contains all four source checkouts (`agent-animation`, `agent-editor`,
`agent-renderer`, and `Rusd`):

```bash
docker build -f agent-animation/benchmark/images/Dockerfile \
  -t animation-benchmark:2026-12-22 .
```

The image uses Ubuntu and Vulkan, not CUDA: `agent-animation` renders through
`wgpu`, while the NVIDIA Container Toolkit only exposes the host driver and GPU.

Run a benchmark task in a fresh isolated container:

```bash
python3 scripts/animation_benchmark.py --executor docker \
  run --model MiniMax-M4 --topic backflip
```

The Docker executor mounts source, input USD and dependency checkouts read-only,
disables networking, drops capabilities, enables `no-new-privileges`, limits
CPU/memory/PIDs, and exposes only the run staging directory for output. It passes
the host GPU through `--gpus all`. The image id, expanded container commands and
input/source/video hashes are recorded in `result.json`. Docker is optional;
omitting `--executor docker` keeps the original host execution path.

On `whiting_main`, the deployment root is `/home/whting/animation-benchmark-src`,
with the four checkouts side by side. The image tag is
`animation-benchmark:2026-12-22`.

The remote host has Docker 29.1.3, NVIDIA Container Toolkit 1.20.3 and an RTX
3060 Ti. The isolated MiniMax-M4 backflip run completed all 82 frames
(101..182). On the current host driver (580.196.07), NVIDIA devices and libraries
are injected but the NVIDIA Vulkan ICD does not initialize inside Docker; the
validated render therefore uses Mesa llvmpipe. The image still requests
`--gpus all`, so a working host driver can use the NVIDIA Vulkan path without a
framework change. No CUDA runtime is installed or required.

If the remote proxy is unhealthy, a local proxy can be exposed over SSH:

```bash
ssh -N -o ExitOnForwardFailure=yes -R 127.0.0.1:17899:127.0.0.1:7899 whiting-main
```

Verify the route from the remote before using it:

```bash
curl -x http://127.0.0.1:17899 -I https://registry-1.docker.io/v2/
```

## Model + harness matrix

The model authoring loop is separate from the build/render loop. The harness
runner reads `models[].model` (a `provider/model` roster name), creates one gongga
session per runnable model/topic pair, sends `HARNESS_PROMPT.md`, waits for the
session to become idle, and then invokes the Docker executor. Sessions are
deleted after each result by default; pass `--keep-sessions` to retain their full
trajectories for audit.

Preview the matrix without starting a model:

```bash
python3 scripts/run_benchmark_matrix.py --dry-run
```

Run every configured model against every topic:

```bash
python3 scripts/run_benchmark_matrix.py
```

Run one pair:

```bash
python3 scripts/run_benchmark_matrix.py --model MiniMax-M4 --topic backflip
```

The model writes source files to its assigned `source/` directory and renders the
delivered video to the topic's `video/animation.mp4` in the authoring workspace.
After the session, the isolated Docker executor rebuilds the source and renders
a canonical `video/rendered.mp4` for comparison; the submitted
`video/animation.mp4` is published as the deliverable and both hashes are
recorded in `result.json`. The matrix report is written to
`benchmark/runs/matrix-<run-id>.json`.

## Gongga skill plugin

The repository also ships a project-scoped gongga skill at
`.agents/skills/animation-benchmark`. A gongga agent can call it directly:

```json
{"name": "plan", "skill": "animation-benchmark", "args": {"model": "MiniMax-M4", "topic": "backflip"}}
{"name": "start", "skill": "animation-benchmark", "args": {"model": "MiniMax-M4", "topic": "backflip"}}
{"name": "status", "skill": "animation-benchmark", "args": {}}
{"name": "logs", "skill": "animation-benchmark", "args": {"lines": 80}}
{"name": "verify", "skill": "animation-benchmark", "args": {}}
{"name": "stop", "skill": "animation-benchmark", "args": {}}
```

`start` is an asynchronous job API: it returns immediately with `run_id`, `pid`,
and `log`; the agent polls `status`/`logs` and calls `stop` when needed. The skill
is a dependency-free Python package (`pyproject.toml` + `__init__.py`).

## Authoring isolation

When `harness.authoring_isolation.enabled` is true, the matrix runner creates a
fresh authoring container for each model/topic pair. A host-side wrapper makes
the container's `gongga-runner` the session's remote runner, so `exec`, `read`,
`write`, and `edit` all execute inside that container. The container receives a
sanitized read-only checkout, its sibling crates (`agent-editor`,
`agent-renderer`, `Rusd`) read-only, a per-container writable copy of the image's
prewarmed Cargo cache, and only its own `source/` and `video/` directories
writable, so `cargo run --release` and `clip_video` work offline in the authoring
session. Reference
examples, benchmark history, `.dev`, git history, and the benchmark control
scripts are removed. After authoring, the runner extracts only that source
directory, rejects exact reference-code copies, and builds it in a separate
offline container.

## Tests

```powershell
python scripts/animation_benchmark.py --test
```

The tests use fake build/render commands and do not require Cargo, USD or a GPU.
