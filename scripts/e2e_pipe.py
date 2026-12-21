"""Smoke test for Iris Bridge daemon named-pipe IPC."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BRIDGE = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target" / "debug" / "iris-bridge.exe"
PIPE = r"\\.\pipe\iris_bridge"


def request(payload: dict, retries: int = 40) -> dict:
    last = None
    for _ in range(retries):
        try:
            with open(PIPE, "r+b", buffering=0) as pipe:
                pipe.write((json.dumps(payload) + "\n").encode("utf-8"))
                buf = b""
                while not buf.endswith(b"\n"):
                    chunk = pipe.read(1)
                    if not chunk:
                        break
                    buf += chunk
                return json.loads(buf.decode("utf-8"))
        except OSError as exc:
            last = exc
            time.sleep(0.1)
    raise RuntimeError(f"cannot talk to bridge pipe: {last}")


def main() -> int:
    data_dir = Path(tempfile.mkdtemp(prefix="iris_pipe_"))
    env = os.environ.copy()
    env["IRIS_DATA_DIR"] = str(data_dir)
    env["RUST_LOG"] = "warn"
    proc = subprocess.Popen([str(BRIDGE), "daemon"], env=env)
    try:
        ping = request({"cmd": "ping"})
        assert ping["ok"] and ping["data"]["pong"] is True, ping
        status = request({"cmd": "status"})
        assert status["ok"], status
        assert status["data"]["service"] == "iris-bridge"
        assert status["data"]["conversations"] == 0
        events = request({"cmd": "events", "limit": 5})
        assert events["ok"] and events["data"]["events"] == []
        unknown = request({"cmd": "nope"})
        assert unknown["ok"] is False
        print("pipe ping/status/events/unknown ok")
        print("E2E PIPE PASS")
        return 0
    finally:
        proc.kill()
        proc.wait(timeout=10)
        shutil.rmtree(data_dir, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
