//! Embed the application manifest (visual styles / comctl32 v6 +
//! PerMonitorV2 DPI) and the app icon, so the plain Win32 controls
//! look modern and Explorer/taskbar show the logo.
//! Works with MSVC (rc.exe, GitHub Actions) and mingw (windres, local
//! cross-compile). A missing/failing resource compiler FAILS the
//! build: v1.0.1 shipped from Actions with no icon at all because
//! rc.exe is not on PATH there (it lives in the Windows SDK bin
//! folder) and the old code only warned and carried on.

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
/// is missing/corrupt (the caller then fails the build).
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
    // One .rc for both compilers. The syntax is the common subset:
    // `1 24 "app.manifest"` is CREATEPROCESS_MANIFEST_RESOURCE_ID (1)
    // with RT_MANIFEST (24), and `1 ICON "app.ico"` is the icon group
    // Explorer picks. File names are relative and the compiler runs
    // with current_dir = OUT_DIR, where app.manifest/app.ico live,
    // so no absolute paths (with spaces/backslashes) enter the .rc.
    let mut rc_text = String::from("1 24 \"app.manifest\"\n");
    match build_ico() {
        Some(ico) => {
            std::fs::write(out.join("app.ico"), ico).unwrap();
            rc_text.push_str("1 ICON \"app.ico\"\n");
        }
        None => panic!("icon assets missing/corrupt; refusing to build without an icon"),
    }
    std::fs::write(&rc, rc_text).unwrap();

    let target = std::env::var("TARGET").unwrap_or_default();
    let res = if target.contains("msvc") {
        let res = out.join("app.res");
        let rc_exe = find_rc_exe(&target).unwrap_or_else(|| {
            panic!(
                "rc.exe not found (checked $RC, PATH, WindowsSdkDir and \
                 Windows Kits SDK bin folders); refusing to build \
                 without icon/manifest resources"
            )
        });
        run_resource_compiler(
            &rc_exe,
            &[
                "/nologo".to_string(),
                format!("/fo{}", res.display()),
                rc.display().to_string(),
            ],
            &out,
        );
        res
    } else {
        // mingw / gnu
        let res = out.join("app_res.o");
        let windres = if target.contains("x86_64") {
            "x86_64-w64-mingw32-windres"
        } else {
            "windres"
        };
        run_resource_compiler(
            &PathBuf::from(windres),
            &[
                rc.to_str().unwrap().to_string(),
                "-O".to_string(),
                "coff".to_string(),
                "-o".to_string(),
                res.to_str().unwrap().to_string(),
            ],
            &out,
        );
        res
    };
    if !res.is_file() {
        panic!("resource compiler produced no {}", res.display());
    }
    println!("cargo:rustc-link-arg={}", res.display());
}

/// Run rc.exe/windres; any spawn failure or nonzero exit fails the
/// build with the compiler's own output, never a silent skip.
fn run_resource_compiler(tool: &PathBuf, args: &[String], cwd: &PathBuf) {
    let output = Command::new(tool)
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap_or_else(|e| panic!("failed to run {}: {e}", tool.display()));
    if !output.status.success() {
        panic!(
            "{} failed ({}):\n{}{}",
            tool.display(),
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// Locate the Windows SDK resource compiler. On GitHub Actions
/// (windows-latest, MSVC Rust) rc.exe is NOT on PATH: it lives in
/// `C:\Program Files (x86)\Windows Kits\10\bin\<version>\x64\rc.exe`,
/// which is why the v1.0.1 release exe lost its icon/manifest.
/// Search, in order: $RC, PATH, $WindowsSdkDir, then the standard
/// Windows Kits install folders (newest SDK version first).
fn find_rc_exe(target: &str) -> Option<PathBuf> {
    let arch = if target.contains("aarch64") {
        "arm64"
    } else if target.contains("i686") || target.contains("i586") {
        "x86"
    } else {
        "x64"
    };
    if let Ok(rc) = std::env::var("RC") {
        let p = PathBuf::from(rc);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let p = dir.join("rc.exe");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let mut sdk_roots: Vec<PathBuf> = Vec::new();
    if let Ok(dir) = std::env::var("WindowsSdkDir") {
        sdk_roots.push(PathBuf::from(dir));
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(dir) = std::env::var(var) {
            let kits = PathBuf::from(dir).join("Windows Kits");
            sdk_roots.push(kits.join("10"));
            sdk_roots.push(kits.join("8.1"));
        }
    }
    for root in sdk_roots {
        // <sdk>\bin\<version>\<arch>\rc.exe, newest version first.
        let bin = root.join("bin");
        if let Ok(entries) = std::fs::read_dir(&bin) {
            let mut versions: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            versions.sort();
            for version in versions.iter().rev() {
                let p = version.join(arch).join("rc.exe");
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        // Older SDK layout: <sdk>\bin\<arch>\rc.exe.
        let p = bin.join(arch).join("rc.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}
