# Installer MSI per-user

Installer MSI tersedia di `installer/Iris.wxs` dan dibangun lewat `scripts/package.ps1` memakai WiX Toolset (schema v4, diuji dengan WiX 5.0.2).

```powershell
# sekali saja: install WiX CLI (versi 5 tidak memerlukan persetujuan OSMF WiX 7)
dotnet tool install --global wix --version 5.0.2

# build release + MSI + portable ZIP + checksum
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
# hasil:
#   dist\Iris-0.2.0-x64.msi
#   dist\Iris-0.2.0-windows-x64-portable.zip
#   dist\SHA256SUMS.txt
#   (plus .wixpdb)
```

Jika binary release sudah ada:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\package.ps1 -SkipBuild
```

Isi paket:

- **MSI** memasang `Iris.exe` dan `iris-bridge.exe` ke `%LOCALAPPDATA%\Programs\Iris` (`Scope="perUser"`, tanpa admin), membuat shortcut Start Menu `Iris.lnk` yang menunjuk ke `Iris.exe` dengan icon Iris, serta mengatur `ARPPRODUCTICON` di Add/Remove Programs.
- **Portable ZIP** berisi `Iris.exe`, `iris-bridge.exe`, dan `README.txt` dari `installer\PORTABLE_README.txt`; ekstrak lalu jalankan `Iris.exe`.
- **SHA256SUMS.txt** berisi checksum SHA-256 MSI dan portable ZIP.
- Upgrade memakai `MajorUpgrade`; data pengguna di `%APPDATA%\Iris` (`config.toml`, `iris.db`, `workspace`) tidak disentuh oleh installer/uninstaller.
- Uninstall lewat **Settings → Apps → Iris** atau `msiexec /x dist\Iris-0.2.0-x64.msi`.

Rilis GitHub otomatis dibuat oleh `.github/workflows/release.yml` saat tag `v*` di-push (lihat `docs/releases/v0.2.0.md`).

## Code signing (Authenticode)

`scripts/package.ps1` mendukung penandatanganan binary (`Iris.exe`, `iris-bridge.exe`) sebelum MSI dibangun dan MSI setelah dibangun, memakai `signtool.exe` (Windows SDK Signing Tools) dan sertifikat yang sudah ada di certificate store user:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\package.ps1 -Sign -CertificateThumbprint <THUMBPRINT>
# atau set $env:IRIS_SIGN_CERT_THUMBPRINT
```

Repo tidak menyimpan sertifikat, private key, atau password. Timestamp default `http://timestamp.digicert.com` (dapat diganti `-TimestampUrl`).

## Verifikasi yang sudah dilakukan

- `scripts\package.ps1` (build release penuh) menghasilkan `dist\Iris-0.2.0-x64.msi`, `dist\Iris-0.2.0-windows-x64-portable.zip`, dan `dist\SHA256SUMS.txt`; checksum terverifikasi cocok.
- Portable ZIP diekstrak dan `Iris.exe` dijalankan dengan `IRIS_DATA_DIR` sementara: aplikasi tetap hidup tanpa jendela terminal, membuat `config.toml` dan `iris.db`, dan proses tampil sebagai `Iris.exe` dengan metadata/icon Iris.
- `msiexec /i ... /qn` berhasil (exit 0): `Iris.exe` dan `iris-bridge.exe` terpasang di `%LOCALAPPDATA%\Programs\Iris`, shortcut Start Menu dibuat dengan icon Iris, dan `iris-bridge.exe --version` melaporkan `0.2.0`.
- `msiexec /x ... /qn` berhasil (exit 0): folder install dihapus; upgrade dari `v0.1.0` juga diuji agar `iris-desktop.exe` lama tidak tertinggal.

## Belum tercakup

- MSIX packaging dan auto-update.
- Penandatanganan nyata memerlukan sertifikat Authenticode milik penerbit.
- Autostart bridge tidak diaktifkan otomatis oleh MSI; aktifkan lewat Settings UI atau `iris-bridge.exe autostart enable`.
