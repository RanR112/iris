import { createHmac, timingSafeEqual } from "node:crypto";

export const IRIS_IDENTITY_FIELD = "_iris_identity";
const SIGNATURE_VERSION = "iris-claude-identity:v1";
const MAX_CLOCK_SKEW_SEC = 300;
const ACCOUNT_PATTERN = /^claude-[1-4]$/;
const SIGNATURE_PATTERN = /^[0-9a-f]{64}$/;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export type IdentityVerification =
  | { ok: true; args: Record<string, unknown>; claudeAccount?: string }
  | { ok: false; error: string };

export function identitySignature(
  secret: string,
  accountId: string,
  issuedAt: number,
): Buffer {
  return createHmac("sha256", secret)
    .update(`${SIGNATURE_VERSION}\n${accountId}\n${issuedAt}`)
    .digest();
}

/**
 * Verify and strip the identity envelope that Multi-MCP Gateway adds to Iris
 * calls from a per-account connector URL. Unsigned or malformed envelopes are
 * rejected; a request with no envelope keeps the normal behavior for other
 * clients and providers.
 */
export function verifyIrisIdentity(
  args: Record<string, unknown>,
  secret: string | undefined,
  nowMs: number = Date.now(),
): IdentityVerification {
  const cleaned = { ...args };
  const raw = cleaned[IRIS_IDENTITY_FIELD];
  delete cleaned[IRIS_IDENTITY_FIELD];
  if (raw === undefined) {
    return { ok: true, args: cleaned };
  }
  if (!secret) {
    return { ok: false, error: "gateway identity secret is not configured" };
  }
  if (!isRecord(raw)) {
    return { ok: false, error: "invalid gateway identity envelope" };
  }
  const accountId = raw.account_id;
  const issuedAt = raw.issued_at;
  const signature = raw.signature;
  if (typeof accountId !== "string" || !ACCOUNT_PATTERN.test(accountId)) {
    return { ok: false, error: "invalid Claude account identity" };
  }
  if (
    typeof issuedAt !== "number" ||
    !Number.isSafeInteger(issuedAt) ||
    Math.abs(nowMs / 1000 - issuedAt) > MAX_CLOCK_SKEW_SEC
  ) {
    return { ok: false, error: "gateway identity envelope is expired or invalid" };
  }
  if (typeof signature !== "string" || !SIGNATURE_PATTERN.test(signature)) {
    return { ok: false, error: "invalid gateway identity signature" };
  }
  const expected = identitySignature(secret, accountId, issuedAt);
  const presented = Buffer.from(signature, "hex");
  if (presented.length !== expected.length || !timingSafeEqual(expected, presented)) {
    return { ok: false, error: "invalid gateway identity signature" };
  }
  return { ok: true, args: cleaned, claudeAccount: accountId };
}
