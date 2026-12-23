//! Plain modal Settings dialog: Theme (Light/Dark), Quality,
//! Cache (Storage/RAM), Cache limit, Clear cache, Close. All
//! settings live here, not
//! on the main window (Ariq's request).
//!
//! Reentrancy care (the RefCell crash lesson): the dialog keeps its
//! own thread-local state, never touches the main window's APP
//! RefCell, and is opened without that borrow held. Changes are
//! posted to the main window, which applies + persists them; the
//! clear-cache result is posted back here for display. The parent is
//! disabled while the dialog runs its own message loop (modal), so
//! main-window messages (timer, player ended, UI updates) still flow.

use crate::cache::{CacheLimit, CacheMode, Settings};
use crate::quality::Quality;
use crate::theme::Theme;

use std::cell::RefCell;

use super::theme as win_theme;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetStockObject, DEFAULT_GUI_FONT, HFONT, COLOR_WINDOW};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_SETTINGS_CHANGED: u32 = WM_APP + 40; // to main, Box<Settings>
pub const WM_CLEAR_CACHE: u32 = WM_APP + 41; // to main, wparam = dialog hwnd
const WM_CLEAR_RESULT: u32 = WM_APP + 42; // to dialog, Box<String>

const ID_QUALITY: i32 = 201;
const ID_CACHE_MODE: i32 = 202;
const ID_CACHE_LIMIT: i32 = 203;
const ID_CLEAR: i32 = 204;
const ID_CLOSE: i32 = 205;
const ID_RESULT: i32 = 206;
const ID_THEME: i32 = 207;
const CBS_DROPDOWNLIST: u32 = 0x0003;
const CB_ADDSTRING: u32 = 0x0143;
const CB_SETCURSEL: u32 = 0x014E;
const CB_GETCURSEL: u32 = 0x0147;
const CBN_SELCHANGE: u32 = 1;

struct DialogState {
    parent: HWND,
    settings: Settings,
    result_label: HWND,
}

thread_local! {
    static DLG: RefCell<Option<DialogState>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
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

unsafe fn combo(parent: HWND, x: i32, y: i32, id: i32, labels: &[&str], sel: usize) -> HWND {
    let hwnd = make_control(
        parent,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST) | WS_VSCROLL,
        x,
        y,
        150,
        140,
        id,
    );
    for label in labels {
        let wl = wide(label);
        let _ = send_msg(hwnd, CB_ADDSTRING, WPARAM(0), LPARAM(wl.as_ptr() as isize));
    }
    let _ = send_msg(hwnd, CB_SETCURSEL, WPARAM(sel), LPARAM(0));
    hwnd
}

fn post_settings(parent: HWND, settings: Settings) {
    unsafe {
        let _ = PostMessageW(
            Some(parent),
            WM_SETTINGS_CHANGED,
            WPARAM(0),
            LPARAM(Box::into_raw(Box::new(settings)) as isize),
        );
    }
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
            let code = ((wparam.0 >> 16) & 0xffff) as u32;
            match id {
                ID_CLOSE => {
                    let _ = DestroyWindow(hwnd);
                }
                ID_CLEAR => {
                    DLG.with(|d| {
                        if let Ok(guard) = d.try_borrow() {
                            if let Some(state) = guard.as_ref() {
                                let _ = PostMessageW(
                                    Some(state.parent),
                                    WM_CLEAR_CACHE,
                                    WPARAM(hwnd.0 as usize),
                                    LPARAM(0),
                                );
                                let t = wide("Clearing cache...");
                                let _ = SetWindowTextW(state.result_label, PCWSTR(t.as_ptr()));
                            }
                        }
                    });
                }
                ID_THEME | ID_QUALITY | ID_CACHE_MODE | ID_CACHE_LIMIT if code == CBN_SELCHANGE => {
                    let sel = send_msg(
                        GetDlgItem(Some(hwnd), id).unwrap_or_default(),
                        CB_GETCURSEL,
                        WPARAM(0),
                        LPARAM(0),
                    )
                    .0;
                    if sel >= 0 {
                        DLG.with(|d| {
                            if let Ok(mut guard) = d.try_borrow_mut() {
                                if let Some(state) = guard.as_mut() {
                                    match id {
                                        ID_THEME => {
                                            state.settings.theme =
                                                Theme::from_index(sel as usize)
                                        }
                                        ID_QUALITY => {
                                            state.settings.quality =
                                                Quality::from_index(sel as usize)
                                        }
                                        ID_CACHE_MODE => {
                                            state.settings.cache_mode =
                                                CacheMode::from_index(sel as usize)
                                        }
                                        _ => {
                                            state.settings.cache_limit =
                                                CacheLimit::from_index(sel as usize)
                                        }
                                    }
                                    // Applied + persisted by the main window.
                                    post_settings(state.parent, state.settings);
                                }
                            }
                        });
                    }
                    if id == ID_THEME && sel >= 0 {
                        win_theme::apply(hwnd, Theme::from_index(sel as usize));
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => match win_theme::erase_background(hwnd, wparam) {
            Some(result) => result,
            None => DefWindowProcW(hwnd, msg, wparam, lparam),
        },
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN
        | WM_CTLCOLORDLG | WM_CTLCOLORSCROLLBAR => match win_theme::ctl_color(msg, wparam) {
            Some(result) => result,
            None => DefWindowProcW(hwnd, msg, wparam, lparam),
        },
        WM_DRAWITEM => {
            let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
            win_theme::draw_button(dis);
            LRESULT(1)
        }
        WM_CLEAR_RESULT => {
            let text = *Box::from_raw(lparam.0 as *mut String);
            DLG.with(|d| {
                if let Ok(guard) = d.try_borrow() {
                    if let Some(state) = guard.as_ref() {
                        let t = wide(&text);
                        let _ = SetWindowTextW(state.result_label, PCWSTR(t.as_ptr()));
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Open the modal Setting dialog. Caller must NOT hold the main APP
/// borrow: this runs a nested message loop until Close.
pub fn open_settings_dialog(parent: HWND, settings: Settings) {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("lightMusicSetting");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(dlg_wndproc),
            hInstance: hinstance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(
                (COLOR_WINDOW.0 + 1) as isize as *mut core::ffi::c_void,
            ),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let title = wide("Settings — lightMusic");
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            360,
            336,
            Some(parent),
            None,
            Some(hinstance.into()),
            None,
        );
        let Ok(hwnd) = hwnd else { return };

        make_control(hwnd, w!("STATIC"), "Theme:", WINDOW_STYLE::default(), 16, 20, 110, 20, 213);
        combo(hwnd, 136, 16, ID_THEME, &["Light", "Dark"], settings.theme.index());
        make_control(hwnd, w!("STATIC"), "Quality:", WINDOW_STYLE::default(), 16, 56, 110, 20, 210);
        combo(hwnd, 136, 52, ID_QUALITY, &["Low", "Medium", "High"], settings.quality.index());
        make_control(hwnd, w!("STATIC"), "Cache:", WINDOW_STYLE::default(), 16, 92, 110, 20, 211);
        combo(
            hwnd,
            136,
            88,
            ID_CACHE_MODE,
            &["Storage", "RAM"],
            settings.cache_mode.index(),
        );
        make_control(hwnd, w!("STATIC"), "Cache limit:", WINDOW_STYLE::default(), 16, 128, 110, 20, 212);
        combo(
            hwnd,
            136,
            124,
            ID_CACHE_LIMIT,
            &["500 MB", "1 GB", "2 GB", "5 GB"],
            settings.cache_limit.index(),
        );
        make_control(
            hwnd,
            w!("BUTTON"),
            "Clear cache",
            WINDOW_STYLE(BS_OWNERDRAW as u32),
            16,
            168,
            150,
            28,
            ID_CLEAR,
        );
        let result_label = make_control(hwnd, w!("STATIC"), "", WINDOW_STYLE::default(), 16, 204, 320, 40, ID_RESULT);
        make_control(
            hwnd,
            w!("BUTTON"),
            "Close",
            WINDOW_STYLE(BS_OWNERDRAW as u32),
            236,
            252,
            100,
            28,
            ID_CLOSE,
        );

        DLG.with(|d| {
            *d.borrow_mut() = Some(DialogState {
                parent,
                settings,
                result_label,
            })
        });
        win_theme::apply(hwnd, settings.theme);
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

/// Post the clear-cache result text back to the dialog.
pub fn post_clear_result(dialog: HWND, text: String) {
    unsafe {
        let _ = PostMessageW(
            Some(dialog),
            WM_CLEAR_RESULT,
            WPARAM(0),
            LPARAM(Box::into_raw(Box::new(text)) as isize),
        );
    }
}
