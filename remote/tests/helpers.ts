export interface JsonRpcMessage {
  jsonrpc?: string;
  id?: number | string;
  method?: string;
  params?: Record<string, unknown>;
  result?: unknown;
  error?: { code?: number; message?: string; data?: unknown };
}

export interface CallToolResultShape {
  content?: Array<{ type: string; text?: string }>;
  structuredContent?: Record<string, unknown>;
  isError?: boolean;
}

export function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export async function readMcpMessages(response: Response): Promise<JsonRpcMessage[]> {
  const text = await response.text();
  if (!text.trim()) return [];

  const contentType = response.headers.get("content-type") ?? "";
  if (!contentType.includes("text/event-stream")) {
    const parsed: unknown = JSON.parse(text);
    return Array.isArray(parsed) ? (parsed as JsonRpcMessage[]) : [parsed as JsonRpcMessage];
  }

  const messages: JsonRpcMessage[] = [];
  for (const block of text.split(/\r?\n\r?\n/)) {
    const dataLines = block
      .split(/\r?\n/)
      .filter((line) => line.startsWith("data:"))
      .map((line) => line.slice(5).trimStart());
    if (dataLines.length === 0) continue;
    const payload = dataLines.join("\n").trim();
    if (!payload) continue;
    try {
      const parsed: unknown = JSON.parse(payload);
      if (Array.isArray(parsed)) messages.push(...(parsed as JsonRpcMessage[]));
      else messages.push(parsed as JsonRpcMessage);
    } catch {
      // Ignore non-JSON SSE payloads (for example keepalive comments or text).
    }
  }
  return messages;
}

export type FetchLike = (input: string | URL | Request, init?: RequestInit) => Promise<Response>;

export function routerFetch(
  router: (request: Request) => Promise<Response>,
): FetchLike {
  return async (input, init) => {
    const request = input instanceof Request ? input : new Request(input, init);
    return router(request);
  };
}

export class McpHttpClient {
  private nextId = 1;
  private protocolVersion = "2025-11-25";

  constructor(
    private readonly url: string,
    private readonly token: string,
    private readonly fetchImpl: FetchLike = fetch,
  ) {}

  private headers(extra: Record<string, string> = {}): HeadersInit {
    return {
      Authorization: `Bearer ${this.token}`,
      "Content-Type": "application/json",
      Accept: "application/json, text/event-stream",
      "MCP-Protocol-Version": this.protocolVersion,
      ...extra,
    };
  }

  async initialize(): Promise<{ protocolVersion?: string; serverInfo?: unknown }> {
    const result = (await this.request("initialize", {
      protocolVersion: "2025-11-25",
      capabilities: {},
      clientInfo: { name: "iris-remote-test", version: "0.3.0" },
    })) as { protocolVersion?: string; serverInfo?: unknown };
    if (result.protocolVersion) this.protocolVersion = result.protocolVersion;
    await this.notify("notifications/initialized");
    return result;
  }

  async request(method: string, params: Record<string, unknown>): Promise<unknown> {
    const id = this.nextId++;
    const response = await this.fetchImpl(this.url, {
      method: "POST",
      headers: this.headers(),
      body: JSON.stringify({ jsonrpc: "2.0", id, method, params }),
    });
    if (!response.ok) {
      const body = await response.text();
      throw new Error(`${method} HTTP ${response.status}: ${body}`);
    }
    const messages = await readMcpMessages(response);
    const match = messages.find((message) => message.id === id);
    if (!match) {
      throw new Error(`${method} returned no response for id ${id}: ${JSON.stringify(messages)}`);
    }
    if (match.error) {
      throw new Error(`${method} JSON-RPC error ${match.error.code}: ${match.error.message}`);
    }
    return match.result;
  }

  async notify(method: string, params?: Record<string, unknown>): Promise<void> {
    const message: Record<string, unknown> = { jsonrpc: "2.0", method };
    if (params) message.params = params;
    const response = await this.fetchImpl(this.url, {
      method: "POST",
      headers: this.headers(),
      body: JSON.stringify(message),
    });
    if (!response.ok) {
      const body = await response.text();
      throw new Error(`${method} HTTP ${response.status}: ${body}`);
    }
    // Drain body (202 notifications are empty).
    await response.arrayBuffer();
  }

  async listTools(): Promise<Array<{ name: string; title?: string; description?: string }>> {
    const result = (await this.request("tools/list", {})) as {
      tools: Array<{ name: string; title?: string; description?: string }>;
    };
    return result.tools;
  }

  async callTool(name: string, args: Record<string, unknown> = {}): Promise<CallToolResultShape> {
    return (await this.request("tools/call", { name, arguments: args })) as CallToolResultShape;
  }

  async callToolStructured(
    name: string,
    args: Record<string, unknown> = {},
  ): Promise<Record<string, unknown>> {
    const result = await this.callTool(name, args);
    if (result.isError) {
      throw new Error(`tool ${name} returned error: ${JSON.stringify(result)}`);
    }
    if (!result.structuredContent) {
      throw new Error(`tool ${name} returned no structuredContent: ${JSON.stringify(result)}`);
    }
    return result.structuredContent;
  }
}
