fn main() {
    let mut attrs = tauri_build::Attributes::new();

    // Manifest disematkan lewat linker (bukan resource tauri-build) supaya binary tes juga
    // memuat Common Controls v6. Tanpa itu `cargo test` di Windows gagal dengan 0xC0000139.
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    if env("CARGO_CFG_TARGET_OS") == "windows" && env("CARGO_CFG_TARGET_ENV") == "msvc" {
        let manifest = std::path::Path::new(&env("CARGO_MANIFEST_DIR")).join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
        attrs = attrs.windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
    }

    tauri_build::try_build(attrs).expect("gagal menjalankan tauri-build");
}
