# Checklist MVP

Dokumen ini memetakan kriteria MVP di `Rancangan Awal.md` ke status implementasi dan cara verifikasi.

## Otomatis (sudah diverifikasi)

- [x] `cargo test --workspace` lulus untuk seluruh crate (termasuk test baru Phase 5/6).
- [x] `cargo clippy --workspace --all-targets` bersih tanpa warning.
- [x] `cargo build --workspace` / `cargo build --release -p iris-desktop -p iris-bridge` menghasilkan `Iris.exe` dan `iris-bridge.exe` dengan resource icon/metadata Windows.
- [x] `cargo test -p iris-tools --lib -- --ignored --nocapture` lulus live smoke: Chrome headless terkelola (navigate/read_text/screenshot, domain lain ditolak) dan desktop UIA (list_windows/list_controls/screenshot).
- [x] `python scripts/e2e_mcp.py` lulus: MCP stdio 17 tools, idempotency, approval gate, summarize/handoff/select_provider/delegate_task, events/approvals persisten.
- [x] `python scripts/e2e_pipe.py` lulus: named pipe `ping`, `status`, `events`, command tidak dikenal.
- [x] `powershell -ExecutionPolicy Bypass -File scripts/package.ps1` menghasilkan `dist/Iris-0.2.0-x64.msi`, portable ZIP, dan `SHA256SUMS.txt`; `msiexec /i` dan `/x` diuji (exit 0, file + shortcut dibuat/dihapus), upgrade dari v0.1.0 menghapus `iris-desktop.exe` lama.
- [x] `Iris.exe` portable smoke test: PE subsystem Windows GUI (tanpa terminal), proses tampil sebagai `Iris`, icon/metadata benar, logo tampil di sidebar dan welcome screen, data dibuat di `IRIS_DATA_DIR`.
- [x] Remote relay: `npm run typecheck` + `npm run test:all` lulus (16 test relay/Upstash + E2E worker Rust); production Vercel `/api/health` 200 dan `/api/mcp` tanpa token 401.

Cakupan test Rust:

- Config default aman + roundtrip TOML (termasuk field Codex/Gemini); `PermissionAction` default `ask`; workspace default satu root.
- Permission: path traversal ditolak, path di luar root ditolak, path di dalam root diterima.
- Memory: update/get global & conversation.
- Providers: echo menghasilkan balasan; registry mendaftarkan 5 provider bawaan; normalisasi error HTTP (401/403/404/429/5xx); parsing JSONL Codex + failure; request/response Gemini & OpenAI-compatible via mock HTTP server (header auth, endpoint, usage); body Gemini system/role mapping; descriptor siap setelah credential store diisi.
- Credentials: in-memory roundtrip + Windows Credential Manager roundtrip nyata (entry test dibuat dan dihapus).
- Core: chat roundtrip via echo, tool approval flow (ask → pending → approve/deny), idempotency event, apply config, simpan/hapus kredensial tanpa menyimpan secret di SQLite, usage summary.
- Tools: batas workspace, write/read/list/search, PowerShell timeout; unit test domain/app allowlist + penolakan skema URL non-web; ignored live test Chrome CDP dan desktop UIA.
- Phase 6: context budget memangkas riwayat + menyisipkan auto-summary; registry mengekspos 10 tool browser/desktop baru dengan default `needs_approval`; summarize/search/memory/link CRUD; routing deterministik (`iris-echo` netral vs `openai-compatible` untuk hint ringkasan), handoff + event `conversation.handoff`, delegasi child `agent-delegation` + link parent + batas depth 2.

## Manual di Iris Desktop

- [ ] Jalankan `cargo run -p iris-desktop` (opsional set `IRIS_DATA_DIR`).
- [ ] Klik **+ Percakapan Baru**, kirim pesan dengan provider **Iris Echo (local)** → balasan muncul dan tersimpan setelah aplikasi ditutup/dibuka ulang.
- [ ] Klik **○ Bagikan ke MCP** → berubah menjadi **● Dibagikan**; status sidebar menampilkan conversation aktif.
- [ ] Dari MCP client (atau `scripts/e2e_mcp.py` yang dimodifikasi / inspector), panggil `create_conversation`, `append_message`, `update_conversation_summary`, `update_shared_memory` → UI menampilkan notice dan percakapan/pesan baru tanpa restart.
- [ ] Pilih provider OpenCode / Codex CLI → status di topbar/Settings menunjukkan `siap` atau `belum terpasang` sesuai keberadaan CLI.
- [ ] Di **Pengaturan → Kredensial Provider & Status**, tempel API key palsu/nyata untuk `OpenAI-compatible API` atau `Google Gemini API` lalu klik **Simpan ke Credential Manager** → status berubah menjadi `siap` dengan auth `Windows Credential Manager`; input ter-mask dan kosong kembali; cek `cmdkey /list` menampilkan target `Iris` (hapus lewat tombol **Hapus** setelahnya).
- [ ] Isi konfigurasi OpenAI-compatible / Gemini (base URL, model, nama env API key), **Simpan & Terapkan** → kirim pesan mendapat balasan API dan baris usage bertambah di Settings.
- [ ] Set env API key (`OPENAI_API_KEY`/`GEMINI_API_KEY`) tanpa menyimpan key di Credential Manager → status auth menjadi environment variable (env diprioritaskan).
- [ ] Buka tab **Tools**, jalankan `fs.list_dir` (default allow) → sukses langsung; jalankan `fs.write_file` (default ask) → modal approval muncul, coba **Tolak** lalu ulangi dengan **Setujui & Jalankan** → file dibuat di workspace dan riwayat eksekusi tercatat.
- [ ] Ubah permission `filesystem_write` menjadi `deny` → request tool ditolak dan tercatat.
- [ ] Jalankan `iris-bridge daemon` → status sidebar berubah menjadi online; matikan daemon → offline.
- [ ] Aktifkan autostart di Settings → cek `reg query HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v IrisBridge`; nonaktifkan kembali jika tidak diinginkan.
- [ ] Tambahkan root workspace di Settings → tool hanya bisa mengakses root yang terdaftar; path di luar root ditolak.
- [ ] Di tab **Memori**, tambah memori global & percakapan, tautkan percakapan ke client/reference, lalu hapus salah satu; di tab **Cari**, cari kata kunci dan buka hasil percakapan/pesan/memori.
- [ ] Pilih provider **Auto (routing cerdas)** di topbar; pada percakapan berisi pesan, ganti ke provider `ready` lain → notice handoff muncul dan preferensi tersimpan.
- [ ] Di **Pengaturan → Browser & Desktop Automation**, isi allowlist domain/app (satu per baris) dan simpan; di tab **Tools** jalankan `browser.navigate` ke URL diizinkan → modal approval muncul; setujui → screenshot tersimpan di `.iris\artifacts\`. Jalankan `desktop.list_windows`/`desktop.screenshot` → approval yang sama.
- [ ] Klik tray icon → menu Tampilkan Iris / Percakapan Baru / Keluar berfungsi.
- [ ] Install `dist\Iris-0.3.0-x64.msi`, jalankan `Iris.exe` dari Start Menu, lalu uninstall; data di `%APPDATA%\Iris` tetap ada.

## Kriteria MVP dari Rancangan

| Kriteria | Status | Bukti |
|---|---|---|
| Desktop app local-first berjalan | Selesai | `Iris.exe` launch check (tanpa console), screenshot UI dengan logo resmi, tray/window/exe icon |
| Chat multi-provider dengan riwayat persisten | Selesai | `iris-echo`, OpenCode/Codex CLI, OpenAI-compatible API, Gemini API; SQLite `conversations`/`messages` |
| Capability matrix, normalisasi error, usage tracking | Selesai (Phase 4) | `provider_reports()`, `ProviderError`, `provider_usage`, Settings UI |
| Shared conversation eksplisit | Selesai | tombol Bagikan, `active_conversation_id`, MCP read tools |
| MCP server dengan tools yang direncanakan | Selesai (17 tools, termasuk handoff/delegasi/routing/summary) | `iris-mcp`, `scripts/e2e_mcp.py` |
| Bridge tetap hidup saat UI ditutup | Selesai (daemon user-session) | `iris-bridge daemon`, named pipe, autostart HKCU |
| Event queue persisten + idempotency + recovery | Selesai | `bridge_events`, `processing` requeue saat startup |
| Permission & workspace policy + approval | Selesai | `iris-permissions`, `ToolService`, modal UI |
| Shared memory global/conversation | Selesai | `iris-memory`, MCP tools, konteks chat |
| Tool lokal dasar | Selesai (19 tool: 9 dasar + 4 browser + 6 desktop) | filesystem, PowerShell, git, CDP browser, UIA desktop |
| Audit log tool/approval | Selesai | `tool_executions`, `approvals` |
| Tidak ada ekstraksi cookie/session token | Selesai | tidak ada kode semacam itu; provider hanya jalur resmi |
| Remote MCP relay (`remote/` di Vercel + `iris-bridge relay`) | Selesai (static bearer; OAuth belum) | `/api/mcp` Streamable HTTP + Upstash Redis + worker outbound; 17 tools sama; import ESM `.js`, dukungan env `IRIS_KV_REST_API_*`, prefix Redis dapat dikonfigurasi; 16 test + E2E lulus; production health 200 / auth 401; lihat `remote/README.md` |
| Browser/desktop tools | Selesai (Phase 5) | `browser.*` CDP profil terkelola + allowlist domain; `desktop.*` UIA + allowlist app; approval `ask`; live test ignored lulus |
| Advanced orchestration | Selesai (Phase 6) | budget konteks + auto-summary, routing `auto`, handoff + event, delegasi depth 2, memory manager/link viewer/search global |
| Credential Manager/DPAPI | Selesai untuk API key | `WindowsCredentialStore` (`keyring` windows-native), Settings simpan/hapus, test roundtrip nyata |
| Login akun web/OAuth di dalam Iris | Belum | akun resmi memakai login CLI (OpenCode/Codex) atau API key di Credential Manager |
| System tray | Selesai | `tray-icon` di `iris-ui`, menu Tampilkan/Percakapan Baru/Keluar |
| Branding & logo | Selesai (v0.2.0) | `resources/icons/iris-logo.png` + `iris.ico`; UI/sidebar/welcome, tray, window/taskbar, resource exe, MSI/shortcut/ARP |
| Redesign UI Iris Bloom | Selesai (v0.3.0) | `theme.rs`/`widgets.rs`/`icons.rs` + view chat/tools/memory/search/settings/approval; modal argumen lengkap scrollable; permission segmented & toggle autostart |
| Installer & code signing | MSI selesai; signing pipeline siap | `installer/Iris.wxs` + `scripts/package.ps1` (WiX 5), `-Sign` butuh sertifikat penerbit; MSIX/auto-update belum |
