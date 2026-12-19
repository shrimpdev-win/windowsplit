use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf};

fn main() {
    const ENGINE: &str = "payload/windowsplit-nsis-payload.exe";
    const ICON: &str = "../assets/icon.ico";

    println!("cargo:rerun-if-env-changed=WINDOWSPLIT_REQUIRE_PAYLOAD");
    for file in [ENGINE, ICON, "setup.manifest", "../LICENSE"] {
        println!("cargo:rerun-if-changed={file}");
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let require_payload = env::var("WINDOWSPLIT_REQUIRE_PAYLOAD").as_deref() == Ok("1");

    let (has_payload, bytes) = match fs::read(ENGINE) {
        Ok(data) if !data.is_empty() => {
            assert!(data.starts_with(b"MZ"), "expected a Windows NSIS payload");
            (true, data)
        }
        _ if require_payload => {
            panic!(
                "missing NSIS payload at installer/{ENGINE}; run scripts/build-windows-setup.ps1"
            );
        }
        _ => (false, Vec::new()),
    };

    let sha256 = format!("{:x}", Sha256::digest(&bytes));
    fs::write(out.join("engine.bin"), &bytes).expect("stage engine");
    fs::write(
        out.join("license.txt"),
        fs::read("../LICENSE").expect("read LICENSE"),
    )
    .expect("stage GPL");
    fs::write(
        out.join("payload_meta.rs"),
        format!(
            "pub const HAS_PAYLOAD: bool = {has_payload};\npub const PAYLOAD_BYTES: u64 = {};\npub const PAYLOAD_SHA256: &str = \"{sha256}\";\n",
            bytes.len()
        ),
    )
    .expect("write payload_meta.rs");

    let version = env!("CARGO_PKG_VERSION");
    let pe_version = format!("{version}.0");
    tauri_winres::WindowsResource::new()
        .set_icon(ICON)
        .set_manifest_file("setup.manifest")
        .set("ProductName", "WindowSplit")
        .set("CompanyName", "shrimpdev")
        .set("FileDescription", "WindowSplit Setup")
        .set(
            "LegalCopyright",
            "Copyright © 2026 shrimpdev. GPL-3.0-only.",
        )
        .set(
            "OriginalFilename",
            &format!("WindowSplit_{version}_x64-setup.exe"),
        )
        .set("ProductVersion", &pe_version)
        .set("FileVersion", &pe_version)
        .compile()
        .expect("embed setup resources");
}
