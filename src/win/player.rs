//! Audio playback via Media Foundation's IMFMediaEngine (audio only).
//! Events are posted back to the main window as WM_APP messages.

use windows::core::{implement, BSTR, Result as WinResult};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::core::Interface;
use windows::Win32::Media::MediaFoundation::{
    IMFMediaEngine, IMFMediaEngineClassFactory, IMFMediaEngineEx, IMFMediaEngineNotify,
    IMFMediaEngineNotify_Impl, MFCreateAttributes, MFCreateMFByteStreamOnStream, MFStartup,
    CLSID_MFMediaEngineClassFactory, MFSTARTUP_FULL, MF_MEDIA_ENGINE_CALLBACK,
    MF_MEDIA_ENGINE_EVENT, MF_MEDIA_ENGINE_EVENT_ENDED, MF_MEDIA_ENGINE_EVENT_ERROR, MF_VERSION,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_PLAYER_ENDED: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 20;
pub const WM_PLAYER_ERROR: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 21;

#[implement(IMFMediaEngineNotify)]
struct Notify {
    hwnd: isize,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, param1: usize, param2: u32) -> WinResult<()> {
        let hwnd = HWND(self.hwnd as *mut core::ffi::c_void);
        if MF_MEDIA_ENGINE_EVENT(event as i32) == MF_MEDIA_ENGINE_EVENT_ENDED {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_PLAYER_ENDED, WPARAM(0), LPARAM(0));
            }
        } else if MF_MEDIA_ENGINE_EVENT(event as i32) == MF_MEDIA_ENGINE_EVENT_ERROR {
            // param1 = MF_MEDIA_ENGINE_ERR code, param2 = HRESULT.
            // Forward both so the UI can log them for diagnosis.
            unsafe {
                let _ = PostMessageW(
                    Some(hwnd),
                    WM_PLAYER_ERROR,
                    WPARAM(param1),
                    LPARAM(param2 as i32 as isize),
                );
            }
        }
        Ok(())
    }
}

pub struct Player {
    engine: IMFMediaEngine,
}

impl Player {
    pub fn new(hwnd: HWND) -> Result<Player, String> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("MFStartup: {e}"))?;
            let factory: IMFMediaEngineClassFactory = windows::Win32::System::Com::CoCreateInstance(
                &CLSID_MFMediaEngineClassFactory,
                None,
                windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
            )
            .map_err(|e| format!("MF factory: {e}"))?;
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1).map_err(|e| format!("MF attrs: {e}"))?;
            let attrs = attrs.ok_or("MF attrs empty")?;
            let notify: IMFMediaEngineNotify = Notify {
                hwnd: hwnd.0 as isize,
            }
            .into();
            attrs
                .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)
                .map_err(|e| format!("MF callback: {e}"))?;
            let engine = factory
                .CreateInstance(0, &attrs)
                .map_err(|e| format!("MF CreateInstance: {e}"))?;
            Ok(Player { engine })
        }
    }

    pub fn set_source(&self, url: &str) -> Result<(), String> {
        unsafe {
            self.engine
                .SetSource(&BSTR::from(url))
                .map_err(|e| format!("SetSource: {e}"))?;
            self.engine.Load().map_err(|e| format!("Load: {e}"))
        }
    }

    /// Play audio bytes held in RAM (RAM cache mode) without touching
    /// disk: SHCreateMemStream -> IMFByteStream -> SetSourceFromByteStream.
    /// `hint_name` (e.g. "song.m4a") tells MF the container type.
    pub fn set_source_bytes(&self, bytes: &[u8], hint_name: &str) -> Result<(), String> {
        unsafe {
            let stream = SHCreateMemStream(Some(bytes)).ok_or("SHCreateMemStream failed")?;
            let byte_stream = MFCreateMFByteStreamOnStream(&stream)
                .map_err(|e| format!("MFCreateMFByteStreamOnStream: {e}"))?;
            let ex: IMFMediaEngineEx = self
                .engine
                .cast()
                .map_err(|e| format!("IMFMediaEngineEx: {e}"))?;
            ex.SetSourceFromByteStream(&byte_stream, &BSTR::from(hint_name))
                .map_err(|e| format!("SetSourceFromByteStream: {e}"))?;
            self.engine.Load().map_err(|e| format!("Load: {e}"))
        }
    }

    pub fn play(&self) {
        unsafe {
            let _ = self.engine.Play();
        }
    }

    pub fn pause(&self) {
        unsafe {
            let _ = self.engine.Pause();
        }
    }

    pub fn is_paused(&self) -> bool {
        unsafe { self.engine.IsPaused().as_bool() }
    }

    pub fn position(&self) -> f64 {
        unsafe { self.engine.GetCurrentTime() }
    }

    pub fn duration(&self) -> f64 {
        let d = unsafe { self.engine.GetDuration() };
        if d.is_nan() || d.is_infinite() {
            0.0
        } else {
            d
        }
    }

    pub fn seek(&self, secs: f64) {
        unsafe {
            let _ = self.engine.SetCurrentTime(secs);
        }
    }

    pub fn set_volume(&self, v: f64) {
        unsafe {
            let _ = self.engine.SetVolume(v.clamp(0.0, 1.0));
        }
    }
}
