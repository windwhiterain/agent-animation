"""The animation graph's document, and the vocabulary its fields are written in.

A graph is JSON — ``{"times": {...}, "nodes": [...]}`` — and that document is
the one thing ``run_graph``, ``layers`` and ``paths`` read. In Python a graph
*is* a plain ``dict``: nodes are written, patched, generated in a loop and cut
down with Python's own lists and dicts, and there is no class around it. What
this module holds is the small vocabulary the fields are written in —
anchors, axes, poles, tracks, mix cuts, targets, constraints, limits — as
functions that build those JSON values, and a few functions over the document
itself::

    import agent_animation
    import agent_animation_graph as ag

    graph = ag.graph(start=101, end=173, step=1)     # {"times": ..., "nodes": []}
    graph["nodes"] += [
        {"id": "char", "type": "import", "asset": "examples/HumanFemale.walk.usdc"},
        {"id": "hold", "type": "freeze", "input": "char", "at": 0},
        {"id": "hips", "type": "move", "input": "hold", "joint": "Hips",
         "to": [0.0, 8.0, 73.0]},
        {"id": "leg", "type": "ik_2bone", "input": "hips",
         "root": "LLeg", "middle": "LKnee", "end": "LFoot",
         "target": ag.controller("foot.L"), "pole": ag.direction([-0.7, -0.7, 0.0])},
    ]
    ag.check(graph)                                  # ids, inputs, cycles
    ag.save(graph, "squat.json")
    client.run_graph(graph=graph, out="baked.usdc")

A node's fields are the JSON ones `docs/animation-graph.md` writes: an
``import`` names its ``asset``, a ``bone`` names its ``joint`` (``ag.bone``
spells the node — a joint the graph authors itself, no asset behind it), a
``merge`` and a ``mix`` name their ``inputs``, and every other node takes one
``input`` naming the node it reads.
What a node means, and which fields it takes, is that document's; this module
checks only what the graph itself has to hold — ``ag.check(graph)`` refuses a
duplicate id, an input naming no node, a cycle and a mix cut that is not one of
the mix's inputs — and answers questions about its shape: ``ag.node(graph,
id)``, ``ag.ancestors(graph, id)``, and ``ag.until(graph, id)``, the part of
the graph one node reads. ``run_graph(graph, out=..., node=id)`` composes that
same part and bakes it, which is how one node's clip is looked at on its own.

An anchor is a place in the world: ``point``, ``path``, ``joint``, ``frame`` or
``controller``. A track is a value over clip time: the bare value, or
``track(...)`` keys. ``world``/``local`` name an axis, ``direction``/``toward``
a pole, ``reference``/``joint``/``controller``/world columns an orientation,
and ``clip(...)`` builds one cut of a ``mix``.
"""

from __future__ import annotations

import copy
import json
import math
from pathlib import Path
from typing import Any, Iterable, Mapping, Sequence

__all__ = [
    "ancestors",
    "axes_limit",
    "bend_guide",
    "bone",
    "bone_constraint",
    "bone_joint",
    "chain",
    "check",
    "clip",
    "controller",
    "direction",
    "frame",
    "graph",
    "joint",
    "load",
    "local",
    "node",
    "orientation_constraint",
    "orientation_target",
    "parameter",
    "path",
    "point",
    "position_constraint",
    "position_target",
    "reference",
    "save",
    "swing_twist_limit",
    "to_json",
    "toward",
    "track",
    "until",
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


def _columns(value: Any, what: str) -> list[list[float]]:
    if isinstance(value, (str, bytes)) or not isinstance(value, Iterable):
        raise ValueError(f"{what} is three columns, got {value!r}")
    columns = list(value)
    if len(columns) != 3:
        raise ValueError(f"{what} is three columns, got {value!r}")
    return [_vector(column, what) for column in columns]


def _numbers(value: Any, size: int, what: str) -> list[float]:
    if isinstance(value, (str, bytes)) or not isinstance(value, Iterable):
        raise ValueError(f"{what} needs {size} numbers, got {value!r}")
    parts = list(value)
    if len(parts) != size:
        raise ValueError(f"{what} needs {size} numbers, got {value!r}")
    return [_number(part, what) for part in parts]


def _component_keys(pairs: Any, size: int, what: str) -> list[list[Any]]:
    """`[time, value]` keys whose value has `size` numbers, rising in time."""
    if isinstance(pairs, (str, bytes)) or not isinstance(pairs, Iterable):
        raise ValueError(f"{what} keys are [time, value] pairs, got {pairs!r}")
    entries = list(pairs)
    if not entries:
        raise ValueError(f"{what} keys are at least one [time, value] pair")
    keys: list[list[Any]] = []
    last: float | None = None
    for pair in entries:
        if isinstance(pair, (str, bytes)) or not isinstance(pair, Iterable):
            raise ValueError(f"{what} keys are [time, value] pairs, got {pair!r}")
        parts = list(pair)
        if len(parts) != 2:
            raise ValueError(f"{what} keys are [time, value] pairs, got {pair!r}")
        time = _number(parts[0], f"a {what} key time")
        if last is not None and time <= last:
            raise ValueError(f"a {what} track's keys must rise in time")
        last = time
        keys.append([time, _numbers(parts[1], size, f"a {what} value")])
    return keys


def bone_joint(
    name: str,
    at: Any = None,
    basis: Any = None,
    *,
    parent: str | None = None,
    translation: Any = None,
    rotation: Any = None,
    scale: Any = None,
) -> dict:
    """One joint of a `bone` node: its name, parent, rest transform and keys.

    `at`/`basis` are the joint's rest transform in its parent's frame (in the
    world for a root); `basis` is three columns. `translation` / `scale` are
    `[time, [x, y, z]]` keys and `rotation` is `[time, [w, x, y, z]]` keys, in
    the joint's own frame — the keys its components move on.
    """
    entry: dict[str, Any] = {"joint": str(name)}
    if parent is not None:
        entry["parent"] = str(parent)
    if at is not None:
        entry["at"] = _vector(at, "a bone joint's position")
    if basis is not None:
        entry["basis"] = _columns(basis, "a bone joint's basis")
    if translation is not None:
        entry["translation"] = _component_keys(translation, 3, "translation")
    if rotation is not None:
        entry["rotation"] = _component_keys(rotation, 4, "rotation")
    if scale is not None:
        entry["scale"] = _component_keys(scale, 3, "scale")
    return entry


def bone(
    name: str | None = None,
    at: Any = None,
    basis: Any = None,
    *,
    parent: str | None = None,
    translation: Any = None,
    rotation: Any = None,
    scale: Any = None,
    joints: Iterable[Mapping[str, Any]] | None = None,
) -> dict:
    """A skeleton the graph authors itself — no asset behind it.

    The node's fields, without its `id`: `{"id": "t", **ag.bone("Target",
    at=[0.1, 0.0, 1.2])}` is a source node like `import`. One joint is
    `name` with `at`/`basis` and optional `translation`/`rotation`/`scale`
    keys; several are `joints=[ag.bone_joint("Target", at=...),
    ag.bone_joint("Pole", parent="Target", at=[0, -0.4, 0])]`, each naming a
    `parent` before it in the list to hang off. `at`/`basis` are the rest
    transform in the parent's frame (the world for a root). Merge its flow
    with a character's and its joints are `t:Target`, `t:Pole` — moved,
    turned, pinned, anchored and oriented like any other joint, with no USD
    read or written for it.
    """
    if joints is not None:
        if (name is not None or at is not None or basis is not None
                or parent is not None or translation is not None
                or rotation is not None or scale is not None):
            raise ValueError("a bone node is one joint or a joints list, not both")
        entries = list(joints)
        if not entries:
            raise ValueError("a bone node's joints list is at least one joint")
        node: dict[str, Any] = {"type": "bone", "joints": []}
        for entry in entries:
            if not isinstance(entry, Mapping) or not entry.get("joint"):
                raise ValueError(f"a bone joint is a dict with a joint name, got {entry!r}")
            node["joints"].append(bone_joint(
                str(entry["joint"]), entry.get("at"), entry.get("basis"),
                parent=entry.get("parent"),
                translation=entry.get("translation"),
                rotation=entry.get("rotation"),
                scale=entry.get("scale"),
            ))
        return node
    if name is None:
        raise ValueError("a bone node needs a joint name or a joints list")
    node = {"type": "bone"}
    node.update(bone_joint(
        name, at, basis,
        parent=parent, translation=translation, rotation=rotation, scale=scale,
    ))
    return node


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


def bend_guide(chain: Any, pole: Any, margin: float | None = None) -> dict:
    """A temporary barrier guide steering a three-joint limb off straight.

    ``chain`` is ``[root, middle, end]`` and ``middle`` must have a configured
    rotation parameter. ``pole`` is a ``direction(...)`` or ``toward(...)`` pole
    naming the side to bend toward. ``margin`` (radians, default 0.05) places the
    auxiliary barrier boundary past straight; it is not a minimum bend limit,
    and the guide's pull vanishes as the solver's barrier parameter falls.
    """
    if isinstance(chain, (str, bytes)) or not isinstance(chain, Sequence) or len(chain) != 3:
        raise ValueError(f"a bend guide chain needs [root, middle, end], got {chain!r}")
    if isinstance(pole, (list, tuple)):
        pole = direction(pole)
    if not isinstance(pole, Mapping) or not pole or not set(pole) <= {"direction", "toward"}:
        raise ValueError(f"a pole is direction(...) or toward(...), got {pole!r}")
    entry: dict[str, Any] = {
        "chain": [str(joint) for joint in chain],
        "pole": dict(pole),
    }
    if margin is not None:
        entry["margin"] = _number(margin, "a bend guide margin")
    return entry


# --- the graph ---------------------------------------------------------------


def _reads(entry: Mapping[str, Any]) -> list[str]:
    """The ids one node reads: `inputs` on a merge or a mix, `input` on a step."""
    inputs = entry.get("inputs")
    if isinstance(inputs, (list, tuple)):
        return [str(name) for name in inputs]
    name = entry.get("input")
    return [] if name is None else [str(name)]


def graph(start: float | None = None, end: float | None = None,
          step: float | None = None) -> dict:
    """A new graph: ``{"times": {...}, "nodes": []}``.

    ``start``/``end`` are the span the graph samples and ``step`` the gap
    between two sampled times; a step needs a span, and a span needs both its
    ends. Without them the graph samples the times the animation's own keys
    carry.
    """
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
    return {"times": times, "nodes": []}


def to_json(graph: Mapping[str, Any], indent: int = 2) -> str:
    """The graph's JSON text."""
    return json.dumps(graph, ensure_ascii=False, indent=indent)


def save(graph: Mapping[str, Any], path: str | Path) -> Path:
    """Write the graph as JSON."""
    target = Path(path)
    target.write_text(to_json(graph) + "\n", encoding="utf-8")
    return target


def load(path: str | Path) -> dict:
    """Read a graph written as JSON."""
    data = json.loads(Path(path).read_text(encoding="utf-8"))
    if not isinstance(data, Mapping):
        raise ValueError(f"a graph is a JSON object, got {type(data).__name__}")
    return {**data, "nodes": [dict(entry) for entry in data.get("nodes") or []]}


def node(graph: Mapping[str, Any], identifier: str) -> dict[str, Any]:
    """The node `identifier` names: the dict the graph itself holds."""
    for entry in graph.get("nodes") or []:
        if entry.get("id") == identifier:
            return entry
    known = ", ".join(str(entry.get("id")) for entry in graph.get("nodes") or [])
    raise ValueError(f"the graph has no node {identifier!r}; its nodes are {known}")


def ancestors(graph: Mapping[str, Any], identifier: str) -> list[str]:
    """Every node id `identifier` reads, its own included, in graph order."""
    entries = list(graph.get("nodes") or [])
    by_id = {entry.get("id"): entry for entry in entries}
    needed: set[str] = set()
    pending = [identifier]
    while pending:
        name = pending.pop()
        if name in needed:
            continue
        entry = by_id.get(name)
        if entry is None:
            node(graph, name)  # raises, naming the ids the graph has
            continue
        needed.add(name)
        pending.extend(_reads(entry))
    return [str(entry.get("id")) for entry in entries if entry.get("id") in needed]


def until(graph: Mapping[str, Any], identifier: str) -> dict[str, Any]:
    """The part of the graph `identifier` reads: the node and its ancestors.

    The graph's ``times`` are carried over as they are, so the answer is the
    same graph cut down: ``run_graph(graph=ag.until(graph, "reach"), out=...)``
    bakes that node's clip, as ``run_graph(graph, out=..., node="reach")``
    does on the whole graph.
    """
    keep = set(ancestors(graph, identifier))
    return {
        "times": dict(graph.get("times") or {}),
        "nodes": [
            copy.deepcopy(entry)
            for entry in graph.get("nodes") or []
            if entry.get("id") in keep
        ],
    }


def check(graph: Mapping[str, Any]) -> None:
    """Refuse a graph whose nodes do not hold together.

    Only what the graph itself has to hold, not what a node's fields mean: the
    daemon reads those and names the node it refused. Every node has a unique
    id; every id a node reads is a node of the graph; the reads form no cycle;
    a ``mix`` cuts only its own ``inputs`` and an ``import`` names an asset;
    ``times`` is a span, or a span with a step.
    """
    if not isinstance(graph, Mapping):
        raise ValueError(f"a graph is an object, got {type(graph).__name__}")
    times = graph.get("times") or {}
    if not isinstance(times, Mapping):
        raise ValueError(f"a graph's times are an object, got {type(times).__name__}")
    start, end, step = times.get("start"), times.get("end"), times.get("step")
    if (start is None) != (end is None):
        raise ValueError("a span needs both a start and an end")
    if step is not None:
        if start is None:
            raise ValueError("a step needs a span to step across")
        if _number(step, "a step") <= 0.0:
            raise ValueError(f"a step is a positive number, got {step}")
    entries = graph.get("nodes")
    if not isinstance(entries, (list, tuple)):
        raise ValueError(f"a graph's nodes are a list, got {type(entries).__name__}")
    by_id: dict[str, Mapping[str, Any]] = {}
    for index, entry in enumerate(entries):
        if not isinstance(entry, Mapping):
            raise ValueError(f"node {index} is an object, got {type(entry).__name__}")
        identifier = entry.get("id")
        if not isinstance(identifier, str) or not identifier:
            raise ValueError(f"node {index} needs a non-empty id, got {identifier!r}")
        if identifier in by_id:
            raise ValueError(f"duplicate node id {identifier!r}")
        kind = entry.get("type")
        if not isinstance(kind, str) or not kind:
            raise ValueError(f"node {identifier} needs a type")
        by_id[identifier] = entry
    for identifier, entry in by_id.items():
        kind = str(entry["type"])
        reads = _reads(entry)
        if kind == "import":
            if reads:
                raise ValueError(f"import {identifier} reads no input node")
            if not entry.get("asset"):
                raise ValueError(f"import {identifier} needs an asset")
        elif kind == "bone":
            if reads:
                raise ValueError(f"bone {identifier} reads no input node")
            joints = entry.get("joints")
            if joints is not None:
                if entry.get("joint") is not None:
                    raise ValueError(
                        f"bone {identifier} writes both joint and joints; write one or the other"
                    )
                if not isinstance(joints, (list, tuple)) or not joints:
                    raise ValueError(f"bone {identifier} needs at least one joint")
                for one in joints:
                    if not isinstance(one, Mapping) or not one.get("joint"):
                        raise ValueError(
                            f"bone {identifier} has a joint with no name: {one!r}"
                        )
            elif not entry.get("joint"):
                raise ValueError(f"bone {identifier} needs a joint")
        elif not reads:
            raise ValueError(f"node {identifier} ({kind}) reads no input node")
        for name in reads:
            if name not in by_id:
                raise ValueError(
                    f"node {identifier} reads {name!r}, which is not in the graph"
                )
        if "clips" in entry:
            clips = entry.get("clips")
            if not isinstance(clips, (list, tuple)) or not clips:
                raise ValueError(f"mix {identifier} needs at least one clip")
            for cut in clips:
                if not isinstance(cut, Mapping) or str(cut.get("input")) not in reads:
                    raise ValueError(
                        f"mix {identifier} cuts {cut!r}, which is not one of its inputs"
                    )
    # No cycle: peel off every node whose inputs are peeled already.
    remaining = dict(by_id)
    while remaining:
        ready = [
            name
            for name, entry in remaining.items()
            if all(read not in remaining for read in _reads(entry))
        ]
        if not ready:
            raise ValueError(
                "the graph's node inputs form a cycle through "
                + ", ".join(remaining)
            )
        for name in ready:
            del remaining[name]
