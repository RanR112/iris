import { createMcpHandler } from "mcp-handler";
import { isAuthorized, unauthorizedResponse } from "./auth.js";
import type { RelayRuntime } from "./config.js";
import { callLocalTool, errorResult } from "./relay.js";
import { verifyIrisIdentity } from "./identity.js";
import { relayTtls } from "./store.js";
import { SERVER_INSTRUCTIONS, irisTools } from "./tools.js";

const SERVICE_NAME = "iris-remote-mcp";
const SERVICE_VERSION = "0.3.0";
const MAX_WORKER_BODY_BYTES = 512 * 1024;
const JOB_ID_PATTERN = /^[A-Za-z0-9_-]{8,96}$/;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export async function handleMcpRequest(
  request: Request,
  runtime: RelayRuntime,
): Promise<Response> {
  if (!isAuthorized(request, runtime.config.mcpToken)) {
    return unauthorizedResponse("iris-relay");
  }

  const handler = createMcpHandler(
    (server) => {
      for (const tool of irisTools) {
        server.registerTool(
          tool.name,
          {
            title: tool.title,
            description: tool.description,
            inputSchema: tool.inputSchema,
          },
          async (args) => {
            const verified = verifyIrisIdentity(
              isRecord(args) ? (args as Record<string, unknown>) : {},
              runtime.config.gatewayIdentitySecret,
            );
            if (!verified.ok) {
              return errorResult(verified.error);
            }
            return callLocalTool(
              runtime.store,
              tool.name,
              verified.args,
              {
                waitMs: runtime.config.waitMs,
                claudeAccount: verified.claudeAccount,
              },
            );
          },
        );
      }
    },
    {
      serverInfo: { name: SERVICE_NAME, version: SERVICE_VERSION },
      instructions: SERVER_INSTRUCTIONS,
    },
  );

  return handler(request);
}

export async function handleRelayPoll(
  request: Request,
  runtime: RelayRuntime,
): Promise<Response> {
  if (!isAuthorized(request, runtime.config.workerToken)) {
    return unauthorizedResponse("iris-relay-worker");
  }
  if (request.method !== "POST") {
    return Response.json(
      { error: "method_not_allowed" },
      { status: 405, headers: { Allow: "POST" } },
    );
  }

  const job = await runtime.store.claim({
    claimMs: relayTtls.claimMs,
    workerTtlMs: relayTtls.workerTtlMs,
  });
  return Response.json({ job }, { headers: { "Cache-Control": "no-store" } });
}

export async function handleRelayResult(
  request: Request,
  runtime: RelayRuntime,
): Promise<Response> {
  if (!isAuthorized(request, runtime.config.workerToken)) {
    return unauthorizedResponse("iris-relay-worker");
  }
  if (request.method !== "POST") {
    return Response.json(
      { error: "method_not_allowed" },
      { status: 405, headers: { Allow: "POST" } },
    );
  }

  const text = await request.text();
  if (Buffer.byteLength(text, "utf8") > MAX_WORKER_BODY_BYTES) {
    return Response.json({ error: "payload_too_large" }, { status: 413 });
  }

  let body: unknown;
  try {
    body = JSON.parse(text);
  } catch {
    return Response.json({ error: "invalid_json" }, { status: 400 });
  }
  if (!isRecord(body)) {
    return Response.json({ error: "invalid_body" }, { status: 400 });
  }

  const id = body.id;
  if (typeof id !== "string" || !JOB_ID_PATTERN.test(id)) {
    return Response.json({ error: "invalid_job_id" }, { status: 400 });
  }
  if (typeof body.ok !== "boolean") {
    return Response.json({ error: "invalid_result" }, { status: 400 });
  }

  if (body.ok) {
    await runtime.store.complete(
      id,
      { ok: true, result: body.result ?? null },
      relayTtls.resultTtlSec,
    );
  } else {
    const error =
      typeof body.error === "string" && body.error.trim()
        ? body.error.trim().slice(0, 8000)
        : "Iris tool failed";
    await runtime.store.complete(
      id,
      { ok: false, error },
      relayTtls.resultTtlSec,
    );
  }

  return Response.json({ ok: true }, { headers: { "Cache-Control": "no-store" } });
}

export async function handleHealthRequest(request: Request): Promise<Response> {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return Response.json(
      { error: "method_not_allowed" },
      { status: 405, headers: { Allow: "GET, HEAD" } },
    );
  }
  return Response.json(
    { ok: true, service: SERVICE_NAME, version: SERVICE_VERSION },
    { headers: { "Cache-Control": "no-store" } },
  );
}

export type RouteHandler = (request: Request, runtime: RelayRuntime) => Promise<Response>;

/**
 * In-process router used by tests and local tooling. On Vercel each API file is
 * its own function and calls the matching handler directly.
 */
export function createFetchRouter(runtime: RelayRuntime) {
  return async (request: Request): Promise<Response> => {
    const url = new URL(request.url);
    try {
      switch (url.pathname) {
        case "/api/mcp":
          return await handleMcpRequest(request, runtime);
        case "/api/relay/poll":
          return await handleRelayPoll(request, runtime);
        case "/api/relay/result":
          return await handleRelayResult(request, runtime);
        case "/api/health":
          return await handleHealthRequest(request);
        default:
          return Response.json({ error: "not_found" }, { status: 404 });
      }
    } catch (error) {
      console.error(
        "iris-remote request failed:",
        error instanceof Error ? error.message : String(error),
      );
      return Response.json({ error: "internal_error" }, { status: 500 });
    }
  };
}
