import { createRelayRuntime, type RelayRuntime } from "./config.js";
import type { RouteHandler } from "./api.js";

/**
 * Wraps a route with lazy environment loading so a missing Vercel environment
 * variable yields a controlled 500 response instead of a module-load crash.
 */
export function vercelRoute(handler: RouteHandler) {
  return {
    async fetch(request: Request): Promise<Response> {
      let runtime: RelayRuntime;
      try {
        runtime = createRelayRuntime();
      } catch (error) {
        console.error(
          "iris-remote configuration error:",
          error instanceof Error ? error.message : String(error),
        );
        return Response.json({ error: "relay_misconfigured" }, { status: 500 });
      }

      try {
        return await handler(request, runtime);
      } catch (error) {
        console.error(
          "iris-remote request failed:",
          error instanceof Error ? error.message : String(error),
        );
        return Response.json({ error: "internal_error" }, { status: 500 });
      }
    },
  };
}
