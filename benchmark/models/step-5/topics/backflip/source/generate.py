#!/usr/bin/env python3
"""Generate the self-contained backflip animation graph.

The rig is 110 scene units tall, faces +Y, and uses +X for a backward
somersault. All tracks are sampled every time code so the baked USD has
predictable interpolation and no dependence on the walk cycle after frame 129.
"""
import json
import math
from pathlib import Path

START, END = 101, 221
TIMES = list(range(START, END + 1))


def smooth(x):
    x = max(0.0, min(1.0, x))
    return x * x * (3.0 - 2.0 * x)


def lerp(a, b, x):
    return a + (b - a) * x


def sample(keys, t):
    if t <= keys[0][0]:
        return keys[0][1]
    for (ta, a), (tb, b) in zip(keys, keys[1:]):
        if t <= tb:
            return lerp(a, b, smooth((t - ta) / (tb - ta)))
    return keys[-1][1]


ROOT_Z = [
    (101, 69.0), (106, 69.0), (113, 52.0), (117, 74.0),
    (125, 124.0), (137, 154.0), (149, 114.0), (156, 58.0),
    (162, 40.0), (168, 28.0), (176, 28.0), (184, 34.0),
    (196, 58.0), (209, 69.0), (221, 69.0),
]
ROTATION = [
    (101, 0.0), (115, 0.0), (120, 0.45), (128, 2.10),
    (137, 3.35), (146, 4.65), (154, 5.75), (160, 2.0 * math.pi),
    (221, 2.0 * math.pi),
]
TORSO = [
    (101, 0.0), (115, 0.0), (125, -0.35), (145, -0.35),
    (158, 0.0), (162, 0.0), (170, -1.02), (180, -1.02),
    (190, -0.30), (204, 0.0), (221, 0.0),
]
NECK = [
    (101, 0.0), (115, 0.0), (125, -0.28), (145, -0.28),
    (158, 0.0), (221, 0.0),
]


def root(t):
    z = sample(ROOT_Z, t)
    if 117 <= t <= 160:
        y = -8.0 * math.sin(math.pi * (t - 117) / 43.0)
    else:
        y = 0.0
    return [0.0, y, z]


def rotate_x(v, angle):
    x, y, z = v
    c, s = math.cos(angle), math.sin(angle)
    return [x, y * c - z * s, y * s + z * c]


def foot(side, t):
    x = 3.0 if side == "L" else -3.0
    stance = [x, 1.0, 6.0]
    if t <= 113:
        return stance
    r = root(t)
    angle = sample(ROTATION, t)
    if t < 125:
        turned = rotate_x([x, -10.0, -35.0], angle)
        tucked = [r[i] + turned[i] for i in range(3)]
        u = smooth((t - 113) / 12.0)
        return [lerp(stance[i], tucked[i], u) for i in range(3)]
    if t < 148:
        offset = [x, -8.0, -30.0] if t < 138 else [x, -10.0, -40.0]
        if 138 <= t < 141:
            a = [x, -8.0, -30.0]
            u = smooth((t - 138) / 3.0)
            offset = [lerp(a[i], offset[i], u) for i in range(3)]
        turned = rotate_x(offset, angle)
        return [r[i] + turned[i] for i in range(3)]
    if t < 158:
        turned = rotate_x([x, -10.0, -40.0], angle)
        opened = [r[i] + turned[i] for i in range(3)]
        u = smooth((t - 148) / 10.0)
        return [lerp(opened[i], stance[i], u) for i in range(3)]
    return stance


def pole(t):
    r = root(t)
    forward = rotate_x([0.0, 100.0, 0.0], sample(ROTATION, t))
    return [r[i] + forward[i] for i in range(3)]


def arm_direction(side, t):
    angle = sample(ROTATION, t)
    side_x = 0.22 if side == "L" else -0.22
    return rotate_x([side_x, 0.0, 1.0], angle)


def track(fn):
    return [[t, fn(t)] for t in TIMES]


nodes = [
    {"type": "freeze", "at": 115},
    {"type": "pivot", "joint": "Hips", "about": {"point": [0.0, 0.0, 75.0]},
     "axis": [1.0, 0.0, 0.0],
     "angle": track(lambda t: sample(ROTATION, t)), "emit": "flip"},
    {"type": "move", "joint": "Hips", "to": [0.0, 0.0, 69.0],
     "by": track(lambda t: [0.0, root(t)[1], root(t)[2] - 69.0]),
     "emit": "root"},
    {"type": "turn", "joint": "Hips/Torso", "axis": {"world": [1.0, 0.0, 0.0]},
     "angle": track(lambda t: sample(TORSO, t))},
    {"type": "turn", "joint": "Hips/Torso/Chest/UpChest/Neck",
     "axis": {"world": [1.0, 0.0, 0.0]},
     "angle": track(lambda t: sample(NECK, t))},
    {"type": "aim", "joint": "Hips/Torso/Chest/UpChest/LShldr/LArm",
     "direction": [1.0, 0.0, -0.20],
     "weight": track(lambda t: 1.0 if t <= 114 else max(0.0, 1.0 - (t - 114) / 4.0))},
    {"type": "aim", "joint": "Hips/Torso/Chest/UpChest/RShldr/RArm",
     "direction": [-1.0, 0.0, -0.20],
     "weight": track(lambda t: 1.0 if t <= 114 else max(0.0, 1.0 - (t - 114) / 4.0))},
    {"type": "aim", "joint": "Hips/Torso/Chest/UpChest/LShldr/LArm",
     "direction": track(lambda t: arm_direction("L", t)),
     "weight": track(lambda t: sample([(101, 0.0), (116, 0.0), (121, 1.0),
                                       (153, 1.0), (159, 0.0), (221, 0.0)], t))},
    {"type": "aim", "joint": "Hips/Torso/Chest/UpChest/RShldr/RArm",
     "direction": track(lambda t: arm_direction("R", t)),
     "weight": track(lambda t: sample([(101, 0.0), (116, 0.0), (121, 1.0),
                                       (153, 1.0), (159, 0.0), (221, 0.0)], t))},
]

for side in ("L", "R"):
    nodes.append({
        "type": "ik_2bone",
        "root": f"Hips/{side}Leg",
        "middle": f"Hips/{side}Leg/{side}Knee",
        "end": f"Hips/{side}Leg/{side}Knee/{side}Foot",
        "target": {"path": track(lambda t, s=side: foot(s, t))},
        "pole": {"toward": {"path": track(pole)}},
        "weight": 1.0,
        "emit": f"foot.{side}",
    })

nodes.extend([
    {"type": "aim", "joint": "Hips/Torso/Chest/UpChest/RShldr/RArm",
     "direction": [0.0, 1.0, -0.25],
     "weight": track(lambda t: sample([(101, 0.0), (160, 0.0), (166, 1.0),
                                       (184, 1.0), (202, 0.0), (221, 0.0)], t))},
    {"type": "ik_2bone",
     "root": "Hips/Torso/Chest/UpChest/LShldr/LArm",
     "middle": "Hips/Torso/Chest/UpChest/LShldr/LArm/LElbow",
     "end": "Hips/Torso/Chest/UpChest/LShldr/LArm/LElbow/LHand",
     "target": {"point": [14.0, 27.0, 3.0]},
     "pole": {"direction": [0.0, -1.0, 0.0]},
     "weight": track(lambda t: sample([(101, 0.0), (162, 0.0), (168, 1.0),
                                       (181, 1.0), (190, 0.0), (221, 0.0)], t)),
     "emit": "hand.L"},
])

graph = {"times": {"start": START, "end": END, "step": 1}, "nodes": nodes}
out = Path(__file__).with_name("graph.json")
out.write_text(json.dumps(graph, indent=2) + "\n")
print(f"wrote {out} ({len(nodes)} nodes, {len(TIMES)} sampled times)")
