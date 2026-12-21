# Checklist MVP

Dokumen ini memetakan kriteria MVP di `Rancangan Awal.md` ke status implementasi dan cara verifikasi.

## Otomatis (sudah diverifikasi)

- [x] `cargo test --workspace` lulus untuk seluruh crate.
- [x] `cargo clippy --workspace --all-targets` bersih tanpa warning.
- [x] `cargo build --workspace` menghasilkan `iris-desktop.exe` dan `iris-bridge.exe`.
- [x] `python scripts/e2e_mcp.py` lulus: MCP stdio 13 tools, idempotency, approval gate, events/approvals persisten.
- [x] `python scripts/e2e_pipe.py` lulus: named pipe `ping`, `status`, `events`, command tidak dikenal.

Cakupan test Rust:

- Config default aman + roundtrip TOML; `PermissionAction` default `ask`; workspace default satu root.
- Permission: path traversal ditolak, path di luar root ditolak, path di dalam root diterima.
- Memory: update/get global & conversation.
- Providers: echo menghasilkan balasan; registry mendaftarkan provider bawaan.
- Tools: batas workspace, write/read/list/search, PowerShell timeout.
- Core: chat roundtrip via echo, tool approval flow (ask → pending → approve/deny), idempotency event, apply config.

## Manual di Iris Desktop

- [ ] Jalankan `cargo run -p iris-desktop` (opsional set `IRIS_DATA_DIR`).
- [ ] Klik **+ Percakapan Baru**, kirim pesan dengan provider **Iris Echo (local)** → balasan muncul dan tersimpan setelah aplikasi ditutup/dibuka ulang.
- [ ] Klik **○ Bagikan ke MCP** → berubah menjadi **● Dibagikan**; status sidebar menampilkan conversation aktif.
- [ ] Dari MCP client (atau `scripts/e2e_mcp.py` yang dimodifikasi / inspector), panggil `create_conversation`, `append_message`, `update_conversation_summary`, `update_shared_memory` → UI menampilkan notice dan percakapan/pesan baru tanpa restart.
- [ ] Pilih provider OpenCode → status di topbar menunjukkan `ready`/`unavailable` sesuai keberadaan CLI `opencode`.
- [ ] Isi konfigurasi OpenAI-compatible (base URL, model, nama env API key), set env API key, **Simpan & Terapkan** → kirim pesan mendapat balasan API.
- [ ] Buka tab **Tools**, jalankan `fs.list_dir` (default allow) → sukses langsung; jalankan `fs.write_file` (default ask) → modal approval muncul, coba **Tolak** lalu ulangi dengan **Setujui & Jalankan** → file dibuat di workspace dan riwayat eksekusi tercatat.
- [ ] Ubah permission `filesystem_write` menjadi `deny` → request tool ditolak dan tercatat.
- [ ] Jalankan `iris-bridge daemon` → status sidebar berubah menjadi online; matikan daemon → offline.
- [ ] Aktifkan autostart di Settings → cek `reg query HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v IrisBridge`; nonaktifkan kembali jika tidak diinginkan.
- [ ] Tambahkan root workspace di Settings → tool hanya bisa mengakses root yang terdaftar; path di luar root ditolak.

## Kriteria MVP dari Rancangan

| Kriteria | Status | Bukti |
|---|---|---|
| Desktop app local-first berjalan | Selesai | `iris-desktop` launch check, screenshot UI |
| Chat multi-provider dengan riwayat persisten | Selesai | `iris-echo` + adapter OpenCode/API; SQLite `conversations`/`messages` |
| Shared conversation eksplisit | Selesai | tombol Bagikan, `active_conversation_id`, MCP read tools |
| MCP server dengan tools yang direncanakan | Selesai (13 tools) | `iris-mcp`, `scripts/e2e_mcp.py` |
| Bridge tetap hidup saat UI ditutup | Selesai (daemon user-session) | `iris-bridge daemon`, named pipe, autostart HKCU |
| Event queue persisten + idempotency + recovery | Selesai | `bridge_events`, `processing` requeue saat startup |
| Permission & workspace policy + approval | Selesai | `iris-permissions`, `ToolService`, modal UI |
| Shared memory global/conversation | Selesai | `iris-memory`, MCP tools, konteks chat |
| Tool lokal dasar | Selesai (9 tool) | filesystem, PowerShell, git |
| Audit log tool/approval | Selesai | `tool_executions`, `approvals` |
| Tidak ada ekstraksi cookie/session token | Selesai | tidak ada kode semacam itu; provider hanya jalur resmi |
| Remote MCP gateway (Claude web) | Belum | dijadwalkan; lihat `docs/provider-feasibility.md` |
| Browser/desktop tools | Belum | kategori policy sudah ada |
| Credential Manager/DPAPI & login akun | Belum | API key via env untuk saat ini |
| Installer & code signing | Belum | lihat `installer/README.md` |
