# Iris Remote MCP Relay (Vercel)

Aplikasi Node/TypeScript ini menjalankan **remote MCP gateway** Iris di Vercel supaya klien MCP (Claude, Cursor, MCP Inspector, dll.) dapat memanggil 17 tool Iris yang sama dengan MCP stdio. Tool tetap dieksekusi di komputer pengguna oleh `iris-bridge relay`; gateway hanya meneruskan job lewat antrean Upstash Redis. Komputer lokal **tidak membuka port masuk apa pun**—worker hanya melakukan polling keluar lewat HTTPS.

```text
Klien MCP ──HTTPS (Bearer MCP token)──▶ /api/mcp (Vercel)
                                             │
                                     Upstash Redis (TTL pendek)
                                             │
iris-bridge relay (lokal) ──poll/result──────┘
   (Bearer worker token, hanya koneksi keluar)
```

Desain lengkap ada di [`../docs/mcp-integration.md`](../docs/mcp-integration.md) dan [`../docs/security.md`](../docs/security.md).

## Endpoint

| Route | Metode | Auth | Fungsi |
|---|---|---|---|
| `/api/mcp` | POST | `Authorization: Bearer <IRIS_RELAY_MCP_TOKEN>` | MCP Streamable HTTP (`mcp-handler`), 17 tools. Mendukung klien legacy `2025-11-25` (initialize + SSE) dan stateless `2026-07-28` (header `MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name`). |
| `/api/relay/poll` | POST | `Authorization: Bearer <IRIS_RELAY_WORKER_TOKEN>` | Worker lokal mengambil satu job; sekaligus memperbarui heartbeat. |
| `/api/relay/result` | POST | `Authorization: Bearer <IRIS_RELAY_WORKER_TOKEN>` | Worker lokal mengirim hasil/error job. |
| `/api/health` | GET/HEAD | — | Health check statis, tidak menyentuh Redis. |

Token MCP dan worker **wajib berbeda**; token MCP tidak bisa memakai endpoint worker dan sebaliknya. Perbandingan token memakai SHA-256 + `timingSafeEqual`.

## Environment Variables

| Variabel | Wajib | Keterangan |
|---|---|---|
| `IRIS_RELAY_MCP_TOKEN` | ya | Bearer token untuk klien MCP, minimal 16 karakter. |
| `IRIS_RELAY_WORKER_TOKEN` | ya | Bearer token untuk `iris-bridge relay`, minimal 16 karakter, harus berbeda dari token MCP. |
| `IRIS_GATEWAY_IDENTITY_SECRET` | tidak | Secret HMAC-SHA256 minimal 32 karakter untuk memverifikasi envelope identitas Claude 1-4 dari Multi-MCP Gateway; samakan dengan `MMG_IRIS_IDENTITY_SECRET` di gateway. Tanpa ini panggilan tanpa envelope tetap berjalan normal. |
| `IRIS_KV_REST_API_URL` / `IRIS_KV_REST_API_TOKEN` | ya untuk Upstash | Nama yang dihasilkan integrasi Vercel Marketplace saat memakai prefix proyek `IRIS_`; didukung otomatis. |
| `UPSTASH_REDIS_REST_URL` / `UPSTASH_REDIS_REST_TOKEN` atau `KV_REST_API_URL` / `KV_REST_API_TOKEN` | ya untuk Upstash | Alternatif nama standar Upstash/Vercel. |
| `IRIS_RELAY_KEY_PREFIX` | tidak | Prefix semua key Redis. Default `iris:relay:v1`. Wajib unik jika database dipakai bersama project lain. |
| `IRIS_RELAY_WAIT_MS` | tidak | Batas tunggu klien MCP dalam ms. Default 45000; nilai di-clamp 3000–55000. |
| `IRIS_RELAY_STORE` | tidak | Default `upstash`. Nilai `memory` hanya untuk test/local non-produksi dan ditolak bila `VERCEL_ENV=production`. |

Jangan pernah commit `.env`, `.env.local`, atau token asli. Contoh ada di [`.env.example`](.env.example).

## 1. Siapkan Upstash Redis

1. Buat proyek Vercel (disarankan lewat integrasi Git dengan **Root Directory** `remote`).
2. Di Vercel Marketplace, tambahkan **Upstash Redis** ke proyek tersebut untuk environment Production (dan Preview bila ingin preview ikut berfungsi).
3. Pastikan environment variable REST Upstash tersedia ke Functions. Integrasi Vercel Marketplace dapat memberi prefix nama proyek, misalnya `IRIS_KV_REST_API_URL`/`IRIS_KV_REST_API_TOKEN`; relay mendukung nama berprefix tersebut dan nama standar `UPSTASH_REDIS_REST_*` / `KV_REST_API_*`.

Adapter Upstash hanya memakai perintah Redis dasar (`GET`, `SET`, `RPUSH`, `LPOP`, `DEL`, `EVAL`) dengan Lua script satu perintah per request, dan mematikan auto-pipelining agar konsumsi request Upstash minimal.

### Berbagi database Upstash dengan project lain

Relay ini aman memakai database Upstash yang sama dengan project lain (misalnya `multi-mcp-gateway`) **selama prefix key-nya berbeda**. Semua key Iris memakai prefix `IRIS_RELAY_KEY_PREFIX` (default `iris:relay:v1`), dan semua Lua script hanya menyentuh key berprefix tersebut.

Namun free tier Upstash (sekitar 500.000 command/bulan, 250 MB, dan 10 GB bandwidth) dibagi bersama seluruh project di database tersebut. Perkiraan konsumsi Iris:

- Idle poll 10 detik selama 24/7 ≈ **259.000 command/bulan** (belum termasuk polling saat aktif).
- Active window 30 detik dengan poll 300 ms ≈ **100 command tambahan per tool call**.
- Polling `takeResult` dari MCP caller menambah beberapa command lagi per panggilan.

Jika harus berbagi database:

- Buat database terpisah dulu bila akun/kuota Vercel memungkinkan.
- Jika hanya bisa satu database, set `IRIS_RELAY_KEY_PREFIX` ke nilai unik yang tidak dipakai project lain, misalnya `iris:relay:prod`.
- Pantau pemakaian command di dashboard Upstash dan jangan jalankan worker 24/7 jika tidak perlu.
- Untuk menghemat kuota, worker dapat diatur lewat `IRIS_RELAY_IDLE_POLL_MS` (mis. `20000`) dan `IRIS_RELAY_ACTIVE_WINDOW_MS` (mis. `5000`) dengan konsekuensi latensi pengambilan job sedikit lebih lama.

## 2. Buat Token Kuat

Jalankan di PowerShell (menghasilkan dua token acak 32 byte, Base64):

```powershell
$rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
$bytes = New-Object byte[] 32
$rng.GetBytes($bytes)
$mcpToken = [Convert]::ToBase64String($bytes)
$rng.GetBytes($bytes)
$workerToken = [Convert]::ToBase64String($bytes)
$mcpToken
$workerToken
# simpan $workerToken untuk langkah 4, lalu hapus variabel dari sesi:
# Remove-Variable mcpToken, workerToken, bytes
```

Set keduanya di Vercel Project → Settings → Environment Variables (Production; Preview opsional):

- `IRIS_RELAY_MCP_TOKEN` = token pertama
- `IRIS_RELAY_WORKER_TOKEN` = token kedua

Atau lewat Vercel CLI, jalankan dari folder `remote/`:

```powershell
npx vercel env add IRIS_RELAY_MCP_TOKEN production
npx vercel env add IRIS_RELAY_WORKER_TOKEN production
```

Bila salah satu token dirotasi, perbarui Vercel dan worker lokal **bersamaan**; token lama langsung tidak berlaku.

## 3. Deploy ke Vercel

Dari folder `remote/`:

```powershell
npm install
npm run typecheck
npm test
npx vercel --prod
```

`vercel.json` mengatur `api/**/*.ts` dengan `maxDuration: 60` detik. Semua import relatif antar-file TypeScript wajib memakai akhiran `.js` (mis. `../lib/api.js`) agar resolusi ESM Node di Vercel berhasil; tanpa itu Functions akan gagal dengan `FUNCTION_INVOCATION_FAILED` / `ERR_MODULE_NOT_FOUND`.

Jika proyek Vercel memakai **Root Directory** `remote`, deploy lewat CLI dari root repo dengan `npx vercel deploy --prod --scope <team> --project <nama-proyek>`, bukan dari dalam folder `remote/` (CLI akan mencari `remote/remote`).

Setelah deploy, cek health dan pastikan endpoint MCP tanpa token mengembalikan `401`, bukan `500`:

```powershell
Invoke-RestMethod https://<project-anda>.vercel.app/api/health
# { ok = True; service = iris-remote-mcp; version = 0.3.0 }
```

Jika health sudah `200` tetapi MCP mengembalikan `500` dengan body `{"error":"relay_misconfigured"}`, periksa nama environment variable Upstash (termasuk prefix proyek seperti `IRIS_KV_REST_API_URL`).

### Development lokal (opsional)

Test unit dan E2E tidak membutuhkan akun Vercel. Untuk mencoba endpoint lewat Vercel CLI:

```powershell
npx vercel link
npx vercel env pull .env.local
npx vercel dev
```

Tanpa Upstash, isi `IRIS_RELAY_STORE=memory` di `.env.local` (jangan pernah di production).

## 4. Jalankan Worker Lokal

Build lalu simpan **worker token** (bukan token MCP) ke Windows Credential Manager. `relay store-token` membaca satu baris dari stdin dan menyimpannya sebagai service `Iris`, username `relay:worker_token`:

```powershell
cargo build --release -p iris-bridge

$secure = Read-Host "Worker token" -AsSecureString
$bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
try {
  [Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr) | .\target\release\iris-bridge.exe relay store-token
} finally {
  [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
}

.\target\release\iris-bridge.exe relay https://<project-anda>.vercel.app
```

Alternatif tanpa Credential Manager (token ada di environment proses):

```powershell
$env:IRIS_RELAY_WORKER_TOKEN = "<worker-token>"
.\target\release\iris-bridge.exe relay https://<project-anda>.vercel.app
```

Atau pakai `IRIS_RELAY_URL=https://<project-anda>.vercel.app` lalu `iris-bridge relay` tanpa argumen. Hapus token tersimpan dengan:

```powershell
.\target\release\iris-bridge.exe relay clear-token
```

Worker memakai database dan `config.toml` yang sama dengan Iris Desktop (`%APPDATA%\Iris` atau `IRIS_DATA_DIR`), menjalankan tool lewat `IrisMcpServer::call_tool` yang sama dengan MCP stdio, dan tetap tunduk pada permission/approval/workspace policy. Iris Desktop tidak harus terbuka; untuk aksi yang butuh approval, buka Desktop lalu setujui.

Variabel tuning opsional worker:

| Variabel | Default | Rentang | Fungsi |
|---|---|---|---|
| `IRIS_RELAY_IDLE_POLL_MS` | 10000 | 250–60000 | Interval polling saat idle. |
| `IRIS_RELAY_ACTIVE_POLL_MS` | 300 | 100–5000 | Interval polling setelah ada aktivitas. |
| `IRIS_RELAY_ACTIVE_WINDOW_MS` | 30000 | 1000–300000 | Lama mode polling cepat setelah aktivitas terakhir. |
| `IRIS_RELAY_HTTP_TIMEOUT_MS` | 15000 | 2000–60000 | Timeout tiap request HTTP worker. |

URL relay hanya menerima `http://` atau `https://` tanpa username/password, query, atau fragment. Produksi harus memakai `https://`.

## 5. Hubungkan Klien MCP

- **URL**: `https://<project-anda>.vercel.app/api/mcp`
- **Header**: `Authorization: Bearer <IRIS_RELAY_MCP_TOKEN>`
- **Transport**: Streamable HTTP

Untuk MCP Inspector, pilih transport Streamable HTTP, masukkan URL dan header di atas. Klien lain yang mendukung custom header bisa memakai URL + header yang sama.

> **Penting:** relay ini memakai static bearer token. Connector seperti Claude web custom connector dapat mewajibkan alur OAuth (authorization server + callback) dan belum tentu menerima header `Authorization` statis. Relay ini belum mengimplementasikan OAuth; gunakan klien yang mendukung custom header atau tambahkan OAuth di lapisan depan sebelum membuka akses publik.

## Perilaku Antrean & Timeout

- Klien MCP menunggu hasil hingga `IRIS_RELAY_WAIT_MS` (default 45 detik; fungsi Vercel dibatasi 60 detik).
- Jika worker belum pernah heartbeat dalam 60 detik terakhir, panggilan gagal cepat dengan pesan “Iris Bridge lokal sedang offline” (tidak menunggu habis).
- Selama menunggu, `/api/mcp` melakukan polling hasil dengan backoff 150 ms → 1000 ms.
- Job yang diklaim tetapi tidak dikonfirmasi dalam 30 detik dikembalikan ke antrean; worker menyimpan cache 256 hasil terakhir di memori agar klaim ulang tidak mengeksekusi tool dua kali.
- Hasil disimpan dengan TTL 180 detik dan diambil tepat satu kali; hasil yang terlambat setelah klien timeout akan kedaluwarsa.
- Argumen job disimpan sementara di Upstash Redis. Jangan menganggap antrean ini sebagai penyimpanan permanen atau terenkripsi end-to-end.
- Request worker yang gagal karena jaringan di-retry dengan exponential backoff; pengiriman hasil di-retry hingga 3 kali.

## Testing

Test berjalan tanpa akun Vercel/Upstash:

```powershell
npm run typecheck
npm test                  # relay unit/HTTP + Lua Upstash via Redis lokal (auto-skip bila redis-server tidak ada)
npm run test:upstash      # hanya test adapter Upstash
cargo build -p iris-bridge
npm run test:e2e          # real Rust worker + 17 tools via HTTP relay
npm run test:all
```

- `tests/relay.test.ts`: auth/config, prefix Redis, kredensial Upstash berprefix `IRIS_`, memory store, HTTP API, SSE, 17 tools, idempotensi, error/timeout, protokol MCP `2025-11-25` dan `2026-07-28`.
- `tests/upstash.test.ts`: menjalankan Lua script produksi melalui `@upstash/redis` terhadap `redis-server` lokal lewat shim REST, termasuk isolasi dua prefix dalam satu database. Butuh `redis-server` di PATH atau `IRIS_TEST_REDIS_SERVER`; test di-skip bila tidak tersedia.
- `tests/e2e.test.ts`: menjalankan binary Rust `iris-bridge relay` sungguhan terhadap server HTTP lokal, lalu memanggil 17 tool (termasuk approval gate, memory, handoff, delegasi). Default binary `target/debug/iris-bridge.exe`; override dengan `IRIS_BRIDGE_BIN`. Test di-skip bila binary belum dibuild.

Total saat ini: 16 test relay/Upstash + 1 E2E worker Rust.

## Batasan Saat Ini

- Hanya static bearer token; belum ada OAuth/consent screen untuk connector yang mewajibkannya.
- Belum ada rate limiting aplikasi; andalkan token acak kuat, kuota Vercel/Upstash, dan rotasi token.
- Adapter Upstash diuji terhadap Redis lokal via shim REST dan deployment production di Vercel (health 200, auth 401 tanpa token). E2E dengan worker sungguhan tetap perlu dijalankan setelah token dan worker lokal dikonfigurasi.
- Payload job/result melewati Upstash Redis untuk sementara (TTL pendek); tidak ada enkripsi end-to-end tambahan di atas TLS/at-rest Upstash.
- Tidak ada progress streaming per-tool; satu panggilan MCP menunggu satu hasil terstruktur.
