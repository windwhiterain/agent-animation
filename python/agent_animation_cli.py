"""Thin command shim for the animation daemon: one JSON command per process.

    python3 agent_animation_cli.py '{"name":"describe","args":{"asset":"..."}}'

This is the same shape as gongga_cli.py: it does not implement any animation
logic; it connects to the daemon through the Python client, sends one command,
and prints the data it answered. Skills and authoring scripts import
``agent_animation`` directly instead of spawning this.

Exit status: 0 the command answered ok, 1 refused or failed, 2 the JSON line
was malformed, 3 no daemon was reachable.
"""

from __future__ import annotations

import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import agent_animation


def main(argv: list[str] | None = None) -> int:
    arguments = list(sys.argv[1:] if argv is None else argv)
    rendezvous = None
    if len(arguments) >= 2 and arguments[0] == "--rendezvous":
        rendezvous = arguments[1]
        arguments = arguments[2:]
    if len(arguments) != 1:
        print(
            'usage: agent_animation_cli.py [--rendezvous PATH] \'{"name":"...","args":{...}}\'',
            file=sys.stderr,
        )
        return 2
    try:
        payload = json.loads(arguments[0])
    except ValueError as malformed:
        print(f"agent_animation_cli: invalid JSON: {malformed}", file=sys.stderr)
        return 2
    if not isinstance(payload, dict) or not isinstance(payload.get("name"), str):
        print('agent_animation_cli: command needs {"name": str, "args": {...}}', file=sys.stderr)
        return 2
    args = payload.get("args") or {}
    if not isinstance(args, dict):
        print("agent_animation_cli: args must be a JSON object", file=sys.stderr)
        return 2
    try:
        client = agent_animation.connect(rendezvous=rendezvous)
    except agent_animation.Unreachable as unreachable:
        print(f"agent_animation_cli: {unreachable}", file=sys.stderr)
        return 3
    try:
        reply = client.call(payload["name"], **args)
    except agent_animation.Unreachable as unreachable:
        print(f"agent_animation_cli: {unreachable}", file=sys.stderr)
        return 3
    if not reply.ok:
        print(f"agent_animation_cli: {reply.message}", file=sys.stderr)
        return 1
    try:
        if reply.data is not None:
            print(json.dumps(reply.data, ensure_ascii=False, indent=2))
        elif reply.message:
            print(reply.message)
    except BrokenPipeError:
        pass
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
