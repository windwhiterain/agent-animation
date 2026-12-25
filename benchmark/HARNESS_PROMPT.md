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

A graph is `{"times": {...}, "nodes": [...]}`. An `import` node brings in an
asset and names it with `asset`; every other node names its `input` (and a
`merge` names `inputs`). The build runs with the repository root as its working
directory, so asset paths in the graph are repository-relative, for example:

```json
{ "id": "char", "type": "import", "asset": "assets/<your-chosen-character>.usdc" }
```

## Rules

1. Do not modify anything outside `{source}`. In particular, do not edit the
   animation crates, docs, assets, other models, other topics, Cargo.lock, or
   generated videos.
2. Read `SPEC.md`, the crate APIs and use `agent-animation-tool describe` and
   `measure` to understand the rig. Reference answer programs and benchmark
   history are not present in the authoring container.
3. The build command must write a non-empty USD to `{work}/animation.usdc`.
   Available placeholders are `{workspace}`, `{root}`, `{source}`, `{work}`,
   `{video}`, `{asset}`, `{model}`, `{topic}`, and `{run}`.
4. Use the asset(s) the task asks for. The topic's configured input asset is:
   `{asset}`. When it says none (or the task asks for a cast), choose from the
   assets under `assets/` (see `assets/CASTING.md` and `assets/casting-sheet.png`);
   any existing asset under `assets/` may be imported by its repository-relative
   path.
5. Do not run Docker, `clip_video`, or the benchmark runner. The harness performs
   an isolated build and render after your session finishes.
6. Do not copy a pre-rendered video into the source directory. The benchmark
   measures whether your source builds the motion.
7. Keep the answer self-contained in `{source}`. The harness snapshots that
   directory before building. Write a working answer into `{source}` as soon as
   you have one and refine it there; aim to finish within roughly half the
   session budget rather than spending it all on verification.
8. Finish with a short summary of the files you wrote and any known limitations.

## Validation available to you

```text
cargo run --release -p agent-animation-tool -- describe <asset>
cargo run --release -p agent-animation-tool -- measure <asset> ...
cargo run --release -p agent-animation-tool -- run --graph <graph.json> --out <copy.usdc>
```

The authoring container has a prewarmed, writable Cargo target; `cargo run
--release` works offline. You may build a temporary USD inside your source
directory for inspection, but remove temporary outputs before finishing. The
final source must contain only the authoring files and `build.json` needed to
reproduce the answer.

## Media

If the task attaches a storyboard image, it is already in your input: inspect it
directly. To attach or inspect another image, video or audio file, use the
multimodal skill:

@skill(multimodal)
