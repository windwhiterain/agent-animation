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


def sample():
    """One small graph: an import, a hold and two branches off it."""
    graph = ag.graph(0, 48, 2)
    graph["nodes"] += [
        {"id": "a", "type": "import", "asset": "a.usdc"},
        {"id": "hold", "type": "freeze", "input": "a", "at": 0},
        {"id": "up", "type": "move", "input": "hold", "joint": "Hips", "by": [0, 5, 0]},
        {"id": "side", "type": "move", "input": "hold", "joint": "Hips", "by": [0, 0, 5]},
        {"id": "joined", "type": "mix", "inputs": ["up", "side"],
         "clips": [ag.clip("side", from_=0, to=48, at=0)]},
    ]
    return graph


class GraphTests(unittest.TestCase):
    def test_a_graph_is_the_plain_document(self):
        self.assertEqual(
            ag.graph(101, 173, 1),
            {"times": {"start": 101.0, "end": 173.0, "step": 1.0}, "nodes": []},
        )
        self.assertEqual(ag.graph()["times"], {})
        self.assertEqual(ag.graph(1, 10)["times"], {"start": 1.0, "end": 10.0})
        # The nodes are a plain list of plain dicts: edited with list methods.
        graph = sample()
        self.assertIs(type(graph), dict)
        self.assertEqual([node["id"] for node in graph["nodes"]],
                         ["a", "hold", "up", "side", "joined"])
        self.assertEqual(json.loads(ag.to_json(graph)), graph)
        ag.check(graph)

    def test_the_vocabulary_spells_its_json(self):
        self.assertEqual(ag.point([1, 2, 3]), {"point": [1.0, 2.0, 3.0]})
        self.assertEqual(ag.point(1, 2, 3), {"point": [1.0, 2.0, 3.0]})
        self.assertEqual(ag.path((0, [0, 0, 0]), (10, [0, 0, 5])),
                         {"path": [[0.0, [0.0, 0.0, 0.0]], [10.0, [0.0, 0.0, 5.0]]]})
        self.assertEqual(ag.joint("Hips"), {"joint": "Hips"})
        self.assertEqual(ag.frame("Hips", [0, 1, 0]),
                         {"frame": {"joint": "Hips", "offset": [0.0, 1.0, 0.0]}})
        self.assertEqual(ag.controller("foot.L"), {"controller": "foot.L"})
        self.assertEqual(ag.reference(), "reference")
        self.assertEqual(ag.world([1, 0, 0]), {"world": [1.0, 0.0, 0.0]})
        self.assertEqual(ag.local([0, 1, 0]), {"local": [0.0, 1.0, 0.0]})
        self.assertEqual(ag.direction([0, -1, 0]), {"direction": [0.0, -1.0, 0.0]})
        self.assertEqual(ag.toward([1, 0, 0]), {"toward": {"point": [1.0, 0.0, 0.0]}})
        self.assertEqual(ag.toward("LKnee"), {"toward": {"joint": "LKnee"}})
        self.assertEqual(ag.track((0, 0.0), (24, 1.0)), [[0.0, 0.0], [24.0, 1.0]])
        self.assertEqual(
            ag.clip("reach", from_=140, to=168, at=132, blend=[132, 140]),
            {"input": "reach", "from": 140.0, "to": 168.0, "at": 132.0,
             "blend": [132.0, 140.0]},
        )
        self.assertEqual(ag.parameter("LLeg", ["rotation"]),
                         {"joint": "LLeg", "components": ["rotation"]})
        self.assertEqual(ag.chain(["Hips", "Spine"]), {"chain": ["Hips", "Spine"]})
        self.assertEqual(
            ag.position_target("LFoot", ag.controller("foot.L"), weight=[(0, 0.0), (12, 1.0)], priority=1),
            {"joint": "LFoot", "position": {"controller": "foot.L"},
             "weight": [[0.0, 0.0], [12.0, 1.0]], "priority": 1},
        )
        self.assertEqual(ag.orientation_target("LFoot", ag.joint("RFoot"), weight=0.5),
                         {"joint": "LFoot", "orientation": {"joint": "RFoot"}, "weight": 0.5})
        self.assertEqual(ag.position_constraint("LFoot", ag.controller("foot.L")),
                         {"joint": "LFoot", "position": {"controller": "foot.L"}})
        self.assertEqual(ag.orientation_constraint("LFoot", ag.reference()),
                         {"joint": "LFoot", "orientation": "reference"})
        self.assertEqual(ag.bone_constraint("Hips"), {"joint": "Hips"})
        self.assertEqual(
            ag.axes_limit("LKnee", "rotation", minimum=[-0.1, None, None], maximum=[0.1, None, None]),
            {"joint": "LKnee", "component": "rotation",
             "min": [-0.1, None, None], "max": [0.1, None, None]},
        )
        self.assertEqual(
            ag.swing_twist_limit("LLeg", axis=[0, 1, 0], swing=1.2, twist=(-0.6, 0.6),
                                 weight=2.0, priority=1),
            {"joint": "LLeg", "axis": [0.0, 1.0, 0.0], "swing": 1.2, "twist": [-0.6, 0.6],
             "weight": 2.0, "priority": 1},
        )

    def test_refuses_values_that_are_not_what_their_field_takes(self):
        def refuses(expected, build):
            with self.assertRaises((ValueError, TypeError)) as caught:
                build()
            self.assertIn(expected, str(caught.exception))

        refuses("span", lambda: ag.graph(start=1))
        refuses("step", lambda: ag.graph(step=1))
        refuses("positive", lambda: ag.graph(0, 10, 0))
        refuses("three numbers", lambda: ag.point([1, 2]))
        refuses("finite", lambda: ag.point(float("nan"), 0, 0))
        refuses("rise", lambda: ag.track((10, 1.0), (10, 2.0)))
        refuses("components", lambda: ag.parameter("Hips", ["spin"]))
        refuses("chain", lambda: ag.chain([]))
        refuses("blend", lambda: ag.clip("a", blend=[0, 1, 2]))
        refuses("anchor", lambda: ag.position_target("Hips", {"where": [0, 0, 0]}))
        refuses("orientation", lambda: ag.orientation_constraint("Hips", {"sideways": [0, 0, 1]}))

    def test_check_refuses_a_graph_whose_nodes_do_not_hold_together(self):
        def refuses(expected, graph):
            with self.assertRaises(ValueError) as caught:
                ag.check(graph)
            self.assertIn(expected, str(caught.exception))

        refuses("duplicate", {"times": {}, "nodes": [
            {"id": "a", "type": "import", "asset": "a.usdc"},
            {"id": "a", "type": "freeze", "input": "a", "at": 0},
        ]})
        refuses("not in the graph", {"times": {}, "nodes": [
            {"id": "hold", "type": "freeze", "input": "missing", "at": 0},
        ]})
        refuses("reads no input", {"times": {}, "nodes": [
            {"id": "hold", "type": "freeze", "at": 0},
        ]})
        refuses("needs an asset", {"times": {}, "nodes": [
            {"id": "a", "type": "import"},
        ]})
        refuses("cycle", {"times": {}, "nodes": [
            {"id": "a", "type": "import", "asset": "a.usdc"},
            {"id": "one", "type": "freeze", "input": "two", "at": 0},
            {"id": "two", "type": "freeze", "input": "one", "at": 0},
        ]})
        refuses("not one of its inputs", {"times": {}, "nodes": [
            {"id": "a", "type": "import", "asset": "a.usdc"},
            {"id": "m", "type": "mix", "inputs": ["a"], "clips": [{"input": "b"}]},
        ]})
        refuses("span", {"times": {"start": 2}, "nodes": []})
        refuses("step", {"times": {"step": 1}, "nodes": []})
        # A merge of three inputs is the daemon's to refuse, not the graph's.
        ag.check({"times": {}, "nodes": [
            {"id": "a", "type": "import", "asset": "a.usdc"},
            {"id": "m", "type": "merge", "inputs": ["a", "a", "a"]},
        ]})
        # A node may be written after the node that reads it.
        ag.check({"times": {}, "nodes": [
            {"id": "hold", "type": "freeze", "input": "a", "at": 0},
            {"id": "a", "type": "import", "asset": "a.usdc"},
        ]})

    def test_until_is_the_part_of_the_graph_one_node_reads(self):
        graph = sample()
        self.assertEqual(ag.ancestors(graph, "up"), ["a", "hold", "up"])
        self.assertEqual(ag.ancestors(graph, "joined"), ["a", "hold", "up", "side", "joined"])
        self.assertEqual(ag.node(graph, "up")["by"], [0, 5, 0])

        cut = ag.until(graph, "up")
        self.assertEqual(cut["times"], graph["times"])
        self.assertEqual([node["id"] for node in cut["nodes"]], ["a", "hold", "up"])
        ag.check(cut)
        # The subgraph is a copy: editing it leaves the graph as it was.
        cut["nodes"][2]["by"] = [0, 9, 0]
        self.assertEqual(ag.node(graph, "up")["by"], [0, 5, 0])

        with self.assertRaises(ValueError) as caught:
            ag.until(graph, "nope")
        self.assertIn("nope", str(caught.exception))
        self.assertIn("joined", str(caught.exception))

    def test_round_trips_through_a_file(self):
        graph = sample()
        with tempfile.TemporaryDirectory() as temporary:
            written = ag.save(graph, Path(temporary) / "graph.json")
            self.assertEqual(ag.load(written), graph)
            self.assertEqual(json.loads(written.read_text(encoding="utf-8")), graph)

    def test_a_bone_node_is_a_source_the_graph_authors_itself(self):
        self.assertEqual(
            ag.bone("Target", at=[0.1, 0.0, 1.2]),
            {"type": "bone", "joint": "Target", "at": [0.1, 0.0, 1.2]},
        )
        self.assertEqual(ag.bone("Target")["joint"], "Target")
        graph = {
            "times": {"start": 0.0, "end": 10.0, "step": 5.0},
            "nodes": [
                {"id": "a", "type": "import", "asset": "a.usdc"},
                {"id": "t", **ag.bone("Target", at=[0.0, 0.0, 2.0])},
                {"id": "rig", "type": "merge", "inputs": ["a", "t"]},
                {"id": "spin", "type": "turn", "input": "rig", "joint": "t:Target",
                 "axis": ag.world([0.0, 0.0, 1.0]), "angle": ag.track((0.0, 0.0), (10.0, 1.5))},
            ],
        }
        ag.check(graph)
        self.assertEqual(ag.ancestors(graph, "spin"), ["a", "t", "rig", "spin"])
        # A bone reads nothing and needs a joint.
        with self.assertRaises(ValueError) as caught:
            ag.check({"nodes": [{"id": "t", "type": "bone", "joint": "Target", "input": "a"},
                                {"id": "a", "type": "import", "asset": "a.usdc"}]})
        self.assertIn("reads no input", str(caught.exception))
        with self.assertRaises(ValueError) as caught:
            ag.check({"nodes": [{"id": "t", "type": "bone"}]})
        self.assertIn("needs a joint", str(caught.exception))
        with self.assertRaises(ValueError):
            ag.bone("Target", basis=[[1.0, 0.0, 0.0]])

    def test_a_bone_node_holds_several_joints_and_their_curves(self):
        node = ag.bone(joints=[
            ag.bone_joint(
                "Wrist", at=[0.0, 0.0, 2.0],
                translation=[(0.0, [0.0, 0.0, 2.0]), (10.0, [1.0, 0.0, 2.0])],
            ),
            ag.bone_joint(
                "Pole", parent="Wrist", at=[0.0, -0.5, 0.0],
                rotation=[(0.0, [1.0, 0.0, 0.0, 0.0]), (10.0, [0.9238795, 0.0, 0.0, 0.3826834])],
            ),
        ])
        self.assertEqual(node["type"], "bone")
        self.assertEqual([one["joint"] for one in node["joints"]], ["Wrist", "Pole"])
        self.assertEqual(node["joints"][1]["parent"], "Wrist")
        self.assertEqual(node["joints"][0]["translation"][1], [10.0, [1.0, 0.0, 2.0]])
        self.assertEqual(node["joints"][1]["rotation"][0], [0.0, [1.0, 0.0, 0.0, 0.0]])
        ag.check({"nodes": [{"id": "t", **node}]})

        with self.assertRaises(ValueError):
            ag.bone(joints=[ag.bone_joint("Wrist")], at=[0.0, 0.0, 0.0])
        with self.assertRaises(ValueError):
            ag.bone_joint("Wrist", translation=[(1.0, [0.0, 0.0, 0.0]), (1.0, [1.0, 0.0, 0.0])])
        with self.assertRaises(ValueError):
            ag.bone_joint("Wrist", rotation=[(0.0, [1.0, 0.0, 0.0])])
        with self.assertRaises(ValueError):
            ag.check({"nodes": [{"id": "t", "type": "bone",
                                 "joints": [{"joint": "A"}, {"joint": ""}]}]})
        with self.assertRaises(ValueError):
            ag.check({"nodes": [{"id": "t", "type": "bone", "joint": "A", "joints": [{"joint": "B"}]}]})


if __name__ == "__main__":
    unittest.main()
