"""Author the bro-storyboard animation graph.

The storyboard is four beats: 甲乙相见互相招手 (they meet and wave), 甲乙击掌
擦肩而过 (right palms slap and they pass shoulder to shoulder), 乙趁势把甲拽住
(B catches his wrist and drags him back), 乙将手搭在甲的肩上 (her hand comes to
rest on his shoulder).

Two characters (甲 = A = Superhero_Male, 乙 = B = Superhero_Female) and an
animated camera bone share one graph, and this file is the choreography: where
each body stands, which way it faces, when each foot steps, where each hand is,
where the camera looks.  `build()` turns that into the graph document
`graph.json` holds:

* **where the two characters stand** - `move` on each pelvis (a `by` track of the
  body's placement) and `turn` about world +Z for the yaw.  A leans back about
  his own left-right axis (`turn` on `spine_01`) while he is dragged.
* **feet planted** - one `ik_general` per character over the six leg joints.
  Every ankle is *constrained* to a path track the footstep planner lays down:
  flat where the foot stands, a lifted arc between marks.  The foot's
  orientation is constrained to the orientation its own trend gives it, so it
  stays flat and turns with the body.  A knee target (weight 0.25) puts each
  knee on the circle its two bones leave it on, toward the way the character
  faces.
* **the grabbed wrist and the hand on the shoulder** - one `ik_general` over
  B's right arm (upper arm, forearm, hand).  Her wrist follows an authored
  track and, over the grab (frames 142-176) and the shoulder rest (206-228),
  her palm is weighed onto A's own joints - `a:hand_r` and then `a:upperarm_l`
  - at weight 300, so the solve meets the contact to a fraction of a
  millimetre (see README.md for the residual `layers` reports).
* **the other arms** - `ik_2bone` chains with targets that follow the body and
  a pole in the pelvis' own frame.
* **the camera** - the seeded `/CameraRig/Camera` bone moved and turned on
  tracks of its own; it pushes in, follows the pass, swings round the drag and
  settles on the final two-shot.

    python3 authoring.py graph.json              # write the graph
    python3 authoring.py graph.json --diagnose   # limb reach and body gap
    python3 authoring.py graph.json --seed       # re-seed cam_base.usdc first

`cam_base.usdc` beside the graph is a copy of 甲's asset with the camera bone
`camera_add` seeded into it at the graph's first eye position; the graph
imports it twice - once for the character, once for the camera.
"""

import json
import math
import os
import sys

REST = {"a":{"pelvis":{"rest":[-0.043,0.0,0.9491],"basis":[[0.0,1.0,0.0],[0.281828,-0.0,0.959465],[0.959465,-0.0,-0.281828]],"len":0.9500735402107239,"parent":"root"},"spine_01":{"rest":[-0.0069,0.0,1.072],"basis":[[0.0,1.0,0.0],[0.101552,-0.0,0.99483],[0.99483,-0.0,-0.101552]],"len":0.12809228897094727,"parent":"root/pelvis"},"spine_02":{"rest":[0.0039,-0.0,1.1778],"basis":[[-0.0,1.0,0.0],[0.022534,-0.0,0.999746],[0.999746,0.0,-0.022534]],"len":0.10634983330965042,"parent":"root/pelvis/spine_01"},"spine_03":{"rest":[0.0069,-0.0,1.3109],"basis":[[0.0,1.0,-0.0],[-0.224554,0.0,0.974462],[0.974462,-0.0,0.224554]],"len":0.13313384354114532,"parent":"root/pelvis/spine_01/spine_02"},"neck_01":{"rest":[-0.0414,0.0,1.5205],"basis":[[0.0,1.0,0.0],[0.289672,-0.0,0.957126],[0.957126,-0.0,-0.289672]],"len":0.2150929719209671,"parent":"root/pelvis/spine_01/spine_02/spine_03"},"Head":{"rest":[-0.0174,0.0,1.5998],"basis":[[0.0,1.0,0.0],[0.028966,-0.0,0.99958],[0.999581,-0.0,-0.028966]],"len":0.08285238593816757,"parent":"root/pelvis/spine_01/spine_02/spine_03/neck_01"},"clavicle_l":{"rest":[0.0335,0.0314,1.4953],"basis":[[0.897552,0.440909,3.2e-05],[-0.440909,0.897551,-0.000625],[-0.000305,0.000546,1.0]],"len":0.1889362633228302,"parent":"root/pelvis/spine_01/spine_02/spine_03"},"clavicle_r":{"rest":[0.0335,-0.0314,1.4953],"basis":[[-0.897552,0.44091,-3.2e-05],[-0.44091,-0.897551,-0.000625],[-0.000304,-0.000547,1.0]],"len":0.1889362633228302,"parent":"root/pelvis/spine_01/spine_02/spine_03"},"upperarm_l":{"rest":[-0.0654,0.212012,1.4555],"basis":[[8.2e-05,3e-06,-1.0],[-0.030265,0.999541,0.0],[0.999542,0.030265,8.2e-05]],"len":0.209727942943573,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_l"},"upperarm_r":{"rest":[-0.0654,-0.212011,1.4555],"basis":[[-8.2e-05,3e-06,1.0],[-0.030265,-0.999541,0.0],[0.999542,-0.030265,8.2e-05]],"len":0.20972788333892822,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_r"},"lowerarm_l":{"rest":[-0.073,0.463011,1.4555],"basis":[[-1e-06,-0.0,-1.0],[0.0312,0.999512,-0.0],[0.999513,-0.0312,-1e-06]],"len":0.25111499428749084,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_l/upperarm_l"},"lowerarm_r":{"rest":[-0.073,-0.463011,1.4555],"basis":[[1e-06,-0.0,1.0],[0.031199,-0.999512,-0.0],[0.999513,0.031199,-1e-06]],"len":0.25111496448516846,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_r/upperarm_r"},"hand_l":{"rest":[-0.0654,0.706487,1.4555],"basis":[[-0.0,-0.0,-1.0],[0.0,0.999999,-0.0],[1.0,-0.0,-0.0]],"len":0.2435941994190216,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_l/upperarm_l/lowerarm_l"},"hand_r":{"rest":[-0.0654,-0.706487,1.4555],"basis":[[-0.0,-0.0,1.0],[-0.0,-0.999999,-0.0],[1.0,-0.0,0.0]],"len":0.2435941994190216,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_r/upperarm_r/lowerarm_r"},"middle_01_l":{"rest":[-0.050286,0.821926,1.450818],"basis":[[-0.999715,-0.02389,-8e-06],[-0.023872,0.998983,-0.038216],[0.000921,-0.038205,-0.99927]],"len":0.11651808023452759,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_l/upperarm_l/lowerarm_l/hand_l"},"middle_01_r":{"rest":[-0.050287,-0.821926,1.450818],"basis":[[0.999715,-0.02389,8e-06],[-0.023872,-0.998983,-0.038216],[0.000921,0.038205,-0.999269]],"len":0.11651813238859177,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_r/upperarm_r/lowerarm_r/hand_r"},"thigh_l":{"rest":[-0.036,0.114305,0.9712],"basis":[[0.0,1.0,-0.0],[-0.000234,-0.0,-1.0],[-1.000003,0.0,0.000234]],"len":0.11663220822811127,"parent":"root/pelvis"},"thigh_r":{"rest":[-0.036,-0.114305,0.9712],"basis":[[0.0,1.0,-0.0],[-0.000234,-0.0,-1.0],[-1.000003,0.0,0.000234]],"len":0.11663220822811127,"parent":"root/pelvis"},"calf_l":{"rest":[-0.0361,0.114305,0.5424],"basis":[[0.0,1.0,-0.0],[-0.112035,0.0,-0.993705],[-0.993707,0.0,0.112034]],"len":0.42880019545555115,"parent":"root/pelvis/thigh_l"},"calf_r":{"rest":[-0.0361,-0.114305,0.5424],"basis":[[0.0,1.0,-0.0],[-0.112035,0.0,-0.993705],[-0.993707,0.0,0.112034]],"len":0.42880019545555115,"parent":"root/pelvis/thigh_r"},"foot_l":{"rest":[-0.0875,0.114305,0.0865],"basis":[[0.0,1.0,1e-06],[0.893926,-0.0,-0.44822],[-0.448221,1e-06,-0.893924]],"len":0.4587884545326233,"parent":"root/pelvis/thigh_l/calf_l"},"foot_r":{"rest":[-0.0875,-0.114305,0.0865],"basis":[[-0.0,1.0,-1e-06],[0.893926,-0.0,-0.44822],[-0.448221,-1e-06,-0.893924]],"len":0.4587884545326233,"parent":"root/pelvis/thigh_r/calf_r"},"ball_l":{"rest":[0.0547,0.114305,0.0152],"basis":[[-0.0,-1.0,-0.0],[1.000003,-0.0,0.0],[-0.0,-0.0,1.0]],"len":0.15907371044158936,"parent":"root/pelvis/thigh_l/calf_l/foot_l"},"ball_r":{"rest":[0.0547,-0.114305,0.0152],"basis":[[-0.0,-1.0,0.0],[1.000003,-0.0,0.0],[-0.0,0.0,1.0]],"len":0.15907371044158936,"parent":"root/pelvis/thigh_r/calf_r/foot_r"},"ball_leaf_l":{"rest":[0.1336,0.114305,0.0152],"basis":[[-0.0,-1.0,0.0],[1.000003,-0.0,0.0],[-0.0,0.0,1.0]],"len":0.07889983803033829,"parent":"root/pelvis/thigh_l/calf_l/foot_l/ball_l"},"ball_leaf_r":{"rest":[0.1336,-0.114305,0.0152],"basis":[[-0.0,-1.0,0.0],[1.000003,-0.0,0.0],[-0.0,0.0,1.0]],"len":0.0788998231291771,"parent":"root/pelvis/thigh_r/calf_r/foot_r/ball_r"}},"b":{"pelvis":{"rest":[-0.0457,0.0,0.9318],"basis":[[-0.0,1.0,0.0],[0.241792,-0.0,0.970328],[0.970328,0.0,-0.241792]],"len":0.9329198598861694,"parent":"root"},"spine_01":{"rest":[-0.0151,0.0,1.0546],"basis":[[-9.9e-05,1.0,1.2e-05],[0.116,-0.0,0.993249],[0.993249,0.0001,-0.116]],"len":0.12655523419380188,"parent":"root/pelvis"},"spine_02":{"rest":[-0.0023,0.0,1.1642],"basis":[[0.0,1.0,0.0],[0.004747,-0.0,0.999988],[0.999989,-0.0,-0.004747]],"len":0.11034486442804337,"parent":"root/pelvis/spine_01"},"spine_03":{"rest":[-0.0017,0.0,1.2906],"basis":[[0.0,1.0,-0.0],[-0.19631,0.0,0.980542],[0.980542,-0.0,0.19631]],"len":0.1264014095067978,"parent":"root/pelvis/spine_01/spine_02"},"neck_01":{"rest":[-0.0406,0.0,1.4849],"basis":[[0.0,1.0,0.0],[0.417186,-0.0,0.908821],[0.908821,-0.0,-0.417186]],"len":0.19815580546855927,"parent":"root/pelvis/spine_01/spine_02/spine_03"},"Head":{"rest":[-0.0109,0.0,1.5496],"basis":[[0.0,1.0,0.0],[0.018084,-0.0,0.999836],[0.999836,-0.0,-0.018084]],"len":0.07119105011224747,"parent":"root/pelvis/spine_01/spine_02/spine_03/neck_01"},"clavicle_l":{"rest":[0.016,0.0293,1.4305],"basis":[[0.872589,0.488455,-2.6e-05],[-0.488455,0.872589,-0.000809],[-0.000373,0.000718,1.0]],"len":0.14402702450752258,"parent":"root/pelvis/spine_01/spine_02/spine_03"},"clavicle_r":{"rest":[0.016,-0.0293,1.4305],"basis":[[-0.872589,0.488456,2.6e-05],[-0.488456,-0.872588,-0.000809],[-0.000373,-0.000719,1.0]],"len":0.14402702450752258,"parent":"root/pelvis/spine_01/spine_02/spine_03"},"upperarm_l":{"rest":[-0.0543,0.1516,1.4181],"basis":[[0.000161,3e-06,-1.0],[-0.018723,0.999825,-0.0],[0.999825,0.018723,0.000161]],"len":0.14160913228988647,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_l"},"upperarm_r":{"rest":[-0.0543,-0.1516,1.4181],"basis":[[-0.000161,3e-06,1.0],[-0.018723,-0.999825,-0.0],[0.999825,-0.018723,0.000161]],"len":0.14160913228988647,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_r"},"lowerarm_l":{"rest":[-0.0588,0.3919,1.4181],"basis":[[-3e-06,0.0,-1.0],[0.028881,0.999583,-0.0],[0.999583,-0.028881,-4e-06]],"len":0.2403421401977539,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_l/upperarm_l"},"lowerarm_r":{"rest":[-0.0588,-0.3919,1.4181],"basis":[[3e-06,0.0,1.0],[0.02888,-0.999583,-0.0],[0.999583,0.02888,-3e-06]],"len":0.24034211039543152,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_r/upperarm_r"},"hand_l":{"rest":[-0.0516,0.6411,1.4181],"basis":[[1e-06,0.0,-1.0],[-0.01587,0.999874,-0.0],[0.999874,0.01587,1e-06]],"len":0.24930401146411896,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_l/upperarm_l/lowerarm_l"},"hand_r":{"rest":[-0.0516,-0.6411,1.4181],"basis":[[-1e-06,-0.0,1.0],[-0.015871,-0.999874,-0.0],[0.999874,-0.015871,1e-06]],"len":0.24930399656295776,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_r/upperarm_r/lowerarm_r"},"middle_01_l":{"rest":[-0.0423,0.7276,1.4162],"basis":[[-0.999261,-0.038433,7e-06],[-0.038433,0.999261,-0.0],[-7e-06,-0.0,-1.0]],"len":0.087019182741642,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_l/upperarm_l/lowerarm_l/hand_l"},"middle_01_r":{"rest":[-0.0423,-0.7276,1.4162],"basis":[[0.999261,-0.038433,-7e-06],[-0.038433,-0.999261,-0.0],[-7e-06,0.0,-1.0]],"len":0.08701923489570618,"parent":"root/pelvis/spine_01/spine_02/spine_03/clavicle_r/upperarm_r/lowerarm_r/hand_r"},"thigh_l":{"rest":[-0.0518,0.1114,0.9441],"basis":[[0.0,1.0,0.0],[0.047576,0.0,-0.998868],[-0.998872,0.0,-0.047576]],"len":0.11224282532930374,"parent":"root/pelvis"},"thigh_r":{"rest":[-0.0518,-0.1114,0.9441],"basis":[[0.0,1.0,0.0],[0.047576,0.0,-0.998868],[-0.998872,0.0,-0.047576]],"len":0.11224284023046494,"parent":"root/pelvis"},"calf_l":{"rest":[-0.0323,0.1114,0.5347],"basis":[[0.0,1.0,-0.0],[-0.09483,0.0,-0.995494],[-0.995498,0.0,0.09483]],"len":0.4098643660545349,"parent":"root/pelvis/thigh_l"},"calf_r":{"rest":[-0.0323,-0.1114,0.5347],"basis":[[0.0,1.0,-0.0],[-0.09483,0.0,-0.995494],[-0.995498,0.0,0.09483]],"len":0.4098643660545349,"parent":"root/pelvis/thigh_r"},"foot_l":{"rest":[-0.076501,0.1114,0.0707],"basis":[[0.0,1.0,0.0],[0.927133,-0.0,-0.374741],[-0.374743,0.0,-0.92713]],"len":0.4661003649234772,"parent":"root/pelvis/thigh_l/calf_l"},"foot_r":{"rest":[-0.076501,-0.1114,0.0707],"basis":[[0.0,1.0,0.0],[0.927133,-0.0,-0.374741],[-0.374743,0.0,-0.92713]],"len":0.4661003649234772,"parent":"root/pelvis/thigh_r/calf_r"},"ball_l":{"rest":[0.061799,0.1114,0.0148],"basis":[[-0.0,-1.0,0.000345],[1.000004,-0.0,-0.0],[0.0,0.000345,1.0]],"len":0.14916978776454926,"parent":"root/pelvis/thigh_l/calf_l/foot_l"},"ball_r":{"rest":[0.061799,-0.1114,0.0148],"basis":[[-0.0,-1.0,0.000345],[1.000004,-0.0,0.0],[0.0,0.000345,1.0]],"len":0.14916978776454926,"parent":"root/pelvis/thigh_r/calf_r/foot_r"},"ball_leaf_l":{"rest":[0.129899,0.1114,0.0148],"basis":[[-0.0,-1.0,-0.0],[1.000005,-0.0,0.0],[0.0,-0.0,1.0]],"len":0.06809990108013153,"parent":"root/pelvis/thigh_l/calf_l/foot_l/ball_l"},"ball_leaf_r":{"rest":[0.129899,-0.1114,0.0148],"basis":[[-0.0,-1.0,-0.0],[1.000004,-0.0,0.0],[0.0,-0.0,1.0]],"len":0.06809987127780914,"parent":"root/pelvis/thigh_r/calf_r/foot_r/ball_r"}}}

V = tuple


def vadd(a, b):
    return [a[0] + b[0], a[1] + b[1], a[2] + b[2]]


def vsub(a, b):
    return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]


def vmul(a, k):
    return [a[0] * k, a[1] * k, a[2] * k]


def vlen(a):
    return math.sqrt(a[0] ** 2 + a[1] ** 2 + a[2] ** 2)


def vnorm(a):
    n = vlen(a)
    return [a[0] / n, a[1] / n, a[2] / n] if n > 1e-12 else [0.0, 0.0, 0.0]


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def rotz(deg, v):
    a = math.radians(deg)
    c, s = math.cos(a), math.sin(a)
    return [c * v[0] - s * v[1], s * v[0] + c * v[1], v[2]]


def matT_vec(cols, v):
    """Apply the transpose of a map stored as columns."""
    return [dot(cols[j], v) for j in range(3)]


def smooth(u):
    u = max(0.0, min(1.0, u))
    return u * u * (3.0 - 2.0 * u)


def hermite(keys, t):
    """The curve of `crates/agent-animation-graph/src/track.rs`: a cubic Hermite
    whose slopes are zero at the ends and where the secants disagree or one is
    flat, so a hold stays flat and nothing overshoots."""
    if t <= keys[0][0]:
        return keys[0][1]
    if t >= keys[-1][0]:
        return keys[-1][1]
    i = 1
    while keys[i][0] < t:
        i += 1
    t0, v0 = keys[i - 1]
    t1, v1 = keys[i]

    def slope(k):
        if k == 0 or k + 1 >= len(keys):
            return 0.0
        left = (keys[k][1] - keys[k - 1][1]) / (keys[k][0] - keys[k - 1][0])
        right = (keys[k + 1][1] - keys[k][1]) / (keys[k + 1][0] - keys[k][0])
        if left * right <= 0.0:
            return 0.0
        sb = keys[k][0] - keys[k - 1][0]
        sa = keys[k + 1][0] - keys[k][0]
        lb, la = 2.0 * sa + sb, sa + 2.0 * sb
        return (lb + la) / (lb / left + la / right)

    span = t1 - t0
    x = (t - t0) / span
    x2, x3 = x * x, x * x * x
    h00 = 2 * x3 - 3 * x2 + 1
    h10 = x3 - 2 * x2 + x
    h01 = -2 * x3 + 3 * x2
    h11 = x3 - x2
    return h00 * v0 + h10 * span * slope(i - 1) + h01 * v1 + h11 * span * slope(i)


def sample(keys, times):
    return [[float(t), round(hermite(keys, t), 6)] for t in times]


def sample3(keys, times):
    """A track of 3-vectors: `keys` is [(t, [x,y,z])]."""
    return [[float(t), [round(hermite([(k[0], k[1][i]) for k in keys], t), 6) for i in range(3)]]
            for t in times]


class Body:
    """A character's placement over time: the world point its root stands on,
    the yaw it faces, and how far its pelvis sits below its rest height."""

    def __init__(self, name, keys):
        # keys: [(time, x, y, yaw_deg, dz)] - one list per component
        self.name = name
        self.rest = REST[name]
        self.keys = keys
        self._x = [(k[0], k[1]) for k in keys]
        self._y = [(k[0], k[2]) for k in keys]
        self._yaw = [(k[0], k[3]) for k in keys]
        self._dz = [(k[0], k[4]) for k in keys]

    def state(self, t):
        return (hermite(self._x, t), hermite(self._y, t),
                hermite(self._yaw, t), hermite(self._dz, t))

    def world(self, t, local):
        """A character-local point (as it sits in the asset's rest pose) in the
        world, carrying the body's yaw and pelvis drop."""
        x, y, yaw, dz = self.state(t)
        p = rotz(yaw, local)
        return [x + p[0], y + p[1], local[2] + dz]

    def joint(self, t, short):
        """A joint's world position in the input animation this body's own
        placement nodes produce."""
        x, y, yaw, dz = self.state(t)
        p = rotz(yaw, self.rest[short]['rest'])
        return [x + p[0], y + p[1], p[2] + dz]

    def pelvis_target(self, t):
        x, y, yaw, dz = self.state(t)
        p = rotz(yaw, self.rest['pelvis']['rest'])
        return [x + p[0], y + p[1], p[2] + dz]

    def pelvis_offset(self, t):
        """The `by` a `move` node needs to put the pelvis where the body is."""
        return vsub(self.pelvis_target(t), self.rest['pelvis']['rest'])

    def stance(self, t, foot):
        """Where a foot is planted when the body stands as it does at `t`."""
        x, y, yaw, _ = self.state(t)
        p = rotz(yaw, self.rest['foot_' + foot]['rest'])
        return [x + p[0], y + p[1], self.rest['foot_' + foot]['rest'][2]]

    def leg_lengths(self, side):
        return (vlen(vsub(self.rest['calf_' + side]['rest'], self.rest['thigh_' + side]['rest'])),
                vlen(vsub(self.rest['foot_' + side]['rest'], self.rest['calf_' + side]['rest'])))

    def hip(self, t, side):
        return self.joint(t, 'thigh_' + side)

    def foot_frame_offset(self, local_point):
        """The offset in the pelvis' own frame that names a character-local
        point, for a `frame` anchor."""
        basis = self.rest['pelvis']['basis']
        rel = vsub(local_point, self.rest['pelvis']['rest'])
        return matT_vec(basis, rel)


def knee_target(body, t, side, ankle):
    """The knee's place on the circle its two bones leave it, nearest the
    direction the character faces."""
    hip = body.hip(t, side)
    l1, l2 = body.leg_lengths(side)
    d = vsub(ankle, hip)
    length = vlen(d)
    length = min(length, l1 + l2 - 1e-6)
    axis = vnorm(d)
    a = (l1 * l1 - l2 * l2 + length * length) / (2 * length)
    r = math.sqrt(max(0.0, l1 * l1 - a * a))
    x, y, yaw, _ = body.state(t)
    fwd = rotz(yaw, [1.0, 0.0, 0.0])
    u = vsub(fwd, vmul(axis, dot(fwd, axis)))
    if vlen(u) < 1e-6:
        u = [0.0, 0.0, 1.0]
        u = vsub(u, vmul(axis, dot(u, axis)))
    u = vnorm(u)
    return vadd(vadd(hip, vmul(axis, a)), vmul(u, r))


def plan_steps(body, t_start, t_end, grid=2.0, swing=6.0, slack=0.018, cooldown=0.0):
    """Footstep events for a body, driven by how nearly straight its planted
    leg would be: a foot steps when the leg would come within `slack` of its
    full length.  Returns {'l': [(t_lift, t_land), ...], 'r': [...]}."""
    events = {'l': [], 'r': []}
    planted = {s: body.stance(t_start, s) for s in 'lr'}
    lengths = {s: sum(body.leg_lengths(s)) for s in 'lr'}
    t = t_start
    while t < t_end - 1e-9:
        ahead = min(t + swing, t_end)
        errs = {}
        for s in 'lr':
            hip = body.hip(ahead, s)
            flat = [planted[s][0] - hip[0], planted[s][1] - hip[1],
                    planted[s][2] - hip[2]]
            errs[s] = math.sqrt(sum(x * x for x in flat)) - (lengths[s] - slack)
        side = max(errs, key=lambda s: errs[s])
        if errs[side] > 0.0:
            land = min(t + swing, t_end)
            events[side].append((t, land))
            planted[side] = body.stance(land, side)
            t = land + cooldown
            continue
        t += grid
    return events


def foot_path(body, foot, events, times, lift=0.075):
    """The ankle's world position at every sampled time: planted where the
    stance put it, and a lifted arc between."""
    track = []
    planted = body.stance(times[0], foot)
    idx = 0
    events = list(events)
    for t in times:
        while idx < len(events) and t >= events[idx][1]:
            planted = body.stance(events[idx][1], foot)
            idx += 1
        if idx < len(events) and events[idx][0] < t < events[idx][1]:
            t0, t1 = events[idx]
            target = body.stance(t1, foot)
            u = (t - t0) / (t1 - t0)
            s = smooth(u)
            p = [planted[i] + (target[i] - planted[i]) * s for i in range(3)]
            p[2] = planted[2] + (target[2] - planted[2]) * s + lift * math.sin(math.pi * u)
            track.append([float(t), [round(v, 6) for v in p]])
        else:
            track.append([float(t), [round(v, 6) for v in planted]])
    return track

START, END, STEP = 0.0, 228.0, 2.0
TIMES = [START + i * STEP for i in range(int((END - START) / STEP) + 1)]

ASSET_A = "assets/quaternius/Superhero_Male/Superhero_Male.usdc"
ASSET_B = "assets/quaternius/Superhero_Female/Superhero_Female.usdc"
CAM_BASE = "cam_base.usdc"

SOLVE = {"iterations": 2048, "tolerance": 0.001, "regularization": 0.005,
         "damping": 0.0001}

# ---------------------------------------------------------------- the beats
#
#   0 -  38  甲乙相见，互相招手       standing face to face, each waves
#  38 -  78  approach                 two steps each
#  78 -  92  甲乙击掌                 right palms meet between them
#  92 - 146 擦肩而过                  A walks on past B, B steps aside
# 142 - 176 乙趁势把甲拽住            B's right palm on A's right wrist; she
#                                     backs off and he is dragged after her,
#                                     leaning back and turning to face the camera
# 176 - 206 hand travels              she steps round behind him; her hand
#                                     slides from his wrist up to his shoulder
# 206 - 228 乙将手搭在甲的肩上        her palm rests on his left shoulder

A_KEYS = [
    # t,      x,      y,    yaw,     dz
    (0.0,   -1.00, -0.05,   0.0, -0.035),
    (38.0,  -1.00, -0.05,   0.0, -0.035),
    (78.0,  -0.36,  0.00,   0.0, -0.080),
    (92.0,  -0.36,  0.00,   0.0, -0.045),
    (146.0,  0.95,  0.17,   0.0, -0.080),
    (160.0,  0.82,  0.10, -14.0, -0.065),
    (176.0,  0.52,  0.02, -42.0, -0.060),
    (194.0,  0.02, -0.15, -75.0, -0.045),
    (228.0, -0.10, -0.15, -80.0, -0.035),
]

B_KEYS = [
    (0.0,    1.00,  0.05,  180.0, -0.035),
    (38.0,   1.00,  0.05,  180.0, -0.035),
    (78.0,   0.42,  0.00,  180.0, -0.080),
    (92.0,   0.42,  0.00,  180.0, -0.045),
    (118.0,  0.46, -0.38,  180.0, -0.080),
    (146.0,  0.46, -0.38,  180.0, -0.045),
    (164.0,  0.22, -0.30,  180.0, -0.055),
    (176.0,  0.06, -0.22,  180.0, -0.055),
    (186.0,  0.00,  0.12,  190.0, -0.070),
    (200.0,  0.26,  0.24,  230.0, -0.060),
    (214.0,  0.40,  0.14,  258.0, -0.045),
    (228.0,  0.42,  0.12,  265.0, -0.035),
]

A = Body("a", A_KEYS)
B = Body("b", B_KEYS)

A_STEPS = plan_steps(A, START, END, swing=6.0)
B_STEPS = plan_steps(B, START, END, swing=6.0)

A_FEET = {s: foot_path(A, s, A_STEPS[s], TIMES, lift=0.07) for s in "lr"}
B_FEET = {s: foot_path(B, s, B_STEPS[s], TIMES, lift=0.07) for s in "lr"}

# ------------------------------------------------------------------ contacts
GRAB_IN, GRAB_OUT = 142.0, 176.0      # B's palm holds A's right wrist
SHOULDER_IN = 206.0                   # B's palm rests on A's left shoulder

# where the two right arms meet while she holds his wrist: most of the way
# from A's right shoulder to B's, but never past what A's arm can reach
def grip_point(t):
    sa = shoulder(A, t, "r")
    sb = shoulder(B, t, "r")
    d = vsub(sb, sa)
    reach = min(0.42, 0.58 * vlen(d))
    return vadd(sa, vmul(vnorm(d), reach))


def within_reach(body, t, side, point, reach):
    """`point`, pulled back toward the shoulder when it is further out than the
    arm goes."""
    base = shoulder(body, t, side)
    d = vsub(point, base)
    length = vlen(d)
    if length <= reach:
        return point
    return vadd(base, vmul(d, reach / length))


def local_point(body, t, local):
    return body.world(t, local)


def shoulder(body, t, side):
    return body.joint(t, "upperarm_" + side)


def lerp(t, t0, t1, a, b):
    u = smooth((t - t0) / (t1 - t0))
    return [a[i] + (b[i] - a[i]) * u for i in range(3)]


def wrist_back_from(point, body, t, side, back=0.09):
    """The wrist that holds a palm at `point`: `back` metres up the forearm,
    never so far that the wrist would sit on the shoulder itself."""
    d = vsub(point, shoulder(body, t, side))
    back = min(back, 0.45 * vlen(d))
    return vadd(point, vmul(vnorm(d), -back))


def b_grip_wrist(t):
    """B's wrist while her palm holds A's right wrist."""
    return within_reach(B, t, "r",
                        wrist_back_from(grip_point(t), B, t, "r"), 0.46)


def b_shoulder_wrist(t):
    """B's wrist while her palm rests on A's left shoulder."""
    return within_reach(B, t, "r",
                        wrist_back_from(shoulder(A, t, "l"), B, t, "r"), 0.46)


def key_track(body, keys):
    """A track from keys that are either body-local ('L') or world ('W')."""
    points = []
    for (t, mode, point) in keys:
        points.append((t, body.world(t, point) if mode == "L" else list(point)))
    return lambda t: [hermite([(k[0], k[1][i]) for k in points], t) for i in range(3)]


def wave_keys(body, up_a, up_b, down):
    """The opening wave: the right hand up by the head, swinging side to side,
    then down to the side."""
    return [(0.0, "L", down), (6.0, "L", down),
            (20.0, "L", up_a), (28.0, "L", up_b), (36.0, "L", up_a),
            (44.0, "L", up_b)]


def local_track(body, keys):
    """A body-relative arm target over time, as a world point."""
    return lambda t: local_point(body, t, [hermite([(k[0], k[1][i]) for k in keys], t)
                                           for i in range(3)])


HIGH_FIVE_A = [-0.06, -0.03, 1.39]
HIGH_FIVE_B = [0.06, 0.03, 1.36]

A_WAVE_UP_A = [0.14, -0.30, 1.70]
A_WAVE_UP_B = [0.08, -0.38, 1.68]
B_WAVE_UP_A = [0.14, -0.30, 1.68]
B_WAVE_UP_B = [0.08, -0.38, 1.66]


a_right_wrist = key_track(A, wave_keys(A, A_WAVE_UP_A, A_WAVE_UP_B, [0.02, -0.34, 0.96]) + [
    (56.0, "L", [0.02, -0.34, 0.98]),
    (70.0, "L", [0.02, -0.34, 1.02]),
    (78.0, "W", HIGH_FIVE_A),
    (90.0, "W", HIGH_FIVE_A),
    (104.0, "L", [0.02, -0.34, 1.00]),
    (124.0, "L", [0.02, -0.34, 1.00]),
    (142.0, "W", grip_point(142.0)),
    (150.0, "W", grip_point(150.0)),
    (158.0, "W", grip_point(158.0)),
    (166.0, "W", grip_point(166.0)),
    (176.0, "W", grip_point(176.0)),
    (206.0, "L", [0.15, -0.11, 1.16]),
    (228.0, "L", [0.15, -0.11, 1.16]),
])

b_right_wrist = key_track(B, wave_keys(B, B_WAVE_UP_A, B_WAVE_UP_B, [0.02, -0.34, 0.94]) + [
    (56.0, "L", [0.02, -0.34, 0.96]),
    (70.0, "L", [0.02, -0.34, 1.00]),
    (78.0, "W", HIGH_FIVE_B),
    (90.0, "W", HIGH_FIVE_B),
    (104.0, "L", [0.02, -0.34, 0.98]),
    (124.0, "L", [0.02, -0.34, 0.98]),
    (142.0, "W", b_grip_wrist(142.0)),
    (150.0, "W", b_grip_wrist(150.0)),
    (158.0, "W", b_grip_wrist(158.0)),
    (166.0, "W", b_grip_wrist(166.0)),
    (176.0, "W", b_grip_wrist(176.0)),
    (190.0, "W", lerp(190.0, 176.0, 206.0, b_grip_wrist(176.0), b_shoulder_wrist(206.0))),
    (206.0, "W", b_shoulder_wrist(206.0)),
    (228.0, "W", b_shoulder_wrist(228.0)),
])

a_left_wrist = local_track(A, [
    (0.0,   [0.02, 0.34, 0.95]),
    (38.0,  [0.02, 0.34, 0.95]),
    (50.0,  [-0.02, 0.32, 1.00]),
    (100.0, [0.02, 0.32, 1.00]),
    (124.0, [0.00, 0.34, 1.06]),
    (150.0, [0.06, 0.30, 1.18]),
    (184.0, [0.10, 0.16, 1.12]),
    (204.0, [0.16, 0.01, 1.21]),
    (228.0, [0.17, -0.04, 1.20]),
])

b_left_wrist = local_track(B, [
    (0.0,   [0.02, 0.34, 0.92]),
    (38.0,  [0.02, 0.34, 0.92]),
    (50.0,  [-0.02, 0.32, 0.98]),
    (118.0, [0.02, 0.32, 0.98]),
    (150.0, [0.02, 0.32, 1.02]),
    (190.0, [0.02, 0.32, 1.00]),
    (228.0, [0.02, 0.32, 1.00]),
])

# ---------------------------------------------------------------- the graph


def path_of(fn):
    return {"path": sample3([(t, fn(t)) for t in TIMES], TIMES)}


def pole(body, local_point_at_rest):
    return {"toward": {"frame": {"joint": body.name + ":pelvis",
                                 "offset": [round(v, 5) for v in
                                            body.foot_frame_offset(local_point_at_rest)]}}}


def leg_node(body, name, feet, previous):
    params, constraints, targets = [], [], []
    for side in ("l", "r"):
        params += [{"joint": f"{name}:thigh_{side}", "components": ["rotation"]},
                   {"joint": f"{name}:calf_{side}", "components": ["rotation"]},
                   {"joint": f"{name}:foot_{side}", "components": ["rotation"]}]
        constraints += [
            {"joint": f"{name}:foot_{side}", "position": {"path": feet[side]}},
            {"joint": f"{name}:foot_{side}",
             "orientation": {"joint": f"{name}:foot_{side}"}},
        ]
        knee = [[float(t), [round(v, 5) for v in knee_target(body, t, side, feet[side][i][1])]]
                for i, t in enumerate(TIMES)]
        targets.append({"joint": f"{name}:calf_{side}", "position": {"path": knee},
                        "weight": 0.25})
    node = {"id": f"legs_{name}", "type": "ik_general", "input": previous,
            "parameters": params, "constraints": constraints, "targets": targets}
    node.update(SOLVE)
    return node


def elbow_target(body, t, side, palm, pole_local):
    """The elbow's place on the circle its two bones leave it, nearest the
    direction `pole_local` (in the body's own frame)."""
    shoulder_p = shoulder(body, t, side)
    l1 = vlen(vsub(body.rest["lowerarm_" + side]["rest"], body.rest["upperarm_" + side]["rest"]))
    l2 = vlen(vsub(body.rest["hand_" + side]["rest"], body.rest["lowerarm_" + side]["rest"]))
    # the palm sits a little past the wrist, along the same bones
    d = vsub(palm, shoulder_p)
    length = max(abs(l1 - l2) + 1e-3, min(vlen(d), l1 + l2 - 1e-4))
    axis = vnorm(d)
    a = (l1 * l1 - l2 * l2 + length * length) / (2 * length)
    r = math.sqrt(max(0.0, l1 * l1 - a * a))
    x, y, yaw, _ = body.state(t)
    pole = rotz(yaw, pole_local)
    u = vsub(pole, vmul(axis, sum(pole[i] * axis[i] for i in range(3))))
    if vlen(u) < 1e-6:
        u = [0.0, 0.0, -1.0]
        u = vsub(u, vmul(axis, sum(u[i] * axis[i] for i in range(3))))
    u = vnorm(u)
    return vadd(vadd(shoulder_p, vmul(axis, a)), vmul(u, r))


def weight_track(keys):
    return sample(keys, TIMES)


def b_elbow(t):
    """Where B's right elbow should fold: the point of the circle her two arm
    bones leave it on, nearest the pole her arm folds toward."""
    # the pole swings from "out and down" while she reaches back for him to
    # "down" while her hand rests on his shoulder
    u = smooth((t - 176.0) / 24.0)
    pole_dir = [(-0.10 + 0.05 * u), (-0.55 + 0.10 * u), (-0.80 - 0.08 * u)]
    if GRAB_IN - 2.0 <= t <= GRAB_OUT:
        end = b_grip_wrist(t)
    elif t > GRAB_OUT:
        end = b_right_wrist(t)
    else:
        end = b_right_wrist(t)
    return elbow_target(B, t, "r", end, pole_dir)


def b_right_arm(previous):
    """B's right arm: an `ik_general` over the three joints of the limb, with
    the wrist on its authored track and, where she holds him, her palm
    weighed onto A's wrist and then onto his left shoulder."""
    g0, g1 = GRAB_IN, GRAB_OUT
    grab_weight = weight_track([(0.0, 0.0), (g0 - 12.0, 0.0), (g0 - 2.0, 300.0),
                                (g1 - 6.0, 300.0), (g1 + 6.0, 0.0), (END, 0.0)])
    wrist_weight = weight_track([(0.0, 1.0), (g0 - 12.0, 1.0), (g0 - 2.0, 0.0),
                                 (g1 - 6.0, 0.0), (g1 + 6.0, 1.0),
                                 (SHOULDER_IN - 10.0, 1.0), (SHOULDER_IN, 0.0),
                                 (END, 0.0)])
    shoulder_weight = weight_track([(0.0, 0.0), (SHOULDER_IN - 12.0, 0.0),
                                    (SHOULDER_IN - 2.0, 300.0), (END, 300.0)])
    elbow = [[float(t), [round(v, 5) for v in b_elbow(t)]] for t in TIMES]
    node = {
        "id": "arm_b_r", "type": "ik_general", "input": previous,
        "parameters": [
            {"joint": "b:upperarm_r", "components": ["rotation"]},
            {"joint": "b:lowerarm_r", "components": ["rotation"]},
            {"joint": "b:hand_r", "components": ["rotation"]},
        ],
        "targets": [
            {"joint": "b:hand_r", "position": {"path": sample3([(t, b_right_wrist(t)) for t in TIMES], TIMES)},
             "weight": wrist_weight},
            {"joint": "b:middle_01_r", "position": {"joint": "a:hand_r"},
             "weight": grab_weight},
            {"joint": "b:middle_01_r", "position": {"joint": "a:upperarm_l"},
             "weight": shoulder_weight},
            {"joint": "b:lowerarm_r", "position": {"path": elbow}, "weight": 0.05},
        ],
    }
    node.update(SOLVE)
    return node


def build():
    nodes = []

    def add(node):
        nodes.append(node)
        return node["id"]

    nodes.append({"id": "a", "type": "import", "asset": ASSET_A})
    nodes.append({"id": "cam", "type": "import", "asset": CAM_BASE,
                  "skeleton": "/CameraRig/Camera"})
    nodes.append({"id": "b", "type": "import", "asset": ASSET_B})
    add({"id": "m1", "type": "merge", "inputs": ["a", "cam"]})
    add({"id": "rig", "type": "merge", "inputs": ["m1", "b"]})
    add({"id": "hold", "type": "freeze", "input": "rig", "at": START})

    # --- where the two characters stand -----------------------------------
    add({"id": "place_a", "type": "move", "input": "hold", "joint": "a:pelvis",
         "by": sample3([(t, A.pelvis_offset(t)) for t in TIMES], TIMES)})
    add({"id": "face_a", "type": "turn", "input": "place_a", "joint": "a:pelvis",
         "axis": {"world": [0.0, 0.0, 1.0]},
         "angle": sample([(t, math.radians(A.state(t)[2])) for t in TIMES], TIMES)})
    add({"id": "place_b", "type": "move", "input": "face_a", "joint": "b:pelvis",
         "by": sample3([(t, B.pelvis_offset(t)) for t in TIMES], TIMES)})
    add({"id": "face_b", "type": "turn", "input": "place_b", "joint": "b:pelvis",
         "axis": {"world": [0.0, 0.0, 1.0]},
         "angle": sample([(t, math.radians(B.state(t)[2])) for t in TIMES], TIMES)})

    # A leans back against the pull, about his own left-right axis
    spine_axis = [round(v, 6) for v in matT_vec(REST["a"]["spine_01"]["basis"], [0.0, 1.0, 0.0])]
    add({"id": "lean_a", "type": "turn", "input": "face_b", "joint": "a:spine_01",
         "axis": {"local": spine_axis},
         "angle": [[0.0, 0.0], [138.0, 0.0], [154.0, -0.14], [174.0, -0.20],
                   [190.0, -0.06], [216.0, -0.04]]})

    # --- feet planted ------------------------------------------------------
    add(leg_node(A, "a", A_FEET, "lean_a"))
    add(leg_node(B, "b", B_FEET, "legs_a"))

    # --- the arms that are not holding anything ---------------------------
    add({"id": "arm_a_r", "type": "ik_2bone", "input": "legs_b",
         "root": "a:upperarm_r", "middle": "a:lowerarm_r", "end": "a:hand_r",
         "target": path_of(a_right_wrist), "pole": pole(A, [-0.12, -0.44, 0.92])})
    add({"id": "arm_a_l", "type": "ik_2bone", "input": "arm_a_r",
         "root": "a:upperarm_l", "middle": "a:lowerarm_l", "end": "a:hand_l",
         "target": path_of(a_left_wrist), "pole": pole(A, [-0.12, 0.44, 0.92])})
    add(b_right_arm("arm_a_l"))
    add({"id": "arm_b_l", "type": "ik_2bone", "input": "arm_b_r",
         "root": "b:upperarm_l", "middle": "b:lowerarm_l", "end": "b:hand_l",
         "target": path_of(b_left_wrist), "pole": pole(B, [-0.12, 0.44, 0.92])})

    # --- camera -----------------------------------------------------------
    add({"id": "cam_move", "type": "move", "input": "arm_b_l", "joint": "cam:Camera",
         "by": cam_offset_track()})
    yaw, pitch = cam_angle_tracks()
    add({"id": "cam_pitch", "type": "turn", "input": "cam_move", "joint": "cam:Camera",
         "axis": {"world": [1.0, 0.0, 0.0]}, "angle": pitch})
    add({"id": "cam_yaw", "type": "turn", "input": "cam_pitch", "joint": "cam:Camera",
         "axis": {"world": [0.0, 0.0, 1.0]}, "angle": yaw})

    return {"times": {"start": START, "end": END, "step": STEP}, "nodes": nodes}


# -------------------------------------------------------------------- camera
CAM_KEYS = [
    # t,      eye,                    target
    (0.0,   [0.00, -4.35, 1.55], [0.00, 0.00, 1.25]),
    (38.0,  [-0.25, -3.60, 1.50], [-0.40, 0.00, 1.28]),
    (84.0,  [-0.05, -2.80, 1.45], [0.00, 0.00, 1.33]),
    (112.0, [0.05, -2.95, 1.50], [0.15, 0.05, 1.28]),
    (146.0, [0.45, -3.05, 1.55], [0.62, 0.00, 1.24]),
    (170.0, [0.35, -2.85, 1.50], [0.30, -0.10, 1.18]),
    (196.0, [0.35, -2.65, 1.52], [0.10, -0.05, 1.20]),
    (228.0, [0.16, -2.40, 1.48], [0.16, 0.00, 1.31]),
]


def cam_eye(t):
    return [hermite([(k[0], k[1][i]) for k in CAM_KEYS], t) for i in range(3)]


def cam_target(t):
    return [hermite([(k[0], k[2][i]) for k in CAM_KEYS], t) for i in range(3)]


CAM_SEED_EYE = cam_eye(START)


def cam_yaw_pitch(t):
    f = vnorm(vsub(cam_target(t), cam_eye(t)))
    return math.atan2(-f[0], f[1]), math.asin(max(-1.0, min(1.0, f[2])))


def cam_offset_track():
    return sample3([(t, vsub(cam_eye(t), CAM_SEED_EYE)) for t in TIMES], TIMES)


def cam_angle_tracks():
    yaw = [(t, cam_yaw_pitch(t)[0]) for t in TIMES]
    pitch = [(t, cam_yaw_pitch(t)[1]) for t in TIMES]
    return sample(yaw, TIMES), sample(pitch, TIMES)


# ------------------------------------------------------------------ diagnose

def diagnose():
    """Print what the choreography asks of the limbs."""
    print("A steps", {k: len(v) for k, v in A_STEPS.items()})
    print("B steps", {k: len(v) for k, v in B_STEPS.items()})
    for body, feet, name in ((A, A_FEET, "a"), (B, B_FEET, "b")):
        worst = 0.0
        for side in "lr":
            l1, l2 = body.leg_lengths(side)
            for i, t in enumerate(TIMES):
                d = vlen(vsub(feet[side][i][1], body.hip(t, side)))
                worst = max(worst, d - (l1 + l2))
        print(f"{name}: worst leg over-reach {worst * 100:.1f} cm")
    for t in TIMES:
        sa, sb = shoulder(A, t, "r"), shoulder(B, t, "r")
        grip = grip_point(t)
        if GRAB_IN <= t <= GRAB_OUT:
            for label, s in (("A", sa), ("B", sb)):
                need = vlen(vsub(grip, s))
                if need > 0.47:
                    print(f"  t={t}: {label}'s shoulder is {need * 100:.1f} cm from the grip")
        if t >= SHOULDER_IN:
            need = vlen(vsub(shoulder(A, t, "l"), sb))
            if need > 0.47:
                print(f"  t={t}: B's shoulder is {need * 100:.1f} cm from A's shoulder")


def seed_camera(path="cam_base.usdc"):
    """Seed the camera bone into a copy of A's asset (`camera_add`), looking
    level along +Y from the graph's first eye position - the pose the camera
    tracks below are written against."""
    here = os.path.dirname(os.path.abspath(__file__))
    root = here
    while root != os.path.dirname(root):
        if os.path.isfile(os.path.join(root, "python", "agent_animation.py")):
            break
        root = os.path.dirname(root)
    sys.path.insert(0, os.path.join(root, "python"))
    os.chdir(root)
    import agent_animation
    client = agent_animation.connect()
    report = client.call(
        "camera_add", asset=ASSET_A, out=path, eye=CAM_SEED_EYE,
        target=[CAM_SEED_EYE[0], CAM_SEED_EYE[1] + 1.0, CAM_SEED_EYE[2]],
        start=START, end=END,
    ).raise_for_status().data
    print("seeded", report["skeleton"], "at", [round(v, 4) for v in report["eye"]])
    return report


if __name__ == "__main__":
    graph = build()
    out = sys.argv[1] if len(sys.argv) > 1 else "graph.json"
    if "--seed" in sys.argv:
        seed_camera(os.path.join(os.path.dirname(os.path.abspath(out)), CAM_BASE))
    with open(out, "w") as f:
        json.dump(graph, f)
    print("wrote", out, len(graph["nodes"]), "nodes", len(TIMES), "times")
    if "--diagnose" in sys.argv:
        diagnose()
