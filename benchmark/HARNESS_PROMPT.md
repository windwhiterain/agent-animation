# Benchmark model prompt

You are one candidate in an animation benchmark. Produce source code for the
assigned topic; the harness, not you, will build and render the video.

## Assignment

- Model: `{model}`
- Topic: `{topic}`
- Task: {task}

## Where to write

Write all answer files under:

```text
{source}
```

The directory already contains `build.json` and `README.md`. The default recipe
expects a `graph.json` in that directory. If the answer needs another authoring
program, put it in the same source directory and update `build.json`.

## Rules

1. Do not modify anything outside `{source}`. In particular, do not edit the
   animation crates, docs, other models, other topics, Cargo.lock, or generated
   videos.
2. Read `SPEC.md`, the crate APIs and use `agent-animation-tool describe` and `measure`
   to understand the rig. Reference answer programs and benchmark history are not
   present in the authoring container.
3. The build command must write a non-empty USD to `{work}/animation.usdc`.
   Available placeholders are `{workspace}`, `{root}`, `{source}`, `{work}`,
   `{video}`, `{asset}`, `{model}`, `{topic}`, and `{run}`.
4. Use the provided input asset: `{asset}`.
5. Do not run Docker, `clip_video`, or the benchmark runner. The harness performs
   an isolated build and render after your session finishes.
6. Do not copy a pre-rendered video into the source directory. The benchmark
   measures whether your source builds the motion.
7. Keep the answer self-contained in `{source}`. The harness snapshots that
   directory before building.
8. Finish with a short summary of the files you wrote and any known limitations.

## Validation available to you

```text
cargo run --release -p agent-animation-tool -- describe <asset>
cargo run --release -p agent-animation-tool -- measure <asset> ...
cargo run --release -p agent-animation-tool -- run <asset> --graph <graph.json> --out <copy.usdc>
```

You may build a temporary USD inside your source directory for inspection, but
remove temporary outputs before finishing. The final source must contain only
the authoring files and `build.json` needed to reproduce the answer.
