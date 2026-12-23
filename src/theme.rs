//! Theme setting (Light / Dark / Device), persisted as plain text
//! `theme=<name>` in %APPDATA%\lightMusic\config.txt.
//!
//! Device follows the Windows app theme
//! (HKCU\...\Themes\Personalize\AppsUseLightTheme; missing = Light).
//! The registry read itself lives in win::theme; the resolution here
//! is pure so it can be unit-tested on any host.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Theme {
    Light,
    Dark,
    /// Follow the Windows setting; the initial default.
    #[default]
    Device,
}

impl Theme {
    pub fn as_str(&self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::Device => "device",
        }
    }

    pub fn from_str(s: &str) -> Option<Theme> {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" => Some(Theme::Light),
            "dark" => Some(Theme::Dark),
            "device" => Some(Theme::Device),
            _ => None,
        }
    }

    pub fn index(&self) -> usize {
        match self {
            Theme::Light => 0,
            Theme::Dark => 1,
            Theme::Device => 2,
        }
    }

    pub fn from_index(i: usize) -> Theme {
        match i {
            0 => Theme::Light,
            1 => Theme::Dark,
            _ => Theme::Device,
        }
    }

    /// Resolve to "paint dark?" given the raw AppsUseLightTheme
    /// registry value (1 = light apps, 0 = dark apps, None = the
    /// value is absent, which Windows treats as Light).
    pub fn is_dark(&self, apps_use_light_theme: Option<u32>) -> bool {
        match self {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::Device => apps_use_light_theme == Some(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_names_and_indexes_roundtrip() {
        for t in [Theme::Light, Theme::Dark, Theme::Device] {
            assert_eq!(Theme::from_str(t.as_str()), Some(t));
            assert_eq!(Theme::from_index(t.index()), t);
        }
        assert_eq!(Theme::from_str(" Dark "), Some(Theme::Dark));
        assert_eq!(Theme::from_str("aneh"), None);
        assert_eq!(Theme::default(), Theme::Device);
    }

    #[test]
    fn device_resolution_from_registry_value() {
        // AppsUseLightTheme: 1 = light, 0 = dark, absent = light.
        assert!(!Theme::Device.is_dark(Some(1)));
        assert!(Theme::Device.is_dark(Some(0)));
        assert!(!Theme::Device.is_dark(None));
        // Explicit choices ignore the registry entirely.
        assert!(!Theme::Light.is_dark(Some(0)));
        assert!(Theme::Dark.is_dark(Some(1)));
        assert!(Theme::Dark.is_dark(None));
    }
}
