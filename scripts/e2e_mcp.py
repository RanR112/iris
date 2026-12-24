"""End-to-end smoke test for Iris MCP stdio + persistent event queue.

Usage: python scripts/e2e_mcp.py [path-to-iris-bridge.exe]
Runs against an isolated IRIS_DATA_DIR and exits non-zero on failure.
"""

from __future__ import annotations

import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BRIDGE = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target" / "debug" / "iris-bridge.exe"


class McpClient:
    def __init__(self, proc: subprocess.Popen):
        self.proc = proc
        self.next_id = 1
        self.stderr_lines: list[str] = []
        self._stderr_thread = threading.Thread(target=self._drain_stderr, daemon=True)
        self._stderr_thread.start()
        self.notifications: list[dict] = []

    def _drain_stderr(self) -> None:
        assert self.proc.stderr is not None
        for raw in self.proc.stderr:
            self.stderr_lines.append(raw.decode("utf-8", "replace").rstrip())
            if len(self.stderr_lines) > 400:
                del self.stderr_lines[:100]

    def send(self, message: dict) -> None:
        assert self.proc.stdin is not None
        self.proc.stdin.write((json.dumps(message) + "\n").encode("utf-8"))
        self.proc.stdin.flush()

    def read_message(self, timeout: float = 20.0) -> dict:
        assert self.proc.stdout is not None
        deadline = time.time() + timeout
        # The stdout pipe is blocking; rely on protocol responses arriving promptly.
        while time.time() < deadline:
            line = self.proc.stdout.readline()
            if not line:
                raise RuntimeError(
                    "MCP server closed stdout. stderr tail:\n" + "\n".join(self.stderr_lines[-25:])
                )
            text = line.decode("utf-8", "replace").strip()
            if not text:
                continue
            return json.loads(text)
        raise TimeoutError("timed out waiting for MCP message")

    def request(self, method: str, params: dict | None = None, timeout: float = 30.0) -> dict:
        req_id = self.next_id
        self.next_id += 1
        message = {"jsonrpc": "2.0", "id": req_id, "method": method}
        if params is not None:
            message["params"] = params
        self.send(message)
        deadline = time.time() + timeout
        while time.time() < deadline:
            msg = self.read_message(timeout=max(1.0, deadline - time.time()))
            if msg.get("id") == req_id:
                if "error" in msg:
                    raise RuntimeError(f"{method} failed: {msg['error']}")
                return msg["result"]
            self.notifications.append(msg)
            # Answer server-side pings if any.
            if "id" in msg and "method" in msg and msg["method"] == "ping":
                self.send({"jsonrpc": "2.0", "id": msg["id"], "result": {}})
        raise TimeoutError(f"timed out waiting for response to {method}")

    def notify(self, method: str, params: dict | None = None) -> None:
        message = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            message["params"] = params
        self.send(message)

    def call_tool(self, name: str, arguments: dict | None = None) -> dict:
        result = self.request("tools/call", {"name": name, "arguments": arguments or {}})
        if result.get("isError"):
            raise AssertionError(f"tool {name} returned error: {result}")
        structured = result.get("structuredContent")
        if structured is not None:
            return structured
        # Fallback: parse text content.
        content = result.get("content") or []
        for block in content:
            if block.get("type") == "text":
                return json.loads(block["text"])
        raise AssertionError(f"No structured content for {name}: {result}")


def main() -> int:
    if not BRIDGE.exists():
        print(f"missing binary: {BRIDGE}", file=sys.stderr)
        return 2
    data_dir = Path(tempfile.mkdtemp(prefix="iris_e2e_"))
    env = os.environ.copy()
    env["IRIS_DATA_DIR"] = str(data_dir)
    env["RUST_LOG"] = "warn"
    proc = subprocess.Popen(
        [str(BRIDGE), "mcp"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
    )
    client = McpClient(proc)
    try:
        init = client.request(
            "initialize",
            {
                "protocolVersion": "2026-07-28",
                "capabilities": {},
                "clientInfo": {"name": "iris-e2e", "version": "0.1.0"},
            },
        )
        assert "serverInfo" in init or "server_info" in init, init
        client.notify("notifications/initialized")

        tools = client.request("tools/list", {})
        names = sorted(t["name"] for t in tools["tools"])
        expected = sorted(
            [
                "get_active_conversation",
                "create_conversation",
                "link_conversation",
                "get_conversation_context",
                "get_messages",
                "append_message",
                "update_conversation_summary",
                "search_conversation_history",
                "get_shared_memory",
                "update_shared_memory",
                "list_available_tools",
                "request_tool_execution",
                "get_tool_execution_status",
                "summarize_conversation",
                "handoff_conversation",
                "select_provider",
                "delegate_task",
            ]
        )
        assert names == expected, f"tool list mismatch: {names}"
        print(f"tools/list ok: {len(names)} tools")
        assert len(names) == 17, f"expected 17 MCP tools, got {len(names)}"

        assert client.call_tool("get_active_conversation")["conversation"] is None

        created = client.call_tool(
            "create_conversation",
            {
                "title": "E2E Shared",
                "initial_message": "hello from claude e2e",
                "idempotency_key": "e2e-create-1",
            },
        )
        conv_id = created["conversation"]["id"]
        assert created["created"] is True
        retry = client.call_tool(
            "create_conversation",
            {
                "title": "E2E Shared",
                "initial_message": "hello from claude e2e",
                "idempotency_key": "e2e-create-1",
            },
        )
        assert retry["created"] is False and retry["conversation"]["id"] == conv_id
        print(f"create_conversation idempotent ok: {conv_id}")

        msg1 = client.call_tool(
            "append_message",
            {
                "conversation_id": conv_id,
                "role": "assistant",
                "content": "second shared message",
                "idempotency_key": "e2e-msg-1",
            },
        )
        assert msg1["created"] is True
        msg2 = client.call_tool(
            "append_message",
            {
                "conversation_id": conv_id,
                "role": "assistant",
                "content": "second shared message",
                "idempotency_key": "e2e-msg-1",
            },
        )
        assert msg2["created"] is False and msg2["message"]["id"] == msg1["message"]["id"]
        print("append_message idempotent ok")

        messages = client.call_tool("get_messages", {"conversation_id": conv_id})
        assert len(messages["messages"]) == 2, messages
        assert messages["total"] == 2 and messages["has_more"] is False, messages
        head = client.call_tool(
            "get_messages",
            {"conversation_id": conv_id, "limit": 1, "offset": 0, "from_start": True},
        )
        assert [m["content"] for m in head["messages"]] == ["hello from claude e2e"], head
        assert head["total"] == 2 and head["has_more"] is True, head
        tail = client.call_tool(
            "get_messages",
            {"conversation_id": conv_id, "limit": 1, "offset": 0, "from_start": False},
        )
        assert [m["content"] for m in tail["messages"]] == ["second shared message"], tail
        print("get_messages head/tail pagination ok")
        summarized = client.call_tool("summarize_conversation", {"conversation_id": conv_id})
        assert "Ringkasan" in summarized["summary"], summarized
        print("summarize_conversation ok")

        linked = client.call_tool(
            "link_conversation",
            {"conversation_id": conv_id, "external_reference": "claude-e2e-session"},
        )
        assert linked["link"]["external_reference"] == "claude-e2e-session"

        client.call_tool(
            "update_conversation_summary",
            {"conversation_id": conv_id, "summary": "Ringkasan E2E: dua pesan dibagikan."},
        )
        context = client.call_tool("get_conversation_context", {"conversation_id": conv_id})
        assert context["summary"].startswith("Ringkasan E2E"), context
        assert len(context["messages"]) == 2
        assert len(context["links"]) == 1
        print("context + summary + link ok")

        mem = client.call_tool(
            "update_shared_memory",
            {"scope": "conversation", "conversation_id": conv_id, "key": "goal", "content": "Uji end-to-end Iris"},
        )
        assert mem["item"]["key"] == "goal"
        global_mem = client.call_tool(
            "update_shared_memory",
            {"scope": "global", "key": "language", "content": "User memakai Bahasa Indonesia"},
        )
        assert global_mem["item"]["scope"] == "global"
        got = client.call_tool(
            "get_shared_memory", {"scope": "conversation", "conversation_id": conv_id}
        )
        assert len(got["items"]) == 1 and got["items"][0]["content"] == "Uji end-to-end Iris"
        print("shared memory ok")

        hits = client.call_tool(
            "search_conversation_history", {"query": "hello from claude"}
        )["hits"]
        assert len(hits) >= 1 and hits[0]["conversation_title"] == "E2E Shared"

        selection = client.call_tool(
            "select_provider", {"task_hint": "halo apa kabar"}
        )
        assert selection["provider_id"] == "iris-echo", selection
        handoff = client.call_tool(
            "handoff_conversation",
            {
                "conversation_id": conv_id,
                "target_provider_id": "iris-echo",
                "note": "e2e handoff",
            },
        )
        assert handoff["to_provider"] == "iris-echo" and handoff["event_id"], handoff
        delegated = client.call_tool(
            "delegate_task",
            {
                "parent_conversation_id": conv_id,
                "title": "E2E Child",
                "task": "halo delegasi e2e",
                "provider_id": "iris-echo",
            },
        )
        assert delegated["provider_id"] == "iris-echo", delegated
        assert "halo delegasi e2e" in delegated["response_content"], delegated
        assert delegated["conversation"]["source"] == "agent-delegation", delegated
        print("select_provider + handoff + delegate_task ok")

        available = client.call_tool("list_available_tools")["tools"]
        tool_names = sorted(t["descriptor"]["name"] for t in available)
        assert "fs.write_file" in tool_names and "terminal.run_powershell" in tool_names
        print(f"list_available_tools ok: {len(available)} tools")

        read = client.call_tool(
            "request_tool_execution",
            {"tool_name": "fs.list_dir", "arguments": {}, "conversation_id": conv_id},
        )
        assert read["status"] == "success", read
        print("auto-allowed tool execution ok")

        write_retry_key = "e2e-tool-write-1"
        write = client.call_tool(
            "request_tool_execution",
            {
                "tool_name": "fs.write_file",
                "arguments": {"path": "mcp-test.txt", "content": "dari MCP"},
                "conversation_id": conv_id,
                "idempotency_key": write_retry_key,
            },
        )
        assert write["status"] == "pending_approval", write
        assert write["approval"]["status"] == "pending"
        execution_id = write["execution"]["id"]
        write_retry = client.call_tool(
            "request_tool_execution",
            {
                "tool_name": "fs.write_file",
                "arguments": {"path": "mcp-test.txt", "content": "dari MCP"},
                "conversation_id": conv_id,
                "idempotency_key": write_retry_key,
            },
        )
        assert write_retry["execution"]["id"] == execution_id
        status = client.call_tool("get_tool_execution_status", {"execution_id": execution_id})
        assert status["execution"]["status"] == "pending_approval"
        print("approval-gated tool + idempotency ok")

        # Verify persistence + pending events while no UI was open.
        proc.stdin.close()
        proc.wait(timeout=15)
        db_path = data_dir / "iris.db"
        con = sqlite3.connect(db_path)
        try:
            conv_count = con.execute("SELECT COUNT(*) FROM conversations").fetchone()[0]
            msg_count = con.execute("SELECT COUNT(*) FROM messages").fetchone()[0]
            pending_events = con.execute(
                "SELECT COUNT(*) FROM bridge_events WHERE status = 'pending'"
            ).fetchone()[0]
            pending_approvals = con.execute(
                "SELECT COUNT(*) FROM approvals WHERE status = 'pending'"
            ).fetchone()[0]
            summary = con.execute(
                "SELECT summary FROM conversations WHERE id = ?", (conv_id,)
            ).fetchone()[0]
        finally:
            con.close()
        assert conv_count == 2, conv_count
        assert msg_count == 4, msg_count
        assert pending_approvals == 1, pending_approvals
        # Parent conversation, links, messages, summary, memory, tool events,
        # handoff, and the delegated child conversation/messages.
        assert pending_events >= 12, pending_events
        assert summary.startswith("Ringkasan E2E")
        print(f"persistence ok: events pending={pending_events}, approvals={pending_approvals}")
        print("E2E MCP PASS")
        return 0
    except Exception:
        print("stderr tail:")
        print("\n".join(client.stderr_lines[-30:]))
        raise
    finally:
        if proc.poll() is None:
            proc.kill()
        shutil.rmtree(data_dir, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
