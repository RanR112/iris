# Pemasangan Claude Sync (Claude 1-4, hanya-baca di Iris)

Panduan ini manual dan per akun. Skill ini **terpisah** dari `/iris`; jangan ubah
skill `/iris` menjadi penulis.

## 1. Siapkan gateway dan Iris Relay

Di Multi-MCP Gateway (lokal/VPS/Vercel) set dua secret acak minimal 32 karakter:

- `MMG_CLAUDE_LINK_SECRET` - menurunkan empat URL/token akun unik.
- `MMG_IRIS_IDENTITY_SECRET` - menandatangani identitas akun ke Iris Relay.

Di Iris Relay (Vercel) set secret yang **sama** dengan `MMG_IRIS_IDENTITY_SECRET`:

- `IRIS_GATEWAY_IDENTITY_SECRET`

Gateway meneruskan identitas hanya ke upstream yang id-nya `iris` di `mmg.toml`.
Relay Iris tidak mengubah perilaku provider/klien lain bila tidak ada envelope
identitas yang valid.

## 2. Cetak empat URL unik

Jalankan di mesin/operator yang memiliki `MMG_CLAUDE_LINK_SECRET`:

```powershell
multi-mcp-gateway --claude-urls https://<domain-gateway-anda>
```

Hasilnya empat URL `/claude/<token-unik>/mcp` berlabel `Claude 1` sampai `Claude 4`.
Perlakukan URL seperti kata sandi: jangan dibagikan, jangan dimasukkan ke chat, dan
jangan memakai URL akun yang sama di dua akun Claude.

## 3. Petakan profil Chrome lebih dulu

1. Buka Iris Desktop > **Settings > Claude in Chrome**.
2. Empat slot **Claude 1**–**Claude 4** awalnya **Not set**. Klik **+ Add Account**
   untuk membuka modal pemilih profil Chrome. Iris hanya membaca metadata
   `Local State` Chrome (tidak membaca cookie, tidak menjalankan Chrome).
3. Pilih profil untuk **Claude N** berikutnya lewat tombol **Select for Claude N**.
   Jika profil itu sudah dipakai slot lain, Iris menampilkan pesan bahwa profil
   tersebut sudah digunakan oleh Claude N dan tidak mengubah pemetaan.
4. Gunakan tombol **Remove** pada baris Claude N untuk membebaskan nomor tersebut:
   bisa untuk mengganti profil Claude N atau berhenti memakai slot itu. Nomor slot
   lain tidak bergeser. Pemetaan tersimpan di SQLite dan bertahan setelah restart.

## 4. Pasang konektor dan skill di tiap akun Claude

Untuk setiap slot `N` (1-4), lakukan **manual** di profil Chrome yang akun Claude-nya
sudah dikonfirmasi sebagai `Claude N`:

1. Di akun Claude tersebut, tambahkan custom connector MCP memakai **URL ke-N** dari
   langkah 2. Jangan memakai URL slot lain.
2. Pasang skill [`skills/iris-claude-sync/SKILL.md`](SKILL.md) atau salin
   instruksinya ke instruksi akun. Skill ini harus diizinkan memanggil
   `append_message`; tool tulis Iris lain tetap ditolak server untuk identitas
   Claude.
3. Ulangi untuk empat akun. Dua akun tidak boleh memakai URL yang sama.

Jangan melakukan scraping `claude.ai`, memakai cookie, atau otomasi browser. Semua
pemasangan konektor dan skill dilakukan operator secara manual.

## 5. Uji penerimaan

1. Buka percakapan di Iris dan tekan **Bagikan ke MCP** hingga status **Dibagikan**.
2. Di satu profil Chrome, kirim pesan ke Claude tentang percakapan itu. Iris harus
   menampilkan tab/panel `Claude N` sesuai profil, tanpa kolom input, tombol kirim,
   delegasi, atau handoff. Pesan `user` dan jawaban `assistant` tersimpan sekali.
3. Ulangi permintaan yang sama saat koneksi timeout; kunci idempotensi harus dicek
   ulang sehingga tidak ada pesan ganda.
4. Matikan **Bagikan ke MCP**, lalu minta Claude menulis lagi. Server harus menolak
   dan tidak ada pesan baru.
5. Restart Iris dan gateway. Konfirmasi profil dan nomor `Claude 1-4` harus tetap.
