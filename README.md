# Iris — Universal AI Harness (Local-first, Rust)

Iris adalah aplikasi desktop Windows **local-first** yang menyatukan percakapan AI dari beberapa provider/client (Claude via MCP, OpenCode, Codex CLI, OpenAI-compatible API, Google Gemini API, dan provider lokal untuk demo) di atas satu *harness* bersama: riwayat percakapan, shared memory, antrean event untuk sinkronisasi eksplisit, serta eksekusi tool lokal dengan permission dan approval.

Rancangan mengikuti `Randy/Projects/Iris/Rancangan Awal.md` di Second Brain. Implementasi ini mencakup **MVP fungsional full-Rust** (egui/eframe + SQLite + MCP stdio + Windows named pipe) dan **Phase 4 — Provider/Agent Adapters & Credential Management** (Credential Manager, adapter Codex CLI & Gemini API, capability matrix, usage tracking).

> Prinsip utama: **tidak ada ekstraksi cookie/session token** dari akun web gratis. Integrasi hanya lewat jalur resmi (MCP, CLI/agent runtime, official API) dan sinkronisasi percakapan selalu **eksplisit** oleh pengguna.

## Fitur MVP

- **Iris Desktop (egui/eframe)** — sidebar percakapan, chat multi-provider, tombol eksplisit `○ Bagikan ke MCP`, panel Tools, Settings, modal approval, status Bridge, notifikasi event MCP.
- **Iris Core** — facade tunggal untuk UI, MCP, dan Bridge: conversation, message, context builder, memory, provider, tool execution, event queue.
- **Iris Bridge** — dua mode:
  - `iris-bridge mcp`: MCP server stdio (13 tools) untuk Claude Desktop / MCP client lain.
  - `iris-bridge daemon`: daemon background Windows named pipe `\\.\pipe\iris_bridge`, tetap hidup walau UI ditutup, plus autostart login via `HKCU\...\Run`.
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
- **Tool lokal**: `fs.read_file`, `fs.list_dir`, `fs.search`, `fs.write_file`, `fs.delete_path`, `terminal.run_powershell`, `git.status`, `git.diff`, `git.commit`.
- **Shared memory** global & per-conversation, plus pencarian riwayat substring.

## Mulai Cepat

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
# hasil: target\release\iris-desktop.exe dan target\release\iris-bridge.exe
```

Letakkan kedua exe dalam folder yang sama agar fitur autostart UI menemukan `iris-bridge.exe` di sebelah `iris-desktop.exe`.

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

Tools MCP yang tersedia (13):

- `get_active_conversation`
- `create_conversation`
- `link_conversation`
- `get_conversation_context`
- `get_messages`
- `append_message`
- `update_conversation_summary`
- `search_conversation_history`
- `get_shared_memory`
- `update_shared_memory`
- `list_available_tools`
- `request_tool_execution`
- `get_tool_execution_status`

Alur eksplisit: pengguna menandai percakapan di Desktop dengan tombol **Bagikan ke MCP** (bintang/lingkaran di sidebar). Claude memanggil `get_active_conversation` / `get_conversation_context`, lalu `append_message` dengan `idempotency_key`. Semua panggilan MCP menulis ke SQLite dan event queue; UI mengambil event `pending` dan menyegarkan tampilan. Detail kontrak: [`docs/mcp-integration.md`](docs/mcp-integration.md).

## Iris Bridge Daemon & Autostart

```powershell
iris-bridge.exe daemon              # pipe \\.\pipe\iris_bridge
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
| `browser` | `ask` | belum ada tool browser (disiapkan untuk tahap berikut) |
| `desktop` | `ask` | belum ada tool desktop (disiapkan untuk tahap berikut) |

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
```

Nilai permission: `"allow"`, `"ask"`, atau `"deny"`. Perubahan di UI diterapkan lewat tombol **Simpan & Terapkan**; data lama di database tetap utuh.

## Testing

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
```

Unit/integration tests mencakup: config roundtrip, permission path traversal & workspace allowlist, memory, provider echo/registry, normalisasi error HTTP, parsing JSONL Codex, request/response Gemini & OpenAI-compatible via mock HTTP server, credential store (in-memory + Windows Credential Manager roundtrip), usage tracking, filesystem tools & PowerShell timeout, chat roundtrip via `iris-echo`, approval flow tool (ask → approve → execute / deny), idempotency event, apply config.

End-to-end smoke test terhadap binary `iris-bridge.exe`:

```powershell
cargo build -p iris-bridge
python scripts\e2e_mcp.py      # MCP stdio 13 tools, idempotency, approval gate, event queue persisten
python scripts\e2e_pipe.py     # named pipe daemon: ping/status/events/unknown
```

Script memakai `IRIS_DATA_DIR` sementara dan membersihkannya setelah selesai.

Checklist manual UI: [`docs/mvp-checklist.md`](docs/mvp-checklist.md).

## Struktur Repositori

```text
crates/
  iris-common         domain model, config, path, ID
  iris-database       SQLite + migrasi + repository
  iris-memory         shared memory service
  iris-permissions    policy allow/ask/deny + validasi workspace
  iris-providers      adapter iris-echo, opencode CLI, Codex CLI, openai-compatible HTTP, Gemini API
  iris-tools          registry + 9 tool lokal
  iris-orchestrator   conversation, context builder, tool service, event pipeline
  iris-core           facade tunggal untuk UI/MCP/Bridge
  iris-mcp            MCP server stdio (rmcp, 13 tools)
  iris-platform       Windows named pipe, autostart registry HKCU, Credential Manager
  iris-bridge         CLI: mcp | daemon | autostart
  iris-ui             aplikasi egui (tema, app, modal approval, view)
  iris-desktop        launcher eframe
migrations/          0001_init.sql, 0002_provider_usage.sql
scripts/              e2e_mcp.py, e2e_pipe.py
docs/                 arsitektur, keputusan, MCP, keamanan, provider, checklist MVP
resources/            placeholder prompt/aset (tahap lanjut)
installer/            catatan packaging (tahap lanjut)
```

## Status MVP & Keterbatasan

Sudah berjalan:

- [x] Chat persisten dengan provider lokal; adapter OpenCode, Codex CLI, OpenAI-compatible API, dan Gemini API siap dikonfigurasi.
- [x] Eksplisit share/unshare conversation + notifikasi event dari MCP.
- [x] MCP stdio 13 tools, idempotency, persistent event queue, recovery `processing`.
- [x] Tool lokal dengan workspace allowlist + approval modal + audit history.
- [x] Bridge daemon named pipe + status online di UI + autostart HKCU.
- [x] Isolasi data via `IRIS_DATA_DIR`, test suite, E2E script, docs.
- [x] **Phase 4**: API key OpenAI-compatible/Gemini di Windows Credential Manager (dikelola dari Settings), adapter resmi Codex CLI & Gemini API, capability matrix/status di UI, normalisasi error provider, usage tracking SQLite (`provider_usage`).

Belum diimplementasikan (tahap berikut sesuai rancangan):

- [ ] Tool `browser.*` dan `desktop.*` (kategori policy sudah ada; adapter Windows UI Automation/browser resmi belum).
- [ ] Remote MCP/relay (MMG gateway) agar Claude web bisa menjangkau Iris lokal.
- [ ] Login akun web resmi end-to-end di dalam Iris (mis. OAuth/device login); saat ini akun resmi memakai CLI yang sudah login (OpenCode/Codex) atau API key di Credential Manager.
- [ ] UI memory manager, link viewer, dan pencarian global di Desktop.
- [ ] System tray / background agent orchestrator dan auto-update.
- [ ] Installer MSI/MSIX dan code signing.

Dokumen lain:

- [`docs/architecture.md`](docs/architecture.md)
- [`docs/decisions.md`](docs/decisions.md)
- [`docs/mcp-integration.md`](docs/mcp-integration.md)
- [`docs/security.md`](docs/security.md)
- [`docs/provider-feasibility.md`](docs/provider-feasibility.md)
- [`docs/mvp-checklist.md`](docs/mvp-checklist.md)
