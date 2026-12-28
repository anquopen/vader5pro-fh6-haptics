//! Build script: generates the monochrome brand icon (`.ico` + RGBA at runtime)
//! and embeds it into the executables via a Windows resource.

#[path = "src/icon_art.rs"]
mod icon_art;

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    println!("cargo:rerun-if-changed=build.rs");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let ico_path = out_dir.join("vader5pro.ico");
    let ico = icon_art::render_icon_ico();
    fs::write(&ico_path, &ico).expect("write generated ico");

    // Also emit the 256px RGBA buffer at build time (useful for tooling/tests).
    let rgba_path = out_dir.join("vader5pro-256.rgba");
    fs::write(&rgba_path, icon_art::render_icon_rgba(256)).expect("write generated rgba");

    println!("cargo:rustc-env=VADER5_ICON_ICO={}", ico_path.display());

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico_path.to_str().expect("utf-8 ico path"));
        res.set("ProductName", "Vader5Pro Haptic Manager for FH6");
        res.set("FileDescription", "Vader5Pro Haptic Manager for FH6");
        res.set("OriginalFilename", "vader5-fh6-haptics.exe");
        res.set("CompanyName", "anquopen");
        // Windows VERSIONINFO numeric fields (semver pre-release suffix is shown in the GUI).
        res.set("ProductVersion", "0.1.0.0");
        res.set("FileVersion", "0.1.0.0");
        res.set(
            "LegalCopyright",
            "Copyright (c) 2026 anquopen. MIT License; bundled fonts under SIL OFL 1.1",
        );
        res.set("Comments", "Beta 0.1 (v0.1.0-beta.1)");
        // Non-fatal fallback: runtime still sets the window icon and uses the fonts,
        // but Windows Explorer will lack the embedded icon if no rc/windres is found.
        if let Err(e) = res.compile() {
            println!(
                "cargo:warning=не удалось вшить иконку/ресурсы Windows ({e}); сборка продолжается без ресурса .ico"
            );
        }
    }
}
