"""Author the bro-storyboard animation graph: two characters and an animated camera.

The choreography is written here as key tracks (pelvis, yaw, footfalls, arm
targets, camera eye/target).  ``build()`` turns it into the graph document that
``graph.json`` holds; ``build.py`` runs it against the daemon.
"""

import json
import math
import os
import sys

REST = {'a': {'pelvis': [-0.043, 0.0, 0.9491],
       'spine_01': [-0.0069, 0.0, 1.072],
       'spine_02': [0.0039, -0.0, 1.1778],
       'spine_03': [0.0069, -0.0, 1.3109],
       'neck_01': [-0.0414, 0.0, 1.5205],
       'Head': [-0.0174, 0.0, 1.5998],
       'clavicle_l': [0.0335, 0.0314, 1.4953],
       'clavicle_r': [0.0335, -0.0314, 1.4953],
       'upperarm_l': [-0.0654, 0.212012, 1.4555],
       'upperarm_r': [-0.0654, -0.212011, 1.4555],
       'lowerarm_l': [-0.073, 0.463011, 1.4555],
       'lowerarm_r': [-0.073, -0.463011, 1.4555],
       'hand_l': [-0.0654, 0.706487, 1.4555],
       'hand_r': [-0.0654, -0.706487, 1.4555],
       'middle_01_l': [-0.050286, 0.821926, 1.450818],
       'middle_01_r': [-0.050287, -0.821926, 1.450818],
       'index_01_l': [-0.024757, 0.823889, 1.448341],
       'index_01_r': [-0.024757, -0.823889, 1.448341],
       'thigh_l': [-0.036, 0.114305, 0.9712],
       'thigh_r': [-0.036, -0.114305, 0.9712],
       'calf_l': [-0.0361, 0.114305, 0.5424],
       'calf_r': [-0.0361, -0.114305, 0.5424],
       'foot_l': [-0.0875, 0.114305, 0.0865],
       'foot_r': [-0.0875, -0.114305, 0.0865],
       'ball_l': [0.0547, 0.114305, 0.0152],
       'ball_r': [0.0547, -0.114305, 0.0152],
       'ball_leaf_l': [0.1336, 0.114305, 0.0152],
       'ball_leaf_r': [0.1336, -0.114305, 0.0152]},
 'a_len': {'pelvis': 0.950074,
           'spine_01': 0.128092,
           'spine_02': 0.10635,
           'spine_03': 0.133134,
           'neck_01': 0.215093,
           'Head': 0.082852,
           'clavicle_l': 0.188936,
           'clavicle_r': 0.188936,
           'upperarm_l': 0.209728,
           'upperarm_r': 0.209728,
           'lowerarm_l': 0.251115,
           'lowerarm_r': 0.251115,
           'hand_l': 0.243594,
           'hand_r': 0.243594,
           'middle_01_l': 0.116518,
           'middle_01_r': 0.116518,
           'index_01_l': 0.124445,
           'index_01_r': 0.124445,
           'thigh_l': 0.116632,
           'thigh_r': 0.116632,
           'calf_l': 0.4288,
           'calf_r': 0.4288,
           'foot_l': 0.458788,
           'foot_r': 0.458788,
           'ball_l': 0.159074,
           'ball_r': 0.159074,
           'ball_leaf_l': 0.0789,
           'ball_leaf_r': 0.0789},
 'b': {'pelvis': [-0.0457, 0.0, 0.9318],
       'spine_01': [-0.0151, 0.0, 1.0546],
       'spine_02': [-0.0023, 0.0, 1.1642],
       'spine_03': [-0.0017, 0.0, 1.2906],
       'neck_01': [-0.0406, 0.0, 1.4849],
       'Head': [-0.0109, 0.0, 1.5496],
       'clavicle_l': [0.016, 0.0293, 1.4305],
       'clavicle_r': [0.016, -0.0293, 1.4305],
       'upperarm_l': [-0.0543, 0.1516, 1.4181],
       'upperarm_r': [-0.0543, -0.1516, 1.4181],
       'lowerarm_l': [-0.0588, 0.3919, 1.4181],
       'lowerarm_r': [-0.0588, -0.3919, 1.4181],
       'hand_l': [-0.0516, 0.6411, 1.4181],
       'hand_r': [-0.0516, -0.6411, 1.4181],
       'middle_01_l': [-0.0423, 0.7276, 1.4162],
       'middle_01_r': [-0.0423, -0.7276, 1.4162],
       'index_01_l': [-0.0168, 0.7299, 1.4139],
       'index_01_r': [-0.0168, -0.7299, 1.4139],
       'thigh_l': [-0.0518, 0.1114, 0.9441],
       'thigh_r': [-0.0518, -0.1114, 0.9441],
       'calf_l': [-0.0323, 0.1114, 0.5347],
       'calf_r': [-0.0323, -0.1114, 0.5347],
       'foot_l': [-0.076501, 0.1114, 0.0707],
       'foot_r': [-0.076501, -0.1114, 0.0707],
       'ball_l': [0.061799, 0.1114, 0.0148],
       'ball_r': [0.061799, -0.1114, 0.0148],
       'ball_leaf_l': [0.129899, 0.1114, 0.0148],
       'ball_leaf_r': [0.129899, -0.1114, 0.0148]},
 'b_len': {'pelvis': 0.93292,
           'spine_01': 0.126555,
           'spine_02': 0.110345,
           'spine_03': 0.126401,
           'neck_01': 0.198156,
           'Head': 0.071191,
           'clavicle_l': 0.144027,
           'clavicle_r': 0.144027,
           'upperarm_l': 0.141609,
           'upperarm_r': 0.141609,
           'lowerarm_l': 0.240342,
           'lowerarm_r': 0.240342,
           'hand_l': 0.249304,
           'hand_r': 0.249304,
           'middle_01_l': 0.087019,
           'middle_01_r': 0.087019,
           'index_01_l': 0.095468,
           'index_01_r': 0.095468,
           'thigh_l': 0.112243,
           'thigh_r': 0.112243,
           'calf_l': 0.409864,
           'calf_r': 0.409864,
           'foot_l': 0.4661,
           'foot_r': 0.4661,
           'ball_l': 0.14917,
           'ball_r': 0.14917,
           'ball_leaf_l': 0.0681,
           'ball_leaf_r': 0.0681}}

TOTAL = 196
STEP = 2

CAM_BASE = os.environ.get("CAM_BASE", "{work}/cam_base.usdc")
FEMALE = "assets/quaternius/Superhero_Female/Superhero_Female.usdc"
PI = math.pi

# contact timing
T_GRAB = 140.0       # B's palm takes A's wrist
T_RELEASE = 168.0    # the wrist is let go
T_SHOULDER = 180.0   # the palm settles on A's shoulder


# ------------------------------------------------------------------ vector math


def rotz(p, ang):
    c, s = math.cos(ang), math.sin(ang)
    return (c * p[0] - s * p[1], s * p[0] + c * p[1], p[2])


def add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def mul(a, k):
    return (a[0] * k, a[1] * k, a[2] * k)


def norm(a):
    n = math.sqrt(a[0] ** 2 + a[1] ** 2 + a[2] ** 2)
    return (a[0] / n, a[1] / n, a[2] / n) if n > 1e-12 else (0.0, 0.0, 0.0)


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def lerp(a, b, u):
    return (a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u, a[2] + (b[2] - a[2]) * u)


def curve(keys, t):
    """Cubic Hermite through (time, value) keys, one component at a time."""
    if t <= keys[0][0]:
        return tuple(keys[0][1])
    if t >= keys[-1][0]:
        return tuple(keys[-1][1])
    n = len(keys)
    i = 0
    while i < n - 2 and t > keys[i + 1][0]:
        i += 1
    t0, v0 = keys[i]
    t1, v1 = keys[i + 1]

    def slope(j):
        if j <= 0:
            a, b = keys[0], keys[1]
        elif j >= n - 1:
            a, b = keys[-2], keys[-1]
        else:
            a, b = keys[j - 1], keys[j + 1]
        k = 1.0 / (b[0] - a[0])
        return tuple((b[1][m] - a[1][m]) * k for m in range(len(b[1])))

    h = t1 - t0
    u = (t - t0) / h
    m0, m1 = slope(i), slope(i + 1)
    h00 = 2 * u ** 3 - 3 * u ** 2 + 1
    h10 = u ** 3 - 2 * u ** 2 + u
    h01 = -2 * u ** 3 + 3 * u ** 2
    h11 = u ** 3 - u ** 2
    return tuple(
        h00 * v0[k] + h10 * h * m0[k] + h01 * v1[k] + h11 * h * m1[k] for k in range(len(v0))
    )


def key1(keys, t):
    return curve([(k, (v,)) for k, v in keys], t)[0]


def sstep(u):
    u = max(0.0, min(1.0, u))
    return u * u * (3 - 2 * u)


def samples():
    return [float(t) for t in range(0, int(TOTAL) + 1, int(STEP))]


# ------------------------------------------------------------------ characters


class Char:
    def __init__(self, cid, rest_key):
        self.id = cid
        self.rest = REST[rest_key]
        hip, knee, ankle = self.rest["thigh_l"], self.rest["calf_l"], self.rest["foot_l"]
        self.l1 = math.dist(hip, knee)
        self.l2 = math.dist(knee, ankle)

    def restof(self, name):
        return tuple(self.rest[name])

    def pelvis_rest(self):
        return self.restof("pelvis")

    def world(self, name, pelvis_pos, yaw):
        return add(pelvis_pos, rotz(sub(self.restof(name), self.pelvis_rest()), yaw))

    def stance(self, foot, pelvis_pos, yaw):
        p = self.world("foot_" + foot, pelvis_pos, yaw)
        return (p[0], p[1])


A = Char("a", "a")
B = Char("b", "b")


def _pelvis_keys(xs, ys, dzs):
    times = sorted(set([k[0] for k in xs] + [k[0] for k in ys] + [k[0] for k in dzs]))
    return [(t, (key1(xs, t), key1(ys, t), key1(dzs, t))) for t in times]


# --- A (male): starts left at x = -1.30 facing +X

A_X = [
    (0, -1.05), (24, -1.05), (36, -0.85), (48, -0.65), (60, -0.45), (76, -0.45),
    (84, -0.2375), (92, -0.025), (100, 0.1875), (108, 0.40), (140, 0.40),
    (148, 0.20), (156, -0.01), (164, -0.07), (TOTAL, -0.07),
]
A_Y = [(0, 0.18), (140, 0.18), (148, 0.14), (156, 0.08), (164, 0.04), (TOTAL, 0.04)]
A_DZ = [
    (0, -0.03), (12, -0.035), (24, -0.03),
    (30, -0.065), (36, -0.045), (42, -0.065), (48, -0.045), (54, -0.065), (60, -0.035),
    (76, -0.035), (80, -0.065), (84, -0.045), (88, -0.065), (92, -0.045),
    (96, -0.065), (100, -0.045), (104, -0.065), (108, -0.04), (140, -0.04),
    (144, -0.07), (148, -0.05), (152, -0.07), (156, -0.05), (160, -0.07),
    (164, -0.04), (TOTAL, -0.04),
]
A_YAW = [(0, 0.0), (140, 0.0), (148, -0.50), (156, -1.10), (164, -PI / 2), (TOTAL, -PI / 2)]
A_PELVIS = _pelvis_keys(A_X, A_Y, A_DZ)

# --- B (female): starts right at x = +1.30 facing -X

B_X = [
    (0, 1.05), (24, 1.05), (36, 0.85), (48, 0.65), (60, 0.45), (76, 0.45),
    (84, 0.27), (92, 0.09), (100, -0.09), (108, -0.09), (132, -0.09),
    (136, 0.025), (140, 0.14), (148, -0.06), (156, -0.26), (164, -0.35), (TOTAL, -0.35),
]
B_Y = [
    (0, -0.18), (108, -0.18), (132, -0.20), (140, -0.22), (148, -0.16), (156, -0.09),
    (164, -0.04), (TOTAL, -0.04),
]
B_DZ = [
    (0, -0.03), (12, -0.035), (24, -0.03),
    (30, -0.065), (36, -0.045), (42, -0.065), (48, -0.045), (54, -0.065), (60, -0.035),
    (76, -0.035), (80, -0.065), (84, -0.045), (88, -0.065), (92, -0.045),
    (96, -0.065), (100, -0.035),
    (104, -0.06), (108, -0.045), (112, -0.06), (116, -0.045), (120, -0.06), (124, -0.04),
    (128, -0.065), (132, -0.045), (136, -0.065), (140, -0.045), (144, -0.07), (148, -0.05), (152, -0.07),
    (156, -0.05), (160, -0.07), (164, -0.04), (TOTAL, -0.04),
]
B_YAW = [
    (0, PI), (100, PI), (108, 2.30), (116, 1.20), (124, 0.0), (140, 0.0),
    (148, -0.50), (156, -1.10), (164, -PI / 2), (TOTAL, -PI / 2),
]
B_PELVIS = _pelvis_keys(B_X, B_Y, B_DZ)


def pelvis_fn(char, keys):
    rest = char.pelvis_rest()

    def at(t):
        x, y, dz = curve(keys, t)
        return (x, y, rest[2] + dz)

    return at


def yaw_fn(keys):
    def at(t):
        return key1(keys, t)

    return at


A_POS = pelvis_fn(A, A_PELVIS)
A_YAWAT = yaw_fn(A_YAW)
B_POS = pelvis_fn(B, B_PELVIS)
B_YAWAT = yaw_fn(B_YAW)

# ------------------------------------------------------------------ foot plans

LIFT = 0.055


def ankle_at(char, plan, foot, t):
    z_ankle = char.restof("foot_" + foot)[2]
    spans = plan[foot]
    for t0, t1, x, y, yaw in spans:
        if t0 - 1e-9 <= t <= t1 + 1e-9:
            return (x, y, z_ankle), yaw
    for i in range(len(spans) - 1):
        a, b = spans[i], spans[i + 1]
        if a[1] < t < b[0]:
            u = (t - a[1]) / (b[0] - a[1])
            s = sstep(u)
            x = a[2] + (b[2] - a[2]) * s
            y = a[3] + (b[3] - a[3]) * s
            yaw = a[4] + (b[4] - a[4]) * s
            return (x, y, z_ankle + LIFT * math.sin(math.pi * u)), yaw
    raise ValueError("time outside the foot plan")


def foot_points(char, foot, ankle, yaw):
    r_ankle = char.restof("foot_" + foot)
    out = [ankle]
    for name in ("ball_" + foot, "ball_leaf_" + foot):
        off = rotz(sub(char.restof(name), r_ankle), yaw)
        out.append(add(ankle, off))
    return out


def knee_point(char, hip, ankle, forward):
    d = sub(ankle, hip)
    dist = math.sqrt(dot(d, d))
    reach = char.l1 + char.l2
    if dist >= reach - 1e-4:
        u = norm(d)
        return add(hip, mul(u, dist * char.l1 / reach))
    u = norm(d)
    d1 = (char.l1 ** 2 - char.l2 ** 2 + dist * dist) / (2 * dist)
    r = math.sqrt(max(char.l1 ** 2 - d1 ** 2, 0.0))
    centre = add(hip, mul(u, d1))
    v = norm(sub(forward, mul(u, dot(forward, u))))
    return add(centre, mul(v, r))


def make_plan(char, pos_fn, yaw_fn, steps):
    """steps: (t_lift, t_land, foot, rule, amount, follow)

    ``fwd`` lands under the pelvis as it is at ``follow``; ``pivot`` lands under
    the pelvis at the landing yaw; ``back`` lands ``amount`` behind the pelvis;
    ``at`` lands on an explicit ``(x, y, yaw)``.
    """
    plan = {"l": [], "r": []}
    start_pos = pos_fn(0.0)
    pending = {
        f: (0.0, char.stance(f, start_pos, yaw_fn(0.0)) + (yaw_fn(0.0),)) for f in ("l", "r")
    }
    for t_lift, t_land, foot, rule, amount, follow in steps:
        t0, (sx, sy, syaw) = pending[foot]
        plan[foot].append((t0, t_lift, sx, sy, syaw))
        if rule == "at":
            px, py, yaw = amount
        elif rule == "pivot":
            px, py = char.stance(foot, pos_fn(t_land), yaw_fn(t_land))
            yaw = yaw_fn(t_land)
        elif rule == "fwd":
            px, py = char.stance(foot, pos_fn(follow), yaw_fn(t_land))
            yaw = yaw_fn(t_land)
        else:  # back
            px, py = char.stance(foot, pos_fn(t_land), yaw_fn(t_land))
            fx, fy = math.cos(yaw_fn(t_land)), math.sin(yaw_fn(t_land))
            px -= amount * fx
            py -= amount * fy
            yaw = yaw_fn(t_land)
        pending[foot] = (t_land, (px, py, yaw))
    for foot in ("l", "r"):
        t0, (sx, sy, syaw) = pending[foot]
        plan[foot].append((t0, TOTAL, sx, sy, syaw))
    return plan


A_STEPS = [
    (24, 36, "r", "fwd", 0.0, 48),
    (36, 48, "l", "fwd", 0.0, 60),
    (48, 60, "r", "fwd", 0.0, 72),
    (76, 84, "r", "fwd", 0.0, 92),
    (84, 92, "l", "fwd", 0.0, 100),
    (92, 100, "r", "fwd", 0.0, 108),
    (100, 108, "l", "fwd", 0.0, 116),
    (140, 148, "r", "at", (-0.10, 0.06, -0.55), 0),
    (148, 156, "l", "at", (0.10, 0.07, -1.15), 0),
    (156, 164, "r", "at", (-0.1843, 0.0845, -PI / 2), 0),
]
B_STEPS = [
    (24, 36, "l", "fwd", 0.0, 48),
    (36, 48, "r", "fwd", 0.0, 60),
    (48, 60, "l", "fwd", 0.0, 72),
    (76, 84, "l", "fwd", 0.0, 92),
    (84, 92, "r", "fwd", 0.0, 100),
    (92, 100, "l", "fwd", 0.0, 108),
    (100, 108, "r", "pivot", 0.0, 0),
    (108, 116, "l", "pivot", 0.0, 0),
    (116, 124, "r", "pivot", 0.0, 0),
    (124, 132, "r", "fwd", 0.0, 140),
    (132, 140, "l", "fwd", 0.0, 140),
    (140, 148, "r", "at", (-0.18, -0.16, -0.55), 0),
    (148, 156, "l", "at", (-0.16, -0.02, -1.15), 0),
    (156, 164, "r", "at", (-0.461, -0.009, -PI / 2), 0),
]

A_PLAN = make_plan(A, A_POS, A_YAWAT, A_STEPS)
B_PLAN = make_plan(B, B_POS, B_YAWAT, B_STEPS)

# ------------------------------------------------------------------ arm keys
# Arm targets and elbow-pole points are written in the body's own frame: x
# forward, y to the character's left, z up from the pelvis.  They become world
# paths at each sampled time, so a keyed reach travels with the body.

A_ARM_R = [
    (0, (0.03, -0.235, 0.06)),
    (8, (0.10, -0.34, 0.66)), (12, (0.12, -0.46, 0.68)), (17, (0.10, -0.26, 0.64)),
    (22, (0.12, -0.46, 0.68)), (27, (0.10, -0.28, 0.64)),
    (34, (0.03, -0.24, 0.07)), (40, (0.10, -0.235, 0.06)), (48, (-0.02, -0.235, 0.06)),
    (56, (0.10, -0.235, 0.06)), (60, (0.02, -0.24, 0.07)),
    (64, (0.12, -0.24, 0.36)), (68, (0.37, -0.21, 0.61)), (72, (0.37, -0.21, 0.61)),
    (78, (0.30, -0.23, 0.50)), (84, (0.04, -0.24, 0.08)),
    (88, (0.10, -0.235, 0.06)), (96, (-0.02, -0.235, 0.06)), (104, (0.10, -0.235, 0.06)),
    (112, (0.02, -0.24, 0.07)), (140, (0.00, -0.32, 0.18)), (148, (0.00, -0.34, 0.18)),
    (156, (0.08, -0.40, 0.22)), (164, (0.10, -0.40, 0.25)), (176, (0.08, -0.40, 0.24)),
    (186, (0.00, -0.32, 0.13)), (TOTAL, (0.03, -0.235, 0.07)),
]
A_POLE_R = [
    (0, (-0.55, -0.30, 0.42)), (8, (-0.10, -0.85, 0.15)), (30, (-0.10, -0.85, 0.15)),
    (40, (-0.55, -0.30, 0.42)), (60, (-0.55, -0.30, 0.42)), (66, (0.0, -0.70, 0.05)),
    (74, (0.0, -0.70, 0.05)), (84, (-0.55, -0.30, 0.42)), (138, (-0.55, -0.30, 0.42)),
    (156, (-0.60, -0.20, 0.35)), (TOTAL, (-0.60, -0.25, 0.38)),
]
A_ARM_L = [
    (0, (0.03, 0.235, 0.06)), (24, (0.03, 0.235, 0.06)), (40, (-0.04, 0.235, 0.06)),
    (48, (0.10, 0.235, 0.06)), (56, (-0.04, 0.235, 0.06)), (64, (0.10, 0.235, 0.06)),
    (76, (0.03, 0.235, 0.06)), (88, (-0.04, 0.235, 0.06)), (96, (0.10, 0.235, 0.06)),
    (104, (-0.04, 0.235, 0.06)), (112, (0.10, 0.235, 0.06)), (140, (0.10, 0.235, 0.07)),
    (148, (0.00, 0.23, 0.10)), (156, (-0.14, 0.22, 0.12)), (164, (-0.20, 0.21, 0.12)),
    (TOTAL, (-0.12, 0.23, 0.09)),
]
A_POLE_L = [
    (0, (-0.55, 0.30, 0.42)), (156, (-0.60, 0.20, 0.35)), (TOTAL, (-0.55, 0.25, 0.38)),
]

B_ARM_R = [
    (0, (0.03, -0.185, 0.115)),
    (8, (0.10, -0.26, 0.60)), (12, (0.12, -0.38, 0.62)), (17, (0.10, -0.18, 0.58)),
    (22, (0.12, -0.38, 0.62)), (27, (0.10, -0.20, 0.58)),
    (34, (0.03, -0.19, 0.12)), (40, (0.10, -0.185, 0.115)), (48, (-0.02, -0.185, 0.115)),
    (56, (0.10, -0.185, 0.115)), (60, (0.02, -0.19, 0.12)),
    (64, (0.12, -0.19, 0.34)), (68, (0.37, -0.17, 0.58)), (72, (0.37, -0.17, 0.58)),
    (78, (0.30, -0.21, 0.48)), (84, (0.04, -0.19, 0.12)),
    (88, (0.10, -0.185, 0.115)), (96, (-0.02, -0.185, 0.115)), (104, (0.10, -0.185, 0.115)),
    (112, (0.02, -0.19, 0.12)), (126, (0.05, -0.20, 0.13)), (134, (0.16, -0.18, 0.24)),
    (140, (0.22, -0.14, 0.30)), (TOTAL, (0.22, -0.14, 0.30)),
]
B_POLE_R = [
    (0, (-0.55, -0.30, 0.40)), (8, (-0.10, -0.80, 0.15)), (30, (-0.10, -0.80, 0.15)),
    (40, (-0.55, -0.30, 0.40)), (60, (-0.55, -0.30, 0.40)), (66, (0.0, -0.65, 0.05)),
    (74, (0.0, -0.65, 0.05)), (84, (-0.55, -0.30, 0.40)), (128, (-0.55, -0.30, 0.40)),
    (140, (0.20, -0.55, 0.20)), (TOTAL, (0.20, -0.55, 0.20)),
]
B_ARM_L = [
    (0, (0.03, 0.185, 0.115)), (24, (0.03, 0.185, 0.115)), (40, (-0.04, 0.185, 0.115)),
    (48, (0.10, 0.185, 0.115)), (56, (-0.04, 0.185, 0.115)), (64, (0.10, 0.185, 0.115)),
    (76, (0.03, 0.185, 0.115)), (88, (-0.04, 0.185, 0.115)), (96, (0.10, 0.185, 0.115)),
    (104, (-0.04, 0.185, 0.115)), (112, (0.10, 0.185, 0.115)), (132, (0.02, 0.19, 0.12)),
    (140, (0.02, 0.19, 0.12)), (150, (-0.12, 0.19, 0.14)), (164, (-0.22, 0.185, 0.17)),
    (TOTAL, (-0.12, 0.19, 0.12)),
]
B_POLE_L = [(0, (-0.55, 0.30, 0.40)), (TOTAL, (-0.55, 0.30, 0.40))]

def drag_wrist(t):
    """Where A's right wrist is while B has hold of it: between the two bodies."""
    a, b = A_POS(t), B_POS(t)
    return (a[0] + 0.55 * (b[0] - a[0]), a[1] + 0.55 * (b[1] - a[1]), a[2] + 0.17)


# splice the world-space drag keys into A's right-arm table, in body terms
A_ARM_R = [(t, v) for t, v in A_ARM_R if not (140 <= t <= 186)] + [
    (
        t,
        tuple(
            round(v, 4)
            for v in rotz(sub(drag_wrist(t), A_POS(t)), -A_YAWAT(t))
        ),
    )
    for t in (140, 148, 156, 164, 172, 178, 186)
]
A_ARM_R.sort(key=lambda k: k[0])

# ------------------------------------------------------------------ camera

CAM_EYE = [
    (0, (-0.05, -4.20, 1.70)), (24, (0.00, -3.90, 1.65)), (48, (0.00, -3.30, 1.55)),
    (68, (0.00, -2.80, 1.50)), (92, (0.25, -2.75, 1.48)), (116, (0.10, -2.75, 1.48)),
    (140, (0.12, -2.70, 1.46)), (164, (-0.20, -2.55, 1.46)), (TOTAL, (-0.21, -2.42, 1.45)),
]
CAM_TARGET = [
    (0, (0.00, 0.00, 1.10)), (24, (0.00, 0.00, 1.10)), (48, (0.00, 0.00, 1.12)),
    (68, (0.00, 0.00, 1.15)), (92, (0.05, 0.00, 1.12)), (116, (0.08, 0.00, 1.12)),
    (140, (0.14, 0.00, 1.10)), (164, (-0.20, 0.00, 1.05)), (TOTAL, (-0.21, 0.04, 0.98)),
]


# ------------------------------------------------------------------ graph


def arm_path(keys, pos_fn, yaw_fn, times):
    """Body-relative keys -> a world path over the sampled times."""
    return [[t, [round(v, 5) for v in add(pos_fn(t), rotz(curve(keys, t), yaw_fn(t)))]] for t in times]


def arm_node(cid, char, side, prev, arm_keys, pole_keys, pos_fn, yaw_fn, times):
    return {
        "id": cid,
        "type": "ik_2bone",
        "input": prev,
        "root": f"{char.id}:upperarm_{side}",
        "middle": f"{char.id}:lowerarm_{side}",
        "end": f"{char.id}:hand_{side}",
        "target": {"path": arm_path(arm_keys, pos_fn, yaw_fn, times)},
        "pole": {"toward": {"path": arm_path(pole_keys, pos_fn, yaw_fn, times)}},
    }


def leg_node(cid, char, plan, pos_fn, yaw_fn, times, prev):
    constraints = []
    for foot in ("l", "r"):
        for t0, t1, x, y, yaw in plan[foot]:
            ankle = (x, y, char.restof("foot_" + foot)[2])
            pts = foot_points(char, foot, ankle, yaw)
            for suffix, pt in zip(("foot_", "ball_", "ball_leaf_"), pts):
                constraints.append(
                    {
                        "joint": f"{char.id}:{suffix}{foot}",
                        "position": {"point": [round(v, 5) for v in pt]},
                        "active": [[t0, t1]],
                    }
                )
    targets = []
    for foot in ("l", "r"):
        spans = plan[foot]
        for i in range(len(spans) - 1):
            a, b = spans[i], spans[i + 1]
            if b[0] - a[1] < 2 * STEP:
                continue
            keys_ankle, keys_ball = [], []
            for t in times:
                if a[1] - 1e-9 <= t <= b[0] + 1e-9:
                    ankle, yaw = ankle_at(char, plan, foot, t)
                    pts = foot_points(char, foot, ankle, yaw)
                    keys_ankle.append([t, [round(v, 5) for v in pts[0]]])
                    keys_ball.append([t, [round(v, 5) for v in pts[1]]])
            weight = [[a[1], 0.0]] + [[t, 1.0] for t in times if a[1] < t < b[0]] + [[b[0], 0.0]]
            targets.append(
                {"joint": f"{char.id}:foot_{foot}", "position": {"path": keys_ankle}, "weight": weight}
            )
            targets.append(
                {"joint": f"{char.id}:ball_{foot}", "position": {"path": keys_ball}, "weight": weight}
            )
    for foot in ("l", "r"):
        keys = []
        for t in times:
            ankle, fyaw = ankle_at(char, plan, foot, t)
            p, yaw = pos_fn(t), yaw_fn(t)
            hip = char.world("thigh_" + foot, p, yaw)
            fwd = rotz((1.0, 0.22 if foot == "l" else -0.22, 0.0), yaw)
            keys.append([t, [round(v, 5) for v in knee_point(char, hip, ankle, fwd)]])
        targets.append(
            {"joint": f"{char.id}:calf_{foot}", "position": {"path": keys}, "weight": 0.25}
        )
    parameters = [
        {"joint": f"{char.id}:{name}", "components": ["rotation"]}
        for name in ("thigh_l", "calf_l", "foot_l", "thigh_r", "calf_r", "foot_r")
    ]
    return {
        "id": cid,
        "type": "ik_general",
        "input": prev,
        "parameters": parameters,
        "targets": targets,
        "constraints": constraints,
        "iterations": 256,
        "tolerance": 1e-3,
        "regularization": 0.02,
    }


A_LEAN = [(0, 0.0), (138, 0.0), (150, -0.28), (160, -0.20), (170, 0.0), (TOTAL, 0.0)]


def lean_at(t):
    return key1(A_LEAN, t)


def build():
    times = samples()
    a_start = A_POS(0.0)
    b_start = B_POS(0.0)
    a_track = [[t, [round(v, 5) for v in sub(A_POS(t), a_start)]] for t in times]
    b_track = [[t, [round(v, 5) for v in sub(B_POS(t), b_start)]] for t in times]
    a_yaw = [[t, round(A_YAWAT(t), 5)] for t in times]
    b_yaw = [[t, round(B_YAWAT(t), 5)] for t in times]

    nodes = [
        {"id": "a", "type": "import", "asset": CAM_BASE},
        {"id": "cam", "type": "import", "asset": CAM_BASE, "skeleton": "/CameraRig/Camera"},
        {"id": "b", "type": "import", "asset": FEMALE},
        {"id": "m1", "type": "merge", "inputs": ["a", "cam"]},
        {"id": "rig", "type": "merge", "inputs": ["m1", "b"]},
        {"id": "hold", "type": "freeze", "input": "rig", "at": 0},
        {
            "id": "place_a",
            "type": "move",
            "input": "hold",
            "joint": "a:pelvis",
            "to": [round(v, 5) for v in a_start],
            "by": a_track,
        },
        {
            "id": "face_a",
            "type": "turn",
            "input": "place_a",
            "joint": "a:pelvis",
            "axis": {"world": [0, 0, 1]},
            "angle": a_yaw,
        },
        {
            "id": "place_b",
            "type": "move",
            "input": "face_a",
            "joint": "b:pelvis",
            "to": [round(v, 5) for v in b_start],
            "by": b_track,
        },
        {
            "id": "face_b",
            "type": "turn",
            "input": "place_b",
            "joint": "b:pelvis",
            "axis": {"world": [0, 0, 1]},
            "angle": b_yaw,
        },
    ]
    prev = "face_b"
    nodes.append(leg_node("legs_a", A, A_PLAN, A_POS, A_YAWAT, times, prev))
    nodes.append(leg_node("legs_b", B, B_PLAN, B_POS, B_YAWAT, times, "legs_a"))
    prev = "legs_b"

    arms = [
        ("arm_a_r", A, "r", A_ARM_R, A_POLE_R, A_POS, A_YAWAT),
        ("arm_a_l", A, "l", A_ARM_L, A_POLE_L, A_POS, A_YAWAT),
        ("arm_b_r", B, "r", B_ARM_R, B_POLE_R, B_POS, B_YAWAT),
        ("arm_b_l", B, "l", B_ARM_L, B_POLE_L, B_POS, B_YAWAT),
    ]
    for cid, char, side, keys, pole, pos_fn, yaw_fn in arms:
        nodes.append(arm_node(cid, char, side, prev, keys, pole, pos_fn, yaw_fn, times))
        prev = cid

    def a_wrist_at(t):
        return add(A_POS(t), rotz(curve(A_ARM_R, t), A_YAWAT(t)))

    transition = []
    for t in times:
        if T_RELEASE - 1e-9 <= t <= T_SHOULDER + 1e-9:
            u = sstep((t - T_RELEASE) / (T_SHOULDER - T_RELEASE))
            point = lerp(a_wrist_at(t), A.world("clavicle_r", A_POS(t), A_YAWAT(t)), u)
            transition.append([t, [round(v, 5) for v in point]])
    transition_weight = [
        [T_RELEASE, 0.0],
        [T_RELEASE + STEP, 1.0],
        [T_SHOULDER - STEP, 1.0],
        [T_SHOULDER, 0.0],
    ]
    nodes.append(
        {
            "id": "grab",
            "type": "ik_general",
            "input": prev,
            "parameters": [
                {"joint": "b:upperarm_r", "components": ["rotation"]},
                {"joint": "b:lowerarm_r", "components": ["rotation"]},
                {"joint": "b:hand_r", "components": ["rotation"]},
            ],
            "constraints": [
                {
                    "joint": "b:middle_01_r",
                    "position": {"joint": "a:hand_r"},
                    "active": [[T_GRAB, T_RELEASE]],
                },
                {
                    "joint": "b:middle_01_r",
                    "position": {"joint": "a:clavicle_r"},
                    "active": [[T_SHOULDER, TOTAL]],
                },
            ],
            "targets": [
                {
                    "joint": "b:middle_01_r",
                    "position": {"path": transition},
                    "weight": transition_weight,
                }
            ],
            "iterations": 256,
            "tolerance": 1e-3,
            "regularization": 0.02,
        }
    )
    prev = "grab"

    # A's body gives a little when he is yanked: a backward lean at the waist.
    nodes.append(
        {
            "id": "lean_a",
            "type": "turn",
            "input": prev,
            "joint": "a:spine_01",
            "axis": {"world": [0, 1, 0]},
            "angle": [[t, round(lean_at(t), 5)] for t in times],
        }
    )
    prev = "lean_a"

    seed = CAM_EYE[0][1]
    cam_offsets, cam_pitch, cam_yaw = [], [], []
    for t in times:
        eye = curve(CAM_EYE, t)
        aim = curve(CAM_TARGET, t)
        d = sub(aim, eye)
        yaw = math.atan2(d[1], d[0])
        pitch = math.atan2(d[2], math.hypot(d[0], d[1]))
        cam_offsets.append([t, [round(v, 5) for v in sub(eye, seed)]])
        cam_pitch.append([t, round(-pitch, 6)])
        cam_yaw.append([t, round(yaw, 6)])
    nodes.append(
        {
            "id": "cam_move",
            "type": "move",
            "input": prev,
            "joint": "cam:Camera",
            "to": [round(v, 5) for v in seed],
            "by": cam_offsets,
        }
    )
    nodes.append(
        {
            "id": "cam_pitch",
            "type": "turn",
            "input": "cam_move",
            "joint": "cam:Camera",
            "axis": {"world": [0, 1, 0]},
            "angle": cam_pitch,
        }
    )
    nodes.append(
        {
            "id": "cam_yaw",
            "type": "turn",
            "input": "cam_pitch",
            "joint": "cam:Camera",
            "axis": {"world": [0, 0, 1]},
            "angle": cam_yaw,
        }
    )
    return {"times": {"start": 0, "end": TOTAL, "step": STEP}, "nodes": nodes}


def diagnose():
    worst = 0.0
    for t in samples():
        for char, plan, pos_fn, yaw_fn in ((A, A_PLAN, A_POS, A_YAWAT), (B, B_PLAN, B_POS, B_YAWAT)):
            p, yaw = pos_fn(t), yaw_fn(t)
            for foot in ("l", "r"):
                ankle, fyaw = ankle_at(char, plan, foot, t)
                hip = char.world("thigh_" + foot, p, yaw)
                ratio = math.dist(hip, ankle) / (char.l1 + char.l2)
                if ratio > 0.995:
                    print(f"  leg {char.id}{foot} over-extended at {t}: {ratio:.3f}")
                worst = max(worst, ratio)
    print(f"  worst leg extension: {worst:.4f} of the limb")
    peak = 0.0
    low = 0.0
    for t in samples():
        if T_GRAB <= t <= T_RELEASE:
            shoulder = B.world("upperarm_r", B_POS(t), B_YAWAT(t))
            wrist = add(A_POS(t), rotz(curve(A_ARM_R, t), A_YAWAT(t)))
            d = math.dist(shoulder, wrist) - 0.088
            peak = max(peak, d)
            if d > 0.382:
                print(f"  grab reach short at {t}: {d:.3f} of 0.382")
        if t >= T_SHOULDER:
            shoulder = B.world("upperarm_r", B_POS(t), B_YAWAT(t))
            target = A.world("clavicle_r", A_POS(t), A_YAWAT(t))
            d = math.dist(shoulder, target) - 0.088
            peak = max(peak, d)
            if d > 0.382:
                print(f"  shoulder reach short at {t}: {d:.3f} of 0.382")
        # the two bodies must not stand inside each other
        if t >= 142:
            gap = math.hypot(A_POS(t)[0] - B_POS(t)[0], A_POS(t)[1] - B_POS(t)[1])
            low = min(low, gap) if low else gap
            if gap < 0.30:
                print(f"  bodies close at {t}: {gap:.2f} m apart")
    print(f"  worst palm reach: {peak:.3f} of 0.382, closest bodies {low:.2f} m")


if __name__ == "__main__":
    arguments = [a for a in sys.argv[1:] if not a.startswith("-")]
    if "--diagnose" in sys.argv:
        diagnose()
    graph = build()
    out = arguments[0] if arguments else "graph.json"
    with open(out, "w", encoding="utf-8") as stream:
        json.dump(graph, stream, indent=1)
    print("wrote", out, len(graph["nodes"]), "nodes")
