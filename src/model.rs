use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub duration: String,
    pub thumbnail_url: Option<String>,
}

impl Song {
    pub fn display(&self) -> String {
        let mut s = self.title.clone();
        if !self.artist.is_empty() {
            s.push_str(" — ");
            s.push_str(&self.artist);
        }
        if !self.duration.is_empty() {
            s.push_str(" (");
            s.push_str(&self.duration);
            s.push(')');
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistEntry {
    /// browseId to open, e.g. "VLPLxxxx", "VLLM", "FEmusic_mixed_for_you".
    pub browse_id: String,
    pub title: String,
    pub subtitle: String,
    pub thumbnail_url: Option<String>,
}

impl PlaylistEntry {
    pub fn display(&self) -> String {
        if self.subtitle.is_empty() {
            format!("[Playlist] {}", self.title)
        } else {
            format!("[Playlist] {} — {}", self.title, self.subtitle)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ListItem {
    Song(Song),
    Playlist(PlaylistEntry),
}

impl ListItem {
    pub fn display(&self) -> String {
        match self {
            ListItem::Song(s) => s.display(),
            ListItem::Playlist(p) => p.display(),
        }
    }
}

/// Saved sign-in. Stored DPAPI-encrypted on Windows; never logged.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub cookie: String,
    pub page_id: Option<String>,
    pub auth_user: i64,
    pub data_sync_id: String,
    pub account_name: String,
    pub account_email: String,
}
