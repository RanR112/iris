# Keamanan & Privasi

## Model Ancaman Singkat

Iris berjalan sebagai aplikasi user biasa di Windows dan menyimpan data di profil pengguna. Aset yang dilindungi: file di luar workspace, eksekusi perintah berbahaya, percakapan yang tidak dibagikan, dan kredensial provider.

## Kontrol yang Sudah Ada

1. **Workspace allowlist**
   - Root workspace berasal dari `config.toml` (`workspace.roots`), default `<data_dir>\workspace`. Semua root yang terdaftar diizinkan; path relatif dan default tool memakai root pertama, sedangkan root lain diakses dengan path absolut.
   - Setiap tool filesystem/git/terminal yang menerima path wajib lolos `PermissionManager::validate_path`.
   - Path dengan komponen `..` ditolak (`PathTraversal`); path yang ada di-canonicalize; path baru memvalidasi ancestor terdekat; hasil akhir harus berada di bawah root yang diizinkan (termasuk pemeriksaan symlink/reparse point).
   - Tool PowerShell dan git berjalan dengan `current_dir` di dalam root workspace; argumen git (`status`, `diff`, `commit`) dibentuk sebagai argumen proses, bukan shell string bebas.
   - Provider runtime eksternal (OpenCode/Codex) menerima seluruh daftar root di system prompt; `current_dir` dipilih ke root yang disebut di percakapan (fallback root pertama).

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
   - MCP lokal hanya lewat stdio; daemon hanya lewat named pipe lokal `\\.\pipe\iris_bridge` (tanpa port TCP). `first_pipe_instance(true)` mencegah pembajakan nama pipe saat daemon aktif.
   - Remote MCP memakai worker keluar `iris-bridge relay` (HTTPS ke Vercel); komputer lokal tidak membuka port masuk untuk MCP remote.
   - Log MCP ke stderr; stdout bersih untuk JSON-RPC.
   - Instruksi server MCP melarang model menganggap isi percakapan sebagai izin melewati policy.

6. **Provider & kredensial**
   - Tidak ada ekstraksi cookie/session token web; integrasi hanya lewat MCP, CLI agen resmi (OpenCode/Codex), atau API resmi (OpenAI-compatible/Gemini).
   - API key `openai-compatible` dan `google-gemini` dibaca dari environment variable lebih dulu, lalu Windows Credential Manager (service `Iris`, username `provider:<id>:api_key`). Key dapat disimpan/dihapus dari Settings; input UI ter-mask dan secret tidak pernah dibaca balik ke UI, ditulis ke `config.toml`/SQLite, atau dimasukkan ke log/event. Tabel `accounts` hanya menyimpan status `connected`/`disconnected`.
   - Adapter CLI (OpenCode/Codex) hanya menjalankan executable yang terpasang dan login oleh pengguna; Codex dipaksa `--sandbox read-only` dan prompt dikirim via stdin.

7. **Browser & desktop automation**
   - Browser hanya menjalankan Chrome/Edge dengan profil terkelola khusus `<data_dir>\browser\profile` dan port CDP terkonfigurasi; marker `managed.json` (port + PID + `process_alive`) mencegah attach ke endpoint debug milik browser pengguna. Hanya URL `http`/`https` yang lolos allowlist host (`exact`, `*.domain`, `*`); skema `javascript:`, `file:`, `data:`, `chrome:`, `about:` ditolak. Tool `browser.*` berada di kategori `browser` (default `ask`).
   - Desktop memakai Windows UI Automation resmi; window hanya boleh dari executable di `desktop.allowed_apps` (default `*`, dapat dipersempit; daftar kosong menolak semua). Nilai kontrol password di-mask dan tidak pernah dikembalikan. Screenshot seluruh desktop hanya diizinkan bila allowlist berisi `*`; screenshot window target tetap dibatasi allowlist app. Tool `desktop.*` berada di kategori `desktop` (default `ask`).
   - Screenshot disimpan ke `.iris\artifacts\` di dalam root workspace yang tervalidasi (atau path workspace eksplisit yang lolos `validate_path`).
   - Kedua kategori melewati `ToolService` yang sama: default `ask` berarti setiap aksi browser/desktop dari UI maupun MCP memerlukan approval manusia di Iris Desktop; output dibatasi 32.000 karakter.
   - GUI memakai system tray (`tray-icon`); menu hanya Tampilkan Iris / Percakapan Baru / Keluar dan tidak menambah akses data. Installer MSI per-user berjalan tanpa admin dan mendukung Authenticode signing; repo tidak menyimpan sertifikat/private key.

8. **Idempotensi & audit**
   - `idempotency_key` unik mencegah duplikasi pesan/tool/event saat retry.
   - Riwayat `tool_executions` (argumen, hasil, status, waktu) dan `approvals` (keputusan, waktu) tersimpan lokal sebagai audit trail.

9. **Remote MCP relay (Vercel + Upstash Redis)**
   - Aplikasi `remote/` hanya meneruskan panggilan 17 tool MCP. Eksekusi tetap terjadi di komputer pengguna lewat `iris-bridge relay` yang memanggil `IrisMcpServer::call_tool` yang sama dengan MCP stdio, sehingga workspace allowlist, permission `allow/ask/deny`, approval manusia, batas output, dan audit trail lokal tetap berlaku. Relay tidak punya jalur bypass policy.
   - Dua bearer token statis terpisah: `IRIS_RELAY_MCP_TOKEN` (klien MCP) dan `IRIS_RELAY_WORKER_TOKEN` (worker lokal). Keduanya minimal 16 karakter, wajib berbeda, dibandingkan constant-time (SHA-256 + `timingSafeEqual`), dan tidak boleh memakai token yang sama di kedua peran.
   - Token gateway ada di Environment Variables Vercel. Token worker lokal diambil dari `IRIS_RELAY_WORKER_TOKEN` atau Windows Credential Manager (service `Iris`, username `relay:worker_token`) lewat `iris-bridge relay store-token`; CLI membaca token dari stdin agar tidak masuk argumen proses. Token relay tidak pernah ditulis ke `config.toml`, SQLite, event payload, atau log. `iris-bridge relay clear-token` menghapusnya.
   - Worker hanya membuka koneksi keluar HTTPS; URL relay ditolak bila bukan `http`/`https`, mengandung username/password, query, atau fragment. Produksi wajib HTTPS. Error 401/403 menghentikan worker dengan pesan konfigurasi token.
   - Antrean job dan hasil memakai Upstash Redis dengan TTL pendek: job request maksimal sekitar 180 detik, hasil 180 detik dan diambil sekali; klaim tanpa konfirmasi 30 detik dikembalikan ke antrean; heartbeat worker 60 detik. Worker menyimpan cache 256 hasil terakhir di memori agar klaim ulang tidak mengeksekusi tool dua kali.
   - **Privasi antrean:** argumen tool yang dipanggil remote dan hasil/error-nya singgah sementara di Upstash Redis (di luar komputer lokal) selama TTL tersebut. Hanya panggilan eksplisit pengguna yang masuk antrean, tetapi jangan gunakan relay untuk data yang tidak boleh diproses oleh Upstash/Vercel. Tidak ada enkripsi end-to-end tambahan di atas TLS dan kontrol at-rest Upstash.
   - `IRIS_RELAY_STORE=memory` hanya untuk test/local non-produksi dan ditolak saat `VERCEL_ENV=production`. `/api/health` statis dan tidak menyentuh Redis.
   - Belum ada OAuth/consent screen maupun rate limiting aplikasi. Gunakan token acak kuat, rotasi token, kuota Vercel/Upstash, dan jangan membuka relay tanpa bearer token.

## Batasan & Pekerjaan Lanjutan

- Database SQLite dan `config.toml` belum dienkripsi at-rest; lindungi folder `%APPDATA%\Iris` dengan izin NTFS/DPAPI. Metadata usage (`provider_usage`), ringkasan otomatis, dan riwayat chat tersimpan polos di SQLite.
- API key sudah memakai Windows Credential Manager, tetapi belum ada login web/OAuth end-to-end di dalam aplikasi (akun CLI tetap login lewat tool masing-masing).
- Remote MCP relay memakai static bearer token; belum ada OAuth authorization server/consent screen, sehingga connector yang mewajibkan OAuth (mis. sebagian connector Claude web) membutuhkan lapisan OAuth tambahan. Belum ada rate limiting aplikasi.
- Adapter Upstash sudah diuji terhadap Redis lokal via shim REST, dan worker Rust diuji E2E terhadap server HTTP lokal; deployment live ke akun Vercel + Upstash pengguna belum dijalankan dari repo ini.
- Belum ada rate limiting/allowlist perintah PowerShell; saat ini mengandalkan approval manusia + timeout.
- Binary/MSI dapat ditandatangani lewat `scripts/package.ps1 -Sign`, tetapi sertifikat Authenticode harus disediakan penerbit; build default tidak ditandatangani.
- Named pipe mengandalkan ACL default Windows untuk user yang sama; hardening ACL tambahan dapat ditambahkan di tahap service.
- Browser automation memakai port CDP lokal dan profil terkelola; jangan arahkan `browser.executable` ke profil browser pribadi. Tool browser/desktop tetap berisiko tinggi sehingga approval manusia wajib ditinjau, jangan ubah permission menjadi `allow` tanpa alasan.

## Praktik Penggunaan yang Disarankan

- Jangan menambahkan root seperti `C:\` atau folder profil sebagai workspace; gunakan folder proyek spesifik.
- Tetap set `filesystem_write`, `terminal`, `git_write` ke `ask` kecuali Anda memahami risikonya.
- Tinjau argumen tool pada modal approval sebelum menyetujui, terutama `terminal.run_powershell` dan `fs.delete_path`.
- Gunakan `IRIS_DATA_DIR` terpisah untuk eksperimen/testing.
- Persempit `desktop.allowed_apps` dan `browser.allowed_domains` sesuai kebutuhan; biarkan hanya aplikasi/domain yang benar-benar dipakai.
- Untuk remote relay: jangan commit `remote/.env*` atau `.vercel/`; gunakan token acak berbeda untuk MCP dan worker, rotasi keduanya bersamaan bila bocor, dan tinjau apakah argumen/hasil tool boleh singgah sementara di Upstash Redis (TTL pendek) sebelum mengaktifkannya.
