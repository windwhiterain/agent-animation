#!/usr/bin/env python3
"""Build the bro-storyboard answer.

    build.py --source <dir> --work <dir> --video <file> --root <repo>

Three steps, all through the library's IPC client:

1. ``camera_add`` seeds a camera bone into a copy of the first character's
   asset (``{work}/cam_base.usdc``), looking along +X with +Z up.  That base
   pose is the frame the graph's camera turns are written against.
2. ``run_graph`` composes ``graph.json`` — the two characters and the camera
   bone in one merged rig — and bakes it to ``{work}/animation.usdc``.
3. ``render_clip`` shoots the baked clip through the animated camera bone.

``graph.json`` names the camera-bearing copy as ``{work}/cam_base.usdc``; the
path is substituted here, because it is where this build put the copy.
"""

import argparse
import json
import os
import sys

CAMERA_BASE = "{work}/cam_base.usdc"
MALE = "assets/quaternius/Superhero_Male/Superhero_Male.usdc"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    here = os.path.dirname(os.path.abspath(__file__))
    parser.add_argument("--source", default=here, help="the directory holding graph.json")
    parser.add_argument("--work", default=os.path.join(here, "..", "work"), help="scratch directory")
    parser.add_argument(
        "--video",
        default=os.path.join(here, "..", "video", "animation.mp4"),
        help="where the rendered clip goes",
    )
    parser.add_argument("--root", default=os.getcwd(), help="the repository root")
    parser.add_argument("--width", type=int, default=960)
    parser.add_argument("--height", type=int, default=720)
    parser.add_argument("--yaw", type=float, default=0.65)
    parser.add_argument("--pitch", type=float, default=0.25)
    args = parser.parse_args()

    root = args.root
    if not os.path.isfile(os.path.join(root, "python", "agent_animation.py")):
        root = os.getcwd()
    sys.path.insert(0, os.path.join(root, "python"))
    import agent_animation

    with open(os.path.join(args.source, "graph.json"), encoding="utf-8") as stream:
        graph = json.load(stream)
    times = graph["times"]
    base = os.path.join(args.work, "cam_base.usdc")
    os.makedirs(args.work, exist_ok=True)
    for node in graph["nodes"]:
        if node.get("asset") == CAMERA_BASE:
            node["asset"] = base
    seed = next(node for node in graph["nodes"] if node["id"] == "cam_move")["to"]

    client = agent_animation.connect()

    camera = client.call(
        "camera_add",
        asset=MALE,
        out=base,
        eye=list(seed),
        target=[seed[0] + 1.0, seed[1], seed[2]],
        start=times["start"],
        end=times["end"],
    ).raise_for_status().data
    print(f"camera bone seeded at {base}: skeleton {camera['skeleton']}")

    baked = os.path.join(args.work, "animation.usdc")
    report = client.call("run_graph", graph=graph, out=baked).raise_for_status().data
    if not os.path.isfile(baked) or os.path.getsize(baked) == 0:
        raise SystemExit(f"run_graph wrote no stage at {baked}")
    for layer in report["layers"]:
        if layer["unmet"]:
            print(f"  layer {layer['id']}: {len(layer['unmet'])} target(s) short, {len(layer['held'])} bound(s) held")
    print(f"baked {baked}: {report['bake']['keys']} keys at {len(report['times'])} times")

    clip = client.call(
        "render_clip",
        asset=baked,
        out=args.video,
        width=args.width,
        height=args.height,
        yaw=args.yaw,
        pitch=args.pitch,
    ).raise_for_status().data
    print(
        f"rendered {clip['out']}: {clip['frames']} frames, {clip['width']}x{clip['height']}, "
        f"{clip['fps']} fps, camera bone {clip['camera_bone']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
