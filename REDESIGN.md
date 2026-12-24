# REDESIGN.md: Tampilan Iris Desktop "Iris Bloom"
 
Dokumen ini adalah instruksi untuk **opencode**. Kerjakan fase demi fase, dan jangan lanjut sebelum fase berjalan lolos verifikasi.
 
## 0. Aturan wajib
 
1. Stack tetap **Rust + egui/eframe 0.38.1**. Jangan pindah ke web, Tauri, atau framework lain.
2. Ubah **hanya tampilan**, di `crates/iris-ui/` (dan `crates/iris-desktop/src/main.rs` bila perlu untuk jendela). Jangan sentuh logika core, permission, tools, MCP, atau bridge.
3. Semua aksi yang ada harus tetap ada dan berperilaku sama: kirim pesan, bagikan ke MCP, pilih provider dan handoff, approval setujui/tolak, restart bridge, autostart, simpan pengaturan, simpan/hapus API key, memori, tautan, pencarian, tray.
4. Keamanan: modal persetujuan tetap menampilkan nama tool, kategori, percakapan, dan **argumen lengkap**. Jangan memotong argumen. Jangan menambah tombol atau pintasan keyboard yang menyetujui tanpa klik.
5. Teks UI tetap Bahasa Indonesia.
6. Sebelum memakai API egui, cek signature-nya di sumber crate versi 0.38 (`~/.cargo/registry`). Nama API di dokumen ini adalah arahan.
7. Jangan commit kecuali diminta pemilik proyek.
 
## 1. Bug prioritas: modal persetujuan terlalu panjang
 
**Gejala:** argumen tool yang panjang (misalnya `fs.write_file` berisi satu dokumen) membuat jendela persetujuan melebihi layar, sehingga tombol setujui/tolak sulit dijangkau.
 
**Penyebab:** di `approval_modal` (`crates/iris-ui/src/app.rs`), argumen ditampilkan dengan `egui::Label` tanpa `ScrollArea`.
 
**Perbaikan (kerjakan di fase 2, sebelum perubahan tampilan lain):**
- Bungkus argumen dengan `ScrollArea::vertical()`, tinggi maks `min(320 px, 45% tinggi layar)`.
- Header dan baris tombol berada **di luar** ScrollArea, sehingga selalu terlihat.
- Argumen tetap utuh, tidak dipotong.
- Uji dengan konten 500 baris pada jendela 960x600.
 
## 2. Referensi dan yang diambil
 
| Referensi | Diambil | Tidak diambil |
|---|---|---|
| [Linear, design refresh](https://linear.app/now/behind-the-latest-design-refresh) | Sidebar lebih redup dari area kerja, teks non-aktif diredam, border halus, ikon kecil, padding vertikal lega | Gaya issue tracker yang padat |
| [Linear, UI redesign](https://linear.app/now/how-we-redesigned-the-linear-ui) | Alignment ketat dan hierarki navigasi; tema diturunkan dari sedikit variabel | Theme generator kustom |
| [Raycast (ringkasan tidak resmi)](https://www.shadcn.io/design/raycast/raw) | Kedalaman lewat tangga permukaan 4 tingkat, bukan bayangan; chip kecil | Aksen merah |
| [Claude Code desktop redesign](https://claude.com/blog/claude-code-desktop-redesign) | Sidebar sebagai pusat daftar sesi; detail tool bisa diringkas | Panel drag-and-drop, terminal, editor |
| Logo Iris | Warna aksen: biru-ungu, anggrek, emas | Gradasi di permukaan besar |
 
Penggabungan: **struktur Linear + kedalaman Raycast + alur percakapan ala aplikasi Claude + warna logo Iris**.
 
## 3. Warna
 
Hasil sampling `resources/icons/iris-logo.png` (piksel dikelompokkan kasar): biru-ungu `#3030F0`-`#7050F0`, biru `#3070F0`/`#3090F0`, anggrek `#D090F0`/`#B070F0`, emas `#F0D070`/`#F0B050`, navy `#101090`.
 
Warna logo **dipakai**. Biru jenuh `#3030F0` tidak dipakai untuk teks karena terlalu gelap di atas latar. Netral dibuat navy keunguan agar senada.
 
| Token di `theme.rs` | Hex | Pakai |
|---|---|---|
| `SIDEBAR_BG` | `#0B0A14` | Sidebar (paling gelap) |
| `BG` | `#100F1C` | Area utama |
| `SURFACE` | `#171527` | Kartu |
| `SURFACE_ALT` | `#201D36` | Hover, item aktif, popup |
| `INPUT_BG` | `#0D0C18` | Field |
| `BORDER_SUBTLE` (baru) | `#252238` | Pemisah, tepi kartu |
| `BORDER` | `#35314F` | Tepi field dan popup |
| `TEXT` | `#ECEAF8` | Teks utama |
| `MUTED` | `#A3A0BF` | Teks sekunder |
| `FAINT` (baru) | `#8A87A8` | Metadata |
| `ACCENT` | `#A996FF` | Teks/ikon aksen, fokus, indikator aktif |
| `ACCENT_FILL` (baru) | `#6A4BE8` | Tombol utama, teks putih (kontras 5.55:1) |
| `ACCENT_SOFT` | `#241E4A` | Seleksi |
| `GOLD` (baru) | `#F0CC6A` | Status "Dibagikan ke MCP" saja |
| `ORCHID` (baru) | `#D095F0` | Peran Tool |
| `INFO` (baru) | `#5AA2F5` | Tautan |
| `SUCCESS` | `#4CC38A` | Sukses |
| `WARNING` | `#F29D4B` | Peringatan (oranye, agar beda dari emas) |
| `DANGER` | `#F06A6A` | Error, risiko tinggi |
| `USER_BUBBLE` | `#241E4A` | Pesan pengguna |
 
Hapus `ASSISTANT_BUBBLE` dan `TOOL_BUBBLE` setelah tidak dipakai. Pindahkan semua `Color32::from_rgb` di `app.rs` ke token `theme.rs`.
 
## 4. Tipografi, jarak, bentuk
 
- **Font:** muat `C:\Windows\Fonts\segoeui.ttf` saat runtime sebagai Proportional utama, dan `seguisb.ttf` sebagai family `semibold` untuk judul. Jika gagal dibaca, pakai font bawaan tanpa panic. Font bawaan tetap jadi fallback.
- **Ukuran:** Display 28, Heading 18, Body 14.5, Button 13.5, Small 12, Mono 13.
- **Spasi:** 4, 8, 12, 16, 24, 32 sebagai konstanta `SP_1`..`SP_6`.
- **Radius:** kontrol 8, kartu 12, composer 16, chip penuh.
- **Bayangan:** hanya untuk modal dan popup.
- **Style:** hover/active mengubah fill, bukan menambah border aksen. `item_spacing` 8x8, `button_padding` 12x7, `interact_size.y` 32.
 
## 5. Ikon
 
Jangan mengandalkan glyph bulatan, bintang, atau panah: ketersediaannya tergantung font. Buat `icons.rs` yang menggambar ikon 16 px dengan `Painter` (chat, tools, memori, cari, pengaturan, plus, share, kirim, titik status, tutup). Jangan menambah dependency ikon tanpa memastikan cocok dengan egui 0.38. Tombol ikon wajib punya `on_hover_text`.
 
## 6. Rancangan layout
 
```text
+------------------+---------------------------------------------+
| [logo] Iris      | Judul percakapan     [Provider v] [Bagikan] |
| [+ Percakapan]   |---------------------------------------------|
|                  |          kolom baca maks 760 px             |
| o Chat           |                      [ pesan pengguna ]     |
| o Tools          |  (logo) Asisten - provider                  |
| o Memori         |  teks jawaban tanpa bubble                  |
| o Cari           |  > Tool: fs.read_file (ringkas, bisa buka)  |
| o Pengaturan     |                                             |
| PERCAKAPAN       |      +------------------------------+       |
|  Judul           |      | Tulis pesan...        [kirim]|       |
|  ...             |      +------------------------------+       |
| * Bridge online  |                                             |
+------------------+---------------------------------------------+
```
 
### Sidebar (lebar 264, min 230, maks 380)
- Header: logo 28 px + "Iris". Versi dan tagline pindah ke tooltip logo.
- Tombol "Percakapan Baru" penuh, `ACCENT_FILL`.
- Navigasi **vertikal** menggantikan `horizontal_wrapped`: baris 32 px, ikon + label. Aktif = `SURFACE_ALT` + garis aksen 3 px di kiri.
- Item percakapan: seluruh baris bisa diklik, judul satu baris dengan elipsis sesuai lebar (bukan potong 26 karakter), metadata `FAINT`. Titik emas jika dibagikan. Tombol bagikan muncul saat hover atau jika sedang dibagikan.
- Footer: status bridge + Restart, approval menunggu, tool sibuk, notice.
 
### Topbar
- Tinggi 52, garis bawah `BORDER_SUBTLE`.
- Kiri: judul dan chip status: "Lokal" (netral) atau "Dibagikan ke MCP" (emas).
- Kanan: ComboBox provider dengan titik status, tombol bagikan. Tooltip lama dipertahankan.
- Banner error: tepi `DANGER`, fill redup, tombol tutup, teks membungkus.
 
### Chat
- Kolom tengah `min(760, lebar_tersedia)`; composer memakai lebar yang sama.
- Pengguna: bubble kanan, maks 80%, `USER_BUBBLE`, tanpa border, radius 16.
- Asisten: tanpa bubble; avatar logo 20 px, label provider kecil, teks selebar kolom.
- Tool: kartu ringkas yang bisa dibuka (`CollapsingHeader`), tepi kiri `ORCHID`, isi monospace. Id unik per `message.id`.
- Sistem: teks kecil di tengah.
- Penanda "via MCP" dipertahankan. Teks tetap bisa diseleksi.
- Composer: satu kartu radius 16, 2 baris awal, tumbuh sampai 8 baris lalu scroll, tombol kirim bulat di dalam kartu, border `ACCENT` saat fokus. Enter kirim, Shift+Enter baris baru (cek `TextEdit::return_key`). Spinner hanya di aliran pesan.
- Keadaan kosong: logo 96 px, "Iris", subjudul, 3 kartu kecil langkah awal (buat percakapan, pilih provider, bagikan ke MCP). Catatan "Iris Echo offline" tetap ada.
 
### Tools, Memori, Cari, Pengaturan
- Buat di `widgets.rs`: `card`, `section_title`, `chip`, `primary_button`, `secondary_button`, `danger_button`, `empty_state`. Ganti `egui::Frame::new()` yang berulang.
- Konten terpusat, maks 880 px, margin 24.
- Tools: form uji di atas; daftar tool berupa baris ringkas dengan chip risk dan decision; riwayat bisa dibuka per item.
- Memori dan Cari: tiap item satu baris judul + cuplikan; aksi di kanan.
- Pengaturan: seksi berjudul (Workspace, Izin, Automasi, Provider, Kredensial, Bridge). **Simpan & Terapkan** di panel bawah yang selalu terlihat. `allow/ask/deny` jadi segmented control (hijau/oranye/merah). Autostart jadi toggle, menggantikan teks `[x]`.
 
### Modal persetujuan
- `egui::Modal` (cek ketersediaannya) atau Window dengan latar digelapkan, lebar 560.
- Chip risiko dan kategori; argumen monospace sesuai perbaikan di bagian 1.
- "Tolak" di kiri (sekunder merah), "Setujui & Jalankan" di kanan. Tidak ada tombol default keyboard. Esc atau klik di luar **tidak** memutuskan apa pun.
 
## 7. Struktur file
 
```text
crates/iris-ui/src/
  lib.rs  brand.rs
  theme.rs      token dan konfigurasi style
  icons.rs      ikon Painter
  widgets.rs    komponen ulang pakai
  app.rs        state, aksi, polling, eframe::App
  app/
    sidebar.rs topbar.rs chat.rs tools.rs
    memory.rs search.rs settings.rs approval.rs
```
 
Modul anak dari `app` bisa mengakses field privat `IrisApp`, jadi tidak perlu membuatnya `pub`.
 
## 8. Fase
 
1. **Baseline:** `cargo build -p iris-desktop` dan `cargo test --workspace`; catat hasil awal.
2. **Perbaiki bug modal** (bagian 1).
3. **Pecah `app.rs`** tanpa mengubah tampilan atau perilaku.
4. **Token, font, style** di `theme.rs`.
5. **`icons.rs` dan `widgets.rs`.**
6. **Sidebar dan topbar.**
7. **Chat, composer, keadaan kosong.**
8. **Tools, Memori, Cari, Pengaturan, modal.**
9. **Rapikan:** hapus token tak terpakai; perbarui tabel warna di `LOGO.md`.
 
Setelah tiap fase: `cargo fmt --all`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`.
 
## 9. Kriteria selesai
 
- [ ] Tidak ada error build dan tidak ada warning clippy baru.
- [ ] Semua aksi di aturan 0.3 dicoba manual dan bekerja.
- [ ] Rapi di 960x600 dan 1200x760, serta skala Windows 100% dan 150%.
- [ ] Tidak ada `Color32::from_rgb` di luar `theme.rs`.
- [ ] Tidak ada kotak glyph hilang.
- [ ] Tombol modal persetujuan selalu terlihat, dan argumen panjang bisa di-scroll sampai habis.
- [ ] Tidak ada pembacaan file atau database baru di fungsi render (repaint berjalan tiap 120 ms).
 
## 10. Di luar lingkup
 
Tema terang, render Markdown, animasi kompleks, title bar kustom. Catat sebagai pekerjaan lanjutan.
 