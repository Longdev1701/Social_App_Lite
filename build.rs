fn main() {
    println!("cargo:rerun-if-changed=zalolite.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let mut res = winres::WindowsResource::new();
        res.set_icon_with_id("zalolite.ico", "1");
        res.set("ProductName", "Zalo Lite (Rust Edition)");
        res.set("FileDescription", "Zalo Lite - Native Rust & WebView2 Client");
        res.set("LegalCopyright", "MIT License");
        let _ = res.compile();
    }
}

