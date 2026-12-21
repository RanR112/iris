# Installer MSI per-user

Installer MSI tersedia di `installer/Iris.wxs` dan dibangun lewat `scripts/package.ps1` memakai WiX Toolset (schema v4, diuji dengan WiX 5.0.2).

```powershell
# sekali saja: install WiX CLI (versi 5 tidak memerlukan persetujuan OSMF WiX 7)
dotnet tool install --global wix --version 5.0.2

# build release + MSI
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
# hasil: dist\Iris-0.1.0-x64.msi (dan .wixpdb)
```

Jika binary release sudah ada:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\package.ps1 -SkipBuild
```

Isi paket:

- `iris-desktop.exe` dan `iris-bridge.exe` dipasang ke `%LOCALAPPDATA%\Programs\Iris` (`Scope="perUser"`, tanpa admin).
- Shortcut Start Menu `Iris.lnk` menunjuk ke `iris-desktop.exe`.
- Upgrade memakai `MajorUpgrade`; data pengguna di `%APPDATA%\Iris` (`config.toml`, `iris.db`, `workspace`) tidak disentuh oleh installer/uninstaller.
- Uninstall lewat **Settings → Apps → Iris** atau `msiexec /x dist\Iris-0.1.0-x64.msi`.

## Code signing (Authenticode)

`scripts/package.ps1` mendukung penandatanganan binary (`iris-desktop.exe`, `iris-bridge.exe`) sebelum MSI dibangun dan MSI setelah dibangun, memakai `signtool.exe` (Windows SDK Signing Tools) dan sertifikat yang sudah ada di certificate store user:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\package.ps1 -Sign -CertificateThumbprint <THUMBPRINT>
# atau set $env:IRIS_SIGN_CERT_THUMBPRINT
```

Repo tidak menyimpan sertifikat, private key, atau password. Timestamp default `http://timestamp.digicert.com` (dapat diganti `-TimestampUrl`).

## Verifikasi yang sudah dilakukan

- `scripts\package.ps1 -SkipBuild` menghasilkan `dist\Iris-0.1.0-x64.msi` (±10 MB).
- `msiexec /i ... /qn` berhasil (exit 0): kedua exe terpasang di `%LOCALAPPDATA%\Programs\Iris` dan shortcut Start Menu dibuat.
- `msiexec /x ... /qn` berhasil (exit 0): folder install dan shortcut dihapus.

## Belum tercakup

- MSIX packaging dan auto-update.
- Penandatanganan nyata memerlukan sertifikat Authenticode milik penerbit.
- Autostart bridge tidak diaktifkan otomatis oleh MSI; aktifkan lewat Settings UI atau `iris-bridge.exe autostart enable`.
