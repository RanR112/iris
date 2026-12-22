import assert from "node:assert/strict";
import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { createFetchRouter } from "../lib/api.js";
import type { RelayRuntime } from "../lib/config.js";
import { MemoryRelayStore } from "../lib/store.js";
import { McpHttpClient, sleep, type CallToolResultShape } from "./helpers.js";

const here = dirname(fileURLToPath(import.meta.url));
const remoteDir = resolve(here, "..");
const repoRoot = resolve(remoteDir, "..");
const bridgeBin =
  process.env.IRIS_BRIDGE_BIN ?? resolve(repoRoot, "target", "debug", "iris-bridge.exe");

const MCP_TOKEN = "e2e-mcp-token-0123456789abcdef";
const WORKER_TOKEN = "e2e-worker-token-0123456789abcdef";

const EXPECTED_TOOLS = [
  "get_active_conversation",
  "create_conversation",
  "link_conversation",
  "get_conversation_context",
  "get_messages",
  "append_message",
  "update_conversation_summary",
  "summarize_conversation",
  "handoff_conversation",
  "select_provider",
  "delegate_task",
  "search_conversation_history",
  "get_shared_memory",
  "update_shared_memory",
  "list_available_tools",
  "request_tool_execution",
  "get_tool_execution_status",
];

function objectOf(value: unknown, label = "object"): Record<string, unknown> {
  assert.ok(value !== null && typeof value === "object" && !Array.isArray(value), label);
  return value as Record<string, unknown>;
}

function arrayOf(value: unknown, label = "array"): unknown[] {
  assert.ok(Array.isArray(value), label);
  return value;
}

async function closeServer(server: Server): Promise<void> {
  await new Promise<void>((resolveClose) => server.close(() => resolveClose()));
}

test(
  "Vercel remote MCP relay E2E with the real iris-bridge Rust worker",
  {
    skip: existsSync(bridgeBin)
      ? false
      : `iris-bridge binary not found at ${bridgeBin}; run cargo build -p iris-bridge first`,
    timeout: 90_000,
  },
  async () => {
    const runtime: RelayRuntime = {
      config: { mcpToken: MCP_TOKEN, workerToken: WORKER_TOKEN, waitMs: 20_000 },
      store: new MemoryRelayStore(),
    };
    const router = createFetchRouter(runtime);

    // Real HTTP server so the Rust worker uses its normal outbound reqwest path.
    const server = createServer(async (req, res) => {
      try {
        const chunks: Buffer[] = [];
        for await (const chunk of req) chunks.push(Buffer.from(chunk));
        const body = chunks.length > 0 ? Buffer.concat(chunks) : undefined;
        const headers = new Headers();
        for (const [key, value] of Object.entries(req.headers)) {
          if (typeof value === "string") headers.set(key, value);
          else if (Array.isArray(value)) headers.set(key, value.join(", "));
        }
        const request = new Request(`http://127.0.0.1:${req.socket.localPort}${req.url}`, {
          method: req.method,
          headers,
          body: req.method === "GET" || req.method === "HEAD" ? undefined : body,
        });
        const response = await router(request);
        res.statusCode = response.status;
        response.headers.forEach((value, key) => {
          if (
            key === "connection" ||
            key === "keep-alive" ||
            key === "transfer-encoding" ||
            key === "upgrade"
          ) {
            return;
          }
          res.setHeader(key, value);
        });
        res.end(Buffer.from(await response.arrayBuffer()));
      } catch (error) {
        res.statusCode = 500;
        res.setHeader("Content-Type", "application/json");
        res.end(JSON.stringify({ error: error instanceof Error ? error.message : String(error) }));
      }
    });
    await new Promise<void>((resolveListen) => server.listen(0, "127.0.0.1", resolveListen));
    const address = server.address();
    assert.ok(address && typeof address === "object");
    const baseUrl = `http://127.0.0.1:${address.port}`;

    const dataDir = mkdtempSync(join(tmpdir(), "iris-remote-e2e-"));
    let worker: ChildProcessWithoutNullStreams | undefined;
    let stdout = "";
    let stderr = "";
    let workerExit: { code: number | null; signal: NodeJS.Signals | null } | null = null;
    const getWorkerExit = () => workerExit;

    try {
      // Outbound relay API is protected on the real HTTP surface too.
      const unauthorized = await fetch(`${baseUrl}/api/mcp`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: "{}",
      });
      assert.equal(unauthorized.status, 401);
      assert.match(unauthorized.headers.get("www-authenticate") ?? "", /iris-relay/);

      const health = await fetch(`${baseUrl}/api/health`);
      assert.equal(health.status, 200);
      assert.equal((await health.json()).ok, true);

      worker = spawn(bridgeBin, ["relay", baseUrl], {
        env: {
          ...process.env,
          IRIS_DATA_DIR: dataDir,
          IRIS_RELAY_WORKER_TOKEN: WORKER_TOKEN,
          IRIS_RELAY_ACTIVE_POLL_MS: "100",
          IRIS_RELAY_IDLE_POLL_MS: "250",
          IRIS_RELAY_ACTIVE_WINDOW_MS: "10000",
          RUST_LOG: "info",
        },
        windowsHide: true,
      });
      worker.stdout.on("data", (chunk) => {
        stdout = (stdout + chunk.toString("utf8")).slice(-40_000);
      });
      worker.stderr.on("data", (chunk) => {
        stderr = (stderr + chunk.toString("utf8")).slice(-80_000);
      });
      worker.once("exit", (code, signal) => {
        workerExit = { code, signal };
      });

      const client = new McpHttpClient(`${baseUrl}/api/mcp`, MCP_TOKEN);
      const initialized = await client.initialize();
      assert.equal(initialized.protocolVersion, "2025-11-25");
      assert.deepEqual(initialized.serverInfo, {
        name: "iris-remote-mcp",
        version: "0.2.0",
      });

      const tools = await client.listTools();
      assert.equal(tools.length, 17);
      assert.deepEqual(
        tools.map((tool) => tool.name).sort(),
        [...EXPECTED_TOOLS].sort(),
      );
      for (const tool of tools) {
        assert.ok(tool.description && tool.description.length > 20, tool.name);
      }

      // Wait until the freshly spawned worker has initialized Iris Core and
      // polled at least once. Before that, relay calls fail fast as offline.
      let lastReadyError: CallToolResultShape | undefined;
      let activeReady = false;
      for (let attempt = 0; attempt < 100; attempt++) {
        const exited = getWorkerExit();
        if (exited) {
          throw new Error(
            `worker exited before becoming ready (${exited.code}/${exited.signal}): ${stderr.slice(-3000)}`,
          );
        }
        const result = await client.callTool("get_active_conversation");
        if (!result.isError) {
          assert.equal(objectOf(result.structuredContent).conversation, null);
          activeReady = true;
          break;
        }
        lastReadyError = result;
        await sleep(100);
      }
      assert.ok(
        activeReady,
        `worker did not become ready: ${JSON.stringify(lastReadyError)} stderr=${stderr.slice(-3000)}`,
      );

      const call = (name: string, args: Record<string, unknown> = {}) =>
        client.callToolStructured(name, args);

      // 1. get_active_conversation was exercised above.
      // 2. create_conversation (idempotent).
      const createArgs = {
        title: "Remote E2E Shared",
        initial_message: "hello from vercel relay e2e",
        idempotency_key: "remote-e2e-create-1",
      };
      const created = await call("create_conversation", createArgs);
      assert.equal(created.created, true);
      const conversation = objectOf(created.conversation);
      const convId = conversation.id as string;
      assert.ok(convId.length > 0);
      const retriedCreate = await call("create_conversation", createArgs);
      assert.equal(retriedCreate.created, false);
      assert.equal(objectOf(retriedCreate.conversation).id, convId);

      // 3. append_message (idempotent).
      const appendArgs = {
        conversation_id: convId,
        role: "assistant",
        content: "second shared message from claude web",
        idempotency_key: "remote-e2e-msg-1",
      };
      const appended = await call("append_message", appendArgs);
      assert.equal(appended.created, true);
      const retriedAppend = await call("append_message", appendArgs);
      assert.equal(retriedAppend.created, false);
      assert.equal(
        objectOf(retriedAppend.message).id,
        objectOf(appended.message).id,
      );

      // 4. get_messages.
      const messages = arrayOf(
        (await call("get_messages", { conversation_id: convId })).messages,
      );
      assert.equal(messages.length, 2);

      // 5. summarize_conversation.
      const summarized = await call("summarize_conversation", {
        conversation_id: convId,
      });
      assert.match(String(summarized.summary), /Ringkasan/);

      // 6. link_conversation.
      const linked = await call("link_conversation", {
        conversation_id: convId,
        external_client: "claude-web-e2e",
        external_reference: "remote-e2e-session",
      });
      assert.equal(objectOf(linked.link).external_reference, "remote-e2e-session");

      // 7. update_conversation_summary + 8. get_conversation_context.
      await call("update_conversation_summary", {
        conversation_id: convId,
        summary: "Ringkasan Remote E2E: dua pesan dibagikan.",
      });
      const context = await call("get_conversation_context", {
        conversation_id: convId,
      });
      assert.ok(String(context.summary).startsWith("Ringkasan Remote E2E"));
      assert.equal(arrayOf(context.messages, "context.messages").length, 2);
      const links = arrayOf(context.links, "context.links");
      assert.equal(links.length, 1);
      assert.equal(objectOf(links[0]).external_client, "claude-web-e2e");

      // 9/10. update_shared_memory + get_shared_memory (conversation + global).
      const memory = await call("update_shared_memory", {
        scope: "conversation",
        conversation_id: convId,
        key: "goal",
        content: "Uji remote MCP lewat Vercel",
        metadata: { source: "e2e" },
      });
      assert.equal(objectOf(memory.item).key, "goal");
      const globalMemory = await call("update_shared_memory", {
        scope: "global",
        key: "language",
        content: "User memakai Bahasa Indonesia",
      });
      assert.equal(objectOf(globalMemory.item).scope, "global");
      const gotMemory = await call("get_shared_memory", {
        scope: "conversation",
        conversation_id: convId,
      });
      const items = arrayOf(gotMemory.items, "memory.items");
      assert.equal(items.length, 1);
      assert.equal(objectOf(items[0]).content, "Uji remote MCP lewat Vercel");

      // 11. search_conversation_history.
      const hits = arrayOf(
        (
          await call("search_conversation_history", {
            query: "hello from vercel relay",
          })
        ).hits,
        "search.hits",
      );
      assert.ok(hits.length >= 1);
      assert.equal(objectOf(hits[0]).conversation_title, "Remote E2E Shared");

      // 12. select_provider.
      const selection = await call("select_provider", {
        task_hint: "halo apa kabar",
      });
      assert.equal(selection.provider_id, "iris-echo");

      // 13. handoff_conversation.
      const handoff = await call("handoff_conversation", {
        conversation_id: convId,
        target_provider_id: "iris-echo",
        note: "remote e2e handoff",
      });
      assert.equal(handoff.to_provider, "iris-echo");
      assert.ok(String(handoff.event_id).length > 0);

      // 14. delegate_task.
      const delegated = await call("delegate_task", {
        parent_conversation_id: convId,
        title: "Remote E2E Child",
        task: "halo delegasi remote e2e",
        provider_id: "iris-echo",
      });
      assert.equal(delegated.provider_id, "iris-echo");
      assert.match(String(delegated.response_content), /halo delegasi remote e2e/);
      assert.equal(objectOf(delegated.conversation).source, "agent-delegation");

      // 15. list_available_tools.
      const available = arrayOf(
        (await call("list_available_tools")).tools,
        "available tools",
      );
      const localToolNames = available.map((entry) => {
        const record = objectOf(entry);
        return String(objectOf(record.descriptor).name);
      });
      assert.ok(localToolNames.includes("fs.write_file"));
      assert.ok(localToolNames.includes("terminal.run_powershell"));
      assert.ok(localToolNames.includes("browser.navigate"));
      assert.ok(localToolNames.includes("desktop.screenshot"));

      // 16. request_tool_execution: auto-allowed read + approval-gated write.
      const read = await call("request_tool_execution", {
        tool_name: "fs.list_dir",
        arguments: {},
        conversation_id: convId,
      });
      assert.equal(read.status, "success");

      const writeArgs = {
        tool_name: "fs.write_file",
        arguments: { path: "remote-mcp-test.txt", content: "dari remote MCP" },
        conversation_id: convId,
        idempotency_key: "remote-e2e-write-1",
      };
      const write = await call("request_tool_execution", writeArgs);
      assert.equal(write.status, "pending_approval");
      assert.equal(objectOf(write.approval).status, "pending");
      const executionId = String(objectOf(write.execution).id);
      const writeRetry = await call("request_tool_execution", writeArgs);
      assert.equal(objectOf(writeRetry.execution).id, executionId);

      // 17. get_tool_execution_status.
      const execution = await call("get_tool_execution_status", {
        execution_id: executionId,
      });
      assert.equal(objectOf(execution.execution).status, "pending_approval");

      assert.equal(getWorkerExit(), null, "worker must stay running");
      assert.ok(
        stderr.includes("job relay selesai"),
        `expected worker job logs; stderr=${stderr.slice(-2000)}`,
      );
      assert.ok(!stderr.includes("panicked at"), `worker panicked: ${stderr.slice(-3000)}`);
      assert.equal(stdout, "", "relay worker must not write to stdout");
    } catch (error) {
      if (stderr) console.error("--- worker stderr ---\n" + stderr.slice(-6000));
      throw error;
    } finally {
      if (worker && worker.exitCode === null) {
        worker.kill();
        await Promise.race([once(worker, "exit"), sleep(3000)]);
      }
      await closeServer(server);
      try {
        rmSync(dataDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
      } catch {
        // Best-effort cleanup on Windows if a SQLite handle is still closing.
      }
    }
  },
);
