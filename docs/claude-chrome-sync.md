# Claude in Chrome 1-4 (panel baca-saja)

Fitur ini menyinkronkan pesan pengguna dan jawaban akhir dari empat akun Claude
yang dipakai lewat profil Chrome ke satu percakapan Iris yang sedang **Dibagikan**.
Ini bukan scraping `claude.ai`, bukan pemakaian cookie, dan bukan otomasi browser.
Semua koneksi memakai connector MCP manual per akun.

## Arsitektur singkat

1. **Multi-MCP Gateway** membuat empat URL connector unik dari
   `MMG_CLAUDE_LINK_SECRET`. Path `/claude/<token>/mcp` menentukan slot
   `claude-1`..`claude-4`; token tidak pernah menjadi argumen tool.
2. Untuk panggilan ke upstream `iris`, gateway membuang `account_id`/`provider`
   bebas dari klien lalu menambahkan envelope `_iris_identity` yang ditandatangani
   HMAC-SHA256 dengan `MMG_IRIS_IDENTITY_SECRET`.
3. **Iris Relay** (`remote/`) memverifikasi envelope dengan
   `IRIS_GATEWAY_IDENTITY_SECRET` (harus sama), membuang envelope dari argumen,
   dan menaruh `claudeAccount` sebagai field job terpisah. Panggilan tanpa envelope
   tetap berjalan seperti sebelumnya.
4. **Iris Bridge worker** memanggil `IrisMcpServer::call_tool_as`, sehingga identitas
   terverifikasi tiba di luar argumen tool. Server hanya mengizinkan baca
   (`get_active_conversation`, `get_messages`, `get_conversation_context`) dan
   `append_message` ke chat yang sedang dibagikan. Tool tulis lain ditolak.
5. Pesan disimpan dengan provider dan `account_id` dari identitas server, `source`
   `claude_chrome`, role hanya `user`/`assistant`, dan idempotency yang diberi
   namespace akun. Pemeriksaan "chat sedang dibagikan" dan penyimpanan berjalan
   dalam satu transaksi SQLite.
6. Iris Desktop menampilkan tab/panel **Claude 1**..**Claude 4** hanya-baca. Panel
   ini tidak punya kolom input, tombol kirim, delegasi, maupun handoff, dan bukan
   tujuan yang dapat dipilih provider lain. Perilaku provider lain tidak berubah.

## Konfigurasi

Multi-MCP Gateway:

- `MMG_CLAUDE_LINK_SECRET`: minimal 32 karakter, untuk menurunkan URL unik.
- `MMG_IRIS_IDENTITY_SECRET`: minimal 32 karakter, untuk menandatangani identitas.
- Jalankan `multi-mcp-gateway --claude-urls https://<domain-gateway>` untuk
  mencetak empat URL berlabel `Claude 1`..`Claude 4`.

Iris Relay (Vercel):

- `IRIS_GATEWAY_IDENTITY_SECRET`: harus sama dengan `MMG_IRIS_IDENTITY_SECRET`.

Tanpa env tersebut, endpoint `/mcp` dan provider lain tetap berjalan seperti biasa.

## Pemetaan profil Chrome dan pemasangan manual

1. Di Iris Desktop buka **Settings > Claude in Chrome**.
2. Empat slot **Claude 1**–**Claude 4** awalnya kosong (**Not set**). Klik
   **+ Add Account** untuk membuka modal pemilih profil Chrome. Iris hanya membaca
   file `Local State` Chrome (`profile.profiles_order` + `profile.info_cache`) dan
   tidak pernah membaca cookie atau menjalankan browser.
3. Di modal, periksa nama, email/hint akun, dan profile key, lalu klik
   **Select for Claude N**. Profil yang dipilih mengisi nomor kosong terendah
   (`Claude 1`, lalu `Claude 2`, dst.).
4. Jika profil sudah dipakai slot lain, Iris menolak dan menampilkan pesan bahwa
   profil itu sudah digunakan oleh Claude N. Hapus dulu dari slot tersebut jika ingin
   memakainya di nomor lain.
5. Tombol **Remove** pada baris Claude N menghapus pasangan profil tersebut dan
   membebaskan nomor N kembali; nomor slot lain tidak bergeser. Ini bisa dipakai
   untuk mengganti profil Claude N atau berhenti memakai slot tersebut.
4. Di tiap profil Chrome/akun Claude yang sesuai, pasang custom connector dengan
   URL slot yang sama, lalu pasang skill
   [`skills/iris-claude-sync/SKILL.md`](../skills/iris-claude-sync/SKILL.md). Skill
   ini terpisah dari `/iris`; `/iris` tetap baca-saja.

Panduan langkah demi langkah: [`skills/iris-claude-sync/INSTALL.md`](../skills/iris-claude-sync/INSTALL.md).

## Kriteria uji

- Percakapan uji tiap akun muncul di chat yang sama dengan label `Claude 1`..`4`
  yang benar, tanpa impor riwayat lama.
- Retry dengan idempotency key yang sama tidak membuat pesan ganda; kunci antar
  akun tidak saling bertabrakan.
- Setelah **Bagikan ke MCP** dimatikan, `append_message` dari identitas Claude
  ditolak di server dan tidak ada pesan baru.
- Restart Iris/gateway tidak mengubah ikatan profil maupun urutan `Claude 1`..`4`.
- Argumen `account_id`/`provider` palsu dari Claude ditolak/dibuang; envelope
  identitas palsu ditolak relay.
- Provider lain dan klien MCP non-Claude tetap berperilaku seperti sebelumnya.
