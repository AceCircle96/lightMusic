//! Blocking HTTP (ureq+rustls) + yt-dlp sidecar. Always called from
//! background threads, never the UI thread.

use crate::innertube;
use crate::model::{ListItem, Session};
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .timeout_write(Duration::from_secs(10))
        .build()
}

/// Last visitorData seen in any InnerTube response, reused in later
/// contexts exactly like SimpMusic (YouTube.visitorData). Not a
/// credential; never logged.
static VISITOR_DATA: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn visitor_data() -> Option<String> {
    VISITOR_DATA.lock().ok().and_then(|g| g.clone())
}

fn remember_visitor_data(v: &Value) {
    if let Some(vd) = innertube::extract_visitor_data(v) {
        if let Ok(mut g) = VISITOR_DATA.lock() {
            *g = Some(vd);
        }
    }
}

/// POST an InnerTube endpoint; returns (HTTP status, JSON body).
/// Non-2xx is an error carrying the status (and Google's message when
/// present) so the UI/log can say "HTTP 400" instead of failing mute.
fn post_innertube(
    endpoint: &str,
    body: &Value,
    session: Option<&Session>,
) -> Result<(u16, Value), String> {
    let mut req = agent().post(&innertube::endpoint_url(endpoint));
    for (k, v) in innertube::headers(session, epoch_secs()) {
        req = req.set(&k, &v);
    }
    match req.send_json(body.clone()) {
        Ok(resp) => {
            let status = resp.status();
            let v = resp
                .into_json::<Value>()
                .map_err(|e| format!("{endpoint}: HTTP {status}, response is not JSON ({e})"))?;
            remember_visitor_data(&v);
            Ok((status, v))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let msg = resp
                .into_json::<Value>()
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .and_then(|m| m.as_str())
                        .map(|s| s.chars().take(120).collect::<String>())
                })
                .unwrap_or_default();
            Err(if msg.is_empty() {
                format!("{endpoint}: HTTP {code}")
            } else {
                format!("{endpoint}: HTTP {code} ({msg})")
            })
        }
        Err(e) => Err(format!("{endpoint}: {e}")),
    }
}

pub fn search(query: &str, session: Option<&Session>) -> Result<Vec<crate::model::Song>, String> {
    let (_status, v) = post_innertube(
        "search",
        &innertube::search_body(query, visitor_data().as_deref()),
        session,
    )?;
    Ok(innertube::parse_songs(&v))
}

/// Browse a page and follow continuations (bounded), returning all items.
pub fn browse(
    browse_id: &str,
    params: Option<&str>,
    session: Option<&Session>,
) -> Result<Vec<ListItem>, String> {
    let mut items: Vec<ListItem> = Vec::new();
    let mut continuation: Option<String> = None;
    // Playlist pages (VL… incl. VLLM Liked Songs) parse strictly from
    // the playlist shelf and follow only its continuation; a generic
    // walk/first-token search leaks recommendation-shelf songs in
    // behind the playlist. Library/mixed pages keep the generic walk.
    let is_playlist = browse_id.starts_with("VL");
    for _page in 0..6 {
        let body = innertube::browse_body(
            browse_id,
            params,
            continuation.as_deref(),
            visitor_data().as_deref(),
        );
        let (_status, v) = post_innertube("browse", &body, session)?;
        // Continuation pages append behind, exact server order.
        let page_items = if is_playlist {
            innertube::parse_playlist_items(&v)
        } else {
            innertube::parse_items(&v)
        };
        innertube::append_items(&mut items, page_items);
        let next = if is_playlist {
            innertube::find_playlist_continuation(&v)
        } else {
            innertube::find_continuation(&v)
        };
        match next {
            Some(tok) if Some(&tok) != continuation.as_ref() => continuation = Some(tok),
            _ => break,
        }
        if items.len() >= 1000 {
            break;
        }
    }
    Ok(items)
}

// ---------------------------------------------------------------- yt-dlp

/// Embedded official yt-dlp 2026.12.12 (Unlicense / public domain),
/// SHA256 4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6.
/// Users only need lightMusic.exe; the embedded copy is extracted once
/// to %APPDATA%\lightMusic\bin\yt-dlp.exe.
#[cfg(windows)]
static EMBEDDED_YTDLP: &[u8] = include_bytes!("../assets/yt-dlp.exe");
#[cfg(not(windows))]
static EMBEDDED_YTDLP: &[u8] = &[];

fn sha1_hex(data: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    Sha1::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Resolve the yt-dlp to run, once per process:
/// 1. yt-dlp.exe beside lightMusic.exe (manual override / update),
/// 2. the embedded copy extracted to %APPDATA%\lightMusic\bin\.
pub fn ensure_ytdlp() -> Result<PathBuf, String> {
    static RESOLVED: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();
    RESOLVED
        .get_or_init(|| {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    let p = dir.join("yt-dlp.exe");
                    if p.is_file() {
                        return Ok(p);
                    }
                }
            }
            extract_embedded_ytdlp()
        })
        .clone()
}

fn extract_embedded_ytdlp() -> Result<PathBuf, String> {
    if EMBEDDED_YTDLP.is_empty() {
        return Err("embedded yt-dlp is not available on this platform".into());
    }
    let appdata = std::env::var_os("APPDATA")
        .ok_or("APPDATA not found; cannot extract embedded yt-dlp")?;
    let bin = PathBuf::from(appdata).join("lightMusic").join("bin");
    let dest = bin.join("yt-dlp.exe");
    let up_to_date = dest.is_file()
        && std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0)
            == EMBEDDED_YTDLP.len() as u64
        && std::fs::read(&dest)
            .map(|data| sha1_hex(&data) == sha1_hex(EMBEDDED_YTDLP))
            .unwrap_or(false);
    if up_to_date {
        return Ok(dest);
    }
    std::fs::create_dir_all(&bin)
        .map_err(|e| format!("failed to create {}: {e}", bin.display()))?;
    let part = bin.join("yt-dlp.exe.part");
    std::fs::write(&part, EMBEDDED_YTDLP)
        .map_err(|e| format!("failed to extract embedded yt-dlp: {e}"))?;
    match std::fs::rename(&part, &dest) {
        Ok(()) => Ok(dest),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            if dest.is_file() {
                // Existing copy is running/locked; use it as-is.
                Ok(dest)
            } else {
                Err(format!("failed to extract embedded yt-dlp: {e}"))
            }
        }
    }
}

/// Resolve a direct m4a/AAC stream URL via the yt-dlp sidecar.
/// The process exits as soon as it prints the URL; nothing stays resident.
pub fn resolve_stream(video_id: &str, quality: crate::quality::Quality) -> Result<String, String> {
    let url = format!("https://music.youtube.com/watch?v={video_id}");
    let mut cmd = std::process::Command::new(ensure_ytdlp()?);
    cmd.args([
        "--no-playlist",
        "--no-warnings",
        "-f",
        quality.format_selector(),
        "-g",
        &url,
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| {
format!("yt-dlp could not be run ({e}).")
        })?;
    let mut out = String::new();
    if let Some(mut so) = child.stdout.take() {
        let _ = so.read_to_string(&mut out);
    }
    let mut err = String::new();
    if let Some(mut se) = child.stderr.take() {
        let _ = se.read_to_string(&mut err);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let stream = out.lines().next().unwrap_or("").trim().to_string();
    if !status.success() || !stream.starts_with("http") {
        let tail: String = err.chars().rev().take(300).collect::<String>().chars().rev().collect();
        return Err(format!("yt-dlp failed to get the stream. {}", tail.trim()));
    }
    Ok(stream)
}

/// Download a resolved stream URL to a `.part` file for the song
/// cache. Bounded by `max_bytes`; caller renames atomically on success
/// and deletes the part file on any failure. Background threads only.
pub fn download_stream_to_file(
    url: &str,
    part_path: &std::path::Path,
    max_bytes: u64,
) -> Result<u64, String> {
    let resp = agent()
        .get(url)
        .set("User-Agent", innertube::USER_AGENT)
        .call()
        .map_err(|e| format!("cache download: {e}"))?;
    let mut reader = resp.into_reader().take(max_bytes + 1);
    let mut file = std::fs::File::create(part_path).map_err(|e| format!("cache file: {e}"))?;
    let written = std::io::copy(&mut reader, &mut file).map_err(|e| format!("cache write: {e}"))?;
    if written > max_bytes {
        return Err("cache download exceeds the limit".into());
    }
    if written < crate::cache::MIN_CACHE_BYTES {
        return Err("cache download too small".into());
    }
    Ok(written)
}

/// Download a resolved stream URL into memory for the RAM cache.
pub fn download_stream_bytes(url: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
    let resp = agent()
        .get(url)
        .set("User-Agent", innertube::USER_AGENT)
        .call()
        .map_err(|e| format!("cache download: {e}"))?;
    let mut buf = Vec::new();
    resp.into_reader()
        .take(max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("cache read: {e}"))?;
    if buf.len() as u64 > max_bytes {
        return Err("cache download exceeds the limit".into());
    }
    if (buf.len() as u64) < crate::cache::MIN_CACHE_BYTES {
        return Err("cache download too small".into());
    }
    Ok(buf)
}

/// Download a thumbnail image (bounded). Background threads only.
pub fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    let resp = agent()
        .get(url)
        .set("User-Agent", innertube::USER_AGENT)
        .call()
        .map_err(|e| format!("thumbnail: {e}"))?;
    let mut buf = Vec::new();
    resp.into_reader()
        .take(2 * 1024 * 1024)
        .read_to_end(&mut buf)
        .map_err(|e| format!("thumbnail: {e}"))?;
    if buf.is_empty() {
        return Err("empty thumbnail".into());
    }
    Ok(buf)
}
