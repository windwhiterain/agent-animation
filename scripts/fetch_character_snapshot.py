"""Fetch the real HumanFemale example through a running Rusd snapshot service.

The asset's license restricts distribution, so the USD binary is intentionally
not committed. Start `rusd serve` on the machine that owns the source asset,
then run this script with --host/--port if they differ from the defaults.
"""

import argparse
import base64
import json
import socket
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--host", default="192.168.1.3")
parser.add_argument("--port", type=int, default=18765)
parser.add_argument(
    "--source",
    default="/dev/shm/behavior-1k/asset_pipeline/b1k_pipeline/tools/HumanFemale/HumanFemale.walk.usd",
)
parser.add_argument("--target", default="examples/HumanFemale.walk.usdc")
args = parser.parse_args()

sock = socket.create_connection((args.host, args.port), timeout=10)
sock.settimeout(120)
stream = sock.makefile("rwb", buffering=0)


def send(method, params, request_id=None):
    message = {"jsonrpc": "2.0", "method": method, "params": params}
    if request_id is not None:
        message["id"] = request_id
    stream.write((json.dumps(message) + "\n").encode())


send("hello", {"client": "agent-animation-asset-copy", "protocol": 1}, 1)
send("subscribe", {"client": "agent-animation-asset-copy"}, 2)
send("open", {"path": args.source}, 3)

target = Path(args.target)
target.parent.mkdir(parents=True, exist_ok=True)
while True:
    line = stream.readline()
    if not line:
        raise SystemExit("Rusd closed the connection before sending a snapshot")
    message = json.loads(line)
    if message.get("method") == "stage_snapshot":
        params = message["params"]
        data = base64.b64decode(params["data"])
        target.write_bytes(data)
        print(f"saved {target} ({len(data)} bytes, version={params.get('version')})")
        break
    if "error" in message:
        raise SystemExit(f"Rusd error: {message['error']}")
