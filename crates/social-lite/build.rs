use std::env;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=../../sociallite.ico");
    println!("cargo:rerun-if-changed=assets/zalo.png");
    println!("cargo:rerun-if-changed=assets/youtube.png");
    println!("cargo:rerun-if-changed=assets/messenger.png");
    println!("cargo:rerun-if-changed=assets/facebook.png");
    println!("cargo:rerun-if-changed=assets/hub_blades.png");
    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let mut res = winres::WindowsResource::new();
        res.set_icon_with_id("../../sociallite.ico", "1");
        res.set("ProductName", "Social Lite (Rust Edition)");
        res.set(
            "FileDescription",
            "Social Lite - All-in-One Zalo, YouTube, Messenger & Facebook (Ultra Low RAM)",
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
