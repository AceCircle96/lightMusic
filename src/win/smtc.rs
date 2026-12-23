//! Windows media panel (SMTC — System Media Transport Controls):
//! lightMusic shows up in the lock-screen / volume-overlay media
//! panel like a browser, with title, artist, album art and
//! working Play/Pause/Next/Previous buttons.
//!
//! Registration is the Win32 interop route: RoGetActivationFactory
//! for Windows.Media.SystemMediaTransportControls, then
//! ISystemMediaTransportControlsInterop::GetForWindow(main HWND).
//! ButtonPressed can fire on a WinRT thread, so the handler only
//! posts WM_SMTC_BUTTON to the UI thread; it never touches the
//! App state directly. Every failure is logged and swallowed —
//! SMTC must never break playback.

use super::log;
use crate::smtc::PlaybackState;
use windows::core::{HSTRING, Ref};
use windows::Foundation::{TypedEventHandler, Uri};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButtonPressedEventArgs,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::WinRT::{
    ISystemMediaTransportControlsInterop, RoGetActivationFactory, RoInitialize,
    RO_INIT_SINGLETHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// wparam = SystemMediaTransportControlsButton code.
pub const WM_SMTC_BUTTON: u32 = WM_APP + 50;

pub struct Smtc {
    controls: SystemMediaTransportControls,
    token: i64,
}

impl Smtc {
    /// Register SMTC for the main window. None (logged) on any
    /// failure; playback continues without the media panel.
    pub fn new(hwnd: HWND) -> Option<Smtc> {
        unsafe {
            // UI thread is already an STA (CoInitializeEx); this
            // just makes WinRT usable on it. S_FALSE / changed-mode
            // are both fine to ignore.
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            let interop: ISystemMediaTransportControlsInterop = match RoGetActivationFactory(
                &HSTRING::from("Windows.Media.SystemMediaTransportControls"),
            ) {
                Ok(f) => f,
                Err(e) => {
                    log::log(&format!("smtc: activation factory failed: {e}"));
                    return None;
                }
            };
            let controls: SystemMediaTransportControls = match interop.GetForWindow(hwnd) {
                Ok(c) => c,
                Err(e) => {
                    log::log(&format!("smtc: GetForWindow failed: {e}"));
                    return None;
                }
            };
            let hwnd_isize = hwnd.0 as isize;
            let handler = TypedEventHandler::<
                SystemMediaTransportControls,
                SystemMediaTransportControlsButtonPressedEventArgs,
            >::new(move |_sender, args: Ref<'_, SystemMediaTransportControlsButtonPressedEventArgs>| {
                if let Some(args) = args.as_ref() {
                    if let Ok(button) = args.Button() {
                        let target = HWND(hwnd_isize as *mut core::ffi::c_void);
                        let _ = PostMessageW(
                            Some(target),
                            WM_SMTC_BUTTON,
                            WPARAM(button.0 as usize),
                            LPARAM(0),
                        );
                    }
                }
                Ok(())
            });
            // Subscribe failure (e.g. Wine E_NOTIMPL) is not fatal:
            // metadata/status still show in the panel, only the
            // buttons would be dead.
            let token = match controls.ButtonPressed(&handler) {
                Ok(t) => t,
                Err(e) => {
                    log::log(&format!(
                        "smtc: ButtonPressed subscribe failed (buttons dead): {e}"
                    ));
                    0
                }
            };
            let _ = controls.SetIsEnabled(true);
            let _ = controls.SetIsPlayEnabled(true);
            let _ = controls.SetIsPauseEnabled(true);
            let _ = controls.SetIsStopEnabled(true);
            let _ = controls.SetIsNextEnabled(true);
            let _ = controls.SetIsPreviousEnabled(true);
            let _ = controls.SetPlaybackStatus(MediaPlaybackStatus::Stopped);
            log::log("smtc: registered for main window");
            Some(Smtc { controls, token })
        }
    }

    pub fn set_status(&self, state: PlaybackState) {
        let _ = self
            .controls
            .SetPlaybackStatus(MediaPlaybackStatus(state.status_code()));
    }

    /// Title/artist/album art for the panel. Thumbnail is a stream
    /// reference to the server URL the app already has (Windows
    /// fetches it; no extra download by us). Any thumbnail failure
    /// still leaves the text metadata working.
    pub fn set_metadata(&self, title: &str, artist: &str, thumbnail_url: Option<&str>) {
        let result = (|| -> windows::core::Result<()> {
            let updater = self.controls.DisplayUpdater()?;
            let _ = updater.ClearAll();
            updater.SetType(MediaPlaybackType::Music)?;
            let music = updater.MusicProperties()?;
            music.SetTitle(&HSTRING::from(title))?;
            music.SetArtist(&HSTRING::from(artist))?;
            if let Some(url) = thumbnail_url {
                if let Ok(uri) = Uri::CreateUri(&HSTRING::from(url)) {
                    if let Ok(reference) = RandomAccessStreamReference::CreateFromUri(&uri) {
                        let _ = updater.SetThumbnail(&reference);
                    }
                }
            }
            updater.Update()
        })();
        if let Err(e) = result {
            log::log(&format!("smtc: metadata update failed: {e}"));
        }
    }
}

impl Drop for Smtc {
    fn drop(&mut self) {
        if self.token != 0 {
            let _ = self.controls.RemoveButtonPressed(self.token);
        }
        let _ = self
            .controls
            .SetPlaybackStatus(MediaPlaybackStatus::Closed);
        let _ = self.controls.SetIsEnabled(false);
    }
}
