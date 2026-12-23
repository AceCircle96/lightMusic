//! Simple Light/Dark theme choice, persisted as plain text
//! `theme=<name>` in %APPDATA%\lightMusic\config.txt.
//!
//! This module is platform-independent so the choice, config
//! round-trip, and palette can be unit-tested on any host. The
//! Win32 application of these colors lives in `win::theme`.

/// Pack an RGB triple the way Win32 `COLORREF` expects it
/// (`0x00BBGGRR`), without depending on the windows crate here.
pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

impl Theme {
    pub fn as_str(&self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    pub fn from_str(s: &str) -> Option<Theme> {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" => Some(Theme::Light),
            "dark" => Some(Theme::Dark),
            _ => None,
        }
    }

    pub fn index(&self) -> usize {
        match self {
            Theme::Light => 0,
            Theme::Dark => 1,
        }
    }

    pub fn from_index(i: usize) -> Theme {
        if i == 1 {
            Theme::Dark
        } else {
            Theme::Light
        }
    }

    pub fn is_dark(&self) -> bool {
        matches!(self, Theme::Dark)
    }

    pub fn palette(&self) -> Palette {
        match self {
            // Light keeps the stock Windows look; these values are
            // only fallbacks where a fixed color is needed.
            Theme::Light => Palette {
                background: rgb(255, 255, 255),
                surface: rgb(255, 255, 255),
                text: rgb(0, 0, 0),
                muted: rgb(109, 109, 109),
                placeholder: rgb(160, 160, 160),
                selection: rgb(0, 120, 215),
                selection_text: rgb(255, 255, 255),
                button: rgb(240, 240, 240),
                button_pressed: rgb(229, 229, 229),
                border: rgb(173, 173, 173),
            },
            Theme::Dark => Palette {
                background: rgb(18, 18, 18),
                surface: rgb(30, 30, 30),
                text: rgb(237, 237, 237),
                muted: rgb(160, 160, 160),
                placeholder: rgb(64, 64, 64),
                selection: rgb(38, 79, 120),
                selection_text: rgb(255, 255, 255),
                button: rgb(45, 45, 45),
                button_pressed: rgb(58, 58, 58),
                border: rgb(85, 85, 85),
            },
        }
    }
}

/// Fixed colors for one theme, as Win32 `COLORREF` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub background: u32,
    pub surface: u32,
    pub text: u32,
    pub muted: u32,
    pub placeholder: u32,
    pub selection: u32,
    pub selection_text: u32,
    pub button: u32,
    pub button_pressed: u32,
    pub border: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_names_roundtrip_and_default() {
        for theme in [Theme::Light, Theme::Dark] {
            assert_eq!(Theme::from_str(theme.as_str()), Some(theme));
            assert_eq!(Theme::from_index(theme.index()), theme);
        }
        assert_eq!(Theme::default(), Theme::Light);
        assert_eq!(Theme::from_str(" DARK "), Some(Theme::Dark));
        assert_eq!(Theme::from_str("system"), None);
        assert_eq!(Theme::from_index(99), Theme::Light);
    }

    #[test]
    fn dark_palette_is_actually_dark() {
        let p = Theme::Dark.palette();
        // COLORREF packs blue in the high byte; check the red
        // channel (low byte) as a simple darkness proxy.
        assert!(p.background & 0xff < 32);
        assert!(p.surface & 0xff < 48);
        assert!(p.text & 0xff > 200);
        assert_ne!(p.background, p.surface);
    }

    #[test]
    fn rgb_packs_like_colorref() {
        assert_eq!(rgb(255, 0, 0), 0x0000_00ff);
        assert_eq!(rgb(0, 255, 0), 0x0000_ff00);
        assert_eq!(rgb(0, 0, 255), 0x00ff_0000);
    }
}
