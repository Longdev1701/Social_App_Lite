fn main() {
    println!("cargo:rerun-if-changed=../../zalolite.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let mut res = winres::WindowsResource::new();
        res.set_icon_with_id("../../zalolite.ico", "1");
        res.set("ProductName", "Zalo Lite (Rust Edition)");
        res.set("FileDescription", "Zalo Lite - Native Rust & WebView2 Client");
        res.set("LegalCopyright", "MIT License");
        let _ = res.compile();

        // Ensure GNU ld includes the compiled .rsrc object under LTO
        if std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default() == "gnu" {
            if let Ok(out_dir) = std::env::var("OUT_DIR") {
                let obj = std::path::Path::new(&out_dir).join("resource.o");
                if obj.exists() {
                    println!("cargo:rustc-link-arg-bins={}", obj.display());
                }
            }
        }
    }
}
