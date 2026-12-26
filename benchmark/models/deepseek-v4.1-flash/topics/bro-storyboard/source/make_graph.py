#!/usr/bin/env python3
"""Author the bro-storyboard clip as an animation graph.

甲 (import id ``a``) is Superhero_Male, 乙 (import id ``b``) is Superhero_Female:
two different assets of the library with the same 65-joint Quaternius rig, in
metres, Z up, facing +X at rest, in a T-pose.

The stage is laid out in the axes of the shot the topic renders (fixed camera
yaw 0.65, pitch 0.25): ``u`` is screen right and ``f`` is toward the camera, so
``+u`` faces the viewer's right and a body yaw of PSI_CAM faces the lens.  The
beats of the storyboard are staged square to that shot:

    1-30    the two meet and wave
    30-54   walk toward each other
    54-68   high five in the middle
    60-98   walk past, shoulder to shoulder
    92-118  乙 turns round and steps after 甲
    118-146 乙 catches 甲's right wrist and swings 甲 round
    142-158 乙 rests a hand on 甲's shoulder, both face the camera
    158-168 hold

Every pose is written as world targets: the pelvis is placed and yawed, the
spine leans, and each of the four limbs is a two-bone IK whose wrist/ankle
target is a path in world space (a body-frame offset from the shoulder for a
pose the body carries, or an absolute point for a contact between the two).
"""

import json
import math
import sys

T_END = 168

# --- the render camera's own axes -------------------------------------------
CAM_YAW = 0.65
F = (math.sin(CAM_YAW), math.cos(CAM_YAW))      # screen depth, toward the camera
U = (-F[1], F[0])                               # screen right
PSI_CAM = math.pi / 2 - CAM_YAW                 # yaw that faces the camera
PSI_U = PSI_CAM + math.pi / 2                   # yaw that faces +u
PSI_NEG_U = PSI_CAM - math.pi / 2               # yaw that faces -u


def stage(su, sf, z=0.0):
    return (su * U[0] + sf * F[0], su * U[1] + sf * F[1], z)


def body_vec(psi, x, y):
    c, s = math.cos(psi), math.sin(psi)
    return (x * c - y * s, x * s + y * c)


# --- the two characters (rest data from `describe`) --------------------------
CH = {
    "a": {
        "asset": "assets/quaternius/Superhero_Male/Superhero_Male.usdc",
        "pelvis": (-0.0430, 0.0, 0.9491),
        "ankle_z": 0.0858,
        "shoulder": (-0.0224, 0.2120, 0.5064),
        "hip": (0.0070, 0.1143, 0.0221),
        "ankle": (-0.0445, 0.1143, -0.8626),
        "reach_arm": 0.4947,
        "reach_leg": 0.888,
    },
    "b": {
        "asset": "assets/quaternius/Superhero_Female/Superhero_Female.usdc",
        "pelvis": (-0.0457, 0.0, 0.9318),
        "ankle_z": 0.0711,
        "shoulder": (-0.0086, 0.1516, 0.4863),
        "hip": (-0.0061, 0.1114, 0.0123),
        "ankle": (-0.0308, 0.1114, -0.8611),
        "reach_arm": 0.4896,
        "reach_leg": 0.874,
    },
}

# --- keyed curves over clip time --------------------------------------------
def interp(keys, t):
    """A keyed curve: [(time, value, mode)].  `mode` eases the segment that
    ends at that key: 's' smoothstep, 'l' linear."""
    if t <= keys[0][0]:
        return keys[0][1]
    for i in range(1, len(keys)):
        t1, v1 = keys[i][0], keys[i][1]
        if t <= t1:
            t0, v0 = keys[i - 1][0], keys[i - 1][1]
            mode = keys[i][2] if len(keys[i]) > 2 else "s"
            u = 0.0 if t1 <= t0 else (t - t0) / (t1 - t0)
            if mode == "s":
                u = u * u * (3.0 - 2.0 * u)
            if isinstance(v0, (tuple, list)):
                return tuple(a + (b - a) * u for a, b in zip(v0, v1))
            return v0 + (v1 - v0) * u
    return keys[-1][1]


# --- the timeline in stage coordinates --------------------------------------
POS = {
    "a": [(1, (-0.90, 0.00)), (30, (-0.90, 0.00)), (54, (-0.34, 0.00)),
          (60, (-0.34, 0.00)), (68, (-0.16, 0.24), "l"), (80, (0.14, 0.24), "l"),
          (98, (0.55, 0.20)),
          (116, (0.55, 0.20)), (130, (0.42, 0.36), "l"), (142, (0.12, 0.26), "l"),
          (154, (-0.11, 0.03)), (168, (-0.12, 0.02))],
    "b": [(1, (0.90, 0.00)), (30, (0.90, 0.00)), (54, (0.34, 0.00)),
          (60, (0.34, 0.00)), (68, (0.16, -0.24), "l"), (80, (-0.14, -0.24), "l"),
          (100, (-0.55, -0.20)),
          (122, (-0.12, -0.05)), (134, (0.08, -0.11), "l"),
          (150, (0.28, -0.16)), (168, (0.30, -0.17))],
}
YAW = {
    "a": [(1, PSI_U), (118, PSI_U), (146, PSI_CAM), (168, PSI_CAM)],
    "b": [(1, PSI_NEG_U), (92, PSI_NEG_U), (108, PSI_U), (132, PSI_U),
          (152, PSI_CAM), (168, PSI_CAM)],
}
DZ = {  # pelvis height offset from rest, so the legs leave their straight rest pose
    "a": [(1, -0.020), (30, -0.020), (34, -0.080), (52, -0.080), (56, -0.025),
          (62, -0.025), (66, -0.080), (96, -0.080), (102, -0.025), (116, -0.025),
          (122, -0.070), (146, -0.025), (168, -0.025)],
    "b": [(1, -0.020), (30, -0.020), (34, -0.075), (52, -0.075), (56, -0.025),
          (62, -0.025), (66, -0.075), (96, -0.075), (104, -0.060), (118, -0.045),
          (132, -0.065), (152, -0.025), (168, -0.025)],
}
LEAN = {  # spine_01 and spine_02 pitch, + is forward
    "a": [(1, 0.02), (30, 0.02), (40, 0.09), (54, 0.05), (60, 0.00), (70, 0.09),
          (96, 0.09), (104, 0.01), (116, 0.00), (124, -0.10), (140, -0.08),
          (154, 0.00), (168, 0.00)],
    "b": [(1, 0.02), (30, 0.02), (40, 0.09), (54, 0.05), (60, 0.00), (70, 0.09),
          (96, 0.09), (108, 0.04), (118, 0.10), (132, 0.04), (150, 0.08),
          (168, 0.08)],
}


def pelvis_w(c, t):
    su, sf = interp(POS[c], t)
    x, y, _ = stage(su, sf)
    return (x, y, CH[c]["pelvis"][2] + interp(DZ[c], t))


def yaw_of(c, t):
    return interp(YAW[c], t)


def lean(c, t):
    return interp(LEAN[c], t)


def body_pt(c, t, off):
    px, py, pz = pelvis_w(c, t)
    dx, dy = body_vec(yaw_of(c, t), off[0], off[1])
    return (px + dx, py + dy, pz + off[2])


def side_sign(side):
    return 1.0 if side == "l" else -1.0


def shoulder_w(c, side, t):
    x, y, z = CH[c]["shoulder"]
    return body_pt(c, t, (x, side_sign(side) * y, z))


def hip_w(c, side, t):
    x, y, z = CH[c]["hip"]
    return body_pt(c, t, (x, side_sign(side) * y, z))


# --- arm poses: offsets in the body frame from the shoulder, (fwd, out, up) --
def arm_pose(c, side, off):
    def f(t):
        sx, sy, sz = shoulder_w(c, side, t)
        dx, dy = body_vec(yaw_of(c, t), off[0], side_sign(side) * off[1])
        return (sx + dx, sy + dy, sz + off[2])
    return f


HANG = (0.02, 0.05, -0.44)
WAVE = (0.10, 0.20, 0.38)


def add3(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def lerp3(a, b, u):
    return (a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u, a[2] + (b[2] - a[2]) * u)


# --- contact points shared by two hands -------------------------------------
def high_five(c, side):
    """The point where the two palms meet, offset to the caller's own side."""
    sign = -1.0 if c == "a" else 1.0
    p = stage(sign * 0.06, 0.0, 1.48)
    return lambda t: p


def grip(c, side):
    """The point where 乙's right hand holds 甲's right wrist: the middle of the
    two right shoulders, a little below them, each side of it by 4 cm."""
    def f(t):
        sa = pelvis_w("a", t)
        sb = pelvis_w("b", t)
        mid = ((sa[0] + sb[0]) * 0.5, (sa[1] + sb[1]) * 0.5, (sa[2] + sb[2]) * 0.5 + 0.30)
        d = (sb[0] - sa[0], sb[1] - sa[1], 0.0)
        n = math.sqrt(d[0] ** 2 + d[1] ** 2 + d[2] ** 2) or 1.0
        d = (d[0] / n, d[1] / n, d[2] / n)
        s = -0.045 if c == "a" else 0.045
        return (mid[0] + d[0] * s, mid[1] + d[1] * s, mid[2] + d[2] * s)
    return f


def shoulder_hand(c, side):
    """乙's left hand resting on 甲's left shoulder."""
    def f(t):
        x, y, z = shoulder_w("a", "l", t)
        # a hand's width out and a little above the joint
        ux, uy = body_vec(yaw_of("a", t), 0.0, 0.10)
        return (x + ux, y + uy, z + 0.06)
    return f


# --- the arm keys of each limb ----------------------------------------------
def arm_keys():
    keys = {}
    a_r = [
        (1, arm_pose("a", "r", HANG)),
        (4, arm_pose("a", "r", HANG)),
        (14, arm_pose("a", "r", WAVE)),
        (18, arm_pose("a", "r", (0.10, 0.08, 0.40))),
        (22, arm_pose("a", "r", (0.10, 0.30, 0.29))),
        (26, arm_pose("a", "r", (0.10, 0.08, 0.40))),
        (30, arm_pose("a", "r", (0.10, 0.30, 0.29))),
        (34, arm_pose("a", "r", WAVE)),
        (44, arm_pose("a", "r", HANG)),
        (42, arm_pose("a", "r", (0.05, 0.06, -0.44))),
        (48, arm_pose("a", "r", (0.20, 0.05, -0.38))),
        (52, arm_pose("a", "r", (0.30, 0.05, 0.10))),
        (56, high_five("a", "r")),
        (60, high_five("a", "r")),
        (66, arm_pose("a", "r", (0.20, 0.20, -0.20))),
        (72, arm_pose("a", "r", (0.06, 0.08, -0.42))),
        (80, arm_pose("a", "r", (0.20, 0.06, -0.38))),
        (88, arm_pose("a", "r", (0.02, 0.06, -0.44))),
        (96, arm_pose("a", "r", (0.02, 0.06, -0.44))),
        (112, arm_pose("a", "r", (0.02, 0.06, -0.44))),
        (118, grip("a", "r")),
        (140, grip("a", "r")),
        (152, arm_pose("a", "r", HANG)),
        (168, arm_pose("a", "r", HANG)),
    ]
    a_l = [
        (1, arm_pose("a", "l", HANG)),
        (30, arm_pose("a", "l", HANG)),
        (36, arm_pose("a", "l", (0.18, 0.05, -0.38))),
        (42, arm_pose("a", "l", (0.02, 0.06, -0.44))),
        (48, arm_pose("a", "l", (0.02, 0.06, -0.44))),
        (54, arm_pose("a", "l", (0.16, 0.05, -0.40))),
        (60, arm_pose("a", "l", (0.02, 0.06, -0.44))),
        (68, arm_pose("a", "l", (0.18, 0.05, -0.38))),
        (76, arm_pose("a", "l", (0.02, 0.06, -0.44))),
        (84, arm_pose("a", "l", (0.18, 0.05, -0.38))),
        (92, arm_pose("a", "l", (0.02, 0.06, -0.44))),
        (104, arm_pose("a", "l", (0.02, 0.06, -0.44))),
        (124, arm_pose("a", "l", (0.08, 0.30, -0.08))),
        (138, arm_pose("a", "l", (0.08, 0.26, -0.18))),
        (152, arm_pose("a", "l", HANG)),
        (168, arm_pose("a", "l", HANG)),
    ]
    b_l = [
        (1, arm_pose("b", "l", HANG)),
        (4, arm_pose("b", "l", HANG)),
        (14, arm_pose("b", "l", WAVE)),
        (18, arm_pose("b", "l", (0.10, 0.08, 0.40))),
        (22, arm_pose("b", "l", (0.10, 0.30, 0.29))),
        (26, arm_pose("b", "l", (0.10, 0.08, 0.40))),
        (30, arm_pose("b", "l", (0.10, 0.30, 0.29))),
        (34, arm_pose("b", "l", WAVE)),
        (44, arm_pose("b", "l", HANG)),
        (42, arm_pose("b", "l", (0.05, 0.06, -0.44))),
        (48, arm_pose("b", "l", (0.20, 0.05, -0.38))),
        (52, arm_pose("b", "l", (0.30, 0.05, 0.10))),
        (56, high_five("b", "l")),
        (60, high_five("b", "l")),
        (66, arm_pose("b", "l", (0.20, 0.20, -0.20))),
        (72, arm_pose("b", "l", (0.06, 0.08, -0.42))),
        (80, arm_pose("b", "l", (0.20, 0.06, -0.38))),
        (88, arm_pose("b", "l", (0.02, 0.06, -0.44))),
        (96, arm_pose("b", "l", (0.02, 0.06, -0.44))),
        (112, arm_pose("b", "l", (0.02, 0.06, -0.44))),
        (140, arm_pose("b", "l", (0.02, 0.06, -0.44))),
        (152, shoulder_hand("b", "l")),
        (160, shoulder_hand("b", "l")),
        (168, shoulder_hand("b", "l")),
    ]
    b_r = [
        (1, arm_pose("b", "r", HANG)),
        (30, arm_pose("b", "r", HANG)),
        (36, arm_pose("b", "r", (0.18, 0.05, -0.38))),
        (42, arm_pose("b", "r", (0.02, 0.06, -0.44))),
        (48, arm_pose("b", "r", (0.02, 0.06, -0.44))),
        (54, arm_pose("b", "r", (0.16, 0.05, -0.40))),
        (60, arm_pose("b", "r", (0.02, 0.06, -0.44))),
        (68, arm_pose("b", "r", (0.18, 0.05, -0.38))),
        (76, arm_pose("b", "r", (0.02, 0.06, -0.44))),
        (84, arm_pose("b", "r", (0.18, 0.05, -0.38))),
        (92, arm_pose("b", "r", (0.02, 0.06, -0.44))),
        (104, arm_pose("b", "r", (0.10, 0.08, -0.40))),
        (112, arm_pose("b", "r", (0.32, 0.05, -0.12))),
        (118, grip("b", "r")),
        (140, grip("b", "r")),
        (152, arm_pose("b", "r", HANG)),
        (168, arm_pose("b", "r", HANG)),
    ]
    keys[("a", "r")] = a_r
    keys[("a", "l")] = a_l
    keys[("b", "l")] = b_l
    keys[("b", "r")] = b_r
    return keys


ARM_KEYS = arm_keys()


def arm_target(c, side, t):
    keys = ARM_KEYS[(c, side)]
    if t <= keys[0][0]:
        return keys[0][1](t)
    for i in range(1, len(keys)):
        t1 = keys[i][0]
        if t <= t1:
            t0 = keys[i - 1][0]
            u = 0.0 if t1 <= t0 else (t - t0) / (t1 - t0)
            u = u * u * (3.0 - 2.0 * u)
            return lerp3(keys[i - 1][1](t), keys[i][1](t), u)
    return keys[-1][1](t)


# --- legs: a footfall planner ------------------------------------------------
def plant_ideal(c, side, t):
    """Where the ankle would be if the foot stood directly under the pelvis."""
    px, py, _ = pelvis_w(c, t)
    ax, ay, _ = CH[c]["ankle"]
    bx, by = body_vec(yaw_of(c, t), ax, side_sign(side) * ay)
    return (px + bx, py + by, CH[c]["ankle_z"])


def plan_feet(c, swing=5, advance=1, threshold=0.08):
    """Decide, frame by frame, when each foot has drifted too far from where it
    should stand and takes a step to where the pelvis will be on landing."""
    busy_until = 0
    current = {"l": plant_ideal(c, "l", 1), "r": plant_ideal(c, "r", 1)}
    plans = {"l": [], "r": []}
    t = 1
    next_side = "l"
    while t < T_END:
        if t <= busy_until:
            t += 1
            continue
        errs = {}
        for side in ("l", "r"):
            ideal = plant_ideal(c, side, t)
            here = current[side]
            errs[side] = math.hypot(ideal[0] - here[0], ideal[1] - here[1])
        side = "l" if errs["l"] > errs["r"] else "r"
        if errs[side] <= threshold:
            t += 1
            continue
        if errs[side] < threshold * 0.6 and next_side in errs and errs[next_side] > threshold:
            side = next_side
        te = min(t + swing, T_END)
        target = plant_ideal(c, side, min(te + advance, T_END))
        plans[side].append((t, te, target))
        current[side] = target
        busy_until = te
        next_side = "r" if side == "l" else "l"
        t = te + 1
    return plans


LIFT = 0.07
PLANS = {"a": plan_feet("a"), "b": plan_feet("b")}


def ankle_track(c, side):
    """Positions of one ankle over the clip: planted, swung in an arc, planted."""
    start = plant_ideal(c, side, 1)
    keys = [(1, start, "l")]
    current = start
    for ts, te, to in PLANS[c][side]:
        mid = lerp3(current, to, 0.5)
        mid = (mid[0], mid[1], max(current[2], to[2]) + LIFT)
        keys.append((ts, current, "s"))
        keys.append(((ts + te) * 0.5, mid, "s"))
        keys.append((te, to, "s"))
        current = to
    keys.append((T_END, current, "l"))
    return keys


# --- poles -------------------------------------------------------------------
FOOT_FIX = {}


def load_foot_fix():
    """Angles for the ankle `turn` that levels each foot, measured by a first
    pass: the foot follows the shin under `ik_2bone`, so it has to be turned
    back about its own hinge to lie flat on the ground."""
    import os
    here = os.path.dirname(os.path.abspath(__file__))
    path = os.path.join(here, "foot_fix.json")
    if os.path.exists(path):
        with open(path, encoding="utf-8") as handle:
            FOOT_FIX.update(json.load(handle))


load_foot_fix()


def leg_pole(c, side):
    def f(t):
        return body_pt(c, t, (0.9, side_sign(side) * 0.07, 0.02))
    return f


def arm_pole(c, side):
    def f(t):
        return body_pt(c, t, (0.0, side_sign(side) * 0.40, -0.30))
    return f


# --- the graph ---------------------------------------------------------------
def track(fn, size=3):
    return [[float(t), [float(x) for x in fn(t)]] for t in range(1, T_END + 1)]


def curve(fn):
    return [[float(t), float(fn(t))] for t in range(1, T_END + 1)]


def build():
    times = [float(t) for t in range(1, T_END + 1)]
    nodes = [
        {"id": "a", "type": "import", "asset": CH["a"]["asset"]},
        {"id": "b", "type": "import", "asset": CH["b"]["asset"]},
        {"id": "pair", "type": "merge", "inputs": ["a", "b"]},
        {"id": "hold", "type": "freeze", "input": "pair", "at": 1.0},
    ]
    prev = "hold"

    def add(node):
        nonlocal prev
        node["input"] = prev
        nodes.append(node)
        prev = node["id"]
        return node["id"]

    for c in ("a", "b"):
        rest = CH[c]["pelvis"]
        by = [[t, [pelvis_w(c, t)[i] - rest[i] for i in range(3)]] for t in times]
        add({"id": f"pelvis_{c}", "type": "move", "joint": f"{c}:pelvis", "by": by})
        add({"id": f"yaw_{c}", "type": "turn", "joint": f"{c}:pelvis",
             "axis": {"world": [0.0, 0.0, 1.0]}, "angle": curve(lambda t, c=c: yaw_of(c, t))})
        for joint, tag in ((f"{c}:spine_01", "spine1"), (f"{c}:spine_02", "spine2")):
            add({"id": f"{tag}_{c}", "type": "turn", "joint": joint,
                 "axis": {"local": [1.0, 0.0, 0.0]},
                 "angle": curve(lambda t, c=c: lean(c, t))})
    for c in ("a", "b"):
        for side in ("l", "r"):
            add({"id": f"leg_{c}{side}", "type": "ik_2bone",
                 "root": f"{c}:thigh_{side}", "middle": f"{c}:calf_{side}",
                 "end": f"{c}:foot_{side}",
                 "target": {"path": track(lambda t, c=c, side=side: interp(ankle_track(c, side), t))},
                 "pole": {"toward": {"path": track(leg_pole(c, side))}}})
        for side in ("l", "r"):
            angles = FOOT_FIX.get(f"{c}{side}")
            if not angles:
                continue
            add({"id": f"ankle_{c}{side}", "type": "turn", "joint": f"{c}:foot_{side}",
                 "axis": {"local": [1.0, 0.0, 0.0]},
                 "angle": [[float(t), float(angles[t - 1])] for t in range(1, T_END + 1)]})
    for c in ("a", "b"):
        for side in ("l", "r"):
            add({"id": f"arm_{c}{side}", "type": "ik_2bone",
                 "root": f"{c}:upperarm_{side}", "middle": f"{c}:lowerarm_{side}",
                 "end": f"{c}:hand_{side}",
                 "target": {"path": track(lambda t, c=c, side=side: arm_target(c, side, t))},
                 "pole": {"toward": {"path": track(arm_pole(c, side))}}})
    # 乙's wrist folds so the hand lies across 甲's shoulder instead of pointing up
    nodes.append({"id": "wrist_b_l", "type": "turn", "input": prev, "joint": "b:hand_l",
                  "axis": {"local": [1.0, 0.0, 0.0]},
                  "angle": curve(lambda t: -0.95 * min(1.0, max(0.0, (t - 146.0) / 12.0)))})
    return {"times": {"start": 1.0, "end": float(T_END), "step": 1.0}, "nodes": nodes}


def report():
    """Print the worst reach ratios so an unreachable target is caught here."""
    out = []
    for c in ("a", "b"):
        for side in ("l", "r"):
            worst_leg = max(
                (math.dist(hip_w(c, side, t), interp(ankle_track(c, side), t)) / CH[c]["reach_leg"], t)
                for t in range(1, T_END + 1))
            worst_arm = max(
                (math.dist(shoulder_w(c, side, t), arm_target(c, side, t)) / CH[c]["reach_arm"], t)
                for t in range(1, T_END + 1))
            out.append(f"{c} {side}: leg {worst_leg[0]:.3f} at {worst_leg[1]:.0f}, "
                       f"arm {worst_arm[0]:.3f} at {worst_arm[1]:.0f}")
    return "\n".join(out)


def main(argv):
    graph = build()
    if "--report" in argv:
        print(report())
    if "--no-write" not in argv:
        path = argv[argv.index("--out") + 1] if "--out" in argv else "graph.json"
        with open(path, "w", encoding="utf-8") as handle:
            json.dump(graph, handle, indent=1)
            handle.write("\n")
        print(f"wrote {path} ({len(graph['nodes'])} nodes)")


if __name__ == "__main__":
    main(sys.argv[1:])
