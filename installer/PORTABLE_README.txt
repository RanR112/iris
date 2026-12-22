Iris — Universal AI Harness (Portable, Windows x64)
====================================================

Cara menjalankan:
1. Ekstrak seluruh isi file ZIP ini ke satu folder, misalnya C:\Tools\Iris.
2. Jalankan Iris.exe (langsung membuka aplikasi tanpa jendela terminal).
3. Biarkan iris-bridge.exe berada di folder yang sama dengan Iris.exe agar
   fitur MCP, daemon, dan autostart bridge dapat ditemukan oleh aplikasi.

Tidak perlu instalasi atau hak administrator. Semua data pengguna disimpan di:
  %APPDATA%\Iris\
    config.toml
    iris.db
    workspace\

Anda dapat memakai folder data lain dengan environment variable IRIS_DATA_DIR.

Perintah bridge yang berguna (jalankan dari folder ini):
  iris-bridge.exe mcp                 # MCP server stdio untuk Claude Desktop / MCP client
  iris-bridge.exe daemon              # daemon named pipe \\.\pipe\iris_bridge
  iris-bridge.exe relay <url>         # worker remote MCP relay (Vercel)
  iris-bridge.exe autostart status    # cek autostart login Windows

Catatan keamanan:
- File EXE belum ditandatangani secara Authenticode. Windows SmartScreen mungkin
  menampilkan peringatan; pilih "More info" -> "Run anyway" hanya jika Anda
  mendapatkan file ini dari halaman rilis resmi:
  https://github.com/RanR112/iris/releases
- API key provider disimpan di Windows Credential Manager, bukan di folder ini.
- Tool browser/desktop membutuhkan Chrome/Edge atau sesi desktop interaktif.

Menghapus aplikasi portable:
- Hapus folder hasil ekstrak.
- Opsional: hapus %APPDATA%\Iris jika ingin menghapus seluruh data dan riwayat.

Dokumentasi lengkap: https://github.com/RanR112/iris
