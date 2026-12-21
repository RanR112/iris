import { createHash, timingSafeEqual } from "node:crypto";

const BEARER_PATTERN = /^Bearer\s+(.+)$/i;

export function extractBearerToken(request: Request): string | null {
  const header = request.headers.get("authorization");
  if (!header) return null;
  const match = BEARER_PATTERN.exec(header.trim());
  if (!match) return null;
  const token = match[1]?.trim();
  return token ? token : null;
}

/** Constant-time token comparison using fixed-length SHA-256 digests. */
export function tokensMatch(provided: string, expected: string): boolean {
  const providedDigest = createHash("sha256").update(provided, "utf8").digest();
  const expectedDigest = createHash("sha256").update(expected, "utf8").digest();
  return timingSafeEqual(providedDigest, expectedDigest);
}

export function isAuthorized(request: Request, expectedToken: string): boolean {
  const token = extractBearerToken(request);
  return token !== null && tokensMatch(token, expectedToken);
}

export function unauthorizedResponse(realm: string): Response {
  return Response.json(
    { error: "unauthorized" },
    {
      status: 401,
      headers: {
        "WWW-Authenticate": `Bearer realm="${realm}", error="invalid_token"`,
        "Cache-Control": "no-store",
      },
    },
  );
}
