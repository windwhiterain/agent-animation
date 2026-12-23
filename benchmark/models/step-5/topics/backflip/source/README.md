# step-5 / backflip

Task: Perform a backflip and land in a controlled three-point squat, then stand back up.

## Files

- `generate.py` deterministically authors the graph from compact motion phases.
- `graph.json` is the generated, self-contained graph consumed by `build.json`.
- `build.json` runs the standard `agent-animation-tool run` recipe and writes
  `{work}/animation.usdc`.

The motion is sampled at every time code from 101 through 221 at 24 fps. It
freezes the source walk, anticipates into a crouch, rotates the complete body
through 360 degrees about +X while following a ballistic root path, tucks with
two-bone leg IK and body-relative targets, opens for a two-foot landing, absorbs
into a deep squat, plants the left hand for the three-point hold, and stands.
The knee poles rotate with the pelvis so the legs remain anatomically oriented
while inverted.

## Validation

The graph was composed and baked against `examples/HumanFemale.walk.usdc` with
the repository's graph implementation. The bake covered 122 time codes and
24,156 component keys with no skipped joints. Numeric checks confirmed ground-
level foot targets through the squat, an exact left-hand contact target during
the hold, and a final upright root height matching the ready pose.

Known limitation: this is a procedural graph performance rather than a
physically simulated or motion-captured flip; the aerial trajectory and deep
squat are art-directed.
