# Kelayakan Provider & Kepatuhan Jalur Resmi

Dokumen ini merangkum jalur integrasi yang layak untuk Iris sesuai prinsip **hanya jalur resmi** dan **tanpa ekstraksi cookie/session token**. Bukan nasihat hukum; selalu periksa ulang terms of service provider sebelum menambah adapter baru.

## Ringkasan Matriks

| Provider / Jalur | Status di Iris | Mekanisme | ToS / risiko | Catatan |
|---|---|---|---|---|
| **Iris Echo** | Diimplementasikan (default) | Lokal, in-process | Tidak ada | Untuk demo/test offline, bukan model AI. |
| **OpenCode CLI** | Diimplementasikan | `opencode run <prompt>` sebagai child process | Bergantung pada CLI & penyedia model yang dikonfigurasi pengguna | Hanya memakai CLI resmi yang sudah terpasang/login oleh pengguna; mendukung shim `.cmd`/`.bat` Windows. |
| **Codex CLI** | Diimplementasikan | `codex exec --json --ephemeral --skip-git-repo-check --sandbox read-only -` (prompt via stdin) | Resmi; memakai login CLI `codex login` atau `CODEX_API_KEY` | Sandbox read-only; parsing JSONL `item.completed`/`turn.completed` + usage. Riset 21 Des 2026: `developers.openai.com/codex/noninteractive`. |
| **OpenAI-compatible HTTP API** | Diimplementasikan | `POST {base_url}/chat/completions`, Bearer API key | Resmi (API berbayar/kuota sesuai akun) | API key dari env atau Windows Credential Manager; bisa diarahkan ke endpoint compatible resmi lain lewat `openai_base_url`/`openai_model`. Usage dicatat bila dilaporkan. |
| **Google Gemini API** | Diimplementasikan | `POST {base_url}/models/{model}:generateContent`, header `x-goog-api-key` | Resmi (Google AI for Developers; kuota/berbayar sesuai akun) | API key dari env (`GEMINI_API_KEY`) atau Credential Manager; usage dari `usageMetadata`. Riset 21 Des 2026: `ai.google.dev/api/generate-content`. |
| **Claude Desktop via MCP** | Diimplementasikan (sisi server) | `iris-bridge mcp` stdio, dikonfigurasi di MCP client | Resmi: MCP didukung Claude Desktop pada paket/versi yang mengaktifkan fitur ini | Eksplisit: pengguna menandai percakapan aktif; Claude memanggil tools. |
| **Claude web (free/web)** | Belum (di luar MVP) | Akan butuh remote MCP/connector resmi (relay MMG) | Tidak boleh otomasi UI/cookie | Rancangan menyebut MMG gateway; belum diimplementasikan. |
| **ChatGPT web / desktop** | Belum | Tidak ada API publik untuk menyuntikkan harness; integrasi resmi adalah API | Otomasi web berisiko melanggar ToS | Opsi resmi: OpenAI API (sudah didukung lewat provider OpenAI-compatible) atau Codex CLI. |
| **Gemini web** | Belum | Integrasi resmi: Gemini API (sudah diimplementasikan) | Otomasi web berisiko melanggar ToS | Gunakan provider `google-gemini`, bukan otomasi web. |
| **Browser/Desktop automation** | Kategori policy ada, tool belum | Akan memakai API/UI Automation resmi | Perlu approval (`browser`/`desktop` default `ask`) | Dijadwalkan setelah MVP. |

## Keputusan Implementasi

1. **Tidak ada** modul yang membaca cookie browser, `localStorage`, session token, atau mengemudikan halaman web gratis secara otomatis. Kode provider hanya berisi:
   - `EchoProvider` (lokal),
   - `OpenCodeProvider` (menjalankan command CLI yang dapat dikonfigurasi),
   - `CodexProvider` (CLI resmi mode eksekusi non-interaktif dengan sandbox read-only),
   - `OpenAiCompatibleProvider` (HTTP resmi dengan Bearer token dari env/Credential Manager),
   - `GeminiProvider` (HTTP resmi `generateContent` dengan `x-goog-api-key` dari env/Credential Manager).

2. **Claude Desktop** adalah jalur "gratis/berlangganan" yang paling bersih untuk integrasi lintas-AI: Iris bertindak sebagai MCP server lokal. Pengguna tetap mengontrol pembagian data dengan tombol eksplisit.

3. **ChatGPT/Gemini/Claude web** tidak dapat dijangkau dari aplikasi lokal tanpa relay yang didukung resmi. Iris belum menyediakan relay tersebut. Untuk saat ini, gunakan API resmi (OpenAI-compatible/Gemini), CLI/agent resmi (OpenCode/Codex), atau MCP client desktop.

4. **Kredensial**: API key dapat berasal dari environment variable atau Windows Credential Manager (service `Iris`, username `provider:<id>:api_key`) dan dikelola dari Settings. Secret tidak pernah ditulis ke `config.toml`, SQLite, log, atau event. Login web/OAuth end-to-end di dalam Iris belum diimplementasikan; untuk akun ChatGPT/Codex digunakan login CLI resmi.

5. **Normalisasi error & usage**: semua adapter memetakan kegagalan ke kategori tetap (`auth`, `rate_limited`, `quota_exceeded`, `not_found`, `network`, `timeout`, `command`, `invalid_response`, `http`, dll.). Usage resmi dinormalisasi (`prompt_tokens`, `completion_tokens`, `total_tokens`, `provider_raw`) dan disimpan di `provider_usage`.

## Rencana Tahap Berikut

- Remote MCP gateway (MMG) dengan autentikasi dan allowlist eksplisit agar Claude web dapat mengakses Iris lokal.
- Tool `browser.*` / `desktop.*` di atas API resmi dengan approval ketat.
- UI memory manager, link viewer, dan pencarian global.
- Login akun web resmi (OAuth/device flow) bila provider menyediakan jalur resmi yang sesuai.
- System tray, installer MSI/MSIX, dan code signing.

Setiap penambahan provider wajib melewati review: apakah jalurnya resmi/terdokumentasi, apakah memerlukan ekstraksi sesi/cookie (jika ya → ditolak), dan apakah data yang dikirim dibatasi pada percakapan yang dibagikan eksplisit.
