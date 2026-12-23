//! SimpMusic Login Sync wire protocol, byte-compatible with
//! core/service/loginSync (LoginSyncWire.kt) and the payload in
//! core/data/.../LoginSyncPayload.kt. The phone app is unmodified:
//! it scans our QR, POSTs a sealed hello, then the sealed sign-ins.

use crate::model::Session;
use aes_gcm::aead::{Aead, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::{engine::general_purpose::URL_SAFE, Engine};
use serde::Deserialize;

pub const HELLO: &str = "hello";
pub const PAYLOAD: &str = "logins";
pub const CANCEL: &str = "cancel";
pub const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
pub const KEY_BYTES: usize = 32;
const NONCE_BYTES: usize = 12;

pub fn aad(kind: &str, reply: bool) -> Vec<u8> {
    format!(
        "simpmusic-login-sync/v1/{kind}/{}",
        if reply { "reply" } else { "request" }
    )
    .into_bytes()
}

pub fn new_key() -> [u8; KEY_BYTES] {
    use aes_gcm::aead::rand_core::RngCore;
    let mut key = [0u8; KEY_BYTES];
    OsRng.fill_bytes(&mut key);
    key
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    use aes_gcm::aead::rand_core::RngCore;
    let mut buf = [0u8; N];
    OsRng.fill_bytes(&mut buf);
    buf
}

/// AES-256-GCM over nonce(12) || ciphertext || tag(16).
pub fn seal(key: &[u8; KEY_BYTES], kind: &str, reply: bool, plain: &[u8]) -> Vec<u8> {
    let cipher = Aes256Gcm::new_from_slice(key).expect("32-byte key");
    let nonce_bytes = random_bytes::<NONCE_BYTES>();
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ct = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plain,
                aad: &aad(kind, reply),
            },
        )
        .expect("seal");
    let mut out = Vec::with_capacity(NONCE_BYTES + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    out
}

pub fn open(key: &[u8; KEY_BYTES], kind: &str, reply: bool, sealed: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < NONCE_BYTES + 16 {
        return None;
    }
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let (nonce_bytes, ct) = sealed.split_at(NONCE_BYTES);
    cipher
        .decrypt(
            Nonce::from_slice(nonce_bytes),
            Payload {
                msg: ct,
                aad: &aad(kind, reply),
            },
        )
        .ok()
}

/// `simpmusic://login-sync?h=<ip,ip>&p=<port>&k=<base64url key>`
pub fn invite_uri(hosts: &[String], port: u16, key: &[u8; KEY_BYTES]) -> String {
    format!(
        "simpmusic://login-sync?h={}&p={}&k={}",
        hosts.join(","),
        port,
        URL_SAFE.encode(key)
    )
}

#[derive(Debug, PartialEq)]
pub struct Invite {
    pub hosts: Vec<String>,
    pub port: u16,
    pub key: [u8; KEY_BYTES],
}

pub fn parse_invite(text: &str) -> Option<Invite> {
    let rest = text.strip_prefix("simpmusic://login-sync?")?;
    let mut hosts = Vec::new();
    let mut port = None;
    let mut key = None;
    for pair in rest.split('&') {
        let (k, v) = pair.split_once('=')?;
        match k {
            "h" => hosts = v.split(',').filter(|s| !s.is_empty()).map(String::from).collect(),
            "p" => port = v.parse::<u16>().ok().filter(|p| *p > 0),
            "k" => {
                let decoded = URL_SAFE.decode(v).ok()?;
                if decoded.len() == KEY_BYTES {
                    let mut arr = [0u8; KEY_BYTES];
                    arr.copy_from_slice(&decoded);
                    key = Some(arr);
                }
            }
            _ => {}
        }
    }
    if hosts.is_empty() {
        return None;
    }
    Some(Invite {
        hosts,
        port: port?,
        key: key?,
    })
}

// ------------------------------------------------------------- payload

#[derive(Deserialize)]
struct LoginBundle {
    youtube: Option<YouTubeLogin>,
    #[serde(default, rename = "spotifySpDc")]
    _spotify: Option<String>,
    #[serde(default)]
    _lastfm: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct YouTubeLogin {
    #[serde(default)]
    accounts: Vec<GoogleAccountWire>,
    cookie: String,
    #[serde(default, rename = "pageId")]
    page_id: Option<String>,
    #[serde(default, rename = "authUser")]
    auth_user: i64,
    #[serde(default, rename = "dataSyncId")]
    data_sync_id: String,
}

#[derive(Deserialize)]
struct GoogleAccountWire {
    #[serde(default)]
    email: String,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "isUsed")]
    is_used: bool,
}

/// Parse the sealed payload the phone sent into a Session.
/// Only YouTube is restored in the lite app.
pub fn parse_payload(plain: &[u8]) -> Result<Session, String> {
    let bundle: LoginBundle =
        serde_json::from_slice(plain).map_err(|e| format!("invalid payload: {e}"))?;
    let yt = bundle
        .youtube
        .ok_or_else(|| "payload has no YouTube login".to_string())?;
    if yt.cookie.trim().is_empty() {
        return Err("empty cookie from phone".to_string());
    }
    let account = yt
        .accounts
        .iter()
        .find(|a| a.is_used)
        .or_else(|| yt.accounts.first());
    Ok(Session {
        cookie: yt.cookie,
        page_id: yt.page_id,
        auth_user: yt.auth_user,
        data_sync_id: yt.data_sync_id,
        account_name: account.map(|a| a.name.clone()).unwrap_or_default(),
        account_email: account.map(|a| a.email.clone()).unwrap_or_default(),
    })
}

/// Ack body the phone expects back: {"services":["YOUTUBE"]}
pub fn ack_json() -> Vec<u8> {
    br#"{"services":["YOUTUBE"]}"#.to_vec()
}

pub fn device_name_json(name: &str, os: &str) -> Vec<u8> {
    serde_json::json!({ "name": name, "os": os })
        .to_string()
        .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_roundtrip() {
        let key = [7u8; KEY_BYTES];
        let uri = invite_uri(&["192.168.1.5".into(), "100.64.0.2".into()], 54321, &key);
        assert!(uri.starts_with("simpmusic://login-sync?h=192.168.1.5,100.64.0.2&p=54321&k="));
        let parsed = parse_invite(&uri).unwrap();
        assert_eq!(parsed.hosts, vec!["192.168.1.5", "100.64.0.2"]);
        assert_eq!(parsed.port, 54321);
        assert_eq!(parsed.key, key);
        assert!(parse_invite("https://example.com").is_none());
        assert!(parse_invite("simpmusic://login-sync?h=&p=1&k=AA==").is_none());
    }

    #[test]
    fn seal_open_roundtrip_and_aad_binding() {
        let key = new_key();
        let sealed = seal(&key, HELLO, false, b"{}");
        assert_eq!(open(&key, HELLO, false, &sealed).unwrap(), b"{}");
        // A captured hello must not replay as a payload or as a reply.
        assert!(open(&key, PAYLOAD, false, &sealed).is_none());
        assert!(open(&key, HELLO, true, &sealed).is_none());
        // Wrong key fails.
        assert!(open(&new_key(), HELLO, false, &sealed).is_none());
        // Truncated fails.
        assert!(open(&key, HELLO, false, &sealed[..10]).is_none());
    }

    #[test]
    fn parse_payload_fixture() {
        let plain = br#"{"youtube":{"accounts":[
            {"email":"a@example.com","name":"Ariq","thumbnailUrl":"","pageId":null,
             "authUser":0,"cache":null,"isUsed":true,"netscapeCookie":null}],
          "cookie":"SAPISID=secret; SID=x","pageId":null,"authUser":0,
          "dataSyncId":"123||456"},
          "spotifySpDc":"ignored","discordToken":"ignored"}"#;
        let s = parse_payload(plain).unwrap();
        assert_eq!(s.account_name, "Ariq");
        assert_eq!(s.account_email, "a@example.com");
        assert!(s.cookie.contains("SAPISID="));
        assert_eq!(ack_json(), br#"{"services":["YOUTUBE"]}"#.to_vec());
        assert!(parse_payload(br#"{"spotifySpDc":"x"}"#).is_err());
    }
}
