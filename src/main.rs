#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    lightmusic::win::run();
    #[cfg(not(windows))]
    eprintln!("lightMusic is Windows-only. Run `cargo test` for the logic unit tests.");
}
