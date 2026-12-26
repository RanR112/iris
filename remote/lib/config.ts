import { Redis } from "@upstash/redis";
import {
  DEFAULT_KEY_PREFIX,
  MemoryRelayStore,
  UpstashRelayStore,
  type RelayStore,
} from "./store.js";

export interface RelayConfig {
  mcpToken: string;
  workerToken: string;
  waitMs: number;
  gatewayIdentitySecret?: string;
}

export interface RelayRuntime {
  config: RelayConfig;
  store: RelayStore;
}

const DEFAULT_WAIT_MS = 45_000;
const MIN_WAIT_MS = 3_000;
const MAX_WAIT_MS = 55_000;
const MIN_TOKEN_LENGTH = 16;

function firstNonEmpty(env: NodeJS.ProcessEnv, names: string[]): string | undefined {
  for (const name of names) {
    const value = env[name]?.trim();
    if (value) return value;
  }
  return undefined;
}

function required(env: NodeJS.ProcessEnv, name: string): string {
  const value = env[name]?.trim();
  if (!value) throw new Error(`missing required environment variable ${name}`);
  return value;
}

export function loadRelayConfig(env: NodeJS.ProcessEnv = process.env): RelayConfig {
  const mcpToken = required(env, "IRIS_RELAY_MCP_TOKEN");
  const workerToken = required(env, "IRIS_RELAY_WORKER_TOKEN");

  if (mcpToken.length < MIN_TOKEN_LENGTH) {
    throw new Error(`IRIS_RELAY_MCP_TOKEN must be at least ${MIN_TOKEN_LENGTH} characters`);
  }
  if (workerToken.length < MIN_TOKEN_LENGTH) {
    throw new Error(`IRIS_RELAY_WORKER_TOKEN must be at least ${MIN_TOKEN_LENGTH} characters`);
  }
  if (mcpToken === workerToken) {
    throw new Error("IRIS_RELAY_MCP_TOKEN and IRIS_RELAY_WORKER_TOKEN must be different");
  }

  const rawWait = env.IRIS_RELAY_WAIT_MS?.trim();
  let waitMs = DEFAULT_WAIT_MS;
  if (rawWait) {
    const parsed = Number(rawWait);
    if (!Number.isFinite(parsed)) {
      throw new Error("IRIS_RELAY_WAIT_MS must be a number of milliseconds");
    }
    waitMs = Math.min(MAX_WAIT_MS, Math.max(MIN_WAIT_MS, Math.round(parsed)));
  }

  const gatewayIdentitySecret = env.IRIS_GATEWAY_IDENTITY_SECRET?.trim() || undefined;
  if (gatewayIdentitySecret && gatewayIdentitySecret.length < 32) {
    throw new Error("IRIS_GATEWAY_IDENTITY_SECRET must be at least 32 characters");
  }

  return { mcpToken, workerToken, waitMs, gatewayIdentitySecret };
}

let memoryStoreSingleton: MemoryRelayStore | undefined;

const KEY_PREFIX_PATTERN = /^[A-Za-z0-9_-]+(?::[A-Za-z0-9_-]+)*$/;
const MAX_KEY_PREFIX_LENGTH = 96;

export function loadRelayKeyPrefix(env: NodeJS.ProcessEnv = process.env): string {
  const raw = env.IRIS_RELAY_KEY_PREFIX?.trim();
  if (!raw) return DEFAULT_KEY_PREFIX;
  if (raw.length > MAX_KEY_PREFIX_LENGTH || !KEY_PREFIX_PATTERN.test(raw)) {
    throw new Error(
      `IRIS_RELAY_KEY_PREFIX must be 1-${MAX_KEY_PREFIX_LENGTH} characters of letters, digits, '_', '-', or ':' segments`,
    );
  }
  return raw;
}

export function createRelayStore(env: NodeJS.ProcessEnv = process.env): RelayStore {
  const kind = (env.IRIS_RELAY_STORE?.trim().toLowerCase() || "upstash") as string;

  if (kind === "memory") {
    if (env.VERCEL_ENV === "production") {
      throw new Error("IRIS_RELAY_STORE=memory is not allowed in production");
    }
    memoryStoreSingleton ??= new MemoryRelayStore();
    return memoryStoreSingleton;
  }

  if (kind !== "upstash") {
    throw new Error("IRIS_RELAY_STORE must be 'upstash' or 'memory'");
  }

  // Vercel Marketplace's Upstash integration may add a custom prefix (for
  // example IRIS_) to the generated KV_REST_API_* variable names.
  const url = firstNonEmpty(env, [
    "IRIS_KV_REST_API_URL",
    "UPSTASH_REDIS_REST_URL",
    "KV_REST_API_URL",
  ]);
  const token = firstNonEmpty(env, [
    "IRIS_KV_REST_API_TOKEN",
    "UPSTASH_REDIS_REST_TOKEN",
    "KV_REST_API_TOKEN",
  ]);
  if (!url || !token) {
    throw new Error(
      "missing Upstash Redis REST credentials (UPSTASH_REDIS_REST_URL / UPSTASH_REDIS_REST_TOKEN, KV_REST_API_URL / KV_REST_API_TOKEN, or IRIS_KV_REST_API_URL / IRIS_KV_REST_API_TOKEN)",
    );
  }
  // Keep each request as one direct command: relay polling is intentionally
  // low-rate and auto-pipelining would only add a JSON pipeline envelope.
  const redis = new Redis({
    url,
    token,
    enableAutoPipelining: false,
    automaticDeserialization: false,
  });
  return new UpstashRelayStore(redis, loadRelayKeyPrefix(env));
}

export function createRelayRuntime(env: NodeJS.ProcessEnv = process.env): RelayRuntime {
  return {
    config: loadRelayConfig(env),
    store: createRelayStore(env),
  };
}
