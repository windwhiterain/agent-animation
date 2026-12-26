"""Checks for `agent_animation_graph`: the JSON it builds and what it refuses.

Pure Python — no daemon: `run_graph` reads exactly this JSON, so a graph that
matches the written form here is a graph the daemon accepts.
"""

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import agent_animation_graph as ag  # noqa: E402


class GraphTests(unittest.TestCase):
    def test_builds_the_documented_json(self):
        documented = {
            "times": {"start": 101.0, "end": 173.0, "step": 1.0},
            "nodes": [
                {"id": "char", "type": "import", "asset": "examples/HumanFemale.walk.usdc"},
                {"id": "hold", "type": "freeze", "input": "char", "at": 0.0},
                {"id": "hips", "type": "move", "input": "hold", "joint": "Hips",
                 "to": [0.0, 8.0, 73.0], "emit": "hips"},
                {"id": "leg", "type": "ik_2bone", "input": "hips", "root": "LLeg",
                 "middle": "LKnee", "end": "LFoot", "target": {"point": [6.5, 0.4, 10.5]},
                 "pole": {"direction": [-0.7, -0.7, 0.0]}},
            ],
        }
        graph = ag.Graph(start=101, end=173, step=1)
        char = graph.import_asset("examples/HumanFemale.walk.usdc", id="char")
        hold = graph.freeze(char, at=0, id="hold")
        hips = graph.move(hold, "Hips", to=[0, 8, 73], emit="hips", id="hips")
        leg = graph.ik_2bone(hips, "LLeg", "LKnee", "LFoot",
                             target=ag.point(6.5, 0.4, 10.5), pole=[-0.7, -0.7, 0.0], id="leg")
        self.assertEqual((char, hold, hips, leg), ("char", "hold", "hips", "leg"))
        self.assertEqual(graph, documented)
        self.assertEqual(json.loads(graph.to_json()), documented)
        self.assertIsInstance(graph, dict)

    def test_every_node_kind_and_its_vocabulary(self):
        graph = ag.Graph(0, 48, 2)
        a = graph.import_asset("a.usdc")
        b = graph.import_asset("b.usdc")
        pair = graph.merge(a, b, id="pair")
        hold = graph.freeze(pair, at=1)
        moved = graph.move(hold, "Hips", by=ag.track((0, [0, 0, 0]), (24, [0, 0, -20])), emit="hips")
        turned = graph.turn(moved, "Spine", axis=[0, 0, 1], angle=ag.track((0, 0.0), (24, 0.4)), emit="spine")
        pivoted = graph.pivot(turned, "Hips", about=ag.point([0, 0, 70]), axis=[0, 0, 1],
                              angle=[(0, 0.0), (24, 0.2)])
        pinned = graph.pin(pivoted, "LFoot", orientation="reference", emit="foot.L")
        aimed = graph.aim(pinned, "Head", direction=[0, 0, -1])
        solved = graph.ik_general(
            aimed,
            parameters=[ag.parameter("LLeg", ["rotation"]), "LFoot", ag.chain(["Hips", "Spine"])],
            targets=[
                ag.position_target("LFoot", ag.controller("foot.L"), weight=[(0, 0.0), (12, 1.0)], priority=1),
                ag.orientation_target("LFoot", ag.joint("RFoot"), weight=0.5),
            ],
            constraints=[
                ag.position_constraint("LFoot", ag.controller("foot.L")),
                ag.orientation_constraint("LFoot", "reference"),
                ag.bone_constraint("Hips"),
            ],
            limits=[
                ag.axes_limit("LKnee", "rotation", minimum=[-0.1, None, None], maximum=[0.1, None, None]),
                ag.swing_twist_limit("LLeg", axis=[0, 1, 0], swing=1.2, twist=(-0.6, 0.6),
                                     weight=2.0, priority=1),
            ],
            iterations=32, warm_start=False, recenter=True,
        )
        face = graph.blendshape(solved, channels={"jawOpen": [(0, 0.0), (10, 0.8)]}, from_file="face.json")
        self.assertEqual(face, "blendshape")

        kinds = [node["type"] for node in graph["nodes"]]
        self.assertEqual(kinds, ["import", "import", "merge", "freeze", "move", "turn", "pivot",
                                 "pin", "aim", "ik_general", "blendshape"])
        node = graph["nodes"][-2]
        self.assertEqual(node["parameters"][0], {"joint": "LLeg", "components": ["rotation"]})
        self.assertEqual(node["parameters"][1], "LFoot")
        self.assertEqual(node["parameters"][2], {"chain": ["Hips", "Spine"]})
        self.assertEqual(node["targets"][0], {
            "joint": "LFoot", "position": {"controller": "foot.L"},
            "weight": [[0.0, 0.0], [12.0, 1.0]], "priority": 1,
        })
        self.assertEqual(node["constraints"][2], {"joint": "Hips"})
        self.assertEqual(node["limits"][0], {
            "joint": "LKnee", "component": "rotation",
            "min": [-0.1, None, None], "max": [0.1, None, None],
        })
        self.assertEqual(node["limits"][1], {
            "joint": "LLeg", "axis": [0.0, 1.0, 0.0], "swing": 1.2, "twist": [-0.6, 0.6],
            "weight": 2.0, "priority": 1,
        })
        self.assertEqual(node["iterations"], 32)
        self.assertIs(node["warm_start"], False)
        self.assertNotIn("tolerance", node)
        self.assertEqual(graph["nodes"][-1]["from"], "face.json")

    def test_mix_cuts_clips_into_one(self):
        graph = ag.Graph(0, 48, 1)
        a = graph.import_asset("a.usdc", id="a")
        b = graph.import_asset("b.usdc", id="b")
        mixed = graph.mix(
            a, b, id="shot",
            clips=[
                ag.clip("b", from_=2, to=10, at=4, stretch=2, blend=[4, 6]),
                {"input": "a", "from": 10, "blend": {"from": 8, "to": 10, "ease": "linear"}},
            ],
        )
        self.assertEqual(mixed, "shot")
        node = graph["nodes"][-1]
        self.assertEqual(node["type"], "mix")
        self.assertEqual(node["inputs"], ["a", "b"])
        self.assertEqual(node["clips"], [
            {"input": "b", "from": 2.0, "to": 10.0, "at": 4.0, "stretch": 2.0, "blend": [4.0, 6.0]},
            {"input": "a", "from": 10.0,
             "blend": {"from": 8.0, "to": 10.0, "ease": "linear"}},
        ])
        # Round-trip through the file form keeps the cuts verbatim.
        self.assertEqual(ag.Graph.from_dict(graph).to_json(), graph.to_json())
        with self.assertRaises(ValueError) as caught:
            graph.mix(a, clips=[ag.clip("b", from_=0, to=4)])
        self.assertIn("not one of its inputs", str(caught.exception))
        with self.assertRaises(ValueError):
            graph.mix(a, clips=[])

    def test_anchors_axes_and_poles_spell_their_json(self):
        self.assertEqual(ag.point([1, 2, 3]), {"point": [1.0, 2.0, 3.0]})
        self.assertEqual(ag.path((0, [0, 0, 0]), (10, [0, 0, 5])),
                         {"path": [[0.0, [0.0, 0.0, 0.0]], [10.0, [0.0, 0.0, 5.0]]]})
        self.assertEqual(ag.joint("Hips"), {"joint": "Hips"})
        self.assertEqual(ag.frame("Hips", [0, 1, 0]), {"frame": {"joint": "Hips", "offset": [0.0, 1.0, 0.0]}})
        self.assertEqual(ag.controller("foot.L"), {"controller": "foot.L"})
        self.assertEqual(ag.reference(), "reference")
        self.assertEqual(ag.world([1, 0, 0]), {"world": [1.0, 0.0, 0.0]})
        self.assertEqual(ag.local([0, 1, 0]), {"local": [0.0, 1.0, 0.0]})
        self.assertEqual(ag.direction([0, -1, 0]), {"direction": [0.0, -1.0, 0.0]})
        self.assertEqual(ag.toward([1, 0, 0]), {"toward": {"point": [1.0, 0.0, 0.0]}})
        self.assertEqual(ag.toward("LKnee"), {"toward": {"joint": "LKnee"}})
        graph = ag.Graph()
        char = graph.import_asset("a.usdc")
        # A bare vector is a fixed point, a bare name a joint, a keyed list a path.
        moved = graph.move(char, "Hips", to=[1, 2, 3])
        pinned = graph.pin(moved, "LFoot", position="RFoot")
        aimed = graph.aim(pinned, "Head", direction=ag.track((0, [0, 0, -1])))
        pulled = graph.ik_2bone(aimed, "LLeg", "LKnee", "LFoot",
                                target=ag.path((0, [1, 2, 3]), (10, [1, 2, 4])), pole="LKnee")
        self.assertEqual(graph["nodes"][1]["to"], [1.0, 2.0, 3.0])
        self.assertEqual(graph["nodes"][2]["position"], {"joint": "RFoot"})
        self.assertEqual(graph["nodes"][3]["direction"], [[0.0, [0.0, 0.0, -1.0]]])
        self.assertEqual(graph["nodes"][4]["pole"], {"toward": {"joint": "LKnee"}})
        self.assertEqual(graph["nodes"][4]["target"]["path"][0], [0.0, [1.0, 2.0, 3.0]])
        self.assertTrue(pulled)

    def test_round_trips_through_a_file(self):
        graph = ag.Graph(0, 48, 4)
        char = graph.import_asset("a.usdc")
        graph.freeze(char, at=0)
        with tempfile.TemporaryDirectory() as temporary:
            written = graph.save(Path(temporary) / "graph.json")
            self.assertEqual(ag.Graph.load(written), graph)
        self.assertEqual(ag.Graph()["times"], {})
        self.assertEqual(ag.Graph(1, 10)["times"], {"start": 1.0, "end": 10.0})

    def test_refuses_what_the_daemon_would_refuse(self):
        def refuses(expected, build):
            with self.assertRaises((ValueError, TypeError)) as caught:
                build()
            self.assertIn(expected, str(caught.exception))

        refuses("span", lambda: ag.Graph(start=1))
        refuses("step", lambda: ag.Graph(step=1))
        refuses("positive", lambda: ag.Graph(0, 10, 0))
        refuses("not in the graph", lambda: ag.Graph().freeze("missing"))
        refuses("not in the graph", lambda: ag.Graph().merge("a", "b"))

        graph = ag.Graph()
        char = graph.import_asset("a.usdc")
        graph.freeze(char, id="hold")
        refuses("duplicate", lambda: graph.freeze(char, id="hold"))
        refuses("input", lambda: graph.add({"type": "freeze", "at": 0}))
        refuses("position", lambda: graph.move(char, "Hips"))
        refuses("orientation", lambda: graph.pin(char, "Hips"))
        refuses("three numbers", lambda: graph.move(char, "Hips", to=[1, 2]))
        refuses("rise", lambda: graph.turn(char, "Hips", axis=[0, 0, 1], angle=[(10, 1.0), (10, 2.0)]))
        refuses("finite", lambda: graph.freeze(char, at=float("nan")))
        refuses("components", lambda: ag.parameter("Hips", ["spin"]))
        refuses("chain", lambda: ag.chain([]))
        refuses("axis", lambda: ag.world([0, 0, 1]) and graph.turn(char, "Hips", axis={"sideways": [1, 0, 0]}, angle=1.0))


if __name__ == "__main__":
    unittest.main()
