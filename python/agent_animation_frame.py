"""Read the values of one evaluated frame.

The daemon's ``frame`` command answers the whole evaluation of one frame —
every joint's local pose and world transform, every blend shape weight:

```python
import agent_animation
import agent_animation_frame as af

client = agent_animation.connect()
f = client.frame(graph="graph.json", time=84).data
```

That answer is plain JSON. This module reads values out of it by name, so a
caller does not have to walk it:

```python
f = af.Frame(client.frame(graph="graph.json", time=84).data)
f.position("a:hand_r")            # world position
f.basis("b:hand_r")               # world basis, its three columns
f.axis("b:hand_r", "y")           # one column of that basis
f.local("b:hand_r")               # the joint's local translation, rotation, scale
f.weight("JawOpen")               # a blend shape weight
f.distance("a:hand_r", "b:hand_r")
f.direction("b:hand_r", "b:middle_01_r")
```

A joint is named any way the rig answers to: its path
(`root/pelvis/.../hand_r`), its short name (`hand_r`), or the part-qualified
`<import id>:<short>` (`a:hand_r`) a merged graph gives it. Each joint entry
is also reachable straight off the dict: ``f["skeleton"]["joints"]``.
"""

from __future__ import annotations

import math
from typing import Any

__all__ = [
    "Frame",
    "joints",
    "joint",
    "parent",
    "local",
    "position",
    "rotation",
    "basis",
    "axis",
    "weight",
    "weights",
    "distance",
    "direction",
]

_AXES = {"x": 0, "y": 1, "z": 2, "0": 0, "1": 1, "2": 2}


def _skeleton(frame: Any) -> dict[str, Any]:
    if not isinstance(frame, dict):
        raise TypeError(f"a frame is the dict the frame command answers, not {type(frame).__name__}")
    skeleton = frame.get("skeleton")
    if not isinstance(skeleton, dict):
        raise ValueError("this is not a frame: it has no skeleton")
    return skeleton


def joints(frame: Any) -> list[dict[str, Any]]:
    """Every joint of the frame's skeleton, in the skeleton's own order."""
    return list(_skeleton(frame).get("joints") or [])


def _names(entry: dict[str, Any]) -> set[str]:
    names = {entry.get("name"), entry.get("short"), entry.get("qualified")}
    part = entry.get("part")
    for name in (entry.get("name"), entry.get("short")):
        if part and name:
            names.add(f"{part}:{name}")
    if entry.get("name"):
        names.add(str(entry["name"]).rsplit("/", 1)[-1])
    names.discard(None)
    return names


def joint(frame: Any, name: str) -> dict[str, Any]:
    """One joint's entry: its names, parent, local pose and world transform."""
    found = [entry for entry in joints(frame) if name in _names(entry)]
    if not found:
        raise KeyError(f"the frame has no joint {name!r}")
    if len(found) > 1:
        names = ", ".join(str(entry.get("qualified") or entry.get("name")) for entry in found)
        raise ValueError(f"the frame has more than one joint {name!r}: {names}")
    return found[0]


def parent(frame: Any, name: str) -> str | None:
    """The name of the joint's parent, or None for a root."""
    return joint(frame, name).get("parent")


def local(frame: Any, name: str) -> dict[str, Any]:
    """The joint's local pose: translation, rotation (w, x, y, z) and scale."""
    return dict(joint(frame, name)["local"])


def position(frame: Any, name: str) -> list[float]:
    """The joint's world position."""
    return list(joint(frame, name)["world"]["translation"])


def rotation(frame: Any, name: str) -> list[float]:
    """The joint's world rotation as the quaternion (w, x, y, z)."""
    return list(joint(frame, name)["world"]["rotation"])


def basis(frame: Any, name: str) -> list[list[float]]:
    """The joint's world basis as three columns — the form an `orientation`
    target's `world` takes."""
    return [list(column) for column in joint(frame, name)["world"]["basis"]]


def axis(frame: Any, name: str, which: str | int = "y") -> list[float]:
    """One column of the joint's world basis: `x`, `y` or `z`."""
    key = str(which).lower()
    if key not in _AXES:
        raise ValueError(f"an axis is x, y or z, not {which!r}")
    return list(basis(frame, name)[_AXES[key]])


def weights(frame: Any) -> dict[str, float]:
    """Every blend shape weight the frame carries, by channel name."""
    return {
        str(entry["name"]): float(entry["weight"])
        for entry in _skeleton(frame).get("blend_shapes") or []
    }


def weight(frame: Any, channel: str) -> float:
    """One blend shape channel's weight at the frame's time."""
    values = weights(frame)
    if channel in values:
        return values[channel]
    matches = [
        (name, value)
        for name, value in values.items()
        if name.rsplit("/", 1)[-1] == channel or name.rsplit(":", 1)[-1] == channel
    ]
    if not matches:
        raise KeyError(f"the frame has no blend shape channel {channel!r}")
    if len(matches) > 1:
        names = ", ".join(name for name, _ in matches)
        raise ValueError(f"the frame has more than one channel {channel!r}: {names}")
    return matches[0][1]


def distance(frame: Any, first: str, second: str) -> float:
    """How far apart two joints' origins are, in world units."""
    a, b = position(frame, first), position(frame, second)
    return math.dist(a, b)


def direction(frame: Any, first: str, second: str) -> list[float]:
    """The unit vector from `first`'s origin to `second`'s, in the world."""
    a, b = position(frame, first), position(frame, second)
    delta = [b[index] - a[index] for index in range(3)]
    length = math.sqrt(sum(value * value for value in delta))
    if length <= 0.0:
        return [0.0, 0.0, 0.0]
    return [value / length for value in delta]


class Frame(dict):
    """A frame's evaluation (the dict the `frame` command answers) with the
    values readable by name."""

    @property
    def time(self) -> float | None:
        return self.get("time")

    def joints(self) -> list[dict[str, Any]]:
        return joints(self)

    def joint(self, name: str) -> dict[str, Any]:
        return joint(self, name)

    def __getitem__(self, name: Any) -> Any:
        if isinstance(name, str) and not dict.__contains__(self, name):
            return self.joint(name)
        return dict.__getitem__(self, name)

    def parent(self, name: str) -> str | None:
        return parent(self, name)

    def local(self, name: str) -> dict[str, Any]:
        return local(self, name)

    def position(self, name: str) -> list[float]:
        return position(self, name)

    def rotation(self, name: str) -> list[float]:
        return rotation(self, name)

    def basis(self, name: str) -> list[list[float]]:
        return basis(self, name)

    def axis(self, name: str, which: str | int = "y") -> list[float]:
        return axis(self, name, which)

    def weight(self, channel: str) -> float:
        return weight(self, channel)

    def weights(self) -> dict[str, float]:
        return weights(self)

    def distance(self, first: str, second: str) -> float:
        return distance(self, first, second)

    def direction(self, first: str, second: str) -> list[float]:
        return direction(self, first, second)
