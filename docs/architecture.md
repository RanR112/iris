# Arsitektur Iris

Iris adalah workspace Cargo dengan 13 crate. Semua komponen berbagi satu database SQLite lokal; komunikasi UI ↔ Bridge daemon lewat Windows named pipe, sedangkan MCP client lokal berkomunikasi lewat stdio JSON-RPC. Untuk klien remote, aplikasi Node/TypeScript terpisah di `remote/` (Vercel + Upstash Redis) meneruskan panggilan ke `iris-bridge relay`, yang hanya membuka koneksi keluar dan menjalankan tool lewat jalur `iris-mcp` yang sama.

Iris Desktop memiliki view **Chat**, **Tools**, **Memori** (memory manager + tautan percakapan), **Cari** (pencarian global), dan **Pengaturan**, serta system tray (`tray-icon`) dengan menu Tampilkan Iris / Percakapan Baru / Keluar.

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
                    | memory    | | providers | | (19 built-in) |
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
| `iris-tools` | Trait `Tool`, registry, 19 tool lokal (filesystem, PowerShell, git, `browser.*` via CDP, `desktop.*` via Windows UI Automation) dengan validasi argumen, allowlist domain/aplikasi, batas ukuran output, timeout. |
| `iris-orchestrator` | `ConversationService` (create/append/list/search/summary/context), `ContextBuilder` (history/memory limit + budget karakter + `extractive_summary`), `SearchHit`, `ToolService` (idempotency, permission decision, approval, eksekusi, event), event pipeline. |
| `iris-core` | Facade aplikasi: memegang config, paths, DB, memory, conversations, context, providers, tools, credential store; dipakai UI/MCP/Bridge; `apply_config`, `provider_reports`, simpan/hapus kredensial, pencatatan usage, `select_provider` (routing otomatis), `handoff_conversation`, `delegate_task` (maks depth 2), `summarize_conversation`, `search_conversations`/`search_history`/`search_memory`, `delete_memory_item`, `conversation_links`/`unlink_conversation`. |
| `iris-mcp` | MCP server stdio berbasis `rmcp` dengan 17 tool dan instruksi server (termasuk pembatasan handoff/delegasi hanya atas permintaan eksplisit); menyediakan `IrisMcpServer::call_tool` publik agar worker relay memakai validasi/idempotency/policy pipeline yang sama. |
| `iris-platform` | Windows named pipe server/client (`\\.\pipe\<name>`), registry autostart `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\IrisBridge`, dan `CredentialStore` (Windows Credential Manager via `keyring`) termasuk entri `relay:worker_token`. |
| `iris-bridge` | Binary CLI: `mcp`, `daemon`/`run`, `relay [url]` (worker polling keluar ke Vercel; `relay store-token` / `relay clear-token`), `autostart enable|disable|status`. |
| `remote/` (Node/TS) | Aplikasi Vercel remote MCP relay: `/api/mcp` (Streamable HTTP, `mcp-handler`), `/api/relay/poll`, `/api/relay/result`, `/api/health`; antrean Upstash Redis atau memory store untuk test; lihat `remote/README.md`. |
| `iris-ui` | Komponen egui: tema gelap, layout sidebar/topbar/chat/tools/memory/search/settings, modal approval, polling background, system tray, aset logo (`brand.rs`). |
| `iris-desktop` | Aplikasi eframe (`Iris.exe`, Windows GUI subsystem, icon/metadata resource). |
| `scripts/package.ps1` + `installer/Iris.wxs` | Build release + WiX MSI per-user ke `%LOCALAPPDATA%\Programs\Iris`, shortcut Start Menu, signing opsional. |

## Alur Chat

1. UI memanggil `IrisCore::send_message` di task Tokio background (runtime dimiliki `IrisApp`).
2. Provider kosong/`auto` di-resolve lewat `select_provider` (`IrisCore::route_provider`) hanya ke provider `ready`; provider id yang dikembalikan dicatat pada pesan/usage. Preferensi handoff (`preferred_provider:<conversation_id>`) menang jika provider target `ready`.
3. Core menyimpan pesan user via `ConversationService::append_message`, membangun context dari riwayat + summary + shared memory, memanggil `ProviderAdapter::send`.
4. `ContextBuilder` menerapkan `history_limit`, `memory_limit`, `max_chars`, dan `keep_recent_messages`: pesan terlama dibuang sampai budget cocok, lalu ringkasan ekstraktif deterministik (`extractive_summary`) disisipkan ke system prompt sebagai "Earlier context auto-summary".
5. Pesan assistant disimpan dan event `message.appended` (jika relevan) masuk antrean; UI me-refresh daftar percakapan/pesan.
6. Provider gagal → pesan user tetap tersimpan, error ditampilkan di UI.

## Orchestration Lanjutan (Phase 6)

- **Routing** (`select_provider(task_hint?, preferred_provider?)`): hanya provider `ready`; `preferred_provider` eksplisit atau preferensi handoff dipilih lebih dulu; hint coding (`kode`, `code`, `rust`, `debug`, `refactor`, `implementasi`, `compile`, `error`) memberi bonus `agent-runtime`; hint tulis/ringkasan (`ringkas`, `tulis`, `summary`, `laporan`, `dokumen`, `analisis`) memberi bonus `usage`; provider default `active_provider` dan `iris-echo` mendapat bonus tie-break. UI menyediakan pilihan provider **Auto (routing cerdas)**.
- **Handoff** (`handoff_conversation` atau ganti provider di UI saat percakapan berisi pesan): menyimpan setting `preferred_provider:<conversation_id>`, menulis event `conversation.handoff`; handoff berikutnya/auto memakai provider target.
- **Delegasi** (`delegate_task`): membuat percakapan child dengan `source="agent-delegation"` (title default dari baris pertama task), menautkan parent `external_client="parent"` bila ada, mengirim task via provider terpilih, mengembalikan child conversation + response + provider. Kedalaman dibatasi 2; `depth > 2` ditolak.
- **Ringkasan**: `summarize_conversation` memakai `extractive_summary` (tanpa panggilan provider; deterministik: kalimat kunci dari pesan yang ada) dan menyimpan `conversations.summary`.
- **Pencarian global**: `search_conversations` (judul + ringkasan), `search_history` (substring konten pesan + judul percakapan), `search_memory` (key + konten semua scope).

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
- Event yang dibuat antara lain: `conversation.created`, `conversation.linked`, `conversation.unlinked`, `conversation.summary_updated`, `conversation.handoff`, `message.appended`, `memory.updated`, `tool.approval_requested`, `tool.executed`.
- Alur konsumsi UI: `claim_pending_events(limit)` → set `processing` → tampilkan notifikasi/refresh → `complete_event` (atau `fail_event`).
- Recovery: saat start, event `processing` yang tertinggal (crash) dikembalikan ke `pending`.
- Event dari MCP tetap tersimpan ketika UI tertutup; UI akan mengambilnya saat dibuka. Idempotency key mencegah duplikasi saat retry.

## Bridge Daemon & Named Pipe

- `iris-bridge daemon` menjalankan `iris_platform::serve_pipe` pada `\\.\pipe\<bridge.pipe_name>` (default `iris_bridge`).
- Protokol: satu baris JSON per request, satu baris JSON response per koneksi.
- Perintah: `ping` (version + pong), `status` (service, data dir, jumlah conversation/provider/approval/event), `events` (limit), `approvals` (pending).
- Autostart: `set_autostart(exe, "daemon", true)` menulis string nilai di `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\IrisBridge`; `autostart_enabled()` memeriksa keberadaan nilai tersebut.
- UI melakukan ping periodik (5 detik) diluar thread UI agar tampilan tetap responsif.

## Remote MCP Relay (Vercel)

- `iris-bridge relay [url]` melakukan polling keluar ke `/api/relay/poll` dengan bearer worker token, mengeksekusi job lewat `IrisMcpServer::call_tool` pada `IrisCore` yang sama, lalu mengirim hasil ke `/api/relay/result` (retry 3×). Tidak ada port TCP lokal yang dibuka.
- Token worker berasal dari env `IRIS_RELAY_WORKER_TOKEN` atau Windows Credential Manager (`Iris` / `relay:worker_token`); URL relay hanya `http`/`https` tanpa kredensial/query/fragment.
- Worker menyimpan cache 256 hasil terakhir di memori agar job yang diklaim ulang setelah timeout 30 detik tidak dieksekusi dua kali; polling idle 10 detik dan aktif 300 ms selama 30 detik setelah aktivitas (dapat dikonfigurasi).
- Gateway Vercel memakai dua token statis terpisah (MCP vs worker), membandingkan token constant-time, dan menyimpan job/hasil sementara di Upstash Redis (hasil TTL 180 detik, take-once). Semua eksekusi tool remote tetap melewati `ToolService`, permission, workspace allowlist, dan approval manusia.
- Detail deployment dan batasan: [`remote/README.md`](../remote/README.md).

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

## Browser & Desktop Automation (Phase 5)

### Browser (`iris-tools/src/browser.rs`)

- Menjalankan Chrome/Edge dengan profil khusus `<data_dir>\browser\profile` dan remote debugging port `browser.cdp_port` (default 9222); executable dideteksi otomatis (Chrome/Edge) atau diatur lewat `browser.executable`.
- `.iris\managed.json` menyimpan marker `port` + `pid`; Iris hanya attach ke endpoint CDP jika marker cocok dengan port dan proses masih hidup (`winutil::process_alive`), sehingga tidak pernah menempel ke endpoint debug browser pengguna lain.
- Navigasi dibatasi URL `http`/`https` dan allowlist `browser.allowed_domains` (exact host, `*.domain`, `*`); skema seperti `javascript:`, `file:`, `data:`, `chrome:`, `about:` ditolak.
- Tool: `browser.navigate` (membuat page bila perlu, menunggu `document.readyState`), `browser.list_pages`, `browser.read_text` (innerText halaman aktif/tertentu), `browser.screenshot` (PNG ke `.iris\artifacts\browser-<ts>.png` atau path workspace). Semua di bawah kategori policy `browser` (default `ask`).
- Implementasi CDP: HTTP `/json/version`, `/json/list`, `/json/new` + WebSocket `tokio-tungstenite` untuk `Runtime.evaluate` / `Page.captureScreenshot`.

### Desktop (`iris-tools/src/desktop.rs`, cfg Windows)

- Menggunakan `uiautomation` 0.26 (`screenshot` feature) dan helper Win32 `windows` 0.101 (`process_alive`, `process_exe_name`, `process_path` lewat `QueryFullProcessImageNameW`).
- Window dibatasi allowlist `desktop.allowed_apps` (nama executable, case-insensitive; `*` untuk semua); `desktop.screenshot` desktop penuh hanya diizinkan jika allowlist berisi `*`.
- Tool: `desktop.list_windows`, `desktop.focus_window`, `desktop.list_controls` (element UIA beserta name/automation id/control type/enabled/offscreen/password, nilai password di-mask), `desktop.invoke_control` (UI InvokePattern), `desktop.type_text` (Keyboard::send_text), `desktop.screenshot` (PNG ke `.iris\artifacts\desktop-<ts>.png`). Semua di bawah kategori `desktop` (default `ask`).
- Karena UI Automation dan screenshot hanya tersedia di Windows interaktif, modul di-cfg untuk `windows` dan test live ditandai `#[ignore]`.

## System Tray & Packaging

- `iris-ui` membuat tray icon (`tray-icon` 0.28, default-features off) di main thread eframe dengan menu **Tampilkan Iris**, **Percakapan Baru**, **Keluar**; icon tray, logo sidebar/welcome, dan window icon berasal dari `resources/icons/iris-logo.png` yang di-embed lewat `brand.rs`. Event handler tray memanggil `ctx.request_repaint()`, `poll_tray` memproses `MenuEvent`/`TrayIconEvent` dan mengirim `ViewportCommand` (Visible/Minimized/Focus/Close).
- `iris-desktop` dikompilasi sebagai `Iris.exe` dengan `windows_subsystem = "windows"` pada release build; `build.rs` (winresource) menanamkan `resources/icons/iris.ico` serta metadata `ProductName=Iris`, `FileDescription`, `OriginalFilename=Iris.exe`, dan versi file. Error startup ditampilkan lewat MessageBox.
- `installer/Iris.wxs` (WiX v4+ schema, diuji dengan WiX 5.0.2) membuat MSI per-user `Scope="perUser"` dengan `INSTALLFOLDER = %LOCALAPPDATA%\Programs\Iris`, file `Iris.exe` + `iris-bridge.exe`, shortcut Start Menu bericon Iris, `ARPPRODUCTICON`, dan `MajorUpgrade`. Data di `%APPDATA%\Iris` tidak disentuh.
- `scripts/package.ps1` menjalankan release build (opsional `-SkipBuild`), memanggil `wix build`, dan mendukung signing Authenticode binary + MSI via `signtool` (`-Sign -CertificateThumbprint ...` / env `IRIS_SIGN_CERT_THUMBPRINT`).

## Konkurensi di UI

- UI egui berjalan di main thread; operasi Core yang mungkin lambat (chat ke provider, eksekusi tool, decision approval, ping bridge) dijalankan di Tokio multi-thread runtime yang dimiliki `IrisApp`.
- Hasil dikirim lewat `std::sync::mpsc` channel dan diproses di `poll_background` setiap frame; `ctx.request_repaint()` dipanggil saat ada task berjalan.
- Event poll berjalan setiap 450 ms; `ctx.request_repaint_after` menjaga loop tetap hidup.
