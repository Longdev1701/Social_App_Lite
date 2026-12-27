use std::env;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=../../sociallite.ico");
    println!("cargo:rerun-if-changed=assets/zalo.png");
    println!("cargo:rerun-if-changed=assets/youtube.png");
    println!("cargo:rerun-if-changed=assets/messenger.png");
    println!("cargo:rerun-if-changed=assets/facebook.png");
    println!("cargo:rerun-if-changed=assets/telegram.png");
    println!("cargo:rerun-if-changed=assets/instagram.png");
    println!("cargo:rerun-if-changed=assets/gemini.png");
    println!("cargo:rerun-if-changed=assets/sheets.png");
    println!("cargo:rerun-if-changed=assets/hub_blades.png");
    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let mut res = winres::WindowsResource::new();
        res.set_icon_with_id("../../sociallite.ico", "1");
        res.set("ProductName", "Social Lite (Rust Edition)");
        res.set(
            "FileDescription",
            "Social Lite - All-in-One 8-in-1 Hub (Zalo, YouTube, Messenger, Facebook, Telegram, Instagram, Gemini, Google Sheets)",
        );
        res.set("LegalCopyright", "MIT License");
        let _ = res.compile();

        // Ensure GNU ld includes the compiled .rsrc object under LTO
        if env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default() == "gnu" {
            if let Ok(out_dir) = env::var("OUT_DIR") {
                let obj = Path::new(&out_dir).join("resource.o");
                if obj.exists() {
                    println!("cargo:rustc-link-arg-bins={}", obj.display());
                }
            }
        }
    }
}
