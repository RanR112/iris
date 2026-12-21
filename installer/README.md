# Installer (tahap berikut)

Belum ada installer MSI/MSIX di MVP ini. Untuk distribusi sementara:

```powershell
cargo build --release -p iris-desktop -p iris-bridge
```

Salin `target\release\iris-desktop.exe` dan `target\release\iris-bridge.exe` ke folder yang sama, lalu jalankan `iris-bridge.exe autostart enable` atau aktifkan autostart dari Settings UI.

Rencana packaging:

1. Bundle `iris-desktop.exe`, `iris-bridge.exe`, dan `resources/`.
2. Installer per-user ke `%LOCALAPPDATA%\Programs\Iris` (tanpa admin).
3. Shortcut Start Menu + opsi autostart login.
4. Code signing (Authenticode) untuk kedua binary dan installer.
5. Upgrade mempertahankan `%APPDATA%\Iris` (`config.toml`, `iris.db`, `workspace`).
