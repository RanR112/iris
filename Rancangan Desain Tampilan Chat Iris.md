# Rancangan Desain Tampilan Chat Iris

## 1. Tujuan

Chat memiliki dua mode tampilan:

| Mode | Isi yang tampil | Kegunaan |
|---|---|---|
| **Gabungan** (default) | Semua pesan dari semua provider, urut waktu | Mengikuti alur percakapan utuh |
| **Per Provider** | Pesan dari satu provider yang dipilih | Fokus pada jawaban satu provider |

Mode hanya mengubah **tampilan**. Semua provider tetap membaca seluruh riwayat chat, termasuk pesan dari provider lain.

> Pada contoh di bawah, `◆ OpenCode` dan `● Claude` mewakili dua provider yang dipakai. `◆` dan `●` adalah pengganti logo asli.

## 2. Label pesan

| Sebelum | Sesudah |
|---|---|
| `[logo Iris] Assistant · OpenCode` | `[logo OpenCode] OpenCode` |

- Logo Iris dan kata "Assistant" dihapus.
- Logo berukuran 16 px, jarak ke nama 6 px, nama tebal sedang (13 px).
- Label sama persis di kedua mode.

## 3. Pengalih mode

Berupa dua tombol bersegmen di header chat, sebelah kanan judul:

```
 Judul chat                               [ Gabungan | Per Provider ]
```

- Pilihan mode disimpan per chat.
- Berpindah mode tidak menghapus draf di kotak input.

## 4. Mode Gabungan

```
┌──────────────────────────────────────────────────────────────┐
│ Paragraf tema acak              [▣ Gabungan | Per Provider ] │
├──────────────────────────────────────────────────────────────┤
│                        ┌───────────────────────────────────┐ │
│                        │ buatkan saya 1 paragraf tema acak │ │
│                        └───────────────────────── ke ◆ ────┘ │
│  ◆ OpenCode                                                  │
│  Di sudut jalan sempit yang jarang tersentuh matahari...     │
│                                                              │
│                        ┌───────────────────────────────────┐ │
│                        │ lanjutkan ceritanya               │ │
│                        └───────────────────────── ke ● ────┘ │
│  ● Claude                                                    │
│  Sore itu, seorang anak datang membawa jam saku...           │
├──────────────────────────────────────────────────────────────┤
│ [ ● Claude ▾ ]  Tulis pesan...                        [ ➤ ]  │
└──────────────────────────────────────────────────────────────┘
```

- Penanda kecil `ke ◆` pada pesan pengguna menunjukkan provider tujuan.
- Provider penjawab dipilih lewat menu di kotak input.

## 5. Mode Per Provider

Panel provider menempel di atas area chat dan tidak ikut tergulung.

```
┌──────────────────────────────────────────────────────────────┐
│ Paragraf tema acak              [ Gabungan | ▣ Per Provider ]│
├──────────────────────────────────────────────────────────────┤
│  [ ◆ OpenCode  1 ]   [ ● Claude  1 ]                         │
│    ▔▔▔▔▔▔▔▔▔▔▔▔                                              │
├──────────────────────────────────────────────────────────────┤
│                        ┌───────────────────────────────────┐ │
│                        │ buatkan saya 1 paragraf tema acak │ │
│                        └───────────────────────────────────┘ │
│  ◆ OpenCode                                                  │
│  Di sudut jalan sempit yang jarang tersentuh matahari...     │
│                                                              │
│  ┄┄┄┄┄┄┄┄┄┄ 2 pesan dengan ● Claude · Lihat ┄┄┄┄┄┄┄┄┄┄┄┄┄┄   │
├──────────────────────────────────────────────────────────────┤
│ [ ◆ OpenCode ▾ ]  Tulis pesan ke OpenCode...          [ ➤ ]  │
│ OpenCode ikut membaca pesan dari provider lain               │
└──────────────────────────────────────────────────────────────┘
```

### Perilaku panel

- **Hanya provider yang dipakai di chat ini yang tampil.** Jika 2 dari 5 provider dipakai, panel berisi 2 tab.
- Angka pada tab adalah jumlah jawaban provider tersebut.
- Urutan tab mengikuti urutan pertama kali provider dipakai, sehingga posisinya tidak berpindah-pindah.
- Saat mode ini dibuka, tab yang aktif adalah provider dari jawaban terakhir.
- Memilih tab menampilkan pertanyaan yang dikirim ke provider itu beserta jawabannya.
- Memilih tab juga mengubah provider tujuan di kotak input.
- Pemisah "2 pesan dengan ● Claude" menandai bagian yang disembunyikan. Klik **Lihat** untuk pindah ke tab itu.

### Memakai provider baru

1. Menu di kotak input menampilkan semua provider yang tersedia (5), sehingga provider baru tetap bisa dipilih.
2. Tab provider baru muncul setelah pesan pertama dikirim kepadanya.
3. Memilih provider tanpa mengirim pesan tidak menambah tab.

## 6. Kondisi khusus

| Kondisi | Tampilan |
|---|---|
| Chat baru tanpa pesan | Panel disembunyikan |
| Baru 1 provider dipakai | Panel berisi 1 tab |
| Provider di tab lain sedang menjawab | Titik berdenyut pada tabnya |
| Ada jawaban baru di tab yang tidak aktif | Titik penanda, hilang setelah tab dibuka |
| Jawaban gagal | Pesan galat di bawah label provider dengan tombol **Coba lagi** |
| Layar sempit | Tab digulir ke samping; nama tetap tampil bersama logo |

## 7. Aturan data

```
pesanTampil     = mode == "gabungan"
                    ? semuaPesan
                    : semuaPesan.filter(p => p.provider == tabAktif)

daftarTab       = provider unik dari semuaPesan, urut kemunculan pertama

konteksProvider = semuaPesan        // tidak pernah difilter oleh mode
```

Setiap pesan, termasuk pesan pengguna, perlu menyimpan `provider`. Data chat contoh sudah menyimpannya.

## 8. Kriteria selesai

- [ ] Label hanya berisi logo dan nama provider.
- [ ] Mode Gabungan menampilkan semua pesan urut waktu.
- [ ] Mode Per Provider hanya menampilkan pesan pada tab aktif.
- [ ] Tab hanya berisi provider yang sudah dipakai di chat tersebut.
- [ ] Provider mana pun bisa menjawab pertanyaan tentang pesan dari provider lain, di kedua mode.
