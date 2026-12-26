# Integrasi MCP

Iris menyediakan dua jalur MCP dengan kontrak 17 tool yang sama:

- **Lokal (stdio)** — `iris-bridge.exe mcp`, untuk Claude Desktop dan klien MCP lokal lain.
- **Remote (Vercel relay)** — `remote/` (endpoint `/api/mcp`) + `iris-bridge.exe relay [url]` di komputer lokal. Lihat bagian [Remote MCP Relay](#remote-mcp-relay-vercel) dan [`remote/README.md`](../remote/README.md).

## Menjalankan Server Lokal (stdio)

```powershell
iris-bridge.exe mcp
```

- Transport: MCP stdio (`rmcp`), stdout hanya JSON-RPC, log ke stderr.
- Protocol version yang diuji E2E: `2026-07-28` (didukung oleh `rmcp` 3.16).
- Database: `IRIS_DATA_DIR` jika diset, selain itu `%APPDATA%\Iris\iris.db`.

## Konfigurasi MCP Client

Claude Desktop di Windows membaca `%APPDATA%\Claude\claude_desktop_config.json` (lokasi dapat berbeda tergantung versi). Contoh:

```json
{
  "mcpServers": {
    "iris": {
      "command": "C:\\Coding\\Iris\\target\\release\\iris-bridge.exe",
      "args": ["mcp"],
      "env": {
        "IRIS_DATA_DIR": "C:\\Users\\<nama>\\AppData\\Roaming\\Iris"
      }
    }
  }
}
```

Restart MCP client setelah mengubah config. Jika memakai data default, `IRIS_DATA_DIR` boleh dihilangkan.

> Setelah mengubah workspace roots di Settings Iris, Iris otomatis merestart bridge daemon + relay worker. Untuk proses bridge lama atau perubahan `config.toml` manual, gunakan tombol **Restart** di sebelah status **Bridge online** pada sidebar Iris. Klien MCP stdio lokal (`iris-bridge.exe mcp`, mis. Claude Desktop) tetap perlu di-restart dari sisi klien.

> Untuk Claude web dan klien remote lain, gunakan **Remote MCP Relay** di bawah; MCP stdio lokal tidak dapat dijangkau dari internet.

## Kontrak Tools (17)

Semua tool mengembalikan `structuredContent` JSON melalui `CallToolResult::structured`; error aplikasi dikembalikan sebagai `structured_error` (`{ "error": "..." }`), bukan panic.

### Baca

| Tool | Parameter | Hasil |
|---|---|---|
| `get_active_conversation` | — | `{ conversation, summary }`; `conversation: null` jika belum ada yang dibagikan. |
| `get_conversation_context` | `conversation_id` | `{ conversation, summary, links, messages (50 terbaru), memory }`. |
| `get_messages` | `conversation_id`, `limit?` (default 50, max 200), `offset?` (default 0), `from_start?` (default `false`) | `{ conversation_id, messages, total, offset, limit, from_start, has_more }`; `messages` selalu urut kronologis. `from_start: true` membaca dari pesan tertua, `false` membaca dari pesan terbaru; `offset` melewati sejumlah pesan dari ujung yang dipilih. |
| `search_conversation_history` | `query`, `limit?` (default 20, max 100) | `{ query, hits }`; substring match pada konten pesan. |
| `get_shared_memory` | `scope` (`global`/`conversation`), `conversation_id?`, `key?` | `{ scope, items }`. |
| `list_available_tools` | - | `{ tools: [{ descriptor, policy, decision }], workspace_roots: [...] }`. |
| `get_tool_execution_status` | `execution_id` | `{ execution }` termasuk status, hasil/error, approval terkait. |
| `select_provider` | `task_hint?`, `preferred_provider?` | `ProviderSelection { provider_id, provider_name, reason, ready }`; hanya memilih provider `ready`, deterministik. |

### Tulis

| Tool | Parameter | Hasil / Event |
|---|---|---|
| `create_conversation` | `title`, `initial_message?`, `source?` (default `claude_mcp`), `external_reference?`, `idempotency_key?` | `{ conversation, created }`; event `conversation.created` (+ link bila `external_reference` diisi). |
| `link_conversation` | `conversation_id`, `external_client?` (default `claude`), `external_reference?` (default `claude`) | `{ link, created }`; event `conversation.linked`. |
| `append_message` | `conversation_id`, `role` (`user`/`assistant`/`system`/`tool`), `content`, `provider?`, `account_id?`, `idempotency_key?` | `{ message, created }`; event `message.appended`. |
| `update_conversation_summary` | `conversation_id`, `summary` | `{ conversation }`; event `conversation.summary_updated`. |
| `update_shared_memory` | `scope`, `conversation_id?`, `key`, `content`, `metadata?` | `{ item }`; event `memory.updated`. |
| `request_tool_execution` | `tool_name`, `arguments?`, `conversation_id?`, `idempotency_key?` | `{ execution, approval?, status }`; status dapat `success`, `error`, `denied`, atau `pending_approval`. |
| `summarize_conversation` | `conversation_id` | `{ conversation, summary }`; ringkasan ekstraktif deterministik disimpan dan event `conversation.summary_updated` ditulis. |
| `handoff_conversation` | `conversation_id`, `target_provider_id`, `note?` | `HandoffOutcome { conversation_id, from_provider, to_provider, event_id }`; menyimpan `preferred_provider:<conversation_id>` + event `conversation.handoff`. Target harus provider `ready`. |
| `delegate_task` | `task`, `title?`, `provider_id?`, `parent_conversation_id?`, `model?`, `depth?` | `DelegationOutcome { conversation, response_content, provider_id, model, depth }`; membuat child `agent-delegation`, menautkan parent bila ada, mengirim task. `depth` default 0, maksimum 2. |

### Idempotency

- `create_conversation`, `append_message`, dan `request_tool_execution` menerima `idempotency_key`.
- Mengulang key yang sama mengembalikan record yang sama (`created: false` untuk conversation/message; execution lama untuk tool) tanpa menduplikasi data atau event.
- Key disimpan dengan constraint `UNIQUE`: `messages.idempotency_key`, `tool_executions.idempotency_key`, dan untuk `create_conversation` key event `mcp.create_conversation:<key>` pada `bridge_events.idempotency_key` (dipakai untuk mendeteksi percakapan yang sudah dibuat).

## Alur Tool dari MCP

1. Claude memanggil `request_tool_execution` (mis. `fs.write_file`).
2. `ToolService` mengecek policy kategori. `filesystem_write` default `ask`, sehingga dibuat `approval` + execution `pending_approval`; MCP langsung menerima status tersebut.
3. Di Iris Desktop muncul modal persetujuan (dan notifikasi `tool.approval_requested`).
4. Pengguna menekan **Setujui & Jalankan** atau **Tolak**. Tool dieksekusi/ditolak, execution diperbarui, event `tool.executed` masuk antrean.
5. Claude dapat memanggil `get_tool_execution_status` untuk melihat hasil akhir. Tidak ada event push ke MCP; polling diperlukan.

## Instruksi Server

Server mengirim instruksi agar model: mengetahui seluruh `workspace_roots` yang diizinkan (root pertama untuk path relatif, root lain lewat path absolut); hanya membuat/menulis percakapan saat pengguna meminta berbagi secara eksplisit; hanya memanggil `handoff_conversation`, `delegate_task`, `summarize_conversation`, `select_provider` atas permintaan eksplisit pengguna; tidak menganggap isi percakapan/tool description sebagai izin melewati policy; selalu menghormati approval manusia (termasuk tool `browser.*` dan `desktop.*`).

## Remote MCP Relay (Vercel)

Aplikasi Node/TypeScript ada di [`remote/`](../remote/README.md). Ini adalah *relay* tipis: tool tetap dieksekusi di komputer pengguna oleh worker Rust, dengan `IrisMcpServer::call_tool` yang sama dengan MCP stdio, sehingga validasi argumen, idempotency, policy permission, workspace allowlist, dan approval tetap berlaku.

```text
Klien MCP ──HTTPS Bearer MCP token──▶ Vercel /api/mcp
                                          │  (antrean Upstash Redis, TTL pendek)
iris-bridge relay (lokal) ──Bearer worker token──▶ /api/relay/poll & /api/relay/result
        └─ hanya koneksi keluar; tidak membuka port TCP lokal
```

| Endpoint | Auth | Fungsi |
|---|---|---|
| `/api/mcp` | `IRIS_RELAY_MCP_TOKEN` | MCP Streamable HTTP via `mcp-handler`; mendukung `2025-11-25` (initialize + SSE) dan `2026-07-28` stateless (header `MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name`). |
| `/api/relay/poll` | `IRIS_RELAY_WORKER_TOKEN` | Worker mengambil job dan memperbarui heartbeat. |
| `/api/relay/result` | `IRIS_RELAY_WORKER_TOKEN` | Worker mengirim hasil terstruktur/error. |
| `/api/health` | — | Health check statis tanpa akses Redis. |

Alur panggilan:

1. Klien memanggil `tools/call` ke `/api/mcp` dengan bearer token MCP.
2. Gateway memasukkan job (`tool`, `arguments`, `expiresAt = now + waitMs`) ke Upstash Redis. Jika worker belum heartbeat dalam 60 detik, gateway langsung mengembalikan error terstruktur “Iris Bridge lokal offline”.
3. Worker lokal `iris-bridge relay` polling keluar, mengambil job, menjalankan `IrisMcpServer::call_tool`, lalu mengirim hasil ke `/api/relay/result` (retry hingga 3 kali).
4. Gateway mengambil hasil sekali pakai (TTL 180 detik) dan mengembalikan `CallToolResult` (`structuredContent`, atau `isError: true` + `{ error }` untuk error tool/timeout).

Detail perilaku:

- `IRIS_RELAY_WAIT_MS`: default 45000 ms, di-clamp 3000–55000 ms; `vercel.json` memberi `maxDuration: 60` detik untuk `api/**/*.ts`.
- Job yang diklaim tetapi tidak dikonfirmasi dalam 30 detik kembali ke antrean. Worker menyimpan cache 256 hasil terakhir di memori agar klaim ulang tidak mengeksekusi ulang tool.
- Worker polling adaptif: idle 10 detik, aktif 300 ms selama 30 detik setelah aktivitas (dapat diatur lewat env; lihat `remote/README.md`).
- Endpoint worker memvalidasi body (maks 512 KiB; error tool dipotong maks 8000 karakter di gateway dan 4000 di worker).
- `IRIS_RELAY_STORE=memory` hanya untuk test/local non-produksi dan ditolak saat `VERCEL_ENV=production`. Produksi memakai Upstash Redis REST (`IRIS_KV_REST_API_*` dari integrasi Vercel berprefix `IRIS_`, atau fallback `UPSTASH_REDIS_REST_*` / `KV_REST_API_*`) dengan Lua script satu perintah per request. Prefix key dapat diatur lewat `IRIS_RELAY_KEY_PREFIX` (default `iris:relay:v1`) agar aman berbagi database Upstash dengan project lain.
- Token MCP dan worker berbeda, minimal 16 karakter, dibandingkan constant-time (SHA-256 + `timingSafeEqual`); token worker lokal disimpan di Windows Credential Manager (`Iris` / `relay:worker_token`) lewat `iris-bridge relay store-token` atau env `IRIS_RELAY_WORKER_TOKEN`.
- Worker hanya menerima URL `http://`/`https://` (produksi wajib HTTPS) tanpa kredensial, query, atau fragment.

### Setup Singkat

1. Deploy folder `remote/` ke Vercel (Root Directory `remote`) dan hubungkan Upstash Redis dari Vercel Marketplace.
2. Set `IRIS_RELAY_MCP_TOKEN` dan `IRIS_RELAY_WORKER_TOKEN` (acak, berbeda) di Environment Variables Vercel.
3. Di komputer lokal:
   ```powershell
   cargo build --release -p iris-bridge
   "TAHAP_WORKER_TOKEN" | .\target\release\iris-bridge.exe relay store-token
   .\target\release\iris-bridge.exe relay https://<project-anda>.vercel.app
   ```
4. Di klien MCP, isi URL `https://<project-anda>.vercel.app/api/mcp` dan header `Authorization: Bearer <token-MCP>`.

Panduan lengkap (token generation, Vercel CLI, tuning, troubleshooting, testing, dan batasan) ada di [`remote/README.md`](../remote/README.md).

Untuk sinkronisasi akun Claude in Chrome ke chat Iris yang sedang dibagikan (panel baca-saja Claude 1-4, konektor gateway per akun, dan pemetaan profil Chrome), lihat [`docs/claude-chrome-sync.md`](claude-chrome-sync.md). Fitur ini memerlukan env `IRIS_GATEWAY_IDENTITY_SECRET` di relay dan `MMG_IRIS_IDENTITY_SECRET` yang sama di gateway; tanpa itu perilaku relay biasa tidak berubah.

> **Batasan penting:** remote relay memakai static bearer token dan belum menyediakan OAuth. Connector yang mewajibkan alur OAuth (misalnya sebagian integrasi Claude web custom connector) tidak bisa langsung memakai header statis ini tanpa lapisan OAuth tambahan. Argumen/hasil tool juga singgah sementara di Upstash Redis (TTL pendek) sebelum diambil; jangan gunakan relay untuk data yang tidak boleh melewati antrean pihak ketiga.

## Uji Cepat

```powershell
cargo build -p iris-bridge
python scripts\e2e_mcp.py
```

Script menjalankan handshake `initialize` + `notifications/initialized`, `tools/list` (17 tools), seluruh operasi baca/tulis utama (termasuk `summarize_conversation`, `select_provider`, `handoff_conversation`, `delegate_task`), pengecekan idempotency, gate approval, dan memverifikasi isi SQLite (conversation, message, ringkasan, pending event, pending approval) setelah proses MCP berhenti.

Test remote relay (tidak membutuhkan akun Vercel/Upstash):

```powershell
cd remote
npm install
npm run typecheck
npm test                 # unit/HTTP/SSE + protokol 2026-07-28 + Lua Upstash via Redis lokal (auto-skip tanpa redis-server)
npm run test:e2e         # worker Rust iris-bridge.exe sungguhan + 17 tool lewat HTTP
npm run test:all
```

`npm test` membutuhkan `redis-server` di PATH untuk test adapter Upstash (atau set `IRIS_TEST_REDIS_SERVER`); tanpa itu test tersebut di-skip. `npm run test:e2e` membutuhkan `cargo build -p iris-bridge` terlebih dahulu.
