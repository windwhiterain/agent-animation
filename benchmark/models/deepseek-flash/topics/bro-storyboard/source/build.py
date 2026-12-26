#!/usr/bin/env python3
"""Build the bro-storyboard answer.

    build.py --source <dir> --work <dir> --video <file> --root <repo>

The answer is the graph: ``{source}/graph.json`` composes the two characters
and the camera bone, and the renderer takes the composed animation frame by
frame - nothing is baked to a USD file.  This script

1. composes the graph once and prints what each ``ik_general`` layer asked for
   and how far short of it the solve ended (the same numbers ``layers``
   prints), so a broken contact is visible in the build log;
2. renders the clip through the animated camera bone to ``{video}``.

``{source}/cam_base.usdc`` (a copy of 甲's asset with the camera bone seeded
into it by ``camera_add``) sits beside ``graph.json`` and is imported by its
bare file name there; the other two assets are repository-relative, so the
build runs with the repository root as its working directory.
"""

import argparse
import json
import os
import sys


def main() -> int:
    here = os.path.dirname(os.path.abspath(__file__))
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", default=here, help="the directory holding graph.json")
    parser.add_argument("--work", default=os.path.join(here, "..", "work"), help="scratch directory")
    parser.add_argument("--video", default=os.path.join(here, "..", "video", "animation.mp4"),
                        help="where the rendered clip goes")
    parser.add_argument("--root", default=os.getcwd(), help="the repository root")
    parser.add_argument("--width", type=int, default=960)
    parser.add_argument("--height", type=int, default=720)
    args = parser.parse_args()

    root = args.root
    if not os.path.isfile(os.path.join(root, "python", "agent_animation.py")):
        root = os.getcwd()
    if root not in sys.path:
        sys.path.insert(0, root)
    sys.path.insert(0, os.path.join(root, "python"))
    import agent_animation

    graph_path = os.path.join(args.source, "graph.json")
    with open(graph_path, encoding="utf-8") as stream:
        graph = json.load(stream)
    times = graph["times"]
    print(f"graph {graph_path}: {len(graph['nodes'])} nodes, "
          f"times {times['start']}..{times['end']} step {times['step']}")
    os.makedirs(args.work, exist_ok=True)
    os.makedirs(os.path.dirname(os.path.abspath(args.video)), exist_ok=True)

    client = agent_animation.connect()

    report = client.call("layers", graph=graph_path).raise_for_status().data
    for layer in report["layers"]:
        if layer["kind"] != "ik_general":
            continue
        # for each target joint: the worst error it ended at where its weight
        # is at its highest, so a contact reads at the weight it is held at
        # (300) and a hint at the weight it is a hint at (0.25, 0.1)
        held = {}
        for residual in layer["residuals"]:
            if residual["kind"] != "position_target":
                continue
            joint = residual["joint"]
            error, weight = abs(residual["error"]), residual["weight"]
            best = held.get(joint)
            if best is None or weight > best[1] + 1.0e-6:
                held[joint] = [error, weight]
            elif abs(weight - best[1]) <= 1.0e-6 and error > best[0]:
                best[0] = error
        parts = [
            f"{joint} {error * 1000:.2f} mm at weight {weight:g}"
            for joint, (error, weight) in
            sorted(held.items(), key=lambda item: -item[1][1])[:4]
        ]
        print(f"  {layer['id']:8s} ik_general  position targets: " + "; ".join(parts))

    clip = client.call(
        "render_clip",
        graph=graph_path,
        out=args.video,
        width=args.width,
        height=args.height,
    ).raise_for_status().data
    print(f"rendered {clip['out']}: {clip['frames']} frames, {clip['width']}x{clip['height']}, "
          f"{clip['fps']} fps, camera bone {clip['camera_bone']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
