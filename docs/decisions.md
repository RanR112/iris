# Architecture Decision Records (ringkas)

Keputusan di bawah ini mengikuti `Rancangan Awal.md` dan disesuaikan dengan kondisi crate saat implementasi.

## ADR-001 — Full Rust dengan egui/eframe

**Keputusan:** Desktop UI memakai Rust + `egui`/`eframe` 0.38 (glow backend, system fonts), tanpa webview/Electron.

**Alasan:** Satu bahasa untuk seluruh stack, binary native kecil, tidak butuh runtime web, kontrol penuh atas render dan threading. Operasi async (provider HTTP, tool, pipe) memakai Tokio runtime yang dimiliki aplikasi UI, sementara render tetap di main thread.

**Konsekuensi:** Widget UI ditulis manual; system tray native ditambahkan lewat `tray-icon` (menu Tampilkan Iris / Percakapan Baru / Keluar), belum ada auto-update/notifikasi native lanjutan.

## ADR-002 — Satu SQLite lokal (WAL) sebagai source of truth

**Keputusan:** Semua state (conversations, messages, events, memory, tools, approvals, provider metadata) di SQLite via `rusqlite` bundled; migrasi SQL di `migrations/`.

**Alasan:** Local-first, transaksional, tidak butuh server; WAL + busy timeout memungkinkan Desktop, MCP, dan Bridge daemon mengakses database yang sama. `idempotency_key` dengan constraint `UNIQUE` memberi jaminan anti-duplikasi di level storage.

**Konsekuensi:** Belum ada enkripsi at-rest untuk database; data sensitif di masa depan perlu DPAPI/SQLCipher atau enkripsi kolom.

## ADR-003 — Bridge daemon: named pipe + autostart HKCU

**Keputusan:** Bridge daemon berjalan sebagai proses user-session (`iris-bridge daemon`) pada `\\.\pipe\<pipe_name>`; autostart memakai nilai registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\IrisBridge`. Windows Service ditunda.

**Alasan:** Tidak butuh admin, cocok dengan MVP local-first; pipe hanya bisa diakses user yang sama dan tidak membuka port jaringan. Dukungan `first_pipe_instance(true)` mencegah dua daemon pada pipe yang sama.

**Konsekuensi:** Daemon mati jika user logout; keandalan multi-user/service adalah pekerjaan lanjutan. MCP client tetap bisa langsung menjalankan `iris-bridge mcp` tanpa daemon.

## ADR-004 — Sinkronisasi MCP eksplisit, bukan otomatis

**Keputusan:** Tidak ada pembacaan otomatis percakapan Claude. Claude hanya melihat percakapan yang ditandai pengguna sebagai aktif (`active_conversation_id`) dan hanya menulis saat memanggil tool tulis (`create_conversation`, `append_message`, `update_shared_memory`, `request_tool_execution`).

**Alasan:** Privasi dan kontrol pengguna; sesuai batasan tidak mengekstrak cookie/session token. Tool description dan server instructions menegaskan batas ini.

**Konsekuensi:** Pengguna harus menekan tombol **Bagikan ke MCP** di Desktop; percakapan yang tidak ditandai tetap lokal.

## ADR-005 — Permission policy + approval manusia sebagai gerbang tool

**Keputusan:** Semua eksekusi tool (dari UI maupun MCP) melalui `ToolService` dan `PermissionManager`. Kategori tool dipetakan ke `allow/ask/deny`; `ask` membuat approval dan execution `pending_approval` yang harus diputuskan di Iris Desktop. Path selalu divalidasi terhadap allowlist workspace.

**Alasan:** MCP client tidak boleh mendapat akses langsung ke filesystem/terminal. Satu jalur kebijakan mencegah perilaku berbeda antara UI dan Claude.

**Konsekuensi:** Request tool dari MCP dapat tertahan sampai pengguna membuka UI dan menyetujui; MCP client harus polling `get_tool_execution_status`.

## ADR-006 — Hanya jalur provider resmi

**Keputusan:** Provider yang diimplementasikan: echo lokal, OpenCode CLI, Codex CLI (`codex exec --json`, sandbox read-only), OpenAI-compatible API, dan Google Gemini API (`generateContent`). API key dibaca dari environment variable atau Windows Credential Manager. Tidak ada otomasi web gratis, scraping, atau reuse cookie/session.

**Alasan:** Menghormati ToS dan mengurangi risiko keamanan/blocking. Detail kelayakan dan referensi dokumentasi resmi ada di `docs/provider-feasibility.md`.

**Konsekuensi:** Provider web/desktop proprietary (Claude web, ChatGPT web, Gemini web) belum terhubung langsung; jalur resmi yang tersedia adalah MCP (Claude Desktop), API resmi, dan CLI agen resmi. Error adapter dinormalisasi ke kategori tetap, dan usage yang dilaporkan API dicatat di `provider_usage`.

## ADR-007 — Event queue persisten untuk sinkronisasi lintas proses

**Keputusan:** Perubahan dari MCP/Bridge menulis ke `bridge_events` dengan `status` + `idempotency_key`. UI meng-claim event (`processing`), memprosesnya, lalu menandai `completed`; event `processing` dipulihkan menjadi `pending` saat startup.

**Alasan:** UI dan MCP bisa hidup di proses berbeda dan tidak selalu bersamaan; event queue memberi replay dan audit. Idempotency key membuat retry aman.

**Konsekuensi:** Notifikasi UI bergantung pada polling 450 ms; event yang gagal diproses saat ini tetap ditandai selesai setelah ditangani (tidak ada retry backoff otomatis).

## ADR-008 — Konfigurasi TOML + `IRIS_DATA_DIR`

**Keputusan:** Data default di `%APPDATA%\Iris` (config.toml, iris.db, workspace/). Override `IRIS_DATA_DIR` untuk dev/test. Perubahan config dari UI disimpan via `apply_config` (menulis config, membangun ulang permission manager dan provider registry, tetap memakai DB yang sama).

**Alasan:** Sederhana, transparan, mudah diisolasi di test/E2E.

**Konsekuensi:** Config belum terenkripsi; jangan pernah menaruh API key langsung di `config.toml` (gunakan env var atau Windows Credential Manager lewat Settings). Field `providers` baru memiliki `#[serde(default)]` sehingga config lama tetap kompatibel.

## ADR-009 — Pemisahan crate menghindari dependency cycle

**Keputusan:** `iris-core` menjadi facade tipis; service konkret berada di `iris-orchestrator`; repository di `iris-database`; domain di `iris-common`. UI, MCP, dan Bridge hanya bergantung pada `iris-core` (dan sedikit tipe pendukung).

**Alasan:** Batas tanggung jawab jelas, memudahkan test unit per crate dan mencegah coupling UI ke SQL.

**Konsekuensi:** Beberapa re-export diperlukan (`iris_common`, `ToolRequestResult`).

## ADR-010 — Windows Credential Manager untuk API key

**Keputusan:** API key provider disimpan lewat crate `keyring` 3.x (`windows-native`) di Windows Credential Manager dengan service `Iris` dan username `provider:<provider_id>:api_key`. `iris-platform` mendefinisikan trait `CredentialStore` (implementasi platform + in-memory untuk test). Resolusi key: environment variable lebih dulu, lalu Credential Manager. UI Settings menyediakan simpan/hapus key (input ter-mask) dan menampilkan status tanpa pernah membaca balik secret ke UI. Tabel `accounts` hanya mencatat metadata `connected`/`disconnected`.

**Alasan:** Secret tidak boleh masuk `config.toml`, SQLite, log, atau event. Credential Manager memakai perlindungan OS untuk kredensial per-user Windows, tanpa menambah dependency login web yang berisiko ToS.

**Konsekuensi:** Aplikasi terikat pada user Windows yang sama; key tidak ikut tersinkron ke mesin lain. Login web/OAuth end-to-end di dalam Iris tetap pekerjaan lanjutan.

## ADR-011 — Usage tracking SQLite & error provider ternormalisasi

**Keputusan:** Migrasi `0002_provider_usage.sql` menambah tabel `provider_usage`. Adapter menormalisasi usage API menjadi `prompt_tokens`, `completion_tokens`, `total_tokens`, dan `provider_raw`; `IrisCore::send_message` menyimpan baris usage setelah pesan assistant tersimpan. Semua kegagalan adapter dipetakan ke `ProviderError` dengan kategori stabil (`auth`, `rate_limited`, `quota_exceeded`, `not_found`, `network`, `timeout`, `command`, `invalid_response`, `http`, `io`, dll.) dan penanda `is_retryable()`.

**Alasan:** Memberi visibilitas biaya/kuota tanpa memanggil API tambahan, serta menyatukan penanganan error lintas provider.

**Konsekuensi:** Usage hanya tersedia untuk provider yang melaporkannya (OpenAI-compatible, Gemini, Codex JSONL); echo dan OpenCode CLI tidak menghasilkan baris usage. Data usage adalah metadata lokal dan belum dienkripsi at-rest.

## ADR-012 — Browser & Desktop Automation lewat API resmi dengan allowlist

**Keputusan:** Browser automation memakai Chrome/Edge terkelola via CDP WebSocket pada profil terpisah `<data_dir>\browser\profile` + marker `managed.json`; domain dibatasi `browser.allowed_domains`; hanya `http`/`https`. Desktop automation memakai crate `uiautomation` + `windows` 0.101 (UI Automation + Win32 process query) dengan allowlist `desktop.allowed_apps`; password di-mask; screenshot desktop penuh butuh `*`. Semua tool berada di bawah `PermissionManager` kategori `browser`/`desktop` default `ask`.

**Alasan:** Memenuhi Phase 5 tanpa cookie scraping atau menempel ke sesi debug browser pribadi pengguna; setiap aksi otomatis dari MCP/UI melewati approval manusia yang sama. Profil terpisah mencegah akses ke login pribadi pengguna.

**Konsekuensi:** Browser butuh Chrome/Edge terpasang; desktop butuh sesi Windows interaktif. Live tests ditandai `#[ignore]`; allowlist default `*` sebaiknya dipersempit pengguna.

## ADR-013 — Orchestration: budget konteks, routing, handoff, delegasi

**Keputusan:** `ContextBuilder` menerapkan `context.max_chars`, `history_limit`, `memory_limit`, `keep_recent_messages`; pesan lama yang dibuang diringkas deterministik dengan `extractive_summary` (tanpa panggilan provider/kuota) dan disisipkan ke system prompt. `IrisCore::select_provider` melakukan routing deterministik hanya ke provider `ready` (preferensi handoff menang; hint coding → `agent-runtime`; hint tulis/analisis → `usage`; default/echo tie-break). Handoff eksplisit menyimpan `preferred_provider:<conversation_id>` + event `conversation.handoff`. `delegate_task` membuat child conversation `agent-delegation`, menautkan parent, mengirim task via provider terpilih, maks depth 2. UI menyediakan mode `auto`, handoff saat ganti provider pada percakapan berisi pesan, memory manager/link viewer, dan pencarian global.

**Alasan:** Menyelesaikan Phase 6 secara transparan dan dapat diuji tanpa heuristik model tersembunyi; anggaran token/karakter tidak bergantung pada tokenizer provider tertentu sehingga cocok lintas provider dan offline.

**Konsekuensi:** Auto-summary bersifat ekstraktif, bukan ringkasan semantik LLM; pengguna tetap dapat meminta `summarize_conversation` atau menulis ringkasan manual. Routing berbasis kata kunci deterministik sehingga preferensi eksplisit/handoff lebih diutamakan. Delegasi belum memiliki orkestrasi paralel multi-level di luar batas depth 2.

## ADR-014 — Tray dan installer MSI per-user

**Keputusan:** `iris-ui` menambahkan tray icon via `tray-icon` 0.28 (default features off) di main thread; `installer/Iris.wxs` (skema WiX v4, diuji dengan WiX 5.0.2) memasang kedua exe ke `%LOCALAPPDATA%\Programs\Iris` dengan `Scope="perUser"`, shortcut Start Menu, dan `MajorUpgrade`. `scripts/package.ps1` membangun MSI dan mendukung Authenticode signing lewat `signtool` bila thumbprint sertifikat diberikan; tidak ada secret yang disimpan di repo.

**Alasan:** Distribusi user-level tanpa admin, mempertahankan data di `%APPDATA%\Iris` saat upgrade/uninstall. WiX 5 dipilih karena WiX 7 meminta persetujuan lisensi/OSMF tambahan di CI.

**Konsekuensi:** MSIX, auto-update, dan penandatanganan dengan sertifikat penerbit nyata belum termasuk; pengguna perlu mengaktifkan autostart bridge secara terpisah.
