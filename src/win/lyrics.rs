//! Plain modal Lyrics dialog: a read-only multiline edit showing
//! the current song's plain lyrics (YouTube Music Lyrics tab),
//! fetched on a background thread so the dialog opens instantly
//! with "Loading lyrics..." and fills in when the answer arrives.
//!
//! Same reentrancy care as the Settings dialog: own thread-local
//! state, never touches the main window's APP RefCell, opened
//! without that borrow held, parent disabled while it runs its
//! own message loop (playback keeps going behind it).

use crate::model::Session;
use crate::net;
use super::theme;
use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetStockObject, DEFAULT_GUI_FONT, HFONT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_LYRICS_DONE: u32 = WM_APP + 50; // to dialog, Box<String>
const ID_TEXT: i32 = 301;
const ID_CLOSE: i32 = 302;
const ES_MULTILINE: u32 = 0x0004;
const ES_READONLY: u32 = 0x0800;
const ES_AUTOVSCROLL: u32 = 0x0040;

struct DialogState {
    text_edit: HWND,
}

thread_local! {
    static DLG: RefCell<Option<DialogState>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Edit controls want CRLF line endings.
fn crlf(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\n', "\r\n")
}

unsafe fn send_msg(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    SendMessageW(hwnd, msg, Some(w), Some(l))
}

unsafe fn make_control(
    parent: HWND,
    class: PCWSTR,
    text: &str,
    style: WINDOW_STYLE,
    x: i32,
    y: i32,
    wdt: i32,
    hgt: i32,
    id: i32,
) -> HWND {
    let hinstance = GetModuleHandleW(None).unwrap_or_default();
    let text_w = wide(text);
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE::default(),
        class,
        PCWSTR(text_w.as_ptr()),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        wdt,
        hgt,
        Some(parent),
        Some(HMENU(id as isize as *mut core::ffi::c_void)),
        Some(hinstance.into()),
        None,
    )
    .unwrap_or_default();
    let font = HFONT(GetStockObject(DEFAULT_GUI_FONT).0);
    let _ = send_msg(hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    hwnd
}

unsafe extern "system" fn dlg_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xffff) as i32;
            if id == ID_CLOSE {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_LYRICS_DONE => {
            let text = *Box::from_raw(lparam.0 as *mut String);
            DLG.with(|d| {
                if let Ok(guard) = d.try_borrow() {
                    if let Some(state) = guard.as_ref() {
                        let t = wide(&crlf(&text));
                        let _ = SetWindowTextW(state.text_edit, PCWSTR(t.as_ptr()));
                    }
                }
            });
            LRESULT(0)
        }
        WM_ERASEBKGND => theme::erase_background(hwnd, wparam),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
            theme::ctl_color(wparam, lparam)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Open the modal Lyrics dialog for `song_title` / `video_id`.
/// Caller must NOT hold the main APP borrow.
pub fn open_lyrics_dialog(
    parent: HWND,
    song_title: &str,
    artist: &str,
    video_id: String,
    session: Option<Session>,
) {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("lightMusicLyrics");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(dlg_wndproc),
            hInstance: hinstance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: theme::app_icon(32),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let heading = if artist.is_empty() {
            song_title.to_string()
        } else {
            format!("{song_title} — {artist}")
        };
        let title = wide(&format!("Lyrics — {heading}"));
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            460,
            560,
            Some(parent),
            None,
            Some(hinstance.into()),
            None,
        );
        let Ok(hwnd) = hwnd else { return };

        let text_edit = make_control(
            hwnd,
            w!("EDIT"),
            "Loading lyrics...",
            WINDOW_STYLE(ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) | WS_BORDER | WS_VSCROLL,
            12,
            12,
            420,
            460,
            ID_TEXT,
        );
        make_control(
            hwnd,
            w!("BUTTON"),
            "Close",
            WINDOW_STYLE(BS_PUSHBUTTON as u32),
            332,
            484,
            100,
            28,
            ID_CLOSE,
        );
        theme::apply_window(hwnd);
        theme::set_window_icon(hwnd);

        DLG.with(|d| {
            *d.borrow_mut() = Some(DialogState { text_edit })
        });

        // Fetch off-thread; the answer is posted back here. If the
        // dialog is closed first, PostMessageW to the dead hwnd
        // simply fails and the Box leaks (tiny, once per close).
        let dialog_hwnd = hwnd.0 as isize;
        std::thread::spawn(move || {
            let text = match net::lyrics(&video_id, session.as_ref()) {
                Ok(Some((lyrics, footer))) => match footer {
                    Some(footer) => format!("{lyrics}\n\n{footer}"),
                    None => lyrics,
                },
                Ok(None) => "No lyrics available for this song.".to_string(),
                Err(e) => format!("Could not load lyrics.\n\n{e}"),
            };
            let target = HWND(dialog_hwnd as *mut core::ffi::c_void);
            let _ = PostMessageW(
                Some(target),
                WM_LYRICS_DONE,
                WPARAM(0),
                LPARAM(Box::into_raw(Box::new(text)) as isize),
            );
        });

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = EnableWindow(parent, false);
        let mut msg = MSG::default();
        while IsWindow(Some(hwnd)).as_bool() && GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        DLG.with(|d| *d.borrow_mut() = None);
        let _ = EnableWindow(parent, true);
        let _ = SetForegroundWindow(parent);
    }
}
