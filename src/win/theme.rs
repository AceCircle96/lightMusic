//! Win32 application of the simple Light/Dark theme.
//!
//! Plain Win32 controls have no single dark-mode switch, so this
//! combines the pieces that do exist:
//! - DWM immersive dark mode for the title bar,
//! - `DarkMode_Explorer` window theme for stock controls
//!   (buttons, edit, listbox, trackbar, scrollbar),
//! - `WM_CTLCOLOR*` colors for labels and text surfaces,
//! - `WM_ERASEBKGND` for the window background itself.
//!
//! Light mode deliberately keeps the stock Windows look: the
//! control theme is cleared and the color messages fall through
//! to `DefWindowProcW`.

use crate::theme::Theme;
use std::cell::{Cell, RefCell};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, DrawFocusRect, DrawTextW, FillRect, GetSysColorBrush,
    InvalidateRect, RedrawWindow, SetBkColor, SetBkMode, SetTextColor, COLOR_WINDOW, DT_CENTER,
    DT_SINGLELINE, DT_VCENTER, HBRUSH, HDC, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, TRANSPARENT,
};
use windows::Win32::UI::Controls::{
    SetWindowTheme, DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, GetClientRect, GetWindowTextLengthW, GetWindowTextW,
    WM_CTLCOLORBTN, WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSCROLLBAR,
    WM_CTLCOLORSTATIC,
};

thread_local! {
    /// The theme every window in this process is currently using.
    /// Kept here (not only in the main App) so paint/color
    /// handlers in dialogs can read it without touching the main
    /// window's RefCell state.
    static CURRENT: Cell<Theme> = const { Cell::new(Theme::Light) };
    /// Cached dark brushes as raw handles: (background, surface).
    /// Created once and kept for the process lifetime, like the
    /// system brushes they stand in for.
    static DARK_BRUSHES: RefCell<Option<(isize, isize)>> = const { RefCell::new(None) };
}

pub fn current() -> Theme {
    CURRENT.with(|c| c.get())
}

pub fn color(value: u32) -> COLORREF {
    COLORREF(value)
}

fn dark_brushes() -> (HBRUSH, HBRUSH) {
    DARK_BRUSHES.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let p = Theme::Dark.palette();
            let bg = unsafe { CreateSolidBrush(color(p.background)) };
            let surface = unsafe { CreateSolidBrush(color(p.surface)) };
            *slot = Some((bg.0 as isize, surface.0 as isize));
        }
        let (bg, surface) = slot.unwrap();
        (
            HBRUSH(bg as *mut core::ffi::c_void),
            HBRUSH(surface as *mut core::ffi::c_void),
        )
    })
}

pub fn background_brush(theme: Theme) -> HBRUSH {
    if theme.is_dark() {
        dark_brushes().0
    } else {
        unsafe { GetSysColorBrush(COLOR_WINDOW) }
    }
}

pub fn surface_brush(theme: Theme) -> HBRUSH {
    if theme.is_dark() {
        dark_brushes().1
    } else {
        unsafe { GetSysColorBrush(COLOR_WINDOW) }
    }
}

unsafe fn apply_title_bar(hwnd: HWND, theme: Theme) {
    let dark: i32 = if theme.is_dark() { 1 } else { 0 };
    let value = &dark as *const i32 as *const core::ffi::c_void;
    let size = std::mem::size_of::<i32>() as u32;
    // Attribute 20 on Windows 10 20H1+ / Windows 11; older
    // Windows 10 builds used 19 for the same thing.
    if DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, value, size).is_err() {
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(19), value, size);
    }
}

unsafe extern "system" fn theme_child(child: HWND, lparam: LPARAM) -> BOOL {
    let dark = lparam.0 != 0;
    let mut buf = [0u16; 64];
    let len = GetClassNameW(child, &mut buf);
    if len > 0 {
        let class = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_uppercase();
        let name: Option<PCWSTR> = match class.as_str() {
            "COMBOBOX" if dark => Some(w!("DarkMode_CFD")),
            "BUTTON" | "EDIT" | "LISTBOX" | "COMBOBOX" | "MSCTLS_TRACKBAR32" | "SCROLLBAR" => {
                Some(if dark { w!("DarkMode_Explorer") } else { w!("") })
            }
            _ => None,
        };
        if let Some(name) = name {
            let _ = SetWindowTheme(child, name, PCWSTR::null());
        }
        // Force a full erase+repaint of every child so controls
        // that cache their background (trackbar sliders) do not
        // keep the previous theme's white rectangle.
        let _ = InvalidateRect(Some(child), None, true);
    }
    BOOL(1)
}

/// Apply `theme` to a top-level window and all its controls,
/// then repaint. Safe to call while the main App is borrowed:
/// this only invalidates, it never forces a synchronous paint.
pub unsafe fn apply(hwnd: HWND, theme: Theme) {
    CURRENT.with(|c| c.set(theme));
    apply_title_bar(hwnd, theme);
    let _ = EnumChildWindows(
        Some(hwnd),
        Some(theme_child),
        LPARAM(if theme.is_dark() { 1 } else { 0 }),
    );
    let _ = RedrawWindow(
        Some(hwnd),
        None,
        None,
        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
    );
    let _ = InvalidateRect(Some(hwnd), None, true);
}

/// `WM_ERASEBKGND` handler. Returns `Some` only in Dark mode;
/// Light mode keeps the class background brush.
pub unsafe fn erase_background(hwnd: HWND, wparam: WPARAM) -> Option<LRESULT> {
    let theme = current();
    if !theme.is_dark() {
        return None;
    }
    let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
    let mut rect = RECT::default();
    let _ = GetClientRect(hwnd, &mut rect);
    let _ = FillRect(hdc, &rect, background_brush(theme));
    Some(LRESULT(1))
}

/// `WM_CTLCOLOR*` handler. Returns `Some(brush)` only in Dark
/// mode; Light mode keeps the stock control colors.
pub unsafe fn ctl_color(msg: u32, wparam: WPARAM) -> Option<LRESULT> {
    let theme = current();
    if !theme.is_dark() {
        return None;
    }
    let p = theme.palette();
    let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
    let brush = match msg {
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let _ = SetTextColor(hdc, color(p.text));
            let _ = SetBkColor(hdc, color(p.surface));
            surface_brush(theme)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLORDLG | WM_CTLCOLORSCROLLBAR => {
            let _ = SetTextColor(hdc, color(p.text));
            let _ = SetBkColor(hdc, color(p.background));
            background_brush(theme)
        }
        _ => return None,
    };
    Some(LRESULT(brush.0 as isize))
}

/// Owner-draw a plain push button in the current theme. Stock
/// themed buttons stay light on a dark window unless the app
/// opts into undocumented dark-mode APIs, so the buttons are
/// drawn here instead: flat fill, 1px border, centered text.
pub unsafe fn draw_button(dis: &DRAWITEMSTRUCT) {
    let p = current().palette();
    let pressed = dis.itemState.0 & ODS_SELECTED.0 != 0;
    let disabled = dis.itemState.0 & ODS_DISABLED.0 != 0;

    let border = CreateSolidBrush(color(p.border));
    let _ = FillRect(dis.hDC, &dis.rcItem, border);
    let _ = DeleteObject(border.into());

    let inner = RECT {
        left: dis.rcItem.left + 1,
        top: dis.rcItem.top + 1,
        right: dis.rcItem.right - 1,
        bottom: dis.rcItem.bottom - 1,
    };
    let fill = CreateSolidBrush(color(if pressed {
        p.button_pressed
    } else {
        p.button
    }));
    let _ = FillRect(dis.hDC, &inner, fill);
    let _ = DeleteObject(fill.into());

    let len = GetWindowTextLengthW(dis.hwndItem);
    if len > 0 {
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(dis.hwndItem, &mut buf);
        if n > 0 {
            let _ = SetBkMode(dis.hDC, TRANSPARENT);
            let _ = SetTextColor(
                dis.hDC,
                color(if disabled { p.muted } else { p.text }),
            );
            let mut rect = dis.rcItem;
            let _ = DrawTextW(
                dis.hDC,
                &mut buf[..n as usize],
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }

    if dis.itemState.0 & ODS_FOCUS.0 != 0 {
        let focus = RECT {
            left: dis.rcItem.left + 3,
            top: dis.rcItem.top + 3,
            right: dis.rcItem.right - 3,
            bottom: dis.rcItem.bottom - 3,
        };
        let _ = DrawFocusRect(dis.hDC, &focus);
    }
}
