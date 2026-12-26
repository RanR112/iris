import type { CallToolResult } from "@modelcontextprotocol/server";
import { randomUUID } from "node:crypto";
import { relayTtls, type RelayJob, type RelayResult, type RelayStore } from "./store.js";

const POLL_START_MS = 150;
const POLL_MAX_MS = 1000;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export function successResult(value: unknown): CallToolResult {
  const structured: Record<string, unknown> = isRecord(value) ? value : { value: value ?? null };
  return {
    content: [{ type: "text", text: JSON.stringify(value ?? null) }],
    structuredContent: structured,
    isError: false,
  };
}

export function errorResult(message: string): CallToolResult {
  return {
    content: [{ type: "text", text: JSON.stringify({ error: message }) }],
    structuredContent: { error: message },
    isError: true,
  };
}

export function toCallToolResult(result: RelayResult): CallToolResult {
  if (result.ok) return successResult(result.result);
  return errorResult(result.error?.trim() || "Iris tool call failed");
}

export interface RelayCallOptions {
  waitMs: number;
  claimMs?: number;
  workerTtlMs?: number;
  requestTtlSec?: number;
  resultTtlSec?: number;
  claudeAccount?: string;
}

/**
 * Queue one MCP tool call for the local Iris Bridge worker and wait for its
 * result. The job expires at the same deadline as the caller so it cannot be
 * executed after the remote client already received a timeout.
 */
export async function callLocalTool(
  store: RelayStore,
  tool: string,
  args: Record<string, unknown>,
  options: RelayCallOptions,
): Promise<CallToolResult> {
  const now = Date.now();
  const job: RelayJob = {
    id: randomUUID(),
    tool,
    arguments: args,
    ...(options.claudeAccount ? { claudeAccount: options.claudeAccount } : {}),
    createdAt: now,
    expiresAt: now + options.waitMs,
  };

  const enqueued = await store.enqueue(
    job,
    {
      requestTtlSec: Math.max(
        options.requestTtlSec ?? 0,
        Math.ceil(options.waitMs / 1000) + 10,
      ),
      workerTtlMs: options.workerTtlMs ?? relayTtls.workerTtlMs,
    },
    now,
  );

  if (enqueued === "offline") {
    return errorResult(
      "Local Iris Bridge is offline. Run `iris-bridge relay` on the computer running Iris Desktop.",
    );
  }

  let delay = POLL_START_MS;
  while (true) {
    const result = await store.takeResult(job.id);
    if (result) return toCallToolResult(result);

    const remaining = job.expiresAt - Date.now();
    if (remaining <= 0) break;
    await sleep(Math.min(delay, remaining));
    delay = Math.min(POLL_MAX_MS, Math.round(delay * 1.5));
  }

  return errorResult(
    "Local Iris Bridge did not respond before the timeout. Make sure `iris-bridge relay` is running and connected to this endpoint.",
  );
}
