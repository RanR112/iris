# Iris — Universal AI Harness (Local-first, Rust)

Iris adalah aplikasi desktop Windows **local-first** yang menyatukan percakapan AI dari beberapa provider/client (Claude via MCP, OpenCode, Codex CLI, OpenAI-compatible API, Google Gemini API, dan provider lokal untuk demo) di atas satu *harness* bersama: riwayat percakapan, shared memory, antrean event untuk sinkronisasi eksplisit, serta eksekusi tool lokal dengan permission dan approval.

Rancangan mengikuti `Randy/Projects/Iris/Rancangan Awal.md` di Second Brain. Implementasi ini mencakup **MVP fungsional full-Rust** (egui/eframe + SQLite + MCP stdio + Windows named pipe), **Phase 4 — Provider/Agent Adapters & Credential Management**, **Phase 5 — Browser/Desktop Automation**, **Phase 6 — Advanced Orchestration** (context budget + auto-summary, routing provider, handoff, delegasi agent), dan **redesign UI Iris Bloom (v0.3.0)**, ditambah system tray, pipeline installer MSI per-user, dan **Remote MCP Relay** Node/TypeScript untuk Vercel dengan worker Rust outbound `iris-bridge relay`.

> Prinsip utama: **tidak ada ekstraksi cookie/session token** dari akun web gratis. Integrasi hanya lewat jalur resmi (MCP, CLI/agent runtime, official API) dan sinkronisasi percakapan selalu **eksplisit** oleh pengguna.

## Fitur MVP

- **Iris Desktop (egui/eframe)** — tampilan **Iris Bloom** dengan sidebar percakapan, chat multi-provider + mode **Auto (routing cerdas)**, tombol eksplisit Bagikan ke MCP, panel **Tools**, **Memori** (memory manager + tautan percakapan), **Cari** (pencarian global percakapan/pesan/memori), **Pengaturan** (permission segmented, toggle autostart, browser/desktop, konteks, provider, kredensial, bridge), modal approval dengan argumen lengkap, status Bridge, dan notifikasi event MCP. System tray menyediakan menu Tampilkan Iris / Percakapan Baru / Keluar.
- **Iris Core** — facade tunggal untuk UI, MCP, dan Bridge: conversation, message, context builder, memory, provider, tool execution, event queue, routing provider, handoff, delegasi agent, pencarian global.
- **Iris Bridge** — tiga mode:
  - `iris-bridge mcp`: MCP server stdio (17 tools) untuk Claude Desktop / MCP client lain.
  - `iris-bridge daemon`: daemon background Windows named pipe `\\.\pipe\iris_bridge`, tetap hidup walau UI ditutup, plus autostart login via `HKCU\...\Run`.
  - `iris-bridge relay [url]`: worker remote MCP yang polling keluar ke relay Vercel (tanpa membuka port masuk), plus `relay store-token` / `relay clear-token` untuk token worker di Windows Credential Manager.
- **Remote MCP Relay (Vercel)** — aplikasi TypeScript di [`remote/`](remote/README.md) (MCP Streamable HTTP `/api/mcp`, antrean Upstash Redis, auth bearer token terpisah untuk klien MCP dan worker). Menjalankan 17 tool yang sama lewat `IrisMcpServer::call_tool` di komputer lokal, sehingga permission/approval/workspace policy tetap berlaku. Detail deployment: [`remote/README.md`](remote/README.md).
- **Penyimpanan lokal SQLite (WAL)** di `%APPDATA%\Iris\iris.db` (atau `IRIS_DATA_DIR`).
- **Event queue persisten** (`bridge_events`) dengan idempotency key; event dari MCP tersimpan saat UI tertutup dan dikonsumsi saat UI dibuka.
- **Permission & workspace policy** — allowlist root workspace, kategori tool, keputusan `allow / ask / deny`, approval manusia, audit trail di `tool_executions` dan `approvals`.
- **Provider**:
  - `iris-echo` (lokal, default, offline untuk uji alur chat)
  - `opencode` (menjalankan `opencode run <prompt>` dari CLI resmi OpenCode)
  - `codex` (OpenAI Codex CLI mode non-interaktif `codex exec --json --ephemeral --sandbox read-only`; parsing JSONL + usage)
  - `openai-compatible` (HTTP API resmi `POST /chat/completions`; API key dari env atau Windows Credential Manager)
  - `google-gemini` (Google AI for Developers `generateContent` resmi; API key dari env atau Windows Credential Manager)
- **Kredensial & status provider** — API key dapat disimpan/dihapus lewat UI ke **Windows Credential Manager** (service `Iris`), tidak pernah ditulis ke `config.toml`/SQLite; Settings menampilkan capability matrix, status auth, dan ringkasan usage per provider.
- **Usage tracking** — token usage yang dilaporkan API resmi (OpenAI-compatible, Gemini, Codex JSONL) dinormalisasi dan disimpan di tabel `provider_usage` (migrasi `0002`).
- **Tool lokal (19)**: `fs.read_file`, `fs.list_dir`, `fs.search`, `fs.write_file`, `fs.delete_path`, `terminal.run_powershell`, `git.status`, `git.diff`, `git.commit`, `browser.navigate`, `browser.list_pages`, `browser.read_text`, `browser.screenshot`, `desktop.list_windows`, `desktop.focus_window`, `desktop.list_controls`, `desktop.invoke_control`, `desktop.type_text`, `desktop.screenshot`.
- **Browser & Desktop Automation (Phase 5)**:
  - Browser: Chrome/Edge terkelola dengan profil terpisah `<data_dir>\browser\profile` lewat CDP WebSocket; marker `managed.json` mencegah attach ke endpoint debug asing. Hanya URL `http`/`https`; allowlist domain exact / `*.domain` / `*`; screenshot ke `.iris\artifacts\browser-<ts>.png`.
  - Desktop: Windows UI Automation (`uiautomation` + `windows` 0.101); allowlist executable aplikasi (`desktop.allowed_apps`); kontrol password di-mask; screenshot desktop penuh hanya jika allowlist `*`; screenshot ke `.iris\artifacts\desktop-<ts>.png`. Kategori policy `browser`/`desktop` default `ask` (approval manusia).
- **Advanced Orchestration (Phase 6)**:
  - Context budget (`context.max_chars`, `history_limit`, `memory_limit`, `keep_recent_messages`): riwayat lama yang melewati budget dibuang dan diringkas deterministik lewat `extractive_summary` (tanpa kuota provider); `summarize_conversation` menyimpan ringkasan.
  - Routing provider (`select_provider` / `send_message` dengan provider `auto`): hanya provider `ready`; hint coding memprioritaskan `agent-runtime`; hint tulis/ringkasan memprioritaskan `usage`; preferensi handoff menang; default provider + `iris-echo` sebagai fallback.
  - Handoff eksplisit (`handoff_conversation` / ganti provider di UI saat percakapan berisi pesan): menyimpan `preferred_provider:<conversation_id>` dan event `conversation.handoff`.
  - Delegasi (`delegate_task`): membuat percakapan child `agent-delegation`, opsional menautkan ke parent (`external_client="parent"`), mengirim task lewat provider terpilih, kedalaman maksimum 2.
- **Shared memory** global & per-conversation dengan UI kelola (tambah/update/hapus), tautan percakapan (tambah/hapus), serta pencarian global substring atas percakapan, pesan, dan memori.
- **Installer MSI per-user & portable ZIP** (`installer/Iris.wxs`, `scripts/package.ps1`): MSI install ke `%LOCALAPPDATA%\Programs\Iris`, membuat shortcut Start Menu, upgrade mempertahankan data di `%APPDATA%\Iris`; portable ZIP berisi `Iris.exe` + `iris-bridge.exe` + `README.txt`; checksum SHA-256 ditulis ke `SHA256SUMS.txt`; mendukung Authenticode signing lewat `signtool` bila sertifikat tersedia.
- **Logo & branding** — logo resmi `resources/icons/iris-logo.png` + `iris.ico` terpasang di sidebar dan welcome screen UI, system tray, icon jendela/taskbar, resource `.exe`, serta MSI/shortcut. Aplikasi dibangun sebagai `Iris.exe` dengan Windows GUI subsystem sehingga double-click langsung membuka aplikasi tanpa jendela terminal; proses di Task Manager tampil sebagai `Iris.exe` dengan logo baru. Brief awal tetap ada di [`LOGO.md`](LOGO.md).
- **GitHub Releases** — workflow `.github/workflows/release.yml` membangun dan mempublikasikan MSI, portable ZIP, dan checksum saat tag `v*` di-push.

## Mulai Cepat

### Unduh & Menjalankan (tanpa build)

Rilis Windows x64 tersedia di halaman [GitHub Releases](https://github.com/RanR112/iris/releases/latest):

- **`Iris-0.3.0-x64.msi`** — installer per-user (tanpa admin), membuat shortcut Start Menu. Disarankan untuk pemakaian sehari-hari.
- **`Iris-0.3.0-windows-x64-portable.zip`** — ekstrak seluruh isi ZIP ke satu folder, lalu jalankan `Iris.exe`. Pastikan `iris-bridge.exe` tetap berada di folder yang sama.
- **`SHA256SUMS.txt`** — checksum SHA-256 untuk MSI dan portable ZIP.

Binary dan MSI belum ditandatangani Authenticode, jadi Windows SmartScreen dapat menampilkan peringatan dari publisher yang tidak dikenal. Verifikasi checksum SHA-256 dengan `Get-FileHash -Algorithm SHA256 <file>` sebelum menjalankan.

### Dari Source

Prasyarat: Windows 10/11, Rust stable (toolchain di `rust-toolchain.toml`), Git. Untuk provider agent: CLI `opencode` atau `codex` terpasang dan login (atau `CODEX_API_KEY`); untuk API resmi: API key OpenAI-compatible/Gemini lewat environment variable atau disimpan di Settings > Kredensial Provider.

```powershell
# dari C:\Coding\Iris
cargo run -p iris-desktop
```

Saat pertama kali dibuka, Iris membuat:

- `%APPDATA%\Iris\config.toml`
- `%APPDATA%\Iris\iris.db`
- `%APPDATA%\Iris\workspace\` (root workspace default)

Gunakan `IRIS_DATA_DIR` untuk mengisolasi data (disarankan saat development/test):

```powershell
$env:IRIS_DATA_DIR = "$env:TEMP\iris-dev"
cargo run -p iris-desktop
```

### Build release

```powershell
cargo build --release -p iris-desktop -p iris-bridge
# hasil: target\release\Iris.exe dan target\release\iris-bridge.exe

# Opsional: bangun MSI + portable ZIP + checksum (WiX: dotnet tool install --global wix --version 5.0.2)
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
# hasil:
#   dist\Iris-0.3.0-x64.msi
#   dist\Iris-0.3.0-windows-x64-portable.zip
#   dist\SHA256SUMS.txt
```

Letakkan kedua exe dalam folder yang sama agar fitur autostart UI menemukan `iris-bridge.exe` di sebelah `Iris.exe`. Installer MSI memasang keduanya ke `%LOCALAPPDATA%\Programs\Iris` (per-user, tanpa admin) dan menjaga data pengguna di `%APPDATA%\Iris` saat upgrade. Untuk menandatangani binary dan MSI, sediakan sertifikat Authenticode di certificate store user lalu jalankan `scripts\package.ps1 -Sign -CertificateThumbprint <thumbprint>` (atau env `IRIS_SIGN_CERT_THUMBPRINT`); repo tidak menyimpan sertifikat/private key.

Browser automation membutuhkan Chrome atau Edge terpasang (auto-deteksi, atau isi path executable di Settings). Desktop automation hanya tersedia di sesi Windows interaktif.

### Rilis ke GitHub

Workflow [`release.yml`](.github/workflows/release.yml) berjalan otomatis saat tag `v*` di-push (atau manual lewat tab Actions → *Release Windows x64*). Workflow akan:

1. Memverifikasi tag sama dengan versi di `Cargo.toml`.
2. Build release Rust + MSI + portable ZIP + `SHA256SUMS.txt` lewat `scripts/package.ps1`.
3. Mempublikasikan GitHub Release dengan ketiga file tersebut dan catatan rilis dari `docs/releases/<tag>.md` bila tersedia (fallback: catatan otomatis GitHub).

Untuk merilis versi baru: perbarui versi di `Cargo.toml`, tambahkan `docs/releases/vX.Y.Z.md`, commit, lalu `git tag vX.Y.Z` dan `git push origin vX.Y.Z`. Rilis terbaru `v0.3.0` memakai [`docs/releases/v0.3.0.md`](docs/releases/v0.3.0.md); rilis sebelumnya ada di [`docs/releases/v0.2.0.md`](docs/releases/v0.2.0.md) dan [`docs/releases/v0.1.0.md`](docs/releases/v0.1.0.md).

## Provider

| Provider | ID | Status | Catatan |
|---|---|---|---|
| Iris Echo (lokal) | `iris-echo` | siap, default | Jawaban echo offline untuk menguji chat, context handoff, event, approval. |
| OpenCode CLI | `opencode` | siap jika CLI ada | `opencode run <prompt>`; command dapat diubah di `providers.opencode_command` atau Settings. |
| Codex CLI | `codex` | siap jika CLI ada | `codex exec --json --ephemeral --skip-git-repo-check --sandbox read-only -` dengan prompt lewat stdin; memakai autentikasi CLI (`codex login`) atau `CODEX_API_KEY`. |
| OpenAI-compatible API | `openai-compatible` | siap dengan API key | `POST {base_url}/chat/completions`; API key dari env (`OPENAI_API_KEY` default) atau Credential Manager. |
| Google Gemini API | `google-gemini` | siap dengan API key | `POST {base_url}/models/{model}:generateContent` dengan header `x-goog-api-key`; API key dari env (`GEMINI_API_KEY` default) atau Credential Manager. |

Detail kelayakan jalur resmi dan ToS ada di [`docs/provider-feasibility.md`](docs/provider-feasibility.md).

### Kredensial & Usage

- Buka **Pengaturan → Kredensial Provider & Status**, tempel API key pada provider `openai-compatible` atau `google-gemini`, lalu klik **Simpan ke Credential Manager**. Key disimpan di Windows Credential Manager dengan service `Iris` dan username `provider:<id>:api_key`.
- Urutan resolusi API key: environment variable (`providers.openai_api_key_env` / `providers.gemini_api_key_env`) lebih dulu, lalu Credential Manager. Jika keduanya tidak ada, status provider menjadi `needs_api_key:<ENV>` dan chat menampilkan error konfigurasi yang jelas.
- Secret tidak pernah ditulis ke `config.toml`, SQLite, log, atau event payload; tabel `accounts` hanya menyimpan metadata `connected`/`disconnected`.
- Error provider dinormalisasi (`auth`, `rate_limited`, `quota_exceeded`, `not_found`, `network`, `timeout`, `command`, `invalid_response`, `http`) agar mudah ditangani UI/MCP.
- Jika provider mengembalikan usage, setiap panggilan dicatat di `provider_usage` (model, prompt/completion/total token, raw usage) dan diringkas di Settings. Provider yang tidak melaporkan usage (mis. `iris-echo`, OpenCode CLI) tidak menambah baris usage.

## Integrasi MCP (Claude Desktop / MCP client lain)

Jalankan MCP server lewat stdio:

```powershell
iris-bridge.exe mcp
```

Contoh konfigurasi MCP client (mis. `claude_desktop_config.json` di Windows):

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

Tools MCP yang tersedia (17):

- `get_active_conversation`
- `create_conversation`
- `link_conversation`
- `get_conversation_context`
- `get_messages`
- `append_message`
- `update_conversation_summary`
- `summarize_conversation`
- `search_conversation_history`
- `get_shared_memory`
- `update_shared_memory`
- `list_available_tools`
- `request_tool_execution`
- `get_tool_execution_status`
- `handoff_conversation`
- `select_provider`
- `delegate_task`

Alur eksplisit: pengguna menandai percakapan di Desktop dengan tombol **Bagikan ke MCP** (bintang/lingkaran di sidebar). Claude memanggil `get_active_conversation` / `get_conversation_context`, lalu `append_message` dengan `idempotency_key`. Semua panggilan MCP menulis ke SQLite dan event queue; UI mengambil event `pending` dan menyegarkan tampilan. `handoff_conversation`, `delegate_task`, dan `summarize_conversation` hanya boleh dipanggil atas permintaan eksplisit pengguna; instruksi server MCP menegaskan hal ini. Detail kontrak: [`docs/mcp-integration.md`](docs/mcp-integration.md).

## Remote MCP Relay (Vercel)

Untuk klien MCP remote, deploy folder [`remote/`](remote/README.md) ke Vercel dengan Upstash Redis dari Marketplace, lalu jalankan worker di komputer lokal:

```powershell
# di Vercel: set IRIS_RELAY_MCP_TOKEN, IRIS_RELAY_WORKER_TOKEN (acak, berbeda),
# dan kredensial Upstash: IRIS_KV_REST_API_URL / IRIS_KV_REST_API_TOKEN,
# UPSTASH_REDIS_REST_URL / UPSTASH_REDIS_REST_TOKEN, atau KV_REST_API_*
# Opsional untuk berbagi database: IRIS_RELAY_KEY_PREFIX (default iris:relay:v1)

# di komputer lokal
cargo build --release -p iris-bridge
.\target\release\iris-bridge.exe relay store-token   # baca worker token dari stdin
.\target\release\iris-bridge.exe relay https://<project-anda>.vercel.app
```

Klien MCP memakai URL `https://<project-anda>.vercel.app/api/mcp` dengan header `Authorization: Bearer <IRIS_RELAY_MCP_TOKEN>`. Relay mendukung klien Streamable HTTP legacy `2025-11-25` maupun stateless `2026-07-28`. Worker hanya membuat koneksi keluar; argumen/hasil tool singgah sementara di Upstash Redis (TTL pendek). Saat ini autentikasi memakai static bearer token (belum ada OAuth), jadi connector yang mewajibkan OAuth memerlukan lapisan tambahan. Panduan lengkap ada di [`remote/README.md`](remote/README.md).

## Iris Bridge Daemon & Autostart

```powershell
iris-bridge.exe daemon              # pipe \\.\pipe\iris_bridge
iris-bridge.exe relay https://<project-anda>.vercel.app
iris-bridge.exe relay store-token
iris-bridge.exe relay clear-token
iris-bridge.exe autostart enable    # daftarkan ke HKCU\...\Run
iris-bridge.exe autostart disable
iris-bridge.exe autostart status
```

Perintah pipe JSON line-delimited (satu request per koneksi): `ping`, `status`, `events`, `approvals`. UI melakukan ping setiap 5 detik untuk menampilkan status online/offline.

## Permission & Keamanan

Default permission (`config.toml`):

| Kategori | Default | Tool |
|---|---|---|
| `filesystem_read` | `allow` | `fs.read_file`, `fs.list_dir`, `fs.search` |
| `filesystem_write` | `ask` | `fs.write_file`, `fs.delete_path` |
| `terminal` | `ask` | `terminal.run_powershell` (timeout, output dibatasi) |
| `git_read` | `allow` | `git.status`, `git.diff` |
| `git_write` | `ask` | `git.commit` |
| `browser` | `ask` | `browser.navigate`, `browser.list_pages`, `browser.read_text`, `browser.screenshot` |
| `desktop` | `ask` | `desktop.list_windows`, `desktop.focus_window`, `desktop.list_controls`, `desktop.invoke_control`, `desktop.type_text`, `desktop.screenshot` |

- Semua path argumen wajib berada di dalam root workspace yang diizinkan; `..` ditolak, path non-eksis divalidasi lewat ancestor terdekat, symlink/reparse dicegah keluar workspace.
- Keputusan `allow` dieksekusi langsung; `ask` membuat baris `approvals` + `tool_executions` berstatus `pending_approval` yang harus disetujui manusia di modal Iris Desktop; `deny` dicatat dan event `tool.executed` tetap dikirim.
- Idempotency key didukung untuk `request_tool_execution`, `create_conversation`, `append_message`.
- Output tool dibatasi ukuran dan waktu; MCP server menulis log hanya ke stderr agar stdout tetap JSON-RPC murni.

Lihat [`docs/security.md`](docs/security.md).

## Konfigurasi

Contoh `config.toml`:

```toml
active_provider = "iris-echo"

[workspace]
roots = ['C:\Users\<nama>\AppData\Roaming\Iris\workspace']

[permissions]
filesystem_read = "allow"
filesystem_write = "ask"
terminal = "ask"
git_read = "allow"
git_write = "ask"
browser = "ask"
desktop = "ask"

[providers]
opencode_command = "opencode"
codex_command = "codex"
openai_base_url = "https://api.openai.com/v1"
openai_model = "gpt-4o-mini"
openai_api_key_env = "OPENAI_API_KEY"
gemini_base_url = "https://generativelanguage.googleapis.com/v1beta"
gemini_model = "gemini-2.5-flash"
gemini_api_key_env = "GEMINI_API_KEY"

[bridge]
pipe_name = "iris_bridge"
autostart = false

[browser]
executable = ""            # kosong = auto-deteksi Chrome/Edge
cdp_port = 9222
allowed_domains = ["*"]    # exact host, *.domain, atau *
headless = true
timeout_ms = 15000

[desktop]
allowed_apps = ["*"]       # executable name, mis. "notepad.exe"; * untuk semua
timeout_ms = 10000

[context]
history_limit = 40
memory_limit = 5
max_chars = 48000
keep_recent_messages = 8
```

Nilai permission: `"allow"`, `"ask"`, atau `"deny"`. Perubahan di UI diterapkan lewat tombol **Simpan & Terapkan**; data lama di database tetap utuh. `browser.executable` kosong berarti Iris mencari Chrome/Edge di lokasi standar. Domain/app allowlist di UI diisi satu entri per baris; daftar kosong berarti semua aksi browser/desktop ditolak sampai diisi.

## Testing

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
```

Unit/integration tests mencakup: config roundtrip, permission path traversal & workspace allowlist, memory, provider echo/registry, normalisasi error HTTP, parsing JSONL Codex, request/response Gemini & OpenAI-compatible via mock HTTP server, credential store (in-memory + Windows Credential Manager roundtrip), usage tracking, filesystem tools & PowerShell timeout, chat roundtrip via `iris-echo`, approval flow tool (ask → approve → execute / deny), idempotency event, apply config, domain/app allowlist browser/desktop, context budget + auto-summary, routing/handoff/delegasi, search, memory/link CRUD.

Test live opsional yang membutuhkan desktop Windows/Chrome (di-ignore secara default):

```powershell
cargo test -p iris-tools --lib -- --ignored --nocapture
# managed_browser_navigates_reads_and_screenshots & desktop_lists_windows_and_captures_screenshot
```

End-to-end smoke test terhadap binary `iris-bridge.exe`:

```powershell
cargo build -p iris-bridge
python scripts\e2e_mcp.py      # MCP stdio 17 tools, idempotency, approval gate, handoff/delegasi, event queue persisten
python scripts\e2e_pipe.py     # named pipe daemon: ping/status/events/unknown
```

Script memakai `IRIS_DATA_DIR` sementara dan membersihkannya setelah selesai.

Test remote relay (tanpa kebutuhan akun Vercel/Upstash; test Upstash memakai `redis-server` lokal dan auto-skip bila tidak ada):

```powershell
cd remote
npm install
npm run typecheck
npm test                 # relay unit/HTTP/SSE + protokol 2026-07-28 + Lua Upstash via Redis lokal
cargo build -p iris-bridge
npm run test:e2e         # worker Rust iris-bridge.exe sungguhan + 17 tool lewat HTTP
npm run test:all
```

Checklist manual UI: [`docs/mvp-checklist.md`](docs/mvp-checklist.md).

## Struktur Repositori

```text
crates/
  iris-common         domain model, config, path, ID
  iris-database       SQLite + migrasi + repository
  iris-memory         shared memory service
  iris-permissions    policy allow/ask/deny + validasi workspace
  iris-providers      adapter iris-echo, opencode CLI, Codex CLI, openai-compatible HTTP, Gemini API
  iris-tools          registry + 19 tool lokal (filesystem/PowerShell/git/browser/desktop)
  iris-orchestrator   conversation, context builder + budget/summary, tool service, event pipeline
  iris-core           facade tunggal untuk UI/MCP/Bridge + routing/handoff/delegasi/search
  iris-mcp            MCP server stdio (rmcp, 17 tools)
  iris-platform       Windows named pipe, autostart registry HKCU, Credential Manager
  iris-bridge         CLI: mcp | daemon | relay [url] (worker outbound Vercel)
  iris-ui             aplikasi egui (tema, app, modal approval, view, memory/search, system tray)
  iris-desktop        aplikasi eframe (menghasilkan Iris.exe)
migrations/          0001_init.sql, 0002_provider_usage.sql
scripts/              e2e_mcp.py, e2e_pipe.py, package.ps1
remote/               aplikasi Vercel remote MCP relay (TypeScript, mcp-handler, Upstash Redis) + tests
docs/                 arsitektur, keputusan, MCP, keamanan, provider, checklist MVP, releases/v0.1.0.md, releases/v0.2.0.md, releases/v0.3.0.md
resources/            ikon aplikasi (iris-logo.png, iris.ico); brief logo di LOGO.md
installer/            Iris.wxs (MSI per-user), PORTABLE_README.txt, README.md
.github/workflows/    release.yml (build + publikasi GitHub Release saat tag v*)
```

## Status MVP & Keterbatasan

Sudah berjalan:

- [x] Chat persisten dengan provider lokal; adapter OpenCode, Codex CLI, OpenAI-compatible API, dan Gemini API siap dikonfigurasi.
- [x] Eksplisit share/unshare conversation + notifikasi event dari MCP + link viewer.
- [x] MCP stdio 17 tools, idempotency, persistent event queue, recovery `processing`.
- [x] Tool lokal dengan workspace allowlist + approval modal + audit history.
- [x] Bridge daemon named pipe + status online di UI + autostart HKCU.
- [x] Isolasi data via `IRIS_DATA_DIR`, test suite, E2E script, docs.
- [x] **Phase 4**: API key OpenAI-compatible/Gemini di Windows Credential Manager (dikelola dari Settings), adapter resmi Codex CLI & Gemini API, capability matrix/status di UI, normalisasi error provider, usage tracking SQLite (`provider_usage`).
- [x] **Phase 5**: tool `browser.*` (CDP Chrome/Edge profil terkelola, domain allowlist, screenshot) dan `desktop.*` (Windows UI Automation, app allowlist, screenshot) di bawah permission `ask` + approval.
- [x] **Phase 6**: context budget + ringkasan otomatis deterministik, routing provider otomatis (`auto`), handoff eksplisit lintas provider, delegasi task agent-to-agent (maks depth 2), UI memory manager/link viewer/pencarian global.
- [x] **Redesign Iris Bloom (v0.3.0)**: palet/tipografi terpusat, sidebar/topbar baru, chat/composer/empty state baru, tampilan Tools/Memori/Cari/Pengaturan yang konsisten, permission segmented, toggle autostart, panel simpan selalu terlihat, dan modal approval dengan argumen lengkap yang dapat di-scroll tanpa terpotong.
- [x] System tray (Tampilkan Iris / Percakapan Baru / Keluar), logo resmi di UI/tray/window/exe/MSI, dan `Iris.exe` GUI subsystem tanpa jendela terminal.
- [x] Installer MSI per-user (WiX) + pipeline Authenticode signing opsional (`scripts/package.ps1`).
- [x] **Remote MCP Relay (Vercel + Upstash Redis)** + worker Rust outbound `iris-bridge relay` (worker token di Windows Credential Manager/env), 17 tools yang sama dengan MCP lokal; lihat [`remote/README.md`](remote/README.md).

Belum diimplementasikan (tahap berikut sesuai rancangan):

- [ ] OAuth/device login end-to-end di dalam Iris (termasuk OAuth authorization server untuk remote MCP connector yang mewajibkannya); saat ini akun resmi memakai CLI yang sudah login (OpenCode/Codex) atau API key di Credential Manager, dan remote relay memakai static bearer token.
- [ ] Auto-update dan MSIX packaging.
- [ ] Enkripsi at-rest untuk SQLite/`config.toml`.

Catatan status remote relay: implementasi dan test lokal lulus (16 test relay/Upstash termasuk protokol MCP `2026-07-28`, isolasi prefix Redis, kredensial Upstash berprefix `IRIS_`, dan E2E worker Rust + 17 tool). Deployment production di Vercel sudah diverifikasi untuk `/api/health` dan auth challenge pada `/api/mcp`; E2E dengan worker sungguhan perlu dijalankan setelah token dan worker lokal dikonfigurasi.

Dokumen lain:

- [`LOGO.md`](LOGO.md) — brief dan instruksi pembuatan logo Iris
- [`docs/releases/v0.3.0.md`](docs/releases/v0.3.0.md) — catatan rilis v0.3.0 (redesign Iris Bloom)
- [`docs/releases/v0.2.0.md`](docs/releases/v0.2.0.md) — catatan rilis v0.2.0
- [`docs/releases/v0.1.0.md`](docs/releases/v0.1.0.md) — catatan rilis v0.1.0
- [`docs/architecture.md`](docs/architecture.md)
- [`docs/decisions.md`](docs/decisions.md)
- [`docs/mcp-integration.md`](docs/mcp-integration.md)
- [`docs/security.md`](docs/security.md)
- [`docs/provider-feasibility.md`](docs/provider-feasibility.md)
- [`docs/mvp-checklist.md`](docs/mvp-checklist.md)
