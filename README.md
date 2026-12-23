# lightMusic (SimpMusic Lite for Windows)

A very lightweight Windows music app based on the
[SimpMusic](https://github.com/maxrave-dev/SimpMusic) protocols
(InnerTube WEB_REMIX and QR Login Sync).
Rust + native Win32 controls — not web/Electron/WebView. The UI is
deliberately simple: plain default controls, no decoration.

Target: under 150 MB RAM on a Celeron N4500 / 8 GB / Windows 10 laptop
(measured around 9–15 MB while playing).

Note: this project is vibecoded — built with an AI assistant, tested
live on real hardware along the way.

## How to use

1. Run `lightMusic.exe`. That is the only file you need: yt-dlp is
   embedded in the app and extracted once to
   `%APPDATA%\lightMusic\bin\yt-dlp.exe` on first run.
2. Search for a song, double-click to play. The queue follows the
   list you opened, in exact server/playlist order. Every song and
   playlist row shows a small album cover; the playing song's cover,
   title, and artist are at the bottom left.
3. Login (optional, for your account playlists): press **QR Login**,
   then scan the QR from SimpMusic on your phone. Phone and laptop
   must be on the same WiFi. Windows Firewall will ask once — choose
   **Private network**.
4. **My Playlists** shows Liked Songs, Mixed for You, and your
   account playlists. Double-click to open, double-click a song to
   play.
5. **Logout** removes the cookie from this laptop.

## Settings

Everything lives behind the **Settings** button:

- **Theme** (Light / Dark): simple manual toggle for the main
  window, Settings, and QR Login dialog (the QR code itself stays
  black on white so it scans reliably). Applies immediately.
- **Quality** (Low / Medium / High): stream quality, applies to the
  next song loaded.
- **Cache** (Storage / RAM): where played songs are cached,
  SimpMusic style. A cached song plays instantly with no stream
  fetching (status shows "Playing (cache)."). Storage keeps cache
  files in `%APPDATA%\lightMusic\cache\` across restarts; RAM keeps
  them in memory only, gone when the app closes. Switching modes
  does not delete the storage cache.
- **Cache limit** (500 MB / 1 GB / 2 GB / 5 GB): when the cache is
  full, the least recently played songs are removed first. The song
  currently playing is never removed.
- **Clear cache**: empties the active cache (a song currently
  playing from cache is kept until it ends).

Settings are saved immediately to
`%APPDATA%\lightMusic\config.txt`.

Note: this app is deliberately simple — plays here are NOT recorded
in Google History/Recap. Login is only used to read your account
playlists.

The login cookie is stored DPAPI-encrypted per user in
`%APPDATA%\lightMusic\session.bin`, never in plain text.
(This app was previously called NorthriqMusic; on first run,
`session.bin` and `config.txt` are copied automatically from
`%APPDATA%\NorthriqMusic\`, and the old folder is left untouched.)

## Embedded yt-dlp

lightMusic embeds the official yt-dlp 2026.12.12
(SHA256 `4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6`)
to resolve each song's m4a/AAC stream; it exits right after. That is
why `lightMusic.exe` is about 26 MB instead of 2.5 MB — RAM use is
unchanged.

To update yt-dlp manually, put a newer `yt-dlp.exe` in the same
folder as `lightMusic.exe`; that copy takes priority over the
embedded one. Delete it to go back to the embedded version.

yt-dlp is released under the Unlicense (public domain).

## Build

Requires Rust stable. Note: `assets/yt-dlp.exe` is not in this repo
(it is a 23 MB binary). Before building locally, download the
official yt-dlp 2026.12.12 from
<https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp.exe>,
verify its SHA256 is
`4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6`,
and place it at `assets/yt-dlp.exe`. The GitHub Actions workflow
does this download and hash check automatically.

On Windows (MSVC):

```powershell
cargo build --release
```

Cross-compile from Linux (mingw-w64):

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --target x86_64-pc-windows-gnu
```

The dev profile uses opt-level 2 without LTO (fast iteration); the
release profile uses thin LTO + strip. The GitHub Actions workflow in
`.github/workflows/build.yml` builds the exe on windows-latest with
dependency caching and uploads it as an artifact.

Logic unit tests (InnerTube parsing, Login Sync seal/open, SAPISIDHASH,
payload, cache, settings, theme): `cargo test` on any host.

## License

GPL-3.0. A derivative project following the SimpMusic protocols
(GPL-3.0, © maxrave-dev and contributors). Not an official SimpMusic
or YouTube app. Embedded yt-dlp is Unlicense (public domain).
