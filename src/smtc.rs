//! Pure mapping logic for the Windows media panel (SMTC — System
//! Media Transport Controls): playback state -> MediaPlaybackStatus
//! code, SMTC button / WM_APPCOMMAND code -> action. The WinRT
//! plumbing lives in win::smtc; this part is unit-tested anywhere.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    /// Song chosen, stream still loading.
    Loading,
    Playing,
    Paused,
    Stopped,
}

impl PlaybackState {
    /// Windows.Media.MediaPlaybackStatus value.
    pub fn status_code(&self) -> i32 {
        match self {
            PlaybackState::Loading => 1, // Changing
            PlaybackState::Stopped => 2,
            PlaybackState::Playing => 3,
            PlaybackState::Paused => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaAction {
    Play,
    Pause,
    /// Keyboard play/pause key: toggle whatever the state is.
    Toggle,
    Stop,
    Next,
    Previous,
}

impl MediaAction {
    /// SystemMediaTransportControlsButton value -> action.
    pub fn from_smtc_button(code: i32) -> Option<MediaAction> {
        match code {
            0 => Some(MediaAction::Play),
            1 => Some(MediaAction::Pause),
            2 => Some(MediaAction::Stop),
            6 => Some(MediaAction::Next),
            7 => Some(MediaAction::Previous),
            _ => None,
        }
    }

    /// WM_APPCOMMAND code (GET_APPCOMMAND_LPARAM) -> action.
    /// Values from WinUser.h APPCOMMAND_MEDIA_*.
    pub fn from_appcommand(code: u32) -> Option<MediaAction> {
        match code {
            11 => Some(MediaAction::Next),     // MEDIA_NEXTTRACK
            12 => Some(MediaAction::Previous), // MEDIA_PREVIOUSTRACK
            13 => Some(MediaAction::Stop),     // MEDIA_STOP
            14 => Some(MediaAction::Toggle),   // MEDIA_PLAY_PAUSE
            46 => Some(MediaAction::Play),     // MEDIA_PLAY
            47 => Some(MediaAction::Pause),    // MEDIA_PAUSE
            _ => None,
        }
    }

    /// Dedupe family: one physical media-key press can reach the
    /// app twice (SMTC ButtonPressed and WM_APPCOMMAND), and
    /// Play/Pause/Toggle for the same press must count once.
    pub fn family(&self) -> u8 {
        match self {
            MediaAction::Play | MediaAction::Pause | MediaAction::Toggle => 0,
            MediaAction::Stop => 1,
            MediaAction::Next => 2,
            MediaAction::Previous => 3,
        }
    }
}

/// Extract the APPCOMMAND code from a WM_APPCOMMAND lParam
/// (HIWORD, device bits masked out).
pub fn appcommand_from_lparam(lparam: isize) -> u32 {
    (((lparam >> 16) & 0xffff) as u32) & !0xf000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_state_status_codes() {
        assert_eq!(PlaybackState::Loading.status_code(), 1);
        assert_eq!(PlaybackState::Stopped.status_code(), 2);
        assert_eq!(PlaybackState::Playing.status_code(), 3);
        assert_eq!(PlaybackState::Paused.status_code(), 4);
    }

    #[test]
    fn smtc_button_mapping() {
        assert_eq!(MediaAction::from_smtc_button(0), Some(MediaAction::Play));
        assert_eq!(MediaAction::from_smtc_button(1), Some(MediaAction::Pause));
        assert_eq!(MediaAction::from_smtc_button(2), Some(MediaAction::Stop));
        assert_eq!(MediaAction::from_smtc_button(6), Some(MediaAction::Next));
        assert_eq!(
            MediaAction::from_smtc_button(7),
            Some(MediaAction::Previous)
        );
        // Record / fast-forward / rewind / channel: not offered.
        for code in [3, 4, 5, 8, 9, -1] {
            assert_eq!(MediaAction::from_smtc_button(code), None);
        }
    }

    #[test]
    fn appcommand_mapping_and_lparam() {
        assert_eq!(MediaAction::from_appcommand(14), Some(MediaAction::Toggle));
        assert_eq!(MediaAction::from_appcommand(11), Some(MediaAction::Next));
        assert_eq!(
            MediaAction::from_appcommand(12),
            Some(MediaAction::Previous)
        );
        assert_eq!(MediaAction::from_appcommand(13), Some(MediaAction::Stop));
        assert_eq!(MediaAction::from_appcommand(46), Some(MediaAction::Play));
        assert_eq!(MediaAction::from_appcommand(47), Some(MediaAction::Pause));
        assert_eq!(MediaAction::from_appcommand(10), None); // volume mute
        // lParam: command in HIWORD, FAPPCOMMAND_KEY device bit set.
        let lparam = ((14u32 | 0x8000) << 16) as isize;
        assert_eq!(appcommand_from_lparam(lparam), 14);
    }

    #[test]
    fn dedupe_families() {
        assert_eq!(MediaAction::Play.family(), MediaAction::Toggle.family());
        assert_eq!(MediaAction::Pause.family(), MediaAction::Toggle.family());
        assert_ne!(MediaAction::Next.family(), MediaAction::Previous.family());
        assert_ne!(MediaAction::Stop.family(), MediaAction::Toggle.family());
    }
}
