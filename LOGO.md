# Brief Logo Iris — Universal AI Harness

Dokumen ini adalah instruksi dan gambaran untuk membuat logo resmi **Iris**. Logo harus terasa menyatu dengan produk: aplikasi desktop Windows **local-first** yang menyatukan banyak provider AI, menyimpan konteks secara lokal, dan mengeksekusi tool hanya dengan izin pengguna.

---

## 1. Identitas Produk

| Item | Nilai |
|---|---|
| Nama | **Iris** |
| Nama lengkap | Iris — Universal AI Harness |
| Kategori | Aplikasi desktop Windows (egui/eframe) untuk mengorkestrasi banyak AI/agent |
| Prinsip utama | Local-first, eksplisit, aman, dan tetap di bawah kendali pengguna |
| Pengguna | Developer, power user, dan pengguna yang memakai beberapa AI/CLI sekaligus |
| Kepribadian | Jernih, tenang, presisi, terpercaya, hangat, teknis tetapi tidak dingin/robotik |

**Yang harus dirasakan dari logo:** seperti lensa yang memusatkan banyak sumber cahaya menjadi satu fokus yang jernih. Iris adalah *aperture* yang mempertemukan banyak AI, memory, dan tool ke dalam satu harness lokal yang terkendali.

**Tagline opsional (bukan bagian wajib logo):**
- "One harness. Every AI. Local-first."
- "Banyak AI, satu fokus, tetap lokal."

---

## 2. Makna Visual

Gunakan metafora **iris mata / aperture kamera / lensa** secara abstrak dan geometris:

- **Lingkaran luar** = harness yang membingkai dan mengendalikan.
- **Lingkaran/segmen dalam** = banyak provider, agent, dan tool yang bertemu di satu titik.
- **Titik tengah** = fokus percakapan dan kendali pengguna.
- **Celah kecil pada cincin** (opsional) = pertukaran konteks yang **eksplisit**—terbuka hanya saat pengguna mengizinkan, bukan kebocoran otomatis.
- **Palet gelap dengan aksen indigo/cyan** = aplikasi desktop malam yang tenang, presisi, dan bernuansa alat developer modern.

**Hindari:**
- Bola mata realistis, kelopak mata, atau wajah (terasa creepy/kurang profesional).
- Bunga iris literal atau ilustrasi botani.
- Robot, otak, chip, atau ikon "AI" generik.
- Jaringan node yang terlalu ramai sampai tidak terbaca di ukuran 16 px.
- Gradasi pelangi penuh atau neon berlebihan; logo bukan bendera atau pelangi sastra.
- Huruf/chat bubble di dalam simbol aplikasi.

---

## 3. Arah Konsep

### Konsep utama (direkomendasikan): **Iris Aperture**

App icon berupa tile persegi membulat berwarna navy gelap, berisi tanda iris geometris:

- Cincin luar tegas berwarna **Iris Indigo** (`#708CFF`).
- Cincin dalam atau 2–3 segmen aperture dengan aksen **Signal Cyan** (`#38BDF8`).
- Titik pupil di tengah berwarna terang (`#E6EAF2`) atau cyan dengan kontras tinggi.
- Opsional: satu celah terarah di cincin luar (sekitar jam 1–2) untuk memberi karakter "bridge/portal" tanpa mengurangi keterbacaan.
- Gaya: flat vector, sudut presisi, sedikit gradasi halus, tanpa bayangan berat atau efek 3D.

Tray icon yang saat ini digambar prosedural di `crates/iris-ui/src/app.rs` sudah memakai ide cincin konsentris biru/cyan dengan pupil terang. Jadikan itu fondasi visual, lalu naikkan kualitasnya menjadi logo resmi yang lebih khas.

### Alternatif 1: **Converging Arcs**

Beberapa busur tipis berwarna indigo/cyan saling tumpang tindih membentuk lingkaran iris. Cocok untuk menekankan "banyak provider bertemu di satu fokus". Pastikan tetap terbaca saat disederhanakan menjadi 2–3 bentuk di ukuran kecil.

### Alternatif 2: **Bridge Ring**

Cincin dengan satu node/lubang yang terhubung ke inti melalui jembatan singkat, melambangkan Iris Desktop ↔ Iris Bridge ↔ remote relay. Gunakan hanya jika tetap terlihat sebagai iris/aperture, bukan sekadar donat atau ikon koneksi generik.

---

## 4. Palet Warna

Warna utama harus konsisten dengan tema aplikasi **Iris Bloom** di `crates/iris-ui/src/theme.rs`:

| Peran | Token `theme.rs` | Hex | RGB | Pemakaian |
|---|---|---|---|---|
| Sidebar | `SIDEBAR_BG` | `#0B0A14` | `11, 10, 20` | Sidebar (paling gelap) |
| Latar utama | `BG` | `#100F1C` | `16, 15, 28` | Area utama |
| Permukaan | `SURFACE` | `#171527` | `23, 21, 39` | Kartu |
| Permukaan hover/aktif | `SURFACE_ALT` | `#201D36` | `32, 29, 54` | Hover, item aktif, popup |
| Field | `INPUT_BG` | `#0D0C18` | `13, 12, 24` | Field |
| Pemisah halus | `BORDER_SUBTLE` | `#252238` | `37, 34, 56` | Pemisah, tepi kartu |
| Tepi field/popup | `BORDER` | `#35314F` | `53, 49, 79` | Tepi field dan popup |
| Teks utama | `TEXT` | `#ECEAF8` | `236, 234, 248` | Teks utama |
| Teks sekunder | `MUTED` | `#A3A0BF` | `163, 160, 191` | Teks sekunder |
| Metadata | `FAINT` | `#8A87A8` | `138, 135, 168` | Metadata |
| Aksen teks/ikon | `ACCENT` | `#A996FF` | `169, 150, 255` | Teks/ikon aksen, fokus, indikator aktif |
| Tombol utama | `ACCENT_FILL` | `#6A4BE8` | `106, 75, 232` | Tombol utama, teks putih (kontras 5.55:1) |
| Seleksi | `ACCENT_SOFT` | `#241E4A` | `36, 30, 74` | Seleksi |
| Emas status MCP | `GOLD` | `#F0CC6A` | `240, 204, 106` | Status "Dibagikan ke MCP" saja |
| Peran Tool | `ORCHID` | `#D095F0` | `208, 149, 240` | Peran Tool |
| Tautan | `INFO` | `#5AA2F5` | `90, 162, 245` | Tautan |
| Sukses | `SUCCESS` | `#4CC38A` | `76, 195, 138` | Sukses |
| Peringatan | `WARNING` | `#F29D4B` | `242, 157, 75` | Peringatan (oranye, agar beda dari emas) |
| Bahaya | `DANGER` | `#F06A6A` | `240, 106, 106` | Error, risiko tinggi |
| Bubble pengguna | `USER_BUBBLE` | `#241E4A` | `36, 30, 74` | Pesan pengguna |
| Teks di atas aksen | `ON_ACCENT` | `#FFFFFF` | `255, 255, 255` | Teks/ikon di atas `ACCENT_FILL` |
| Latar sukses redup | `SUCCESS_SOFT` | `#1A382E` | `26, 56, 46` | Permukaan persetujuan |
| Latar bahaya redup | `DANGER_SOFT` | `#361D26` | `54, 29, 38` | Banner error dan aksi destruktif |
| Backdrop modal | `BACKDROP` | `#000000A0` | `0, 0, 0, 160` | Latar digelapkan di belakang modal |

Aturan warna:

- Logo utama tetap memakai aset resmi `resources/icons/iris-logo.png` / `iris.ico` dengan **2–3 warna inti** (navy, biru-ungu/anggrek, emas). Warna status UI tidak perlu masuk logo.
- Gradasi tipis dan halus diperbolehkan; sediakan versi flat satu warna untuk favicon/tray/monochrome.
- Kontras teks/ikon terhadap latar harus kuat; hindari aksen terang di atas putih tanpa garis/outline yang cukup.
- Jika palet tema berubah, perbarui `crates/iris-ui/src/theme.rs` dan tabel ini bersamaan; aset logo resmi tetap menjadi sumber identitas visual.

---

## 5. Konstruksi & Ukuran

- Kanvas master: **1024 × 1024 px** (SVG viewBox `0 0 1024 1024`).
- Tile app icon: persegi dengan sudut membulat sekitar **22–24%** dari sisi (mis. radius 224–240 px), mengikuti bahasa UI yang membulat (`CornerRadius` 8–12 pada komponen).
- Tanda iris berada dalam safe area; diameter tanda sekitar **56–64%** sisi tile agar tidak terasa sempit dan tidak menyentuh tepi.
- Ketebalan cincin minimal cukup tebal agar tetap terlihat pada **16 px** dan **32 px**; sederhanakan detail (hilangkan segmen kecil/gradasi rumit) pada ukuran kecil.
- Pupil di tengah harus jelas dan tidak tenggelam ke cincin.
- Optically centered: koreksi visual bila perlu, jangan hanya mengandalkan pusat matematis.
- Gunakan grid dan bentuk geometris bersih; hindari garis super tipis (< 2 px pada 32 px).

### Panduan ukuran

| Konteks | Ukuran | Catatan |
|---|---|---|
| App icon / taskbar | 16, 24, 32, 48, 256 px | ICO multi-resolusi; bentuk harus dikenali di 16 px |
| Tray icon Windows | 16–32 px | Kontras tinggi; hindari detail kecil |
| Logo di UI/README | 32–128 px | Simbol saja atau lockup horizontal |
| Installer & shortcut | ICO 16–256 px | Sama dengan app icon |
| GitHub social preview | 1280 × 640 px | Latar gelap + logo + nama produk |
| Banner README | 1600 × 400 px (opsional) | Jangan terlalu ramai |

---

## 6. Wordmark & Lockup

- Nama ditulis **"Iris"** dengan kapital di awal (bukan "IRIS" semua kapital, kecuali untuk label kecil).
- Font sans-serif geometris/humanis yang open-source dan aman secara lisensi: **Inter SemiBold/Bold**, **Space Grotesk Medium/SemiBold**, atau **IBM Plex Sans SemiBold**.
- Opsional: titik huruf "i" diganti dengan miniatur cincin aperture; hanya jika tetap jelas terbaca sebagai "Iris".
- Descriptor **"Universal AI Harness"** memakai Inter Medium/SemiBold ukuran lebih kecil dengan letter-spacing sedikit renggang; tidak wajib ada di semua lockup.
- Lockup horizontal: simbol di kiri, wordmark di kanan, dipisahkan ruang setara tinggi pupil.
- Clear space di sekeliling logo minimal **25% tinggi simbol** atau diameter pupil (pilih yang lebih besar).
- Ukuran minimum lockup horizontal: lebar **96 px** (simbol 24 px); di bawah itu gunakan simbol saja.

---

## 7. Varian yang Diperlukan

1. **App icon gelap** — tile rounded navy + iris indigo/cyan (utama).
2. **App icon terang** — latar putih/`#F5F7FB` + iris navy/indigo, untuk konteks terang.
3. **Simbol transparan** — untuk overlay di UI.
4. **Monokrom putih & hitam** — untuk cetak, tray, dan fallback.
5. **Lockup horizontal gelap & terang** — logo + wordmark "Iris".
6. **Lockup vertikal** — untuk banner/splash.
7. **Social preview GitHub** dan **banner README**.

---

## 8. Prompt Siap Pakai untuk Generator AI

Gunakan prompt berbahasa Inggris berikut di tool yang menghasilkan vektor/logo (Recraft, Ideogram, Midjourney, DALL·E, atau sejenisnya), lalu **vektorkan ulang dan rapikan manual** di Figma/Illustrator/Inkscape.

### Prompt simbol utama

```text
Minimal geometric vector app icon for "Iris", a local-first universal AI harness for Windows. A precise abstract iris aperture / camera lens symbol made of two or three concentric ring segments in periwinkle indigo (#708CFF) and electric cyan (#38BDF8), with a single bright center pupil dot (#E6EAF2). Place it centered on a deep navy (#0F1219) rounded-square tile with 23% corner radius. Optional small intentional gap in the outer ring at the upper right. Calm, trustworthy, modern developer tool aesthetic. Flat vector, crisp geometric edges, subtle clean gradient, no heavy glow, no 3D, no shadows, high contrast, perfectly balanced, legible as a 16x16 Windows tray icon. No text. No eyeball or realistic eye anatomy. No flower, no robot, no brain, no circuit board, no chat bubble, no extra symbols.
```

### Negative prompt

```text
realistic eyeball, eyelashes, face, human eye, flower petal, botanical iris flower, robot head, brain, microchip, circuit board, rainbow pride colors, heavy neon, lens flare, 3D render, glossy plastic, drop shadow, clutter, more than 3 colors, tiny unreadable details, text, watermark, photorealistic, low contrast
```

### Prompt wordmark (opsional)

```text
Clean modern logotype for the name "Iris" in a geometric humanist sans-serif, semibold weight, dark off-white #E6EAF2 on transparent background, balanced letter spacing, subtle tech-brand confidence, no outline, no shadow, vector, minimal, professional desktop software brand. Optionally replace the dot of the first "i" with a tiny aperture ring mark.
```

Setelah menghasilkan kandidat, pilih yang paling kuat lalu:
1. Redraw bentuk utama dengan jumlah shape sedikit mungkin.
2. Uji di 16, 24, 32, 48, 256 px.
3. Uji versi hitam-putih dan latar terang/gelap.
4. Pastikan tidak menyerupai logo merek terkenal lain.

---

## 9. Rencana Integrasi ke Repositori

Ketika aset resmi sudah siap, letakkan di `resources/icons/` dan integrasikan:

| Kebutuhan | Lokasi saat ini | Tindakan saat logo tersedia |
|---|---|---|
| Tray icon | `crates/iris-ui/src/app.rs` (`tray_icon_rgba()`, masih gambar prosedural 32 px) | Ganti dengan RGBA dari aset resmi (embed bytes atau rasterisasi sederhana); sediakan fallback 16 px yang tajam. |
| Ikon jendela/taskbar | `crates/iris-desktop/src/main.rs` (`ViewportBuilder`) | Tambahkan `.with_icon(Arc<egui::IconData>)` dari PNG 64/256 px yang di-embed. |
| Ikon `.exe` | Belum ada resource icon Windows | Tambahkan `iris.ico` multi-resolusi + resource/build script (mis. `winres`/`embed-resource`) untuk `iris-desktop.exe` dan `iris-bridge.exe`. |
| Installer MSI | `installer/Iris.wxs` | Tambahkan `<Icon Id="IrisIcon.ico" SourceFile=...>`, `ARPPRODUCTICON`, dan `Icon` pada shortcut Start Menu. |
| Portable zip | `scripts/package.ps1` | Pastikan aset ikon yang sama dipakai pada build exe/MSI/zip. |
| GitHub / README | `README.md`, social preview repo | Unggah social preview 1280×640 dan banner bila ada; gunakan varian gelap agar konsisten. |
| Dokumentasi aset | `resources/README.md` | Catat nama file, palet, dan sumber master SVG. |

### Nama file yang disarankan

```text
resources/icons/
  iris-logo-primary.svg
  iris-mark.svg
  iris-mark-mono-white.svg
  iris-mark-mono-black.svg
  iris-wordmark.svg
  iris-lockup-horizontal-dark.svg
  iris-icon-16.png
  iris-icon-24.png
  iris-icon-32.png
  iris-icon-48.png
  iris-icon-64.png
  iris-icon-128.png
  iris-icon-256.png
  iris-icon-512.png
  iris-icon-1024.png
  iris.ico
  iris-social-preview.png        # 1280x640
  iris-readme-banner.png         # opsional 1600x400
```

---

## 10. Checklist Sebelum Logo Dianggap Final

- [ ] Terbaca jelas di ukuran **16×16** dan **32×32** (tray/taskbar).
- [ ] Bentuk tetap kuat dalam **1 warna hitam/putih**.
- [ ] Kontras baik di latar gelap (`#0F1219`) dan terang (`#F5F7FB`).
- [ ] Tidak memakai bola mata realistis, bunga, robot, atau ikon AI generik.
- [ ] Warna selaras dengan `theme.rs` (Iris Bloom: aksen `#A996FF`, tombol utama `#6A4BE8`, emas `#F0CC6A`, latar `#100F1C`, teks `#ECEAF8`).
- [ ] Master SVG rapi (layer/group bernama, path bersih, tanpa elemen tersembunyi).
- [ ] Ekspor PNG bersih dengan latar transparan untuk simbol.
- [ ] ICO berisi minimal 16, 24, 32, 48, 64, 128, 256 px.
- [ ] Wordmark memakai font open-source atau sudah dikonversi ke outline.
- [ ] Tidak ada kesamaan membingungkan dengan logo merek lain.
- [ ] Clear space, ukuran minimum, dan varian terang/gelap sudah diterapkan.

---

**Status:** Diimplementasikan pada v0.2.0 dengan aset resmi `resources/icons/iris-logo.png` dan `resources/icons/iris.ico` (logo bunga iris + orbit emas yang disediakan pemilik proyek), lalu disempurnakan pada v0.3.0 bersama redesign UI **Iris Bloom**. Integrasi mencakup sidebar/welcome UI, tray icon, window/taskbar icon, resource `Iris.exe` + `iris-bridge.exe`, MSI/shortcut Start Menu, dan `ARPPRODUCTICON`. Placeholder tray prosedural sudah dihapus.
