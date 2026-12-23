//! Dark/light painting for the plain Win32 UI, plus the app icon.
//!
//! One palette drives every window (main, Settings, QR login):
//! window background, control surfaces, text, list selection and
//! the cover placeholder. Native controls additionally get
//! SetWindowTheme("DarkMode_Explorer") and the undocumented
//! uxtheme AllowDarkModeForWindow/SetPreferredAppMode ordinals
//! (looked up at runtime, silently skipped where unavailable,
//! e.g. under Wine) so scrollbars, edit boxes, combo boxes and
//! buttons follow. The titlebar uses DWM immersive dark mode.
//!
//! Theme switches never paint synchronously: apply only sets
//! attributes/themes and invalidates (RedrawWindow without
//! RDW_UPDATENOW), so WM_DRAWITEM cannot reenter a handler that
//! still holds the APP RefCell borrow (the old playlist crash).

use crate::theme::Theme;
use std::cell::Cell;
use windows::core::{w, BOOL, PCSTR, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, FillRect, GetSysColor, RedrawWindow, SetBkColor, SetTextColor,
    COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT, HBRUSH,
    HDC, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, GetClientRect, LoadImageW, SendMessageW, HICON, IMAGE_ICON,
    LR_DEFAULTCOLOR, WM_SETICON,
};

const fn rgb(r: u32, g: u32, b: u32) -> COLORREF {
    COLORREF(r | (g << 8) | (b << 16))
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: COLORREF,
    pub surface: COLORREF,
    pub text: COLORREF,
    pub muted: COLORREF,
    pub selection_bg: COLORREF,
    pub selection_text: COLORREF,
    pub placeholder: COLORREF,
}

thread_local! {
    static CURRENT_DARK: Cell<bool> = const { Cell::new(false) };
    /// (dark, bg brush, surface brush); recreated on theme switch.
    static BRUSHES: Cell<Option<(bool, HBRUSH, HBRUSH)>> = const { Cell::new(None) };
}

pub fn is_dark() -> bool {
    CURRENT_DARK.with(|c| c.get())
}

pub fn set_current(dark: bool) {
    CURRENT_DARK.with(|c| c.set(dark));
}

pub fn palette() -> Palette {
    if is_dark() {
        Palette {
            bg: rgb(0x20, 0x20, 0x20),
            surface: rgb(0x2b, 0x2b, 0x2b),
            text: rgb(0xf0, 0xf0, 0xf0),
            muted: rgb(0xb0, 0xb0, 0xb0),
            selection_bg: rgb(0x26, 0x4f, 0x78),
            selection_text: rgb(0xff, 0xff, 0xff),
            placeholder: rgb(0x3a, 0x3a, 0x3a),
        }
    } else {
        // Light stays exactly the system look it always had.
        unsafe {
            Palette {
                bg: COLORREF(GetSysColor(COLOR_WINDOW)),
                surface: COLORREF(GetSysColor(COLOR_WINDOW)),
                text: COLORREF(GetSysColor(COLOR_WINDOWTEXT)),
                muted: COLORREF(GetSysColor(COLOR_GRAYTEXT)),
                selection_bg: COLORREF(GetSysColor(COLOR_HIGHLIGHT)),
                selection_text: COLORREF(GetSysColor(COLOR_HIGHLIGHTTEXT)),
                placeholder: COLORREF(GetSysColor(COLOR_GRAYTEXT)),
            }
        }
    }
}

fn brushes() -> (HBRUSH, HBRUSH) {
    let dark = is_dark();
    BRUSHES.with(|cell| {
        if let Some((d, bg, surface)) = cell.get() {
            if d == dark {
                return (bg, surface);
            }
            unsafe {
                let _ = DeleteObject(bg.into());
                let _ = DeleteObject(surface.into());
            }
        }
        let p = palette();
        let pair = unsafe { (CreateSolidBrush(p.bg), CreateSolidBrush(p.surface)) };
        cell.set(Some((dark, pair.0, pair.1)));
        pair
    })
}

pub fn bg_brush() -> HBRUSH {
    brushes().0
}

/// Raw AppsUseLightTheme value: Some(1) light, Some(0) dark,
/// None when the value does not exist (Windows default: Light).
pub fn apps_use_light_theme() -> Option<u32> {
    unsafe {
        let mut value: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let rc = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        );
        if rc.0 == 0 {
            Some(value)
        } else {
            None
        }
    }
}

/// Resolve a Theme setting to "paint dark?" right now.
pub fn resolve(theme: Theme) -> bool {
    theme.is_dark(apps_use_light_theme())
}

// ------------------------------------------------- uxtheme dark ordinals

type SetPreferredAppModeFn = unsafe extern "system" fn(i32) -> i32;
type AllowDarkModeForWindowFn = unsafe extern "system" fn(HWND, BOOL) -> BOOL;
type RefreshImmersiveColorPolicyStateFn = unsafe extern "system" fn();

unsafe fn uxtheme_ordinal(ordinal: usize) -> Option<*mut core::ffi::c_void> {
    let module = LoadLibraryW(w!("uxtheme.dll")).ok()?;
    let proc = GetProcAddress(module, PCSTR(ordinal as *const u8))?;
    Some(proc as *mut core::ffi::c_void)
}

/// Once at startup: tell uxtheme this app supports dark mode
/// (PreferredAppMode::AllowDark = 1) so native controls can go
/// dark per window. No-op where the ordinals do not exist.
pub fn init_dark_mode_support() {
    unsafe {
        if let Some(p) = uxtheme_ordinal(135) {
            let set_preferred: SetPreferredAppModeFn = std::mem::transmute(p);
            set_preferred(1);
        }
        if let Some(p) = uxtheme_ordinal(104) {
            let refresh: RefreshImmersiveColorPolicyStateFn = std::mem::transmute(p);
            refresh();
        }
    }
}

unsafe fn allow_dark_mode(hwnd: HWND, dark: bool) {
    if let Some(p) = uxtheme_ordinal(133) {
        let allow: AllowDarkModeForWindowFn = std::mem::transmute(p);
        let _ = allow(hwnd, BOOL(dark as i32));
    }
}

// ------------------------------------------------------- window painting

unsafe fn apply_to_one(hwnd: HWND, dark: bool) {
    allow_dark_mode(hwnd, dark);
    let theme_name = if dark {
        w!("DarkMode_Explorer")
    } else {
        w!("Explorer")
    };
    let _ = SetWindowTheme(hwnd, theme_name, PCWSTR::null());
}

unsafe extern "system" fn apply_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
    apply_to_one(hwnd, lparam.0 != 0);
    BOOL(1)
}

/// Apply the current palette to a window and all its children:
/// immersive-dark titlebar, per-control window theme. Does not
/// paint; pair with invalidate_tree (or first ShowWindow).
pub fn apply_window(hwnd: HWND) {
    let dark = is_dark();
    unsafe {
        let flag = BOOL(dark as i32);
        // Attribute 20 on current Windows 10/11; 19 on older builds.
        if DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &flag as *const BOOL as *const core::ffi::c_void,
            std::mem::size_of::<BOOL>() as u32,
        )
        .is_err()
        {
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(19),
                &flag as *const BOOL as *const core::ffi::c_void,
                std::mem::size_of::<BOOL>() as u32,
            );
        }
        apply_to_one(hwnd, dark);
        let _ = EnumChildWindows(
            Some(hwnd),
            Some(apply_child),
            LPARAM(dark as isize),
        );
    }
}

/// Repaint a window tree later (async WM_PAINT, never synchronous
/// WM_DRAWITEM into a borrowed handler).
pub fn invalidate_tree(hwnd: HWND) {
    unsafe {
        let _ = RedrawWindow(
            Some(hwnd),
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME,
        );
    }
}

pub fn apply_and_invalidate(hwnd: HWND) {
    apply_window(hwnd);
    invalidate_tree(hwnd);
}

/// WM_ERASEBKGND: fill the client area with the palette bg.
pub fn erase_background(hwnd: HWND, wparam: WPARAM) -> LRESULT {
    unsafe {
        let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
        let mut rect = RECT::default();
        let _ = GetClientRect(hwnd, &mut rect);
        let _ = FillRect(hdc, &rect, bg_brush());
    }
    LRESULT(1)
}

/// WM_CTLCOLORSTATIC/EDIT/LISTBOX/BTN: palette text on palette
/// background (surface for input controls, window bg otherwise).
pub fn ctl_color(wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
        let child = HWND(lparam.0 as *mut core::ffi::c_void);
        let mut name = [0u16; 64];
        let n = GetClassNameW(child, &mut name);
        let class = String::from_utf16_lossy(&name[..n.max(0) as usize]).to_ascii_lowercase();
        let p = palette();
        let (bg, surface) = brushes();
        let (color, brush) = if matches!(class.as_str(), "edit" | "listbox" | "combobox") {
            (p.surface, surface)
        } else {
            (p.bg, bg)
        };
        let _ = SetTextColor(hdc, p.text);
        let _ = SetBkColor(hdc, color);
        LRESULT(brush.0 as isize)
    }
}

// ------------------------------------------------------------------- icon

/// Icon from the embedded resource (id 1, assembled by build.rs
/// from assets/icon-*.png.b64). Shared resource: do not destroy.
pub fn app_icon(size: i32) -> HICON {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        match LoadImageW(
            Some(hinstance.into()),
            PCWSTR(1usize as *const u16),
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        ) {
            Ok(handle) => HICON(handle.0),
            Err(_) => HICON::default(),
        }
    }
}

/// Titlebar/taskbar icons for one window.
pub fn set_window_icon(hwnd: HWND) {
    unsafe {
        let big = app_icon(32);
        let small = app_icon(16);
        let _ = SendMessageW(
            hwnd,
            WM_SETICON,
            Some(WPARAM(1)), // ICON_BIG
            Some(LPARAM(big.0 as isize)),
        );
        let _ = SendMessageW(
            hwnd,
            WM_SETICON,
            Some(WPARAM(0)), // ICON_SMALL
            Some(LPARAM(small.0 as isize)),
        );
    }
}
