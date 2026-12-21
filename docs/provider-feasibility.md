# Kelayakan Provider & Kepatuhan Jalur Resmi

Dokumen ini merangkum jalur integrasi yang layak untuk Iris sesuai prinsip **hanya jalur resmi** dan **tanpa ekstraksi cookie/session token**. Bukan nasihat hukum; selalu periksa ulang terms of service provider sebelum menambah adapter baru.

## Ringkasan Matriks

| Provider / Jalur | Status di Iris | Mekanisme | ToS / risiko | Catatan |
|---|---|---|---|---|
| **Iris Echo** | Diimplementasikan (default) | Lokal, in-process | Tidak ada | Untuk demo/test offline, bukan model AI. |
| **OpenCode CLI** | Diimplementasikan | `opencode run <prompt>` sebagai child process | Bergantung pada CLI & penyedia model yang dikonfigurasi pengguna | Hanya memakai CLI resmi yang sudah terpasang/login oleh pengguna. |
| **OpenAI-compatible HTTP API** | Diimplementasikan | `POST {base_url}/chat/completions`, API key dari env | Resmi (API berbayar/kuota sesuai akun) | Bisa diarahkan ke endpoint compatible resmi lain dengan mengubah `openai_base_url`/`openai_model`. |
| **Claude Desktop via MCP** | Diimplementasikan (sisi server) | `iris-bridge mcp` stdio, dikonfigurasi di MCP client | Resmi: MCP didukung Claude Desktop pada paket/versi yang mengaktifkan fitur ini | Eksplisit: pengguna menandai percakapan aktif; Claude memanggil tools. |
| **Claude web (free/web)** | Belum (di luar MVP) | Akan butuh remote MCP/connector resmi (relay MMG) | Tidak boleh otomasi UI/cookie | Rancangan menyebut MMG gateway; belum diimplementasikan. |
| **ChatGPT web / desktop** | Belum | Tidak ada API publik untuk menyuntikkan harness; integrasi resmi adalah API | Otomasi web berisiko melanggar ToS | Opsi resmi: OpenAI API (sudah didukung lewat provider OpenAI-compatible). |
| **Gemini web** | Belum | Integrasi resmi: Gemini API | Otomasi web berisiko melanggar ToS | Dapat ditambah adapter API resmi di tahap berikut. |
| **Browser/Desktop automation** | Kategori policy ada, tool belum | Akan memakai API/UI Automation resmi | Perlu approval (`browser`/`desktop` default `ask`) | Dijadwalkan setelah MVP. |

## Keputusan Implementasi

1. **Tidak ada** modul yang membaca cookie browser, `localStorage`, session token, atau mengemudikan halaman web gratis secara otomatis. Kode provider hanya berisi:
   - `EchoProvider` (lokal),
   - `OpenCodeProvider` (menjalankan command CLI yang dapat dikonfigurasi),
   - `OpenAiCompatibleProvider` (HTTP resmi dengan Bearer token dari env).

2. **Claude Desktop** adalah jalur "gratis/berlangganan" yang paling bersih untuk integrasi lintas-AI: Iris bertindak sebagai MCP server lokal. Pengguna tetap mengontrol pembagian data dengan tombol eksplisit.

3. **ChatGPT/Gemini/Claude web** tidak dapat dijangkau dari aplikasi lokal tanpa relay yang didukung resmi. Iris belum menyediakan relay tersebut. Untuk saat ini, gunakan API resmi, CLI/agent resmi, atau MCP client desktop.

4. **Kredensial**: API key hanya dari environment variable. Login akun provider dan penyimpanan kredensial di Windows Credential Manager/DPAPI adalah pekerjaan tahap berikut (crate `accounts` di database sudah disiapkan).

## Rencana Tahap Berikut

- Adapter Gemini API resmi (generateContent) dengan API key env.
- Remote MCP gateway (MMG) dengan autentikasi dan allowlist eksplisit agar Claude web dapat mengakses Iris lokal.
- Integrasi Windows Credential Manager/DPAPI untuk akun resmi.
- Tool `browser.*` / `desktop.*` di atas API resmi dengan approval ketat.

Setiap penambahan provider wajib melewati review: apakah jalurnya resmi/terdokumentasi, apakah memerlukan ekstraksi sesi/cookie (jika ya → ditolak), dan apakah data yang dikirim dibatasi pada percakapan yang dibagikan eksplisit.
