//! Durable-enough relay queue shared by the MCP endpoint and the local worker.
//!
//! Production uses Upstash Redis over its REST API. The in-memory adapter exists
//! only for local tests and `vercel dev` experiments.

import { Redis } from "@upstash/redis";

export interface RelayJob {
  id: string;
  tool: string;
  arguments: Record<string, unknown>;
  /** Server-verified Claude-in-Chrome account identity, separate from args. */
  claudeAccount?: string;
  createdAt: number;
  expiresAt: number;
}

export interface RelayResult {
  ok: boolean;
  result?: unknown;
  error?: string;
}

export interface EnqueueOptions {
  /** How long the queued request remains claimable. */
  requestTtlSec: number;
  /** Worker heartbeat freshness required before accepting work. */
  workerTtlMs: number;
}

export interface ClaimOptions {
  /** Time before an unacknowledged claim is returned to the queue. */
  claimMs: number;
  /** Heartbeat TTL written by the claim. */
  workerTtlMs: number;
}

export interface RelayStore {
  readonly kind: "memory" | "upstash";
  enqueue(
    job: RelayJob,
    options: EnqueueOptions,
    now?: number,
  ): Promise<"ok" | "offline">;
  claim(options: ClaimOptions, now?: number): Promise<RelayJob | null>;
  complete(
    id: string,
    result: RelayResult,
    resultTtlSec: number,
    now?: number,
  ): Promise<void>;
  takeResult(id: string, now?: number): Promise<RelayResult | null>;
}

export function isRelayJob(value: unknown): value is RelayJob {
  if (!isRecord(value)) return false;
  return (
    typeof value.id === "string" &&
    value.id.length > 0 &&
    value.id.length <= 96 &&
    typeof value.tool === "string" &&
    value.tool.length > 0 &&
    value.tool.length <= 96 &&
    isRecord(value.arguments) &&
    (value.claudeAccount === undefined ||
      (typeof value.claudeAccount === "string" &&
        /^claude-[1-4]$/.test(value.claudeAccount))) &&
    typeof value.createdAt === "number" &&
    Number.isFinite(value.createdAt) &&
    typeof value.expiresAt === "number" &&
    Number.isFinite(value.expiresAt)
  );
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

// ---------------------------------------------------------------------------
// In-memory adapter (tests only)
// ---------------------------------------------------------------------------

interface StoredResult extends RelayResult {
  expiresAt: number;
}

export class MemoryRelayStore implements RelayStore {
  readonly kind = "memory" as const;
  private readonly queue: string[] = [];
  private readonly requests = new Map<string, RelayJob>();
  private readonly processing = new Map<string, number>();
  private readonly results = new Map<string, StoredResult>();
  private workerSeenAt: number | null = null;

  async enqueue(
    job: RelayJob,
    options: EnqueueOptions,
    now = Date.now(),
  ): Promise<"ok" | "offline"> {
    if (this.workerSeenAt === null || now - this.workerSeenAt > options.workerTtlMs) {
      return "offline";
    }
    this.requests.set(job.id, job);
    this.queue.push(job.id);
    return "ok";
  }

  async claim(options: ClaimOptions, now = Date.now()): Promise<RelayJob | null> {
    this.workerSeenAt = now;

    for (const [id, deadline] of [...this.processing.entries()]) {
      if (deadline > now) continue;
      this.processing.delete(id);
      if (this.requests.has(id)) this.queue.push(id);
    }

    while (this.queue.length > 0) {
      const id = this.queue.shift();
      if (!id) break;
      const job = this.requests.get(id);
      if (!job) continue;
      if (job.expiresAt <= now) {
        this.requests.delete(id);
        continue;
      }
      this.processing.set(id, now + options.claimMs);
      return job;
    }
    return null;
  }

  async complete(
    id: string,
    result: RelayResult,
    resultTtlSec: number,
    now = Date.now(),
  ): Promise<void> {
    this.requests.delete(id);
    this.processing.delete(id);
    this.results.set(id, { ...result, expiresAt: now + resultTtlSec * 1000 });
  }

  async takeResult(id: string, now = Date.now()): Promise<RelayResult | null> {
    const stored = this.results.get(id);
    if (!stored) return null;
    this.results.delete(id);
    if (stored.expiresAt <= now) return null;
    return stored.ok
      ? { ok: true, result: stored.result }
      : { ok: false, error: stored.error };
  }
}

// ---------------------------------------------------------------------------
// Upstash Redis adapter
// ---------------------------------------------------------------------------

export const DEFAULT_KEY_PREFIX = "iris:relay:v1";
const REQUEST_TTL_SEC = 180;
const RESULT_TTL_SEC = 180;

// Single-command scripts keep idle worker polling cheap on Upstash's
// request-based pricing. Every script uses one command and no client-side loops.

const ENQUEUE_SCRIPT = `
local prefix = ARGV[5]
local worker = redis.call('GET', prefix .. ':worker')
if not worker then return 0 end
local now = tonumber(ARGV[1])
if now - tonumber(worker) > tonumber(ARGV[4]) then return 0 end
local id = ARGV[6]
local ttl = tonumber(ARGV[3])
redis.call('SET', prefix .. ':req:' .. id, ARGV[2], 'EX', ttl)
redis.call('RPUSH', prefix .. ':queue', id)
return 1
`;

const CLAIM_SCRIPT = `
local now = tonumber(ARGV[1])
local claim_ms = tonumber(ARGV[2])
local prefix = ARGV[4]
redis.call('SET', prefix .. ':worker', tostring(now), 'PX', tonumber(ARGV[3]))
local processing = prefix .. ':processing'
local queue = prefix .. ':queue'
local expired = redis.call('ZRANGEBYSCORE', processing, '-inf', now, 'LIMIT', 0, 32)
for _, id in ipairs(expired) do
  if redis.call('ZREM', processing, id) == 1 then
    if redis.call('EXISTS', prefix .. ':req:' .. id) == 1 then
      redis.call('RPUSH', queue, id)
    end
  end
end
for i = 1, 32 do
  local id = redis.call('LPOP', queue)
  if not id then return nil end
  local key = prefix .. ':req:' .. id
  local raw = redis.call('GET', key)
  if raw then
    local ok, job = pcall(cjson.decode, raw)
    if ok and job and tonumber(job.expiresAt) and tonumber(job.expiresAt) > now then
      redis.call('ZADD', processing, now + claim_ms, id)
      return raw
    else
      redis.call('DEL', key)
    end
  end
end
return nil
`;

const COMPLETE_SCRIPT = `
local prefix = ARGV[4]
local id = ARGV[1]
redis.call('SET', prefix .. ':res:' .. id, ARGV[2], 'EX', tonumber(ARGV[3]))
redis.call('DEL', prefix .. ':req:' .. id)
redis.call('ZREM', prefix .. ':processing', id)
return 1
`;

const TAKE_RESULT_SCRIPT = `
local key = ARGV[2] .. ':res:' .. ARGV[1]
local value = redis.call('GET', key)
if value then redis.call('DEL', key) end
return value
`;

function evalNumber(redis: Redis, script: string, args: string[]): Promise<number> {
  return redis.eval<string[], number>(script, [], args);
}

function evalText(redis: Redis, script: string, args: string[]): Promise<string | null> {
  return redis.eval<string[], string | null>(script, [], args);
}

export class UpstashRelayStore implements RelayStore {
  readonly kind = "upstash" as const;

  constructor(
    private readonly redis: Redis,
    private readonly prefix = DEFAULT_KEY_PREFIX,
  ) {}

  async enqueue(
    job: RelayJob,
    options: EnqueueOptions,
    now = Date.now(),
  ): Promise<"ok" | "offline"> {
    const accepted = await evalNumber(this.redis, ENQUEUE_SCRIPT, [
      String(now),
      JSON.stringify(job),
      String(options.requestTtlSec),
      String(options.workerTtlMs),
      this.prefix,
      job.id,
    ]);
    return accepted === 1 ? "ok" : "offline";
  }

  async claim(options: ClaimOptions, now = Date.now()): Promise<RelayJob | null> {
    const raw = await evalText(this.redis, CLAIM_SCRIPT, [
      String(now),
      String(options.claimMs),
      String(options.workerTtlMs),
      this.prefix,
    ]);
    if (!raw) return null;
    try {
      const parsed: unknown = typeof raw === "string" ? JSON.parse(raw) : raw;
      return isRelayJob(parsed) ? parsed : null;
    } catch {
      return null;
    }
  }

  async complete(
    id: string,
    result: RelayResult,
    resultTtlSec = RESULT_TTL_SEC,
  ): Promise<void> {
    await evalNumber(this.redis, COMPLETE_SCRIPT, [
      id,
      JSON.stringify(result),
      String(resultTtlSec),
      this.prefix,
    ]);
  }

  async takeResult(id: string): Promise<RelayResult | null> {
    const raw = await evalText(this.redis, TAKE_RESULT_SCRIPT, [id, this.prefix]);
    if (!raw) return null;
    try {
      const parsed: unknown = typeof raw === "string" ? JSON.parse(raw) : raw;
      if (!isRecord(parsed) || typeof parsed.ok !== "boolean") return null;
      return parsed.ok
        ? { ok: true, result: parsed.result }
        : {
            ok: false,
            error: typeof parsed.error === "string" ? parsed.error : "Iris tool failed",
          };
    } catch {
      return null;
    }
  }
}

export const relayTtls = {
  requestTtlSec: REQUEST_TTL_SEC,
  resultTtlSec: RESULT_TTL_SEC,
  claimMs: 30_000,
  workerTtlMs: 60_000,
};
