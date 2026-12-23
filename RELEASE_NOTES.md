Release **lightMusic v1.0.1** — a lightweight, portable desktop music player for Windows (x64).

### What's New
- **Dark / Light theme toggle:** New **Theme** option in Settings. Dark mode themes the main window, Settings, and the QR Login dialog (the QR code itself stays black on white so it scans reliably), including the title bar, song list, buttons, and sliders. Applies immediately and is remembered between launches.
- **Fixed:** Seek and volume sliders could keep a white background in Dark mode after switching themes.

### Highlights
- **Native Win32 UI (Rust):** Fast and lightweight with no Electron or WebView overhead.
- **SimpMusic protocol compatibility:** Supports InnerTube (`WEB_REMIX`) and QR Login Sync.
- **`m4a/AAC` streaming:** Bundles SHA256-verified `yt-dlp` (`2026.12.12`) directly in the build.
- **Portable:** Single executable, no installation required.

### Included Files
- `lightMusic.exe`
- `README.md`

### Usage
1. Download the file from **Assets** below (extract first if it's a `.zip`).
2. Run `lightMusic.exe`.
3. Search and play right away; for your account playlists, use QR Login with SimpMusic on your phone (same WiFi).
4. Switch themes anytime via **Settings → Theme**.
