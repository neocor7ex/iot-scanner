# IoT Scanner

[English](README.md) | **Bahasa Indonesia**

Scanner dan client desktop untuk perangkat IoT/OT: OPC UA, MQTT, Modbus TCP, REST/HTTP, CoAP, BACnet/IP, dan SSDP. Dibuat dengan Rust dan Tauri.

Antarmuka tersedia dalam bahasa Indonesia dan Inggris; ganti lewat ikon bola dunia di kanan atas.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/discovery-light.png">
  <img src="docs/discovery-dark.png" alt="Hasil scan jaringan">
</picture>

## Platform yang didukung

| OS | Arsitektur | Versi minimum | Paket |
|---|---|---|---|
| Windows | x86-64 | Windows 10 / 11 | `.msi`, `-setup.exe` (disarankan), `.exe` portabel |
| Ubuntu | x86-64 | 22.04 LTS | `.deb`, `.AppImage` |
| Ubuntu | arm64 | 22.04 LTS | `.deb` |
| Raspberry Pi OS | arm64 | Bookworm **64-bit** | `.deb` (arm64) |

Tidak didukung: Raspberry Pi OS 32-bit (armhf), Raspberry Pi OS Bullseye, Ubuntu 20.04 (tidak ada WebKitGTK 4.1).

### Catatan per platform

- **Windows**: installer (`.msi` / `-setup.exe`) otomatis memasang WebView2 bila belum ada; `.exe` portabel membutuhkan WebView2 yang sudah terpasang. Saat pertama kali dijalankan, izinkan aplikasi di Windows Defender Firewall (jaringan **Private**) agar balasan SSDP, BACnet Who-Is, dan CoAP multicast bisa diterima.
- **Ubuntu / Raspberry Pi OS**: pasang dengan `sudo apt install ./iot-scanner_*.deb` agar dependensi WebKitGTK ikut terpasang. Binary portabel (`iot-scanner-linux-*`) membutuhkan `libwebkit2gtk-4.1-0` sudah terpasang.
- **Raspberry Pi**: gunakan image *Raspberry Pi OS (64-bit)*. Cek dengan `dpkg --print-architecture` — hasilnya harus `arm64`. Jangan membuild dari source di Pi ber-RAM ≤ 2 GB; gunakan paket dari GitHub Releases.
- Di Linux, aplikasi otomatis menyetel `WEBKIT_DISABLE_DMABUF_RENDERER=1` untuk menghindari jendela putih/kosong (Wayland, NVIDIA, GPU Raspberry Pi). Setel variabel itu ke `0` bila ingin akselerasi DMA-BUF.

## One-Click Launch

Klik langsung file launcher di folder utama sesuai OS:

- **Windows**: `IoT-Scanner.bat`
- **Ubuntu / Raspberry Pi OS**: `IoT-Scanner.desktop` (atau `IoT-Scanner.sh`)

> **Catatan pertama kali di Linux** (jika folder disalin dari Windows/NTFS): beri izin eksekusi sekali lewat terminal:
> `chmod +x IoT-Scanner.sh IoT-Scanner.desktop`
> (di Ubuntu/GNOME, klik kanan `IoT-Scanner.desktop` lalu pilih **Allow Launching**).

Launcher otomatis mendeteksi dan menjalankan binary release yang sudah ada (misalnya dari GitHub Releases / Actions) tanpa perlu Rust/Node.js:
- **Windows**: `iot-scanner.exe` atau `iot-scanner-windows-x64.exe` di folder utama / `bin/` / `bin/windows/`, `src-tauri/target/release/`, atau hasil install `.msi` / `-setup.exe`.
- **Linux**: `iot-scanner`, `iot-scanner-linux-x64`, `iot-scanner-linux-arm64`, atau `*.AppImage` di folder utama / `bin/` / `bin/linux/`, `src-tauri/target/release/`, atau paket `.deb` yang sudah terinstall.

> Launcher menjalankan binary yang ditemukan di folder tersebut. Hanya gunakan binary dari sumber resmi (GitHub Releases proyek ini).

Jika binary release belum ditemukan, launcher otomatis menyiapkan dependensi dan menjalankan `tauri dev`. Tambahkan argumen `--build` untuk membuild versi release atau `--dev` untuk memaksa mode development.

## Keamanan

- **OPC UA**: kunci klien dan sertifikat disimpan di folder data user (`%LOCALAPPDATA%\iot-scanner\pki` di Windows, `~/.local/share/iot-scanner/pki` di Linux, izin 0700). Untuk endpoint Sign/SignAndEncrypt, sertifikat server yang belum dikenal **ditolak** sampai Anda mencentang *"Percayai sertifikat server ini"* atau memindahkan file `.der` dari `pki/rejected` ke `pki/trusted`.
- **Write OPC UA** dan **MQTT publish dengan Retain** meminta konfirmasi sebelum dikirim. Modbus hanya baca (read-only).
- Gunakan hanya pada jaringan/perangkat milik Anda atau yang Anda punya izin untuk mengujinya.

## Pengembangan

```powershell
npm ci
npm run tauri dev
```

Build release (menghasilkan `.exe`, `-setup.exe`, dan `.msi`): `npm run tauri build`

Tes: `cargo test --lib` di `src-tauri/`. Tes integrasi membutuhkan server uji di `tools/` (`pip install -r tools/requirements.txt`, lalu jalankan tiap `tools/test_*.py`), kemudian `cargo test --lib -- --ignored --test-threads=1`.

Rilis: push tag `v*` atau jalankan workflow secara manual. Push biasa ke `main` hanya menjalankan tes.

## Recommended IDE Setup

- [VS Code](https://code.visualstudio.com/) + [Tauri](https://marketplace.visualstudio.com/items?itemName=tauri-apps.tauri-vscode) + [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer)

## Lisensi

[Apache License 2.0](LICENSE). Bila Anda membagikan ulang proyek ini atau turunannya, sertakan file [NOTICE](NOTICE).
