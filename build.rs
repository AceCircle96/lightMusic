//! Embed the application manifest (visual styles / comctl32 v6 +
//! PerMonitorV2 DPI) so the plain Win32 controls look modern.
//! Works with MSVC (rc.exe, GitHub Actions) and mingw (windres, local
//! cross-compile). If neither tool exists the build still succeeds,
//! just without the manifest.

use std::path::PathBuf;
use std::process::Command;

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="0.1.0.0" name="lightMusic"/>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0" processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/PM</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>
"#;

const ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// Minimal base64 decoder (whitespace ignored); None on bad input.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut nbits = 0;
    for &c in text.as_bytes() {
        if c == b'=' {
            break;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        acc = (acc << 6) | val(c)?;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
        }
    }
    Some(out)
}

/// Assemble a .ico from the base64 PNG assets; None if any asset
/// is missing/corrupt (build then continues without an icon).
fn build_ico() -> Option<Vec<u8>> {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").ok()?);
    let mut pngs: Vec<(u32, Vec<u8>)> = Vec::new();
    for size in ICON_SIZES {
        let path = manifest_dir.join(format!("assets/icon-{size}.png.b64"));
        println!("cargo:rerun-if-changed={}", path.display());
        let text = std::fs::read_to_string(&path).ok()?;
        let png = base64_decode(&text)?;
        // PNG magic check so a corrupt asset fails here, not in rc.
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return None;
        }
        pngs.push((size, png));
    }
    let mut ico = Vec::new();
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    ico.extend_from_slice(&(pngs.len() as u16).to_le_bytes());
    let mut offset = 6 + pngs.len() * 16;
    for (size, png) in &pngs {
        let dim = if *size >= 256 { 0 } else { *size as u8 };
        ico.push(dim); // width (0 = 256)
        ico.push(dim); // height
        ico.push(0); // palette colors
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += png.len();
    }
    for (_, png) in &pngs {
        ico.extend_from_slice(png);
    }
    Some(ico)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let manifest = out.join("app.manifest");
    let rc = out.join("app.rc");
    std::fs::write(&manifest, MANIFEST).unwrap();
    let mut rc_text = String::from("1 24 \"app.manifest\"\n");
    match build_ico() {
        Some(ico) => {
            std::fs::write(out.join("app.ico"), ico).unwrap();
            rc_text.push_str("1 ICON \"app.ico\"\n");
        }
        None => {
            println!("cargo:warning=icon assets missing/corrupt, icon tidak tertanam");
        }
    }
    std::fs::write(&rc, rc_text).unwrap();

    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("msvc") {
        let res = out.join("app.res");
        let ok = Command::new("rc")
            .args(["/nologo", &format!("/fo{}", res.display()), &rc.display().to_string()])
            .current_dir(&out)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            println!("cargo:rustc-link-arg={}", res.display());
        } else {
            println!("cargo:warning=rc.exe tidak ditemukan, manifest tidak tertanam");
        }
    } else {
        // mingw / gnu
        let res = out.join("app_res.o");
        let windres = if target.contains("x86_64") {
            "x86_64-w64-mingw32-windres"
        } else {
            "windres"
        };
        let ok = Command::new(windres)
            .args([
                rc.to_str().unwrap(),
                "-O",
                "coff",
                "-o",
                res.to_str().unwrap(),
            ])
            .current_dir(&out)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            println!("cargo:rustc-link-arg={}", res.display());
        } else {
            println!("cargo:warning=windres tidak ditemukan, manifest tidak tertanam");
        }
    }
}
