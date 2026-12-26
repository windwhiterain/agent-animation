"""Checks for `agent_animation_frame`: reading a frame's values by name.

Pure Python — no daemon: the frame here is the shape the `frame` command
answers.
"""

import math
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import agent_animation_frame as af  # noqa: E402


def sample():
    """One frame of a merged rig: two parts, each with a hand, and weights."""
    return {
        "time": 84.0,
        "range": [0.0, 228.0],
        "skeleton": {
            "path": "/Z_UP/Armature/Armature",
            "joints": [
                {
                    "name": "root/pelvis",
                    "short": "pelvis",
                    "part": "a",
                    "qualified": "a:pelvis",
                    "parent": None,
                    "local": {"translation": [0.0, 0.0, 0.0], "rotation": [1.0, 0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0]},
                    "world": {"translation": [0.0, 0.0, 1.0], "rotation": [1.0, 0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0], "basis": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]},
                },
                {
                    "name": "root/pelvis/hand_r",
                    "short": "hand_r",
                    "part": "a",
                    "qualified": "a:hand_r",
                    "parent": "root/pelvis",
                    "local": {"translation": [0.0, 0.5, 0.0], "rotation": [1.0, 0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0]},
                    "world": {"translation": [0.3, 0.0, 0.0], "rotation": [1.0, 0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0], "basis": [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]},
                },
                {
                    "name": "root/pelvis/hand_r",
                    "short": "hand_r",
                    "part": "b",
                    "qualified": "b:hand_r",
                    "parent": "root/pelvis",
                    "local": {"translation": [0.0, 0.5, 0.0], "rotation": [1.0, 0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0]},
                    "world": {"translation": [0.3, 0.4, 0.0], "rotation": [1.0, 0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0], "basis": [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]},
                },
            ],
            "blend_shapes": [{"name": "blendShapes/JawOpen", "weight": 0.25}],
        },
        "diagnostics": [],
    }


class FrameTests(unittest.TestCase):
    def test_a_joint_is_read_by_path_short_name_or_part(self):
        f = sample()
        first = af.joint(f, "a:hand_r")
        self.assertEqual(first["world"]["translation"], [0.3, 0.0, 0.0])
        self.assertEqual(af.joint(f, "b:hand_r")["part"], "b")
        # A short name that two parts share is ambiguous rather than arbitrary.
        with self.assertRaises(ValueError):
            af.joint(f, "hand_r")
        with self.assertRaises(KeyError):
            af.joint(f, "nope")

    def test_a_world_pose_reads_as_position_basis_and_axis(self):
        f = sample()
        self.assertEqual(af.position(f, "a:hand_r"), [0.3, 0.0, 0.0])
        self.assertEqual(af.basis(f, "a:hand_r"), [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]])
        self.assertEqual(af.axis(f, "a:hand_r", "y"), [0.0, 0.0, 1.0])
        self.assertEqual(af.axis(f, "a:hand_r", 2), [1.0, 0.0, 0.0])
        self.assertEqual(af.local(f, "a:hand_r")["translation"], [0.0, 0.5, 0.0])
        self.assertEqual(af.rotation(f, "a:hand_r"), [1.0, 0.0, 0.0, 0.0])
        self.assertEqual(af.parent(f, "a:hand_r"), "root/pelvis")
        self.assertIsNone(af.parent(f, "a:pelvis"))
        with self.assertRaises(ValueError):
            af.axis(f, "a:hand_r", "w")

    def test_between_two_joints_there_is_a_distance_and_a_direction(self):
        f = sample()
        self.assertAlmostEqual(af.distance(f, "a:hand_r", "b:hand_r"), 0.4)
        direction = af.direction(f, "a:hand_r", "b:hand_r")
        self.assertTrue(all(abs(value - expected) < 1.0e-9 for value, expected in zip(direction, [0.0, 1.0, 0.0])))

    def test_a_weight_is_read_by_channel_name_or_its_tail(self):
        f = sample()
        self.assertEqual(af.weight(f, "blendShapes/JawOpen"), 0.25)
        self.assertEqual(af.weight(f, "JawOpen"), 0.25)
        self.assertEqual(af.weights(f), {"blendShapes/JawOpen": 0.25})
        with self.assertRaises(KeyError):
            af.weight(f, "Nope")

    def test_a_frame_wrapper_reads_the_same_values(self):
        f = af.Frame(sample())
        self.assertEqual(f.time, 84.0)
        self.assertEqual(f.position("a:hand_r"), [0.3, 0.0, 0.0])
        self.assertEqual(f.axis("b:hand_r", "x"), [0.0, 1.0, 0.0])
        self.assertEqual(f.weight("JawOpen"), 0.25)
        self.assertEqual(f["a:hand_r"]["short"], "hand_r")
        self.assertEqual(f["skeleton"]["path"], "/Z_UP/Armature/Armature")
        self.assertEqual(len(f.joints()), 3)
        self.assertTrue(math.isclose(f.distance("a:hand_r", "a:pelvis"), math.dist([0.3, 0.0, 0.0], [0.0, 0.0, 1.0])))


if __name__ == "__main__":
    unittest.main()
