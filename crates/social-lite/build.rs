fn main() {
    println!("cargo:rerun-if-changed=../../sociallite.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let mut res = winres::WindowsResource::new();
        res.set_icon_with_id("../../sociallite.ico", "1");
        res.set("ProductName", "Social Lite (Rust Edition)");
        res.set(
            "FileDescription",
            "Social Lite - All-in-One Zalo, YouTube, Messenger & Facebook Client",
        );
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
