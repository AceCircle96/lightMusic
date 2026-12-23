//! Default stream quality setting (Low/Medium/High), persisted as
//! plain text `quality=<name>` in %APPDATA%\lightMusic\config.txt.
//! Applies to the next song loaded; the playing song is not restarted.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Quality {
    Low,
    Medium,
    /// Previous behaviour (best m4a) and the initial default.
    #[default]
    High,
}

impl Quality {
    pub fn as_str(&self) -> &'static str {
        match self {
            Quality::Low => "low",
            Quality::Medium => "medium",
            Quality::High => "high",
        }
    }

    pub fn from_str(s: &str) -> Option<Quality> {
        match s.trim().to_ascii_lowercase().as_str() {
            "low" => Some(Quality::Low),
            "medium" => Some(Quality::Medium),
            "high" => Some(Quality::High),
            _ => None,
        }
    }

    pub fn index(&self) -> usize {
        match self {
            Quality::Low => 0,
            Quality::Medium => 1,
            Quality::High => 2,
        }
    }

    pub fn from_index(i: usize) -> Quality {
        match i {
            0 => Quality::Low,
            1 => Quality::Medium,
            _ => Quality::High,
        }
    }

    /// yt-dlp format selector. m4a/AAC first so Media Foundation can
    /// always decode it; ordered fallbacks if the exact cap is absent.
    pub fn format_selector(&self) -> &'static str {
        match self {
            Quality::Low => {
                "bestaudio[ext=m4a][abr<=96]/bestaudio[abr<=96]/bestaudio[ext=m4a]/bestaudio"
            }
            Quality::Medium => {
                "bestaudio[ext=m4a][abr<=160]/bestaudio[abr<=160]/bestaudio[ext=m4a]/bestaudio"
            }
            Quality::High => "bestaudio[ext=m4a]/140/bestaudio",
        }
    }

    pub fn to_config(&self) -> String {
        format!("quality={}\n", self.as_str())
    }

    pub fn from_config(text: &str) -> Quality {
        for line in text.lines() {
            if let Some(v) = line.trim().strip_prefix("quality=") {
                if let Some(q) = Quality::from_str(v) {
                    return q;
                }
            }
        }
        Quality::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_selectors() {
        assert!(Quality::Low.format_selector().contains("abr<=96"));
        assert!(Quality::Medium.format_selector().contains("abr<=160"));
        assert_eq!(
            Quality::High.format_selector(),
            "bestaudio[ext=m4a]/140/bestaudio"
        );
        for q in [Quality::Low, Quality::Medium, Quality::High] {
            assert!(q.format_selector().starts_with("bestaudio[ext=m4a]"));
        }
    }

    #[test]
    fn config_roundtrip_and_default() {
        for q in [Quality::Low, Quality::Medium, Quality::High] {
            assert_eq!(Quality::from_config(&q.to_config()), q);
            assert_eq!(Quality::from_index(q.index()), q);
        }
        assert_eq!(Quality::from_config(""), Quality::High);
        assert_eq!(Quality::from_config("quality=aneh\n"), Quality::High);
        assert_eq!(Quality::from_config("# komentar\nquality=low\n"), Quality::Low);
    }
}
