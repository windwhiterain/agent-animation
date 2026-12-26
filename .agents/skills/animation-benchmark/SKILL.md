---
name: animation-benchmark
description: Control the agent-animation benchmark from a gongga agent. Preview the model x topic matrix, start it in the background, inspect published videos and logs, stop a run, and verify source/video hashes. Use this instead of manually creating gongga sessions or invoking the benchmark scripts when the user asks to run or inspect the animation benchmark.
---

# Animation benchmark control

This skill is the agent-facing control plane for `benchmark/`. The model writes
source; the harness builds and renders it in an isolated Docker container.

## Functions

### `plan(model=None, topic=None)`

Preview the runnable matrix without starting a model session. Only registry
entries with a `model` roster name are runnable.

### `start(model=None, topic=None, keep_sessions=False, timeout=None)`

Start the matrix runner in the background. With no filters it runs every
runnable model against every topic. `timeout` overrides the per-session
`timeout_seconds`; `keep_sessions` is retained for compatibility — the matrix
runner never deletes candidate sessions (a timeout only interrupts the turn). When the matrix finishes (success or failure) it sends a completion
message to the calling gongga session via `GONGGA_SESSION`. Returns
`run_id`, `pid`, `command`, and `log`. This call does not wait for the model or Docker build.

### `status(model=None, topic=None)`

List the latest published videos and their status from the benchmark worker.

### `logs(run_id=None, lines=80)`

Read the tail of a background matrix log. With no `run_id`, use the latest run.

### `stop(run_id=None)`

Stop the latest or specified background matrix process and its children.

### `verify(model=None, topic=None)`

Verify that published source and video files still match their manifests.

### `new(model, topic, force=False)`

Create the default `graph.json` source bundle for one model/topic pair (runs the
benchmark script on the worker). `force=True` replaces an existing source
directory.

### `run(model, topic, use_submitted_video=False, executor=None)`

Build and render one model/topic pair. `use_submitted_video=True` publishes the
video delivered in the source slot and keeps the harness render as
`video/rendered.mp4`; `executor` overrides the configured executor (`host` or
`docker`).

### `latest(model=None, topic=None)`

List the latest published video for each matching pair as structured entries
(`pair`, `status`, `video`). `status` is the same view built from the worker.

### `refresh()`

Regenerate the benchmark gallery index (`index.json` / `index.html`).

### `adopt(model, topic, source, video)`

Register an existing source directory and video as an imported (archival)
result. Paths are resolved on the benchmark worker when the workspace is
remote.

## Asynchronous job API

Long-running model authoring, Docker builds, and renders are first-class async
jobs. `start` returns immediately with a job handle (`run_id`, `pid`, `log`).
The agent does not hold a tool turn while the job runs; it polls `status` and
`logs`, calls `verify` after completion, and uses `stop` to cancel. A future
`wait`-style convenience call should remain non-blocking or return a job handle,
not sleep inside the skill call.

## Typical agent workflow

1. Call `plan` to show what will run.
2. Call `start` with the requested model/topic filters.
3. Report the returned `run_id` and log path.
4. Use `status`, `logs`, and `verify` in later turns; do not block a turn waiting
   for the matrix to finish.

## Configuration

Edit `benchmark/config.json`:

- `models[].model` is the gongga roster name, for example
  `minimax-cn-plan/MiniMax-M4` or `stepfun-plan/step-5`.
- `topics[]` defines the task and input asset.
- `harness.workspace` selects the checkout used by model sessions and the
  benchmark worker.
- `harness.executor` selects `docker` or `host`.

The skill is a Python package. Its public functions are the callable names above;
imported modules and private helpers are not part of the API.
