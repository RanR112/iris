# Resources

Direktori ini disiapkan untuk aset yang akan dibundel pada tahap berikut (prompt sistem, ikon, tema tambahan, template). Saat ini prompt sistem/instruksi masih tertanam di kode (mis. instruksi server MCP di `crates/iris-mcp/src/lib.rs`) dan tema di `crates/iris-ui/src/theme.rs`.

- Brief pembuatan logo resmi Iris ada di [`../LOGO.md`](../LOGO.md).
- Tray icon di `crates/iris-ui/src/app.rs` (`tray_icon_rgba()`) masih berupa placeholder prosedural sampai aset logo resmi dibuat.
- Setelah aset tersedia, simpan di `resources/icons/` sesuai daftar nama di `LOGO.md` dan ikuti langkah integrasi di bagian 9 brief tersebut.
