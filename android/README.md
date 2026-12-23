# lightMusic for Android

A very lightweight Android music app based on the
[SimpMusic](https://github.com/maxrave-dev/SimpMusic) protocols
(InnerTube WEB_REMIX and QR Login Sync), ported from the Windows
build in this repo. Unofficial.

**One universal APK for 32-bit and 64-bit phones.** The app ships
no native code at all (pure Kotlin + Android framework), so the
same APK runs on armeabi-v7a, arm64-v8a, x86 and x86_64,
Android 7.0 (API 24) and up. No Compose, no AndroidX, no Media3:
plain Views, `MediaPlayer`, `MediaSession`. The APK is under
1 MB; the only dependency is ZXing core for QR generation.

## Features

Everything from the Windows build except Discord Rich Presence
(removed on Android by design):

- Search and play, album art on every song/playlist row, queue in
  exact server/playlist order.
- QR Login Sync with SimpMusic (scan the QR from another phone on
  the same WiFi, or open the invite link in SimpMusic on this
  phone) for account playlists: Liked Songs, Mixed for You, and
  your playlists. The cookie is stored encrypted with an Android
  Keystore key, never in plain text. Logout removes it.
- Playback downloads the song into the storage cache first
  (direct InnerTube stream, VISIONOS client first, then IOS,
  then ANDROID_VR; no yt-dlp on Android), then plays the local
  copy. Cached songs play instantly. Next song is prefetched.
- Cache limit 500 MB / 1 GB / 2 GB / 5 GB, least-recently-played
  eviction, playing song protected, Clear cache button.
- Quality Low / Medium / High.
- Theme Light / Dark / Device.
- Lyrics button: plain lyrics from YouTube Music with source.
- Shuffle and Repeat (Off / All / One).
- Background playback with media notification + lock-screen /
  media-key controls (MediaSession).

Plays are NOT recorded in Google History/Recap, same as Windows.

## Build

Requires JDK 17 and the Android SDK (platform 34).

```bash
cd android
gradle wrapper --gradle-version 8.9   # once, generates ./gradlew
./gradlew assembleRelease
# app/build/outputs/apk/release/app-release-unsigned.apk
```

Sign with your own keystore for distribution, or
`./gradlew assembleDebug` for a debug-signed APK.

## License

GPL-3.0, same as the Windows build (see ../LICENSE).
