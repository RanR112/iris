import assert from "node:assert/strict";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { once } from "node:events";
import { createServer, type Server } from "node:http";
import net from "node:net";
import { test } from "node:test";
import { Redis } from "@upstash/redis";
import { UpstashRelayStore } from "../lib/store.js";
import { sleep } from "./helpers.js";

/**
 * Production uses Upstash Redis over HTTP. This test runs the same Lua scripts
 * through @upstash/redis against a local Redis server via a tiny RESP-to-REST
 * test shim, so no Upstash account is required. Skipped when `redis-server` is
 * not installed (set IRIS_TEST_REDIS_SERVER to override the binary).
 */
const redisBinary = process.env.IRIS_TEST_REDIS_SERVER ?? "redis-server";
const redisAvailable = spawnSync(redisBinary, ["--version"], { stdio: "ignore" }).status === 0;

class RespError extends Error {}

function encodeResp(args: string[]): Buffer {
  const chunks: Buffer[] = [Buffer.from(`*${args.length}\r\n`, "utf8")];
  for (const arg of args) {
    const bytes = Buffer.from(arg, "utf8");
    chunks.push(Buffer.from(`$${bytes.length}\r\n`, "utf8"), bytes, Buffer.from("\r\n"));
  }
  return Buffer.concat(chunks);
}

function findCrlf(buffer: Buffer, from: number): number {
  for (let i = from; i + 1 < buffer.length; i++) {
    if (buffer[i] === 13 && buffer[i + 1] === 10) return i;
  }
  return -1;
}

function tryParseResp(
  buffer: Buffer,
  offset = 0,
): { value: unknown; next: number } | null {
  if (offset >= buffer.length) return null;
  const kind = String.fromCharCode(buffer[offset]);
  if (kind === "$" || kind === "*") {
    const lineEnd = findCrlf(buffer, offset + 1);
    if (lineEnd < 0) return null;
    const header = buffer.subarray(offset + 1, lineEnd).toString("utf8");
    const size = Number.parseInt(header, 10);
    if (!Number.isFinite(size)) throw new Error(`invalid RESP header: ${header}`);
    if (size < 0) return { value: null, next: lineEnd + 2 };

    if (kind === "$") {
      const start = lineEnd + 2;
      const end = start + size;
      if (buffer.length < end + 2) return null;
      return { value: buffer.subarray(start, end).toString("utf8"), next: end + 2 };
    }

    let cursor = lineEnd + 2;
    const items: unknown[] = [];
    for (let i = 0; i < size; i++) {
      const parsed = tryParseResp(buffer, cursor);
      if (!parsed) return null;
      items.push(parsed.value);
      cursor = parsed.next;
    }
    return { value: items, next: cursor };
  }

  const lineEnd = findCrlf(buffer, offset + 1);
  if (lineEnd < 0) return null;
  const line = buffer.subarray(offset + 1, lineEnd).toString("utf8");
  const next = lineEnd + 2;
  switch (kind) {
    case "+":
      return { value: line, next };
    case "-":
      throw new RespError(line);
    case ":":
      return { value: Number.parseInt(line, 10), next };
    default:
      throw new Error(`unsupported RESP kind: ${kind}`);
  }
}

async function sendRedisCommand(port: number, args: string[]): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const socket = net.createConnection({ host: "127.0.0.1", port });
    let buffer: Buffer = Buffer.alloc(0);
    const timer = setTimeout(() => {
      socket.destroy();
      reject(new Error("local Redis command timed out"));
    }, 5000);

    const fail = (error: Error) => {
      clearTimeout(timer);
      socket.destroy();
      reject(error);
    };

    socket.once("connect", () => socket.write(encodeResp(args)));
    socket.once("error", fail);
    socket.on("data", (chunk) => {
      buffer = Buffer.concat([buffer, typeof chunk === "string" ? Buffer.from(chunk) : chunk]);
      try {
        const parsed = tryParseResp(buffer);
        if (!parsed) return;
        clearTimeout(timer);
        socket.destroy();
        resolve(parsed.value);
      } catch (error) {
        fail(error instanceof Error ? error : new Error(String(error)));
      }
    });
  });
}

async function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      const port = address && typeof address === "object" ? address.port : 0;
      server.close(() => resolve(port));
    });
  });
}

async function waitForPort(port: number, timeoutMs = 5000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const connected = await new Promise<boolean>((resolve) => {
      const socket = net.connect({ host: "127.0.0.1", port });
      socket.once("connect", () => {
        socket.destroy();
        resolve(true);
      });
      socket.once("error", () => resolve(false));
    });
    if (connected) return;
    await sleep(50);
  }
  throw new Error(`port ${port} did not open in time`);
}

test(
  "UpstashRelayStore Lua scripts work against Redis through the REST client",
  {
    skip: redisAvailable
      ? false
      : `${redisBinary} not found; skipping local Upstash adapter test`,
    timeout: 30_000,
  },
  async () => {
    const redisPort = await freePort();
    const redisProcess: ChildProcess = spawn(
      redisBinary,
      [
        "--port",
        String(redisPort),
        "--bind",
        "127.0.0.1",
        "--save",
        "",
        "--appendonly",
        "no",
      ],
      { stdio: ["ignore", "ignore", "pipe"], windowsHide: true },
    );
    let redisStderr = "";
    redisProcess.stderr?.on("data", (chunk) => {
      redisStderr = (redisStderr + chunk.toString("utf8")).slice(-4000);
    });

    const REST_TOKEN = "local-upstash-test-token";
    const shim: Server = createServer(async (req, res) => {
      const reply = (status: number, body: unknown) => {
        res.statusCode = status;
        res.setHeader("Content-Type", "application/json");
        res.end(JSON.stringify(body));
      };
      try {
        if (req.headers.authorization !== `Bearer ${REST_TOKEN}`) {
          reply(401, { error: "unauthorized" });
          return;
        }
        if (req.method !== "POST") {
          reply(405, { error: "method not allowed" });
          return;
        }
        const chunks: Buffer[] = [];
        for await (const chunk of req) chunks.push(Buffer.from(chunk));
        const command: unknown = JSON.parse(Buffer.concat(chunks).toString("utf8"));
        if (
          !Array.isArray(command) ||
          !command.every((part) => typeof part === "string" || typeof part === "number")
        ) {
          reply(400, { error: "invalid command" });
          return;
        }
        const result = await sendRedisCommand(redisPort, command.map(String));
        reply(200, { result });
      } catch (error) {
        if (error instanceof RespError) {
          reply(400, { error: error.message });
        } else {
          reply(500, { error: error instanceof Error ? error.message : String(error) });
        }
      }
    });

    try {
      await waitForPort(redisPort);
      await new Promise<void>((resolveListen) => shim.listen(0, "127.0.0.1", resolveListen));
      const shimAddress = shim.address();
      assert.ok(shimAddress && typeof shimAddress === "object");

      const redis = new Redis({
        url: `http://127.0.0.1:${shimAddress.port}`,
        token: REST_TOKEN,
        enableAutoPipelining: false,
        automaticDeserialization: false,
      });
      const prefix = `iris:test:relay:${Date.now()}:${Math.random().toString(36).slice(2)}`;
      const store = new UpstashRelayStore(redis, prefix);
      assert.equal(store.kind, "upstash");

      const job = {
        id: "job-00000001",
        tool: "get_messages",
        arguments: { conversation_id: "conv-1", limit: 2 },
        createdAt: 1000,
        expiresAt: 100_000,
      };

      // No heartbeat yet: fail fast instead of queueing.
      assert.equal(
        await store.enqueue(job, { requestTtlSec: 180, workerTtlMs: 60_000 }, 1000),
        "offline",
      );

      // Claim with an empty queue still records the worker heartbeat.
      assert.equal(
        await store.claim({ claimMs: 30_000, workerTtlMs: 60_000 }, 1000),
        null,
      );
      assert.equal(
        await store.enqueue(job, { requestTtlSec: 180, workerTtlMs: 60_000 }, 1100),
        "ok",
      );

      // A second prefix in the same Redis database is fully isolated.
      const otherStore = new UpstashRelayStore(redis, `${prefix}:other`);
      assert.equal(
        await otherStore.enqueue(job, { requestTtlSec: 180, workerTtlMs: 60_000 }, 1100),
        "offline",
      );
      assert.equal(
        await otherStore.claim({ claimMs: 30_000, workerTtlMs: 60_000 }, 1100),
        null,
      );
      assert.deepEqual(
        await store.claim({ claimMs: 30_000, workerTtlMs: 60_000 }, 1200),
        job,
      );
      assert.equal(
        await store.claim({ claimMs: 30_000, workerTtlMs: 60_000 }, 1200),
        null,
      );
      await store.complete(job.id, { ok: true, result: { isolated: false } }, 60);
      await store.takeResult(job.id);

      // Put the job back for the main flow below.
      assert.equal(
        await store.enqueue(job, { requestTtlSec: 180, workerTtlMs: 60_000 }, 1100),
        "ok",
      );
      const claimed = await store.claim({ claimMs: 30_000, workerTtlMs: 60_000 }, 1200);
      assert.deepEqual(claimed, job);
      assert.equal(
        await store.claim({ claimMs: 30_000, workerTtlMs: 60_000 }, 1300),
        null,
      );

      // Claim deadline 1200 + 30000 = 31200; at 31300 the job is requeued.
      const reclaimed = await store.claim(
        { claimMs: 30_000, workerTtlMs: 60_000 },
        31_300,
      );
      assert.deepEqual(reclaimed, job);

      const successResult = {
        ok: true,
        result: { conversation_id: "conv-1", messages: [{ role: "assistant", content: "ok" }] },
      };
      await store.complete(job.id, successResult, 60);
      assert.deepEqual(await store.takeResult(job.id), successResult);
      assert.equal(await store.takeResult(job.id), null);

      await store.complete(job.id, { ok: false, error: "tidak diizinkan" }, 60);
      assert.deepEqual(await store.takeResult(job.id), {
        ok: false,
        error: "tidak diizinkan",
      });

      // Expired jobs are pruned and never claimed.
      const expired = { ...job, id: "job-00000002", expiresAt: 5000 };
      assert.equal(
        await store.enqueue(expired, { requestTtlSec: 180, workerTtlMs: 60_000 }, 4000),
        "ok",
      );
      assert.equal(
        await store.claim({ claimMs: 30_000, workerTtlMs: 60_000 }, 6000),
        null,
      );

      // The worker heartbeat uses real Redis key expiry (PX workerTtlMs).
      await store.claim({ claimMs: 30_000, workerTtlMs: 100 }, 7000);
      await sleep(300);
      assert.equal(
        await store.enqueue(job, { requestTtlSec: 180, workerTtlMs: 60_000 }, 7100),
        "offline",
      );
      assert.ok(
        !redisStderr.includes("ERR") && !redisStderr.includes("FATAL"),
        `redis errors: ${redisStderr}`,
      );
    } finally {
      if (redisProcess.exitCode === null) {
        redisProcess.kill();
        await Promise.race([once(redisProcess, "exit"), sleep(2000)]);
      }
      shim.closeAllConnections();
      await new Promise<void>((resolveClose) => shim.close(() => resolveClose()));
    }
  },
);
