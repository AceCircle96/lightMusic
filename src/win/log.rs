//! Startup log + panic hook so a startup failure is never silent.
//! Writes stage lines to %APPDATA%\lightMusic\startup.log.
//! Never logs cookies/tokens — only stage names and error strings.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

static LOG_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

fn log_path() -> Option<PathBuf> {
    let mut guard = LOG_PATH.lock().ok()?;
    if guard.is_none() {
        let dir = super::data_dir()?;
        let _ = std::fs::create_dir_all(&dir);
        *guard = Some(dir.join("startup.log"));
    }
    guard.clone()
}

pub fn log(stage: &str) {
    let Some(path) = log_path() else { return };
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "[{secs}] {stage}");
    }
}

pub fn message_box(title: &str, text: &str) {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let text_w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(text_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Install once at process start: panic -> log file + MessageBox,
/// instead of the window simply never appearing.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("panic: {info}");
        log(&msg);
        message_box(
            "lightMusic error",
            &format!(
                "The app failed to start.\n\n{msg}\n\nDetails are in %APPDATA%\\lightMusic\\startup.log"
            ),
        );
    }));
}
