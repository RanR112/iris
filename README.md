# Iris — Universal AI Harness (Local-first, Rust)

Iris adalah aplikasi desktop Windows **local-first** yang menyatukan percakapan AI dari beberapa provider/client (Claude via MCP, OpenCode, OpenAI-compatible API, dan provider lokal untuk demo) di atas satu *harness* bersama: riwayat percakapan, shared memory, antrean event untuk sinkronisasi eksplisit, serta eksekusi tool lokal dengan permission dan approval.

Rancangan mengikuti `Randy/Projects/Iris/Rancangan Awal.md` di Second Brain. Implementasi ini adalah **MVP fungsional full-Rust** (egui/eframe + SQLite + MCP stdio + Windows named pipe), bukan sekadar prototipe UI.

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
  - `openai-compatible` (HTTP API resmi lewat base URL + API key dari environment variable)
- **Tool lokal**: `fs.read_file`, `fs.list_dir`, `fs.search`, `fs.write_file`, `fs.delete_path`, `terminal.run_powershell`, `git.status`, `git.diff`, `git.commit`.
- **Shared memory** global & per-conversation, plus pencarian riwayat substring.

## Mulai Cepat

Prasyarat: Windows 10/11, Rust stable (toolchain di `rust-toolchain.toml`), Git. Untuk provider OpenCode: CLI `opencode` terpasang dan login; untuk API: environment variable API key.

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
| OpenAI-compatible API | `openai-compatible` | siap dengan API key | `POST {base_url}/chat/completions`; API key dibaca dari env (`OPENAI_API_KEY` default), tidak ditulis ke config/DB. |

Detail kelayakan jalur resmi dan ToS ada di [`docs/provider-feasibility.md`](docs/provider-feasibility.md).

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
openai_base_url = "https://api.openai.com/v1"
openai_model = "gpt-4o-mini"
openai_api_key_env = "OPENAI_API_KEY"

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

Unit/integration tests mencakup: config roundtrip, permission path traversal & workspace allowlist, memory, provider echo/registry, filesystem tools & PowerShell timeout, chat roundtrip via `iris-echo`, approval flow tool (ask → approve → execute / deny), idempotency event, apply config.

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
  iris-providers      adapter iris-echo, opencode CLI, openai-compatible HTTP
  iris-tools          registry + 9 tool lokal
  iris-orchestrator   conversation, context builder, tool service, event pipeline
  iris-core           facade tunggal untuk UI/MCP/Bridge
  iris-mcp            MCP server stdio (rmcp, 13 tools)
  iris-platform       Windows named pipe + autostart registry HKCU
  iris-bridge         CLI: mcp | daemon | autostart
  iris-ui             aplikasi egui (tema, app, modal approval, view)
  iris-desktop        launcher eframe
migrations/0001_init.sql
scripts/              e2e_mcp.py, e2e_pipe.py
docs/                 arsitektur, keputusan, MCP, keamanan, provider, checklist MVP
resources/            placeholder prompt/aset (tahap lanjut)
installer/            catatan packaging (tahap lanjut)
```

## Status MVP & Keterbatasan

Sudah berjalan:

- [x] Chat persisten dengan provider lokal; adapter OpenCode & API resmi siap dikonfigurasi.
- [x] Eksplisit share/unshare conversation + notifikasi event dari MCP.
- [x] MCP stdio 13 tools, idempotency, persistent event queue, recovery `processing`.
- [x] Tool lokal dengan workspace allowlist + approval modal + audit history.
- [x] Bridge daemon named pipe + status online di UI + autostart HKCU.
- [x] Isolasi data via `IRIS_DATA_DIR`, test suite, E2E script, docs.

Belum diimplementasikan (tahap berikut sesuai rancangan):

- [ ] Tool `browser.*` dan `desktop.*` (kategori policy sudah ada; adapter Windows UI Automation/browser resmi belum).
- [ ] Remote MCP/relay (MMG gateway) agar Claude web bisa menjangkau Iris lokal.
- [ ] Login akun provider resmi + penyimpanan kredensial via Windows Credential Manager/DPAPI (saat ini API key dari env variable; belum ada login web resmi).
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
