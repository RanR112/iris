# Keamanan & Privasi

## Model Ancaman Singkat

Iris berjalan sebagai aplikasi user biasa di Windows dan menyimpan data di profil pengguna. Aset yang dilindungi: file di luar workspace, eksekusi perintah berbahaya, percakapan yang tidak dibagikan, dan kredensial provider.

## Kontrol yang Sudah Ada

1. **Workspace allowlist**
   - Root workspace berasal dari `config.toml` (`workspace.roots`), default `<data_dir>\workspace`.
   - Setiap tool filesystem/git/terminal yang menerima path wajib lolos `PermissionManager::validate_path`.
   - Path dengan komponen `..` ditolak (`PathTraversal`); path yang ada di-canonicalize; path baru memvalidasi ancestor terdekat; hasil akhir harus berada di bawah root yang diizinkan (termasuk pemeriksaan symlink/reparse point).
   - Tool PowerShell dan git berjalan dengan `current_dir` di dalam root workspace; argumen git (`status`, `diff`, `commit`) dibentuk sebagai argumen proses, bukan shell string bebas.

2. **Permission policy terpusat**
   - Kategori tool: `filesystem_read`, `filesystem_write`, `terminal`, `git_read`, `git_write`, `browser`, `desktop`.
   - Nilai: `allow` (langsung), `ask` (butuh approval manusia), `deny` (ditolak).
   - Default aman: hanya baca filesystem & git-read yang `allow`; tulis, terminal, git-write, browser, desktop `ask`.
   - MCP tidak punya jalur bypass; semua `request_tool_execution` masuk `ToolService` yang sama dengan UI.

3. **Approval manusia**
   - `ask` membuat baris `approvals` (`pending`) + `tool_executions` (`pending_approval`).
   - Hanya UI Desktop yang bisa memutuskan (`decide_approval`), lalu tool dijalankan/ditolak dan dicatat.
   - Tool dari MCP akan menunggu sampai pengguna membuka UI dan menyetujui.

4. **Batasan eksekusi tool**
   - `fs.read_file`: maksimum 2 MiB.
   - Output tool (termasuk PowerShell) dipotong maksimum 32.000 karakter; PowerShell memiliki timeout; error dikembalikan sebagai hasil terstruktur.
   - `fs.search` tidak mengikuti symlink direktori.

5. **MCP & IPC**
   - MCP hanya lewat stdio; daemon hanya lewat named pipe lokal `\\.\pipe\iris_bridge` (tanpa port TCP). `first_pipe_instance(true)` mencegah pembajakan nama pipe saat daemon aktif.
   - Log MCP ke stderr; stdout bersih untuk JSON-RPC.
   - Instruksi server MCP melarang model menganggap isi percakapan sebagai izin melewati policy.

6. **Provider & kredensial**
   - Tidak ada ekstraksi cookie/session token web; integrasi hanya lewat MCP, CLI agen resmi (OpenCode/Codex), atau API resmi (OpenAI-compatible/Gemini).
   - API key `openai-compatible` dan `google-gemini` dibaca dari environment variable lebih dulu, lalu Windows Credential Manager (service `Iris`, username `provider:<id>:api_key`). Key dapat disimpan/dihapus dari Settings; input UI ter-mask dan secret tidak pernah dibaca balik ke UI, ditulis ke `config.toml`/SQLite, atau dimasukkan ke log/event. Tabel `accounts` hanya menyimpan status `connected`/`disconnected`.
   - Adapter CLI (OpenCode/Codex) hanya menjalankan executable yang terpasang dan login oleh pengguna; Codex dipaksa `--sandbox read-only` dan prompt dikirim via stdin.

7. **Idempotensi & audit**
   - `idempotency_key` unik mencegah duplikasi pesan/tool/event saat retry.
   - Riwayat `tool_executions` (argumen, hasil, status, waktu) dan `approvals` (keputusan, waktu) tersimpan lokal sebagai audit trail.

## Batasan & Pekerjaan Lanjutan

- Database SQLite dan `config.toml` belum dienkripsi at-rest; lindungi folder `%APPDATA%\Iris` dengan izin NTFS/DPAPI. Metadata usage (`provider_usage`) dan riwayat chat tersimpan polos di SQLite.
- API key sudah memakai Windows Credential Manager, tetapi belum ada login web/OAuth end-to-end di dalam aplikasi (akun CLI tetap login lewat tool masing-masing).
- Belum ada rate limiting/allowlist perintah PowerShell; saat ini mengandalkan approval manusia + timeout.
- Belum ada signing binary/installer; distribusi release perlu code signing.
- Named pipe mengandalkan ACL default Windows untuk user yang sama; hardening ACL tambahan dapat ditambahkan di tahap service.
- Tool `browser` dan `desktop` belum diimplementasikan sehingga belum ada permukaan risiko tersebut.

## Praktik Penggunaan yang Disarankan

- Jangan menambahkan root seperti `C:\` atau folder profil sebagai workspace; gunakan folder proyek spesifik.
- Tetap set `filesystem_write`, `terminal`, `git_write` ke `ask` kecuali Anda memahami risikonya.
- Tinjau argumen tool pada modal approval sebelum menyetujui, terutama `terminal.run_powershell` dan `fs.delete_path`.
- Gunakan `IRIS_DATA_DIR` terpisah untuk eksperimen/testing.
