# Arsitektur Iris

Iris adalah workspace Cargo dengan 13 crate. Semua komponen berbagi satu database SQLite lokal; komunikasi UI ↔ Bridge daemon lewat Windows named pipe, sedangkan MCP client berkomunikasi lewat stdio JSON-RPC.

## Diagram Komponen

```text
+--------------------+        +---------------------------+
|  Claude Desktop /  |  MCP   |  iris-bridge mcp          |
|  MCP client        | stdio  |  (iris-mcp, rmcp)         |
+--------------------+------->+-------------+-------------+
                                             |
+--------------------+   named pipe         v
| iris-bridge daemon |<----------+   +--------------+
| (status/events/    |           |   |  iris-core   |
|  approvals)        |           +---|  facade      |
+--------------------+               +------+-------+
                                             |
+--------------------+   egui/eframe         |
| iris-desktop       |----------------------+
| (iris-ui)          |
+--------------------+                      |
                                            v
                    +-------------------------------------------+
                    | iris-orchestrator                         |
                    | ConversationService | ContextBuilder |    |
                    | ToolService (permission + approval) |      |
                    | Event pipeline                            |
                    +------+-------------+-------------+--------+
                           |             |             |
                           v             v             v
                    +-----------+ +-----------+ +---------------+
                    | iris-     | | iris-     | | iris-tools    |
                    | memory    | | providers | | (9 built-in)  |
                    +-----+-----+ +-----+-----+ +-------+-------+
                          |             |               |
                          +-------------+-------+-------+
                                        v
                               +-----------------+
                               | iris-database   |
                               | SQLite WAL      |
                               +-----------------+
                                        ^
                                        |
                               +-----------------+
                               | iris-permissions|
                               | policy + bounds |
                               +-----------------+
```

## Peta Crate

| Crate | Tanggung jawab |
|---|---|
| `iris-common` | Tipe domain (`Conversation`, `Message`, `BridgeEvent`, `Approval`, `ToolExecution`, `MemoryItem`, provider), konfigurasi TOML, resolusi paths (`IRIS_DATA_DIR` / `%APPDATA%\Iris`), ID. |
| `iris-database` | Koneksi SQLite (WAL, busy timeout), migrasi `0001_init.sql` + `0002_provider_usage.sql`, repository per area (conversations, messages, events, tools, memory, approvals, providers, usage, settings). |
| `iris-memory` | CRUD shared memory global/conversation dengan unique key dan metadata JSON. |
| `iris-permissions` | `PermissionManager`: mapping kategori tool → `PermissionAction`, validasi path dalam root workspace, penolakan `..`, canonicalize ancestor, symlink escape check. |
| `iris-providers` | Trait `ProviderAdapter` + registry; implementasi `iris-echo`, `opencode` CLI, `codex` CLI, `openai-compatible` HTTP, `google-gemini` HTTP; normalisasi error & usage. |
| `iris-tools` | Trait `Tool`, registry, 9 tool lokal dengan validasi argumen, batas ukuran output, timeout PowerShell. |
| `iris-orchestrator` | `ConversationService` (create/append/list/search/summary/context), `ContextBuilder`, `ToolService` (idempotency, permission decision, approval, eksekusi, event), event pipeline. |
| `iris-core` | Facade aplikasi: memegang config, paths, DB, memory, conversations, context, providers, tools, credential store; dipakai UI/MCP/Bridge; `apply_config`, `provider_reports`, simpan/hapus kredensial, pencatatan usage. |
| `iris-mcp` | MCP server stdio berbasis `rmcp` dengan 13 tool dan instruksi server. |
| `iris-platform` | Windows named pipe server/client (`\\.\pipe\<name>`), registry autostart `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\IrisBridge`, dan `CredentialStore` (Windows Credential Manager via `keyring`). |
| `iris-bridge` | Binary CLI: `mcp`, `daemon`/`run`, `autostart enable|disable|status`. |
| `iris-ui` | Komponen egui: tema gelap, layout sidebar/topbar/chat/tools/settings, modal approval, polling background. |
| `iris-desktop` | Launcher eframe (`iris-desktop.exe`). |

## Alur Chat

1. UI memanggil `IrisCore::send_message` di task Tokio background (runtime dimiliki `IrisApp`).
2. Core menyimpan pesan user via `ConversationService::append_message`, membangun context dari riwayat + summary + shared memory, memanggil `ProviderAdapter::send`.
3. Pesan assistant disimpan dan event `message.appended` (jika relevan) masuk antrean; UI me-refresh daftar percakapan/pesan.
4. Provider gagal → pesan user tetap tersimpan, error ditampilkan di UI.

## Permission & Approval Pipeline

`IrisCore::request_tool_execution_idempotent` → `ToolService`:

```text
request(tool, args, idempotency_key)
  ├─ idempotency_key sudah ada? → kembalikan execution lama
  ├─ tool tidak dikenal? → error
  ├─ PermissionManager::evaluate(category)
  │     ├─ Deny  → catat execution status=denied + event tool.executed → selesai
  │     ├─ Ask   → buat approval pending + execution pending_approval
  │     │           (event tool.requested) → UI modal Approve/Deny
  │     │           Approve → eksekusi tool → status success/error
  │     │           Deny    → execution rejected + event tool.executed
  │     └─ Allow → eksekusi tool langsung → status success/error
  └─ Validasi workspace dilakukan lagi di dalam tool sebelum IO/command
```

Semua path tool harus lolos `PermissionManager::validate_path`: path relatif di-resolve ke root pertama, komponen `..` di input ditolak, path yang ada di-canonicalize, ancestor terdekat di-canonicalize untuk path tulis baru, dan hasil akhir harus `starts_with` root yang diizinkan.

## Event Queue Persisten

Tabel `bridge_events`:

- Kolom: `id`, `event_type`, `conversation_id`, `payload` JSON, `status` (`pending`/`processing`/`completed`/`failed`), `idempotency_key` unik, `attempts`, `last_error`, `created_at`, `processed_at`.
- Event yang dibuat antara lain: `conversation.created`, `conversation.linked`, `conversation.summary_updated`, `message.appended`, `memory.updated`, `tool.approval_requested`, `tool.executed`.
- Alur konsumsi UI: `claim_pending_events(limit)` → set `processing` → tampilkan notifikasi/refresh → `complete_event` (atau `fail_event`).
- Recovery: saat start, event `processing` yang tertinggal (crash) dikembalikan ke `pending`.
- Event dari MCP tetap tersimpan ketika UI tertutup; UI akan mengambilnya saat dibuka. Idempotency key mencegah duplikasi saat retry.

## Bridge Daemon & Named Pipe

- `iris-bridge daemon` menjalankan `iris_platform::serve_pipe` pada `\\.\pipe\<bridge.pipe_name>` (default `iris_bridge`).
- Protokol: satu baris JSON per request, satu baris JSON response per koneksi.
- Perintah: `ping` (version + pong), `status` (service, data dir, jumlah conversation/provider/approval/event), `events` (limit), `approvals` (pending).
- Autostart: `set_autostart(exe, "daemon", true)` menulis string nilai di `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\IrisBridge`; `autostart_enabled()` memeriksa keberadaan nilai tersebut.
- UI melakukan ping periodik (5 detik) diluar thread UI agar tampilan tetap responsif.

## Provider, Kredensial & Usage

- Registry (`ProviderRegistry::from_config_with_credentials`) mendaftarkan `iris-echo`, `opencode`, `codex`, `openai-compatible`, dan `google-gemini`.
- Resolusi API key (`openai-compatible`, `google-gemini`): env var (`openai_api_key_env`/`gemini_api_key_env`) → Windows Credential Manager (`service=Iris`, `username=provider:<id>:api_key`) → status `needs_api_key:<ENV>`.
- `IrisCore::store_provider_credential` / `remove_provider_credential` menulis ke `CredentialStore` dan memperbarui metadata `accounts`; `provider_reports()` mengembalikan descriptor + jenis auth + status env/credential + ringkasan usage untuk Settings.
- `IrisCore::send_message` memanggil adapter, menyimpan pesan assistant, lalu jika `response.usage` ada mencatat `provider_usage` (prompt/completion/total token, model, raw JSON).
- GUI Settings menampilkan capability matrix semua provider, menyediakan input API key ter-mask untuk simpan/hapus, dan field konfigurasi Codex/Gemini/OpenAI.
- Error adapter dinormalisasi ke `ProviderError` dengan kategori stabil dan `is_retryable()`; CLI Windows `.cmd`/`.bat` (shim npm) dijalankan lewat `cmd /C`.

## Database

Skema ada di `migrations/`:

- `0001_init.sql`:
  - `conversations`, `messages` (unique `idempotency_key`), `conversation_links`
  - `bridge_events` (unique `idempotency_key`)
  - `tool_executions` (unique `idempotency_key`, kolom `approval_id`)
  - `memory_items` (unique `scope, conversation_id, key`)
  - `providers`, `accounts` (metadata kredensial; secret tidak disimpan)
  - `approvals`, `app_settings`, `schema_migrations`
- `0002_provider_usage.sql`:
  - `provider_usage` (provider_id, conversation_id, message_id, model, prompt/completion/total token, raw_usage JSON, created_at) + index `(provider_id, created_at DESC)`.

SQLite dibuka dengan WAL dan busy timeout sehingga MCP, Bridge, dan Desktop bisa berbagi file database yang sama.

## Konkurensi di UI

- UI egui berjalan di main thread; operasi Core yang mungkin lambat (chat ke provider, eksekusi tool, decision approval, ping bridge) dijalankan di Tokio multi-thread runtime yang dimiliki `IrisApp`.
- Hasil dikirim lewat `std::sync::mpsc` channel dan diproses di `poll_background` setiap frame; `ctx.request_repaint()` dipanggil saat ada task berjalan.
- Event poll berjalan setiap 450 ms; `ctx.request_repaint_after` menjaga loop tetap hidup.
