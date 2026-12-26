"""Build an animation graph in Python instead of hand-writing its JSON.

A graph is ``{"times": {...}, "nodes": [...]}``: what ``run_graph``, ``layers``
and ``paths`` read. ``Graph`` *is* that object — a ``dict``, so it goes
straight into the client — with one method per node kind, and this module
keeps the small vocabulary the nodes are written in (anchors, axes, tracks,
targets, constraints, limits) as functions that build the JSON objects for
you::

    import agent_animation
    import agent_animation_graph as ag

    client = agent_animation.connect()
    graph = ag.Graph(start=101, end=173, step=1)
    char = graph.import_asset("examples/HumanFemale.walk.usdc")
    hold = graph.freeze(char, at=0)
    foot = graph.move(hold, "LFoot", to=[6.5, 0.4, 10.5], emit="foot.L")
    planted = graph.pin(foot, "LFoot", orientation="reference", emit="foot.L")
    leg = graph.ik_2bone(planted, root="LLeg", middle="LKnee", end="LFoot",
                         target=ag.controller("foot.L"), pole=[-0.7, -0.7, 0.0])
    client.run_graph(graph=graph, out="baked.usdc")
    graph.save("squat.json")

Every node method returns the id of the node it added, which is what the next
node's ``input`` names. Ids are generated from the node kind unless you pass
``id=``; a node's input must already be in the graph, so nodes are written in
the order they run. Joint and channel names are the ones the JSON form takes,
so `docs/animation-graph.md` stays the reference for what a node means.

What each kind takes is its JSON field, spelled as a Python keyword:

===============  ==========================================================
``import_asset`` asset, skeleton
``merge``        the input nodes
``freeze``       input, at
``move``         input, joint, to, by, emit
``turn``         input, joint, axis, angle, emit
``pivot``        input, joint, about, axis, angle, emit
``pin``          input, joint, position, orientation, emit
``aim``          input, joint, direction, emit
``ik_2bone``     input, root, middle, end, target, pole, twist, emit
``ik_general``   input, parameters, targets, constraints, limits and the
                 solver's settings (iterations, tolerance, damping, barrier,
                 regularization, warm_start, warm_weight, recenter), emit
``blendshape``   input, channels, from_file
``mix``          inputs, clips
===============  ==========================================================

A ``mix`` is the editor: cuts of clips of one rig placed on one clock and
blended into one clip. ``clip(input, from_, to, at, stretch, duration,
blend)`` builds one cut; the mix's clip is the stretch its cuts cover (its
``span`` — a node after it reads only those times), and inside it the first
input plays where no cut covers.

An anchor is a place in the world: ``point``, ``path``, ``joint``, ``frame``
or ``controller``; a bare ``[x, y, z]`` is a fixed point and a bare name is a
joint. A track is a value over clip time: the bare value, or ``track(...)``
keys. ``world``/``local`` name an axis, ``direction``/``toward`` a pole, and
``reference``/``joint``/``controller``/world columns an orientation.
"""

from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any, Iterable, Mapping, Sequence

__all__ = [
    "Graph",
    "axes_limit",
    "bone_constraint",
    "chain",
    "clip",
    "controller",
    "direction",
    "frame",
    "joint",
    "local",
    "orientation_constraint",
    "orientation_target",
    "parameter",
    "path",
    "point",
    "position_constraint",
    "position_target",
    "reference",
    "swing_twist_limit",
    "toward",
    "track",
    "world",
]

_COMPONENTS = ("translation", "rotation", "scale")


# --- validation -------------------------------------------------------------


def _number(value: Any, what: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"{what} needs a number, got {value!r}")
    number = float(value)
    if not math.isfinite(number):
        raise ValueError(f"{what} needs a finite number, got {value!r}")
    return number


def _vector(value: Any, what: str) -> list[float]:
    if isinstance(value, (str, bytes)) or not isinstance(value, Iterable):
        raise ValueError(f"{what} needs three numbers, got {value!r}")
    parts = list(value)
    if len(parts) != 3:
        raise ValueError(f"{what} needs three numbers, got {value!r}")
    return [_number(part, what) for part in parts]


def _value(value: Any, size: int, what: str) -> Any:
    return _number(value, what) if size == 1 else _vector(value, what)


def _keyed(value: Any) -> bool:
    return (
        isinstance(value, (list, tuple))
        and len(value) > 0
        and isinstance(value[0], (list, tuple))
    )


def _track(value: Any, size: int, what: str) -> Any:
    """A value over clip time: the bare value, or ``[time, value]`` keys."""
    if not _keyed(value):
        return _value(value, size, what)
    keys: list[list[Any]] = []
    previous: float | None = None
    for pair in value:
        if not isinstance(pair, (list, tuple)) or len(pair) != 2:
            raise ValueError(f"{what} key is (time, value), got {pair!r}")
        time = _number(pair[0], f"{what} key time")
        if previous is not None and time <= previous:
            raise ValueError(f"{what} keys must rise in time: {time} after {previous}")
        previous = time
        keys.append([time, _value(pair[1], size, what)])
    return keys


def _components(value: Any) -> list[str]:
    parts = [value] if isinstance(value, str) else list(value)
    unknown = [part for part in parts if part not in _COMPONENTS]
    if unknown:
        raise ValueError(f"components are {', '.join(_COMPONENTS)}, not {unknown!r}")
    return list(parts)


# --- the vocabulary nodes are written in ------------------------------------


def point(x: Any, y: float | None = None, z: float | None = None) -> dict:
    """A fixed world position: ``point([x, y, z])`` or ``point(x, y, z)``."""
    if y is None and z is None:
        return {"point": _vector(x, "a point")}
    if y is None or z is None:
        raise ValueError("a point is three numbers")
    return {"point": _vector([x, y, z], "a point")}


def path(*keys: tuple[float, Any]) -> dict:
    """A world position over time: ``path((0, [0, 0, 0]), (24, [0, 0, 5]))``."""
    return {"path": _keys(3, keys)}


def joint(name: str) -> dict:
    """Where a joint of the animation the node reads is — or the orientation it has."""
    return {"joint": str(name)}


def frame(name: str, offset: Any) -> dict:
    """A point in a joint's own frame, carried by that joint's world transform."""
    return {"frame": {"joint": str(name), "offset": _vector(offset, "a frame offset")}}


def controller(name: str) -> dict:
    """Where a handle a previous node emitted is — or the orientation it stands for."""
    return {"controller": str(name)}


def reference() -> str:
    """The joint's own world orientation at the first sampled time."""
    return "reference"


def world(direction: Any) -> dict:
    """A world direction an axis turns about."""
    return {"world": _vector(direction, "a world axis")}


def local(direction: Any) -> dict:
    """A direction in the joint's own frame an axis turns about."""
    return {"local": _vector(direction, "a local axis")}


def direction(vector: Any) -> dict:
    """The world direction a limb's middle joint is pushed toward."""
    return {"direction": _vector(vector, "a pole direction")}


def toward(anchor: Any) -> dict:
    """A place in the world a limb's middle joint is pushed toward."""
    return {"toward": _anchor(anchor)}


def track(*pairs: tuple[float, Any]) -> list:
    """A value over clip time: ``track((0, 0.0), (24, 1.0))``.

    The keys carry numbers or ``[x, y, z]`` vectors; a bare value in a node's
    track field is the same as one key at time 0.
    """
    if not pairs:
        raise ValueError("a track needs at least one (time, value) key")
    if not isinstance(pairs[0], (list, tuple)) or len(pairs[0]) != 2:
        raise ValueError(f"a track key is (time, value), got {pairs[0]!r}")
    size = 3 if isinstance(pairs[0][1], (list, tuple)) else 1
    return _keys(size, pairs)


def clip(input: str, from_: float | None = None, to: float | None = None,
         at: float | None = None, stretch: float | None = None,
         duration: float | None = None, blend: Any = None) -> dict:
    """One cut of an input clip for a ``mix`` node.

    ``clip("reach", from_=140, to=168, at=132, blend=[132, 140])`` takes the
    stretch 140..168 of the clip named ``reach``, places it at 132 on the
    output clock, and eases it in across output time 132..140. ``from`` is a
    Python keyword, so the JSON field is spelled ``from_`` here.
    """
    entry: dict[str, Any] = {"input": str(input)}
    if from_ is not None:
        entry["from"] = _number(from_, "a cut from")
    if to is not None:
        entry["to"] = _number(to, "a cut to")
    if at is not None:
        entry["at"] = _number(at, "a cut at")
    if stretch is not None:
        entry["stretch"] = _number(stretch, "a cut stretch")
    if duration is not None:
        entry["duration"] = _number(duration, "a cut duration")
    if blend is not None:
        entry["blend"] = _blend(blend)
    return entry


def _blend(value: Any) -> Any:
    if isinstance(value, (list, tuple)) and len(value) == 2:
        return [_number(value[0], "a blend from"), _number(value[1], "a blend to")]
    if isinstance(value, Mapping):
        known = {"from", "to", "ease"}
        if not value or "from" not in value or "to" not in value or not set(value) <= known:
            raise ValueError(
                f"a blend is [from, to] or from, to and ease, got {dict(value)!r}"
            )
        entry: dict[str, Any] = {
            "from": _number(value["from"], "a blend from"),
            "to": _number(value["to"], "a blend to"),
        }
        ease = value.get("ease")
        if ease is not None:
            if ease not in ("smooth", "linear"):
                raise ValueError(f"a blend ease is smooth or linear, got {ease!r}")
            entry["ease"] = ease
        return entry
    raise ValueError(f"a blend is [from, to] or an object, got {value!r}")


def _mix_clip(entry: Any) -> dict:
    if isinstance(entry, Mapping):
        known = {"input", "from", "to", "at", "stretch", "duration", "blend"}
        if not entry or "input" not in entry or not set(entry) <= known:
            raise ValueError(
                f"a clip is input, from, to, at, stretch, duration or blend, got {dict(entry)!r}"
            )
        return clip(
            entry["input"],
            from_=entry.get("from"),
            to=entry.get("to"),
            at=entry.get("at"),
            stretch=entry.get("stretch"),
            duration=entry.get("duration"),
            blend=entry.get("blend"),
        )
    raise ValueError(f"a clip is an object, got {entry!r}")


def _keys(size: int, pairs: Sequence[Any]) -> list:
    if not pairs:
        raise ValueError("a track needs at least one (time, value) key")
    return _track(list(pairs), size, "a track")


def _anchor(value: Any) -> Any:
    if isinstance(value, Mapping):
        known = {"point", "path", "joint", "frame", "controller"}
        if not value or not set(value) <= known:
            raise ValueError(
                f"an anchor is point, path, joint, frame or controller, got {dict(value)!r}"
            )
        return dict(value)
    if isinstance(value, str):
        return {"joint": value}
    if isinstance(value, (list, tuple)) and len(value) == 3 and not _keyed(value):
        return {"point": _vector(value, "an anchor point")}
    if _keyed(value):
        return {"path": _track(value, 3, "an anchor path")}
    raise ValueError(f"an anchor is a point, a path, a joint, a frame or a controller: {value!r}")


def _axis(value: Any) -> Any:
    if isinstance(value, Mapping):
        if len(value) != 1 or not (set(value) == {"world"} or set(value) == {"local"}):
            raise ValueError(f"an axis is world or local, got {dict(value)!r}")
        return dict(value)
    return {"world": _vector(value, "an axis")}


def _pole(value: Any) -> Any:
    if isinstance(value, Mapping):
        if not value or not set(value) <= {"direction", "toward"}:
            raise ValueError(f"a pole is direction or toward, got {dict(value)!r}")
        if "toward" in value:
            return {"toward": _anchor(value["toward"])}
        return {"direction": _vector(value["direction"], "a pole direction")}
    if isinstance(value, str):
        return {"toward": {"joint": value}}
    return {"direction": _vector(value, "a pole direction")}


def _orientation(value: Any) -> Any:
    if value == "reference":
        return "reference"
    if isinstance(value, Mapping):
        known = {"joint", "controller", "world"}
        if not value or not set(value) <= known:
            raise ValueError(
                f"an orientation is reference, joint, controller or world, got {dict(value)!r}"
            )
        return dict(value)
    if isinstance(value, str):
        return {"joint": value}
    raise ValueError(f"an orientation is reference, a joint, a controller or world: {value!r}")


def parameter(name: str, components: Any = None) -> Any:
    """One configured joint: ``"Hips"``, or the components it may move."""
    if components is None:
        return str(name)
    return {"joint": str(name), "components": _components(components)}


def chain(names: Iterable[str], components: Any = None) -> dict:
    """A chain of adjacent joints, root first, moved as one rigid unit."""
    joints = [str(name) for name in names]
    if not joints:
        raise ValueError("a chain is at least one joint, root first")
    entry: dict[str, Any] = {"chain": joints}
    if components is not None:
        entry["components"] = _components(components)
    return entry


def position_target(name: str, position: Any, weight: Any = None, priority: int = 0) -> dict:
    """A weighted world position a joint is solved toward."""
    target: dict[str, Any] = {"joint": str(name), "position": _anchor(position)}
    if weight is not None:
        target["weight"] = _track(weight, 1, "a target weight")
    if priority:
        target["priority"] = int(priority)
    return target


def orientation_target(name: str, orientation: Any, weight: Any = None, priority: int = 0) -> dict:
    """A weighted world orientation a joint is solved toward."""
    target: dict[str, Any] = {"joint": str(name), "orientation": _orientation(orientation)}
    if weight is not None:
        target["weight"] = _track(weight, 1, "a target weight")
    if priority:
        target["priority"] = int(priority)
    return target


def position_constraint(name: str, position: Any) -> dict:
    """A world position the solve must meet exactly, at every sampled time."""
    return {"joint": str(name), "position": _anchor(position)}


def orientation_constraint(name: str, orientation: Any) -> dict:
    """A world orientation the solve must meet exactly, at every sampled time."""
    return {"joint": str(name), "orientation": _orientation(orientation)}


def bone_constraint(name: str) -> dict:
    """The joint's own offset from its parent, as the animation gives it."""
    return {"joint": str(name)}


def axes_limit(
    name: str,
    component: str,
    minimum: Any = None,
    maximum: Any = None,
) -> dict:
    """Inclusive bounds on the three axes of a joint's local component.

    ``minimum``/``maximum`` are three numbers each, with ``None`` for an
    unbounded axis; the units are the component's own (scene units, factors,
    radians of rotation from the rest pose).
    """

    def bound(value: Any, what: str) -> list[float | None]:
        if value is None:
            return [None, None, None]
        if isinstance(value, (str, bytes)) or not isinstance(value, Iterable):
            raise ValueError(f"{what} needs three numbers or None, got {value!r}")
        parts = list(value)
        if len(parts) != 3:
            raise ValueError(f"{what} needs three numbers or None, got {value!r}")
        return [None if part is None else _number(part, what) for part in parts]

    if component not in _COMPONENTS:
        raise ValueError(f"a component is {', '.join(_COMPONENTS)}, not {component!r}")
    return {
        "joint": str(name),
        "component": component,
        "min": bound(minimum, "a lower bound"),
        "max": bound(maximum, "an upper bound"),
    }


def swing_twist_limit(
    name: str,
    axis: Any = None,
    swing: float | None = None,
    twist: Any = None,
    weight: float | None = None,
    priority: int = 0,
) -> dict:
    """A soft bound on a joint's rotation, on its swing-twist split."""
    entry: dict[str, Any] = {"joint": str(name)}
    if axis is not None:
        entry["axis"] = _vector(axis, "a twist axis")
    if swing is not None:
        entry["swing"] = _number(swing, "a swing bound")
    if twist is not None:
        if isinstance(twist, (str, bytes)) or not isinstance(twist, Iterable):
            raise ValueError(f"a twist range is [from, to], got {twist!r}")
        parts = list(twist)
        if len(parts) != 2:
            raise ValueError(f"a twist range is [from, to], got {twist!r}")
        entry["twist"] = [_number(parts[0], "a twist bound"), _number(parts[1], "a twist bound")]
    if weight is not None:
        entry["weight"] = _number(weight, "a bound weight")
    if priority:
        entry["priority"] = int(priority)
    return entry


# --- the graph --------------------------------------------------------------


class Graph(dict):
    """A graph as data, with one method per node kind.

    ``Graph(start, end, step)`` samples the graph's times at that grid; without
    ``step`` it samples the animation's own key times inside ``start..end``;
    without a span all of them. The graph is a ``dict`` of ``times`` and
    ``nodes``, so it goes into ``run_graph``/``layers``/``paths`` as it is and
    ``json.dumps`` it as its file.
    """

    def __init__(self, start: float | None = None, end: float | None = None,
                 step: float | None = None):
        if (start is None) != (end is None):
            raise ValueError("a span needs both a start and an end")
        if step is not None and start is None:
            raise ValueError("a step needs a span to step across")
        times: dict[str, float] = {}
        if start is not None:
            times = {"start": _number(start, "a span start"), "end": _number(end, "a span end")}
            if step is not None:
                step = _number(step, "a step")
                if step <= 0.0:
                    raise ValueError(f"a step is a positive number, got {step}")
                times["step"] = step
        self._nodes: list[dict[str, Any]] = []
        self._ids: set[str] = set()
        super().__init__(times=times, nodes=self._nodes)

    # --- bookkeeping --------------------------------------------------------

    def __repr__(self) -> str:
        return f"Graph(times={self['times']!r}, nodes={len(self._nodes)})"

    def to_json(self, indent: int = 2) -> str:
        """The graph's JSON text."""
        return json.dumps(self, ensure_ascii=False, indent=indent)

    def save(self, path: str | Path) -> Path:
        """Write the graph as JSON."""
        target = Path(path)
        target.write_text(self.to_json() + "\n", encoding="utf-8")
        return target

    @classmethod
    def load(cls, path: str | Path) -> "Graph":
        """Read a graph written as JSON."""
        return cls.from_dict(json.loads(Path(path).read_text(encoding="utf-8")))

    @classmethod
    def from_dict(cls, data: Mapping[str, Any]) -> "Graph":
        """Read a graph from its data: ``{"times": ..., "nodes": [...]}``."""
        times = dict(data.get("times") or {})
        graph = cls(start=times.get("start"), end=times.get("end"), step=times.get("step"))
        for node in data.get("nodes") or []:
            graph.add(dict(node))
        return graph

    def add(self, node: Mapping[str, Any]) -> str:
        """Append one node written as its JSON object and return its id.

        The escape hatch for a node kind this class has no method for, and how
        `from_dict` puts a printed graph back together.
        """
        if not isinstance(node, Mapping):
            raise TypeError(f"a node is an object, got {type(node).__name__}")
        kind = node.get("type")
        if not isinstance(kind, str) or not kind:
            raise ValueError(f"a node needs a type: {dict(node)!r}")
        identifier = node.get("id")
        if identifier is None:
            identifier = self._fresh_id(kind)
        elif not isinstance(identifier, str) or not identifier:
            raise ValueError(f"a node id is a non-empty string, got {identifier!r}")
        elif identifier in self._ids:
            raise ValueError(f"duplicate node id {identifier!r}")
        clean: dict[str, Any] = {"id": identifier, "type": kind}
        for key, value in node.items():
            if key in {"id", "type"} or value is None:
                continue
            clean[key] = value
        self._check_inputs(clean)
        self._ids.add(identifier)
        self._nodes.append(clean)
        return identifier

    def _fresh_id(self, kind: str) -> str:
        candidate = kind
        index = 2
        while candidate in self._ids:
            candidate = f"{kind}{index}"
            index += 1
        return candidate

    def _check_inputs(self, node: Mapping[str, Any]) -> None:
        identifier = node["id"]
        if node["type"] == "import":
            if not node.get("asset"):
                raise ValueError(f"import {identifier} needs an asset")
            return
        if node["type"] == "merge":
            inputs = node.get("inputs")
            if not isinstance(inputs, (list, tuple)) or len(inputs) < 2:
                raise ValueError(f"merge {identifier} needs at least two input nodes")
            for name in inputs:
                self._known(name, identifier)
            return
        if node["type"] == "mix":
            inputs = node.get("inputs")
            if not isinstance(inputs, (list, tuple)) or not inputs:
                raise ValueError(f"mix {identifier} needs at least one input clip")
            for name in inputs:
                self._known(name, identifier)
            clips = node.get("clips")
            if not isinstance(clips, (list, tuple)) or not clips:
                raise ValueError(f"mix {identifier} needs at least one clip")
            for entry in clips:
                if not isinstance(entry, Mapping) or entry.get("input") not in inputs:
                    raise ValueError(
                        f"mix {identifier} cuts {entry!r}, which is not one of its inputs"
                    )
            return
        name = node.get("input")
        if not isinstance(name, str) or not name:
            raise ValueError(f"node {identifier} ({node['type']}) needs an input node")
        self._known(name, identifier)

    def _known(self, name: str, identifier: str) -> None:
        if name not in self._ids:
            raise ValueError(f"node {identifier} reads {name!r}, which is not in the graph")

    # --- nodes --------------------------------------------------------------

    def import_asset(self, asset: str, skeleton: str | None = None,
                     id: str | None = None) -> str:
        """Bring an asset's scene in: the only node that names an asset path."""
        return self.add({"id": id, "type": "import", "asset": str(asset), "skeleton": skeleton})

    def merge(self, *inputs: str, id: str | None = None) -> str:
        """Merge two or more scene flows into one rig, in that order."""
        return self.add({"id": id, "type": "merge", "inputs": [str(name) for name in inputs]})

    def mix(self, *inputs: str, clips: Iterable[Any], id: str | None = None) -> str:
        """Cut clips and place the cuts on one clock, blended into one clip.

        The inputs are clips of one rig — the first is what plays wherever no
        cut covers the time. Each entry of ``clips`` is a cut, as ``ag.clip``
        builds it or as its JSON object: ``input``, and optionally ``from``,
        ``to`` (the stretch of that clip it takes, the whole clip by default),
        ``at`` (where it sits on the output clock, the previous cut's end by
        default), ``stretch``/``duration``, and ``blend`` (the output-time
        window it eases in across). Cuts are laid over one another in order,
        so a transition out of a cut is the next cut's ``blend``. The clip the
        mix makes is the stretch its cuts cover (from the earliest cut's start
        to the latest one's end); a node after it reads only those times, so a
        stretch can be cut out, worked on, and cut back in by a second mix.
        """
        if not inputs:
            raise ValueError("a mix needs at least one input clip")
        return self.add({
            "id": id, "type": "mix", "inputs": [str(name) for name in inputs],
            "clips": [_mix_clip(entry) for entry in clips],
        })

    def freeze(self, input: str, at: float = 0.0, id: str | None = None) -> str:
        """Hold the input flow still at the pose it has at time ``at``."""
        return self.add({"id": id, "type": "freeze", "input": str(input), "at": _number(at, "a freeze time")})

    def move(self, input: str, joint: str, to: Any = None, by: Any = None,
             emit: str | None = None, id: str | None = None) -> str:
        """Move a joint to a world position, plus an offset over time."""
        if to is None and by is None:
            raise ValueError("move needs a position (to) or an offset over time (by)")
        return self.add({
            "id": id, "type": "move", "input": str(input), "joint": str(joint),
            "to": None if to is None else _vector(to, "a move position"),
            "by": None if by is None else _track(by, 3, "a move offset"),
            "emit": None if emit is None else str(emit),
        })

    def turn(self, input: str, joint: str, axis: Any, angle: Any,
             emit: str | None = None, id: str | None = None) -> str:
        """Turn a joint about an axis by an angle over time."""
        return self.add({
            "id": id, "type": "turn", "input": str(input), "joint": str(joint),
            "axis": _axis(axis),
            "angle": _track(angle, 1, "a turn angle"),
            "emit": None if emit is None else str(emit),
        })

    def pivot(self, input: str, joint: str, about: Any, axis: Any, angle: Any,
              emit: str | None = None, id: str | None = None) -> str:
        """Turn a joint's whole world transform about a point by an angle."""
        return self.add({
            "id": id, "type": "pivot", "input": str(input), "joint": str(joint),
            "about": _anchor(about),
            "axis": _vector(axis, "a pivot axis"),
            "angle": _track(angle, 1, "a pivot angle"),
            "emit": None if emit is None else str(emit),
        })

    def pin(self, input: str, joint: str, position: Any = None, orientation: Any = None,
            emit: str | None = None, id: str | None = None) -> str:
        """Hold a joint's world position, its world orientation, or both."""
        if position is None and orientation is None:
            raise ValueError("pin needs a position, an orientation, or both")
        return self.add({
            "id": id, "type": "pin", "input": str(input), "joint": str(joint),
            "position": None if position is None else _anchor(position),
            "orientation": None if orientation is None else _orientation(orientation),
            "emit": None if emit is None else str(emit),
        })

    def aim(self, input: str, joint: str, direction: Any,
            emit: str | None = None, id: str | None = None) -> str:
        """Swing a joint's stick toward a direction over time."""
        return self.add({
            "id": id, "type": "aim", "input": str(input), "joint": str(joint),
            "direction": _track(direction, 3, "an aim direction"),
            "emit": None if emit is None else str(emit),
        })

    def ik_2bone(self, input: str, root: str, middle: str, end: str, target: Any, pole: Any,
                 emit: str | None = None, id: str | None = None,
                 *, twist: Any = None) -> str:
        """Solve a two-bone limb toward a target, with its middle joint pushed by the pole.

        The solve turns `root` and `middle` only: the end joint rests at the
        orientation the animation has on it, so a hand's facing is a ``pin``
        (or ``aim``) after this node. ``twist`` rolls the middle joint about
        the bone from the middle joint to the end, an angle in radians. A node
        carries no fade: a limb that comes and goes in time is a branch cut in
        by a ``mix``.
        """
        return self.add({
            "id": id, "type": "ik_2bone", "input": str(input),
            "root": str(root), "middle": str(middle), "end": str(end),
            "target": _anchor(target),
            "pole": _pole(pole),
            "twist": None if twist is None else _track(twist, 1, "an ik twist"),
            "emit": None if emit is None else str(emit),
        })

    def ik_general(self, input: str, parameters: Iterable[Any], targets: Iterable[Any],
                   constraints: Iterable[Any] | None = None,
                   limits: Iterable[Any] | None = None, *,
                   iterations: int | None = None, tolerance: float | None = None,
                   damping: float | None = None, barrier: float | None = None,
                   regularization: float | None = None, warm_start: bool | None = None,
                   warm_weight: float | None = None, recenter: bool | None = None,
                   emit: str | None = None, id: str | None = None) -> str:
        """Optimize the configured parameters against weighted world targets."""
        return self.add({
            "id": id, "type": "ik_general", "input": str(input),
            "parameters": [_parameter(entry) for entry in parameters],
            "targets": [_target(entry) for entry in targets],
            "constraints": None if constraints is None else [_constraint(entry) for entry in constraints],
            "limits": None if limits is None else [_limit(entry) for entry in limits],
            "iterations": None if iterations is None else int(iterations),
            "tolerance": None if tolerance is None else _number(tolerance, "a tolerance"),
            "damping": None if damping is None else _number(damping, "a damping"),
            "barrier": None if barrier is None else _number(barrier, "a barrier"),
            "regularization": None if regularization is None else _number(regularization, "a regularization"),
            "warm_start": warm_start,
            "warm_weight": None if warm_weight is None else _number(warm_weight, "a warm weight"),
            "recenter": recenter,
            "emit": None if emit is None else str(emit),
        })

    def blendshape(self, input: str, channels: Mapping[str, Any] | None = None,
                   from_file: str | None = None, id: str | None = None) -> str:
        """Key blend shape channel weights, by channel path or by face alias."""
        keyed = None
        if channels is not None:
            keyed = {
                str(name): _track(value, 1, f"a blendshape channel {name}")
                for name, value in dict(channels).items()
            }
        return self.add({
            "id": id, "type": "blendshape", "input": str(input),
            "channels": keyed or None,
            "from": None if from_file is None else str(from_file),
        })

    # --- using the graph ----------------------------------------------------

    def _call(self, name: str, client: Any = None, **arguments: Any) -> Any:
        import agent_animation

        client = client or agent_animation.connect()
        for key in ("out", "out_png"):
            if isinstance(arguments.get(key), Path):
                arguments[key] = str(arguments[key])
        return client.call(name, graph=self, **arguments).raise_for_status().data

    def run(self, client: Any = None, **arguments: Any) -> Any:
        """Compose the graph; with ``out``, bake it into a copy of its asset."""
        return self._call("run_graph", client, **arguments)

    def layers(self, client: Any = None, **arguments: Any) -> Any:
        """What each layer of the graph did, and what its solve missed."""
        return self._call("layers", client, **arguments)

    def paths(self, client: Any = None, **arguments: Any) -> Any:
        """Where a joint, or a controller a node emitted, is at every sampled time."""
        return self._call("paths", client, **arguments)


def _parameter(entry: Any) -> Any:
    if isinstance(entry, (str, Mapping)):
        return entry
    raise TypeError(f"a parameter is a joint name, parameter() or chain(), got {entry!r}")


def _target(entry: Any) -> Any:
    if isinstance(entry, Mapping):
        return dict(entry)
    raise TypeError(f"a target is position_target() or orientation_target(), got {entry!r}")


def _constraint(entry: Any) -> Any:
    if isinstance(entry, Mapping):
        return dict(entry)
    raise TypeError(f"a constraint is position_constraint(), orientation_constraint() or bone_constraint(), got {entry!r}")


def _limit(entry: Any) -> Any:
    if isinstance(entry, Mapping):
        return dict(entry)
    raise TypeError(f"a limit is axes_limit() or swing_twist_limit(), got {entry!r}")
