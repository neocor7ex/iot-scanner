// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // WebKitGTK (Ubuntu & Raspberry Pi OS): renderer DMA-BUF sering menghasilkan jendela
    // putih/kosong di Wayland, GPU NVIDIA, atau driver V3D Raspberry Pi. Matikan secara default,
    // kecuali user sudah mengatur variabel ini sendiri.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: dipanggil di awal main(), sebelum thread lain dibuat.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    iot_scanner_lib::run()
}
