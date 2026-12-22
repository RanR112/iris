# Resources

Direktori ini disiapkan untuk aset yang akan dibundel pada tahap berikut (prompt sistem, ikon, tema tambahan, template). Saat ini prompt sistem/instruksi masih tertanam di kode (mis. instruksi server MCP di `crates/iris-mcp/src/lib.rs`) dan tema di `crates/iris-ui/src/theme.rs`.

- Brief pembuatan logo Iris ada di [`../LOGO.md`](../LOGO.md).
- Aset logo resmi yang dipakai aplikasi:
  - `icons/iris-logo.png` — logo sumber (transparan, 1254×1254) untuk sidebar/welcome screen, tray icon, dan window/taskbar icon.
  - `icons/iris.ico` — icon multi-resolusi (16, 24, 32, 48, 64, 128, 256 px) untuk resource `Iris.exe`, `iris-bridge.exe`, MSI, dan shortcut Start Menu.
- Integrasi kode ada di `crates/iris-ui/src/brand.rs` (decode/resize/embed) dan `build.rs` masing-masing binary (winresource). Tray icon prosedural lama sudah dihapus.
