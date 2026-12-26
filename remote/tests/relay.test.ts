import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { createFetchRouter } from "../lib/api.js";
import { extractBearerToken, isAuthorized, tokensMatch } from "../lib/auth.js";
import type { RelayRuntime } from "../lib/config.js";
import { createRelayStore, loadRelayConfig, loadRelayKeyPrefix } from "../lib/config.js";
import { identitySignature, IRIS_IDENTITY_FIELD } from "../lib/identity.js";
import { callLocalTool } from "../lib/relay.js";
import { MemoryRelayStore, relayTtls, type RelayJob } from "../lib/store.js";
import { irisToolNames } from "../lib/tools.js";
import { McpHttpClient, readMcpMessages, routerFetch, sleep } from "./helpers.js";

const MCP_TOKEN = "test-mcp-token-0123456789abcdef";
const WORKER_TOKEN = "test-worker-token-0123456789abcdef";

function makeRuntime(waitMs = 3000): RelayRuntime {
  return {
    config: { mcpToken: MCP_TOKEN, workerToken: WORKER_TOKEN, waitMs },
    store: new MemoryRelayStore(),
  };
}

function authHeaders(token: string): HeadersInit {
  return {
    Authorization: `Bearer ${token}`,
    "Content-Type": "application/json",
    Accept: "application/json, text/event-stream",
    "MCP-Protocol-Version": "2025-11-25",
  };
}

function structuredOf(result: { structuredContent?: unknown }): Record<string, unknown> {
  return (result.structuredContent ?? {}) as Record<string, unknown>;
}

function firstTextOf(result: { content?: unknown[] }): string | undefined {
  const first = result.content?.[0] as { text?: unknown } | undefined;
  return typeof first?.text === "string" ? first.text : undefined;
}

async function workerPoll(router: ReturnType<typeof createFetchRouter>, token = WORKER_TOKEN) {
  return router(
    new Request("http://localhost/api/relay/poll", {
      method: "POST",
      headers: authHeaders(token),
      body: "{}",
    }),
  );
}

async function waitForJob(
  router: ReturnType<typeof createFetchRouter>,
  timeoutMs = 2000,
): Promise<RelayJob> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const response = await workerPoll(router);
    assert.equal(response.status, 200);
    const body = (await response.json()) as { job: RelayJob | null };
    if (body.job) return body.job;
    await sleep(15);
  }
  throw new Error("timed out waiting for a relay job");
}

async function postWorkerResult(
  router: ReturnType<typeof createFetchRouter>,
  body: unknown,
  token = WORKER_TOKEN,
): Promise<Response> {
  return router(
    new Request("http://localhost/api/relay/result", {
      method: "POST",
      headers: authHeaders(token),
      body: JSON.stringify(body),
    }),
  );
}

describe("relay auth and config", () => {
  test("bearer parsing and constant-time token comparison", () => {
    assert.equal(
      extractBearerToken(
        new Request("http://localhost", { headers: { Authorization: "Bearer secret-token" } }),
      ),
      "secret-token",
    );
    assert.equal(extractBearerToken(new Request("http://localhost")), null);
    assert.equal(
      extractBearerToken(
        new Request("http://localhost", { headers: { Authorization: "Basic abc" } }),
      ),
      null,
    );
    assert.equal(tokensMatch("abc", "abc"), true);
    assert.equal(tokensMatch("abc", "abd"), false);
    assert.equal(
      isAuthorized(
        new Request("http://localhost", { headers: { Authorization: `Bearer ${MCP_TOKEN}` } }),
        MCP_TOKEN,
      ),
      true,
    );
  });

  test("key prefix defaults and validation support shared Upstash databases", () => {
    assert.equal(loadRelayKeyPrefix({}), "iris:relay:v1");
    assert.equal(
      loadRelayKeyPrefix({ IRIS_RELAY_KEY_PREFIX: "  iris:shared:gateway  " }),
      "iris:shared:gateway",
    );
    for (const invalid of ["bad prefix", "iris:", ":iris", "iris::relay", "x".repeat(97), "a/b"]) {
      assert.throws(
        () => loadRelayKeyPrefix({ IRIS_RELAY_KEY_PREFIX: invalid }),
        /IRIS_RELAY_KEY_PREFIX/,
      );
    }
  });

  test("Upstash store accepts IRIS_-prefixed Vercel Marketplace credentials", () => {
    const store = createRelayStore({
      IRIS_KV_REST_API_URL: "https://example.upstash.io",
      IRIS_KV_REST_API_TOKEN: "test-upstash-token",
      IRIS_RELAY_KEY_PREFIX: "iris:test:prefix",
    });
    assert.equal(store.kind, "upstash");
    assert.throws(
      () => createRelayStore({ IRIS_KV_REST_API_URL: "https://example.upstash.io" }),
      /missing Upstash Redis REST credentials/,
    );
  });

  test("config requires strong, distinct tokens and clamps wait time", () => {
    assert.throws(
      () => loadRelayConfig({}),
      /missing required environment variable IRIS_RELAY_MCP_TOKEN/,
    );
    assert.throws(
      () =>
        loadRelayConfig({
          IRIS_RELAY_MCP_TOKEN: "short",
          IRIS_RELAY_WORKER_TOKEN: WORKER_TOKEN,
        }),
      /at least 16 characters/,
    );
    assert.throws(
      () =>
        loadRelayConfig({
          IRIS_RELAY_MCP_TOKEN: MCP_TOKEN,
          IRIS_RELAY_WORKER_TOKEN: MCP_TOKEN,
        }),
      /must be different/,
    );

    const low = loadRelayConfig({
      IRIS_RELAY_MCP_TOKEN: MCP_TOKEN,
      IRIS_RELAY_WORKER_TOKEN: WORKER_TOKEN,
      IRIS_RELAY_WAIT_MS: "10",
    });
    assert.equal(low.waitMs, 3000);
    const high = loadRelayConfig({
      IRIS_RELAY_MCP_TOKEN: MCP_TOKEN,
      IRIS_RELAY_WORKER_TOKEN: WORKER_TOKEN,
      IRIS_RELAY_WAIT_MS: "999999",
    });
    assert.equal(high.waitMs, 55000);
    assert.throws(
      () =>
        loadRelayConfig({
          IRIS_RELAY_MCP_TOKEN: MCP_TOKEN,
          IRIS_RELAY_WORKER_TOKEN: WORKER_TOKEN,
          IRIS_RELAY_WAIT_MS: "soon",
        }),
      /must be a number/,
    );
  });
});

describe("memory relay store", () => {
  test("offline detection, FIFO claims, result take-once, and expiry", async () => {
    const store = new MemoryRelayStore();
    const job: RelayJob = {
      id: "job-00000001",
      tool: "get_active_conversation",
      arguments: {},
      createdAt: 1_000,
      expiresAt: 10_000,
    };
    const options = { requestTtlSec: 60, workerTtlMs: 1_000 };

    assert.equal(await store.enqueue(job, options, 1_000), "offline");
    assert.equal(
      await store.claim({ claimMs: 500, workerTtlMs: 1_000 }, 1_000),
      null,
    );
    assert.equal(await store.enqueue(job, options, 1_100), "ok");

    const claimed = await store.claim({ claimMs: 500, workerTtlMs: 1_000 }, 1_200);
    assert.deepEqual(claimed, job);
    assert.equal(await store.claim({ claimMs: 500, workerTtlMs: 1_000 }, 1_300), null);

    // The unacknowledged claim is returned to the queue after its deadline.
    const claimedAgain = await store.claim({ claimMs: 500, workerTtlMs: 1_000 }, 1_700);
    assert.deepEqual(claimedAgain, job);

    await store.complete(job.id, { ok: true, result: { pong: true } }, 60, 1_800);
    assert.deepEqual(await store.takeResult(job.id, 1_900), {
      ok: true,
      result: { pong: true },
    });
    assert.equal(await store.takeResult(job.id, 1_900), null);

    await store.complete(job.id, { ok: false, error: "boom" }, 60, 2_000);
    assert.deepEqual(await store.takeResult(job.id, 62_001), null);
  });

  test("expired jobs are skipped", async () => {
    const store = new MemoryRelayStore();
    const job: RelayJob = {
      id: "job-00000002",
      tool: "get_messages",
      arguments: {},
      createdAt: 1_000,
      expiresAt: 2_000,
    };
    assert.equal(await store.claim({ claimMs: 500, workerTtlMs: 1_000 }, 1_000), null);
    assert.equal(await store.enqueue(job, { requestTtlSec: 60, workerTtlMs: 1_000 }, 1_100), "ok");
    assert.equal(await store.claim({ claimMs: 500, workerTtlMs: 1_000 }, 2_001), null);
  });

  test("callLocalTool maps success, errors, timeout and offline states", async () => {
    const store = new MemoryRelayStore();
    const offline = await callLocalTool(store, "get_active_conversation", {}, { waitMs: 200 });
    assert.equal(offline.isError, true);
    assert.match(String(structuredOf(offline).error), /offline/);

    // Register the worker heartbeat.
    await store.claim({ claimMs: 30_000, workerTtlMs: 60_000 });
    const pending = callLocalTool(
      store,
      "create_conversation",
      { title: "Test" },
      { waitMs: 500 },
    );
    const job = await store.claim({ claimMs: 30_000, workerTtlMs: 60_000 });
    assert.ok(job);
    await store.complete(job.id, { ok: true, result: { created: true } }, 60);
    const success = await pending;
    assert.equal(success.isError, false);
    assert.deepEqual(success.structuredContent, { created: true });
    assert.equal(firstTextOf(success), JSON.stringify({ created: true }));

    const failing = callLocalTool(store, "get_messages", { conversation_id: "x" }, { waitMs: 500 });
    const failingJob = await store.claim({ claimMs: 30_000, workerTtlMs: 60_000 });
    assert.ok(failingJob);
    await store.complete(failingJob.id, { ok: false, error: "not found" }, 60);
    const failure = await failing;
    assert.equal(failure.isError, true);
    assert.deepEqual(failure.structuredContent, { error: "not found" });

    const started = Date.now();
    const timedOut = await callLocalTool(store, "get_messages", {}, { waitMs: 250 });
    assert.equal(timedOut.isError, true);
    assert.match(String(structuredOf(timedOut).error), /timeout/);
    assert.ok(Date.now() - started >= 200);
  });

  test("ttl defaults cover the maximum wait window", () => {
    assert.ok(relayTtls.requestTtlSec >= 60);
    assert.ok(relayTtls.resultTtlSec >= relayTtls.requestTtlSec);
    assert.ok(relayTtls.claimMs >= 10_000);
    assert.ok(relayTtls.workerTtlMs >= relayTtls.claimMs);
  });
});

describe("HTTP API", () => {
  test("health, method checks, role separation and auth challenges", async () => {
    const runtime = makeRuntime();
    const router = createFetchRouter(runtime);

    const health = await router(new Request("http://localhost/api/health"));
    assert.equal(health.status, 200);
    assert.deepEqual(await health.json(), {
      ok: true,
      service: "iris-remote-mcp",
      version: "0.3.0",
    });
    const healthPost = await router(
      new Request("http://localhost/api/health", { method: "POST" }),
    );
    assert.equal(healthPost.status, 405);

    const missingAuth = await router(
      new Request("http://localhost/api/mcp", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: "{}",
      }),
    );
    assert.equal(missingAuth.status, 401);
    assert.match(missingAuth.headers.get("www-authenticate") ?? "", /Bearer realm="iris-relay"/);

    const wrongToken = await router(
      new Request("http://localhost/api/mcp", {
        method: "POST",
        headers: authHeaders(WORKER_TOKEN),
        body: "{}",
      }),
    );
    assert.equal(wrongToken.status, 401);

    const workerOnMcp = await router(
      new Request("http://localhost/api/mcp", {
        method: "POST",
        headers: authHeaders(WORKER_TOKEN),
        body: "{}",
      }),
    );
    assert.equal(workerOnMcp.status, 401);

    const mcpOnWorker = await workerPoll(router, MCP_TOKEN);
    assert.equal(mcpOnWorker.status, 401);

    const pollGet = await router(
      new Request("http://localhost/api/relay/poll", { headers: authHeaders(WORKER_TOKEN) }),
    );
    assert.equal(pollGet.status, 405);

    const resultWrongToken = await postWorkerResult(
      router,
      { id: "job-00000001", ok: true, result: {} },
      MCP_TOKEN,
    );
    assert.equal(resultWrongToken.status, 401);

    const notFound = await router(new Request("http://localhost/api/nope"));
    assert.equal(notFound.status, 404);
  });

  test("worker result endpoint validates payloads", async () => {
    const runtime = makeRuntime();
    const router = createFetchRouter(runtime);

    const invalidJson = await router(
      new Request("http://localhost/api/relay/result", {
        method: "POST",
        headers: authHeaders(WORKER_TOKEN),
        body: "{not json",
      }),
    );
    assert.equal(invalidJson.status, 400);

    assert.equal((await postWorkerResult(router, [])).status, 400);
    assert.equal(
      (await postWorkerResult(router, { id: "../etc", ok: true, result: {} })).status,
      400,
    );
    assert.equal(
      (await postWorkerResult(router, { id: "job-00000001", ok: "yes", result: {} })).status,
      400,
    );

    const ok = await postWorkerResult(router, {
      id: "job-00000001",
      ok: false,
      error: "denied",
    });
    assert.equal(ok.status, 200);
    const result = await runtime.store.takeResult("job-00000001");
    assert.deepEqual(result, { ok: false, error: "denied" });

    const hugeError = await postWorkerResult(router, {
      id: "job-00000002",
      ok: false,
      error: "x".repeat(9000),
    });
    assert.equal(hugeError.status, 200);
    const truncated = await runtime.store.takeResult("job-00000002");
    assert.equal(truncated?.ok, false);
    assert.equal(truncated?.error?.length, 8000);
  });

  test("MCP endpoint lists the same 17 tools and fails fast without a worker", async () => {
    const runtime = makeRuntime();
    const router = createFetchRouter(runtime);
    const client = new McpHttpClient("http://localhost/api/mcp", MCP_TOKEN, routerFetch(router));

    const init = await client.initialize();
    assert.equal(init.protocolVersion, "2025-11-25");
    assert.deepEqual(init.serverInfo, { name: "iris-remote-mcp", version: "0.3.0" });

    const tools = await client.listTools();
    assert.deepEqual(
      tools.map((tool) => tool.name).sort(),
      [...irisToolNames].sort(),
    );
    assert.equal(tools.length, 17);
    for (const tool of tools) {
      assert.ok(tool.description && tool.description.length > 10, `description for ${tool.name}`);
      assert.ok(tool.title, `title for ${tool.name}`);
    }

    const offline = await client.callTool("get_active_conversation");
    assert.equal(offline.isError, true);
    assert.match(String(offline.structuredContent?.error), /offline/);
    assert.ok(offline.content?.[0]?.text?.includes("offline"));

    // Schema validation is enforced by mcp-handler before reaching the relay.
    const invalid = await client.callTool("get_messages", {});
    assert.equal(invalid.isError, true);
    assert.match(JSON.stringify(invalid), /conversation_id/);
  });

  test("MCP tool calls round-trip through poll/result and preserve errors", async () => {
    const runtime = makeRuntime(5000);
    const router = createFetchRouter(runtime);
    // Worker heartbeat.
    const heartbeat = await workerPoll(router);
    assert.equal(heartbeat.status, 200);
    assert.deepEqual(await heartbeat.json(), { job: null });

    const client = new McpHttpClient("http://localhost/api/mcp", MCP_TOKEN, routerFetch(router));
    await client.initialize();

    const callPromise = client.callToolStructured("get_messages", {
      conversation_id: "conv-123",
      limit: 5,
    });
    const job = await waitForJob(router);
    assert.equal(job.tool, "get_messages");
    assert.deepEqual(job.arguments, { conversation_id: "conv-123", limit: 5 });
    assert.ok(job.expiresAt > job.createdAt);

    const resultResponse = await postWorkerResult(router, {
      id: job.id,
      ok: true,
      result: { conversation_id: "conv-123", messages: [{ role: "user", content: "hi" }] },
      completedAt: Date.now(),
    });
    assert.equal(resultResponse.status, 200);
    const result = await callPromise;
    assert.deepEqual(result, {
      conversation_id: "conv-123",
      messages: [{ role: "user", content: "hi" }],
    });

    const errorPromise = client.callTool("get_messages", { conversation_id: "missing" });
    const errorJob = await waitForJob(router);
    await postWorkerResult(router, { id: errorJob.id, ok: false, error: "conversation not found" });
    const errorResult = await errorPromise;
    assert.equal(errorResult.isError, true);
    assert.deepEqual(errorResult.structuredContent, { error: "conversation not found" });

    // The result is consumed exactly once.
    assert.equal(await runtime.store.takeResult(errorJob.id), null);
    const late = await postWorkerResult(router, {
      id: errorJob.id,
      ok: true,
      result: { stale: true },
    });
    assert.equal(late.status, 200);
  });

  test("gateway-signed Claude identity is verified, stripped from args, and queued outside arguments", async () => {
    const identitySecret = "gateway-identity-secret-0123456789abcdef";
    const runtime = makeRuntime(5000);
    runtime.config.gatewayIdentitySecret = identitySecret;
    const router = createFetchRouter(runtime);
    assert.deepEqual(await (await workerPoll(router)).json(), { job: null });
    const client = new McpHttpClient("http://localhost/api/mcp", MCP_TOKEN, routerFetch(router));
    await client.initialize();

    const issuedAt = Math.floor(Date.now() / 1000);
    const accountId = "claude-2";
    const callPromise = client.callToolStructured("get_messages", {
      conversation_id: "conv-123",
      [IRIS_IDENTITY_FIELD]: {
        account_id: accountId,
        issued_at: issuedAt,
        signature: identitySignature(identitySecret, accountId, issuedAt).toString("hex"),
      },
    });
    const job = await waitForJob(router);
    assert.equal(job.claudeAccount, "claude-2");
    assert.deepEqual(job.arguments, { conversation_id: "conv-123" });
    assert.equal(IRIS_IDENTITY_FIELD in job.arguments, false);
    await postWorkerResult(router, {
      id: job.id,
      ok: true,
      result: { conversation_id: "conv-123", messages: [] },
      completedAt: Date.now(),
    });
    assert.deepEqual(await callPromise, { conversation_id: "conv-123", messages: [] });

    // A forged envelope is rejected at the relay edge and never queued.
    const forged = await client.callTool("append_message", {
      conversation_id: "conv-123",
      role: "user",
      content: "spoof",
      idempotency_key: "key-1",
      [IRIS_IDENTITY_FIELD]: {
        account_id: "claude-1",
        issued_at: issuedAt,
        signature: "0".repeat(64),
      },
    });
    assert.equal(forged.isError, true);
    assert.match(JSON.stringify(forged), /invalid gateway identity signature/);
    assert.equal(runtime.store.kind, "memory");
    assert.deepEqual(await (await workerPoll(router)).json(), { job: null });
  });

  test("MCP endpoint supports stateless 2026-07-28 discovery and tool calls", async () => {
    const runtime = makeRuntime();
    const router = createFetchRouter(runtime);
    const meta = {
      "io.modelcontextprotocol/protocolVersion": "2026-07-28",
      "io.modelcontextprotocol/clientInfo": { name: "probe", version: "1.0.0" },
      "io.modelcontextprotocol/clientCapabilities": {},
    };
    const post = (body: unknown, extra: Record<string, string> = {}) =>
      router(
        new Request("http://localhost/api/mcp", {
          method: "POST",
          headers: {
            ...authHeaders(MCP_TOKEN),
            "MCP-Protocol-Version": "2026-07-28",
            ...extra,
          },
          body: JSON.stringify(body),
        }),
      );

    const discover = await post(
      { jsonrpc: "2.0", id: 1, method: "server/discover", params: { _meta: meta } },
      { "Mcp-Method": "server/discover" },
    );
    assert.equal(discover.status, 200);
    const discovered = (await discover.json()) as {
      result: { supportedVersions: string[]; resultType: string };
    };
    assert.deepEqual(discovered.result.supportedVersions, ["2026-07-28"]);
    assert.equal(discovered.result.resultType, "complete");

    // Modern requests must carry matching header metadata; mcp-handler rejects
    // mismatches before the relay is reached.
    const missingMethodHeader = await post({
      jsonrpc: "2.0",
      id: 2,
      method: "server/discover",
      params: { _meta: meta },
    });
    assert.equal(missingMethodHeader.status, 400);
    const mismatch = (await missingMethodHeader.json()) as { error: { code: number } };
    assert.equal(mismatch.error.code, -32020);

    const call = await post(
      {
        jsonrpc: "2.0",
        id: 3,
        method: "tools/call",
        params: {
          name: "get_active_conversation",
          arguments: {},
          _meta: meta,
        },
      },
      { "Mcp-Method": "tools/call", "Mcp-Name": "get_active_conversation" },
    );
    assert.equal(call.status, 200);
    const called = (await call.json()) as {
      result: {
        isError: boolean;
        resultType: string;
        structuredContent: { error: string };
      };
    };
    assert.equal(called.result.resultType, "complete");
    assert.equal(called.result.isError, true);
    assert.match(called.result.structuredContent.error, /offline/);
  });

  test("unauthenticated GET on MCP endpoint is rejected before mcp-handler", async () => {
    const runtime = makeRuntime();
    const router = createFetchRouter(runtime);
    const response = await router(new Request("http://localhost/api/mcp"));
    assert.equal(response.status, 401);
  });

  test("SSE parser handles event-stream responses", async () => {
    const response = new Response(
      'event: message\ndata: {"jsonrpc":"2.0","id":1,"result":{"ok":true}}\n\n',
      { headers: { "Content-Type": "text/event-stream" } },
    );
    const messages = await readMcpMessages(response);
    assert.deepEqual(messages, [{ jsonrpc: "2.0", id: 1, result: { ok: true } }]);
  });
});
