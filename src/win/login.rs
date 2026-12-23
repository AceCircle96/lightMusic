//! QR Login Sync host: one-shot LAN HTTP server (std TcpListener) +
//! plain Win32 dialog showing the QR as black/white squares.
//! Wire-compatible with SimpMusic Android's LoginSyncClient.

use crate::loginsync;
use crate::theme::Theme;
use super::theme;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
    SetBkMode, SetTextColor, DT_LEFT, DT_TOP, DT_WORDBREAK, PAINTSTRUCT,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_LOGIN_DONE: u32 = WM_APP + 30; // to main window, Box<Session>
const WM_QR_READY: u32 = WM_APP + 31; // to dialog, Box<String> invite uri
const WM_QR_STATUS: u32 = WM_APP + 32; // to dialog, Box<String>
const WM_QR_CLOSE: u32 = WM_APP + 33;

struct QrState {
    uri: Option<String>,
    status: String,
    stop: Arc<AtomicBool>,
    theme_choice: Theme,
}

thread_local! {
    static QR: RefCell<Option<QrState>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn open_login_dialog(parent: HWND, theme_choice: Theme) {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("lightMusicQr");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(qr_wndproc),
            hInstance: hinstance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: theme::app_icon(32),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let title = wide("Login QR — lightMusic");
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            420,
            560,
            Some(parent),
            None,
            Some(hinstance.into()),
            None,
        );
        if let Ok(hwnd) = hwnd {
            let stop = Arc::new(AtomicBool::new(false));
            QR.with(|q| {
                *q.borrow_mut() = Some(QrState {
                    uri: None,
                    status: "Preparing QR...".into(),
                    stop: stop.clone(),
                    theme_choice,
                })
            });
            theme::apply_window(hwnd);
            theme::set_window_icon(hwnd);
            let _ = ShowWindow(hwnd, SW_SHOW);
            spawn_server(hwnd, parent.0 as isize, stop);
        }
    }
}

fn spawn_server(dialog: HWND, main_hwnd: isize, stop: Arc<AtomicBool>) {
    let dialog_isize = dialog.0 as isize;
    std::thread::spawn(move || {
        let dialog = HWND(dialog_isize as *mut core::ffi::c_void);
        let post_status = |msg: String| unsafe {
            let _ = PostMessageW(
                Some(dialog),
                WM_QR_STATUS,
                WPARAM(0),
                LPARAM(Box::into_raw(Box::new(msg)) as isize),
            );
        };
        let listener = match TcpListener::bind("0.0.0.0:0") {
            Ok(l) => l,
            Err(e) => {
                post_status(format!("Failed to open port: {e}"));
                return;
            }
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let hosts = super::ips::local_ipv4s();
        if hosts.is_empty() {
            post_status("No network address. Connect the laptop to WiFi first.".into());
            return;
        }
        let key = loginsync::new_key();
        let uri = loginsync::invite_uri(&hosts, port, &key);
        unsafe {
            let _ = PostMessageW(
                Some(dialog),
                WM_QR_READY,
                WPARAM(0),
                LPARAM(Box::into_raw(Box::new(uri)) as isize),
            );
        }
        post_status(format!(
            "Scan this QR from SimpMusic on your phone ({}). Phone and laptop must be on the same WiFi.",
            hosts.join(", ")
        ));
        let _ = listener.set_nonblocking(true);
        let mut delivered = false;
        while !stop.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _addr)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(15)));
                    handle_conn(&mut stream, &key, &mut delivered, main_hwnd, &post_status);
                    if delivered {
                        // Give the phone its ack, then close up.
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        unsafe {
                            let _ = PostMessageW(Some(dialog), WM_QR_CLOSE, WPARAM(0), LPARAM(0));
                        }
                        return;
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
                Err(_) => break,
            }
        }
    });
}

fn read_request(stream: &mut std::net::TcpStream) -> Option<(String, Vec<u8>)> {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let header_end;
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 64 * 1024 {
            return None;
        }
    }
    let header = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let path = header
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .to_string();
    let content_length: usize = header
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-length") {
                v.trim().parse().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);
    if content_length > loginsync::MAX_BODY_BYTES {
        return Some((path, Vec::new()));
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_length);
    Some((path, body))
}

fn respond(stream: &mut std::net::TcpStream, status: u16, body: &[u8]) {
    let reason = match status {
        200 => "OK",
        403 => "Forbidden",
        410 => "Gone",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_conn(
    stream: &mut std::net::TcpStream,
    key: &[u8; loginsync::KEY_BYTES],
    delivered: &mut bool,
    main_hwnd: isize,
    post_status: &dyn Fn(String),
) {
    let Some((path, body)) = read_request(stream) else {
        return;
    };
    let kind = match path.as_str() {
        "/v1/hello" => loginsync::HELLO,
        "/v1/logins" => loginsync::PAYLOAD,
        "/v1/cancel" => loginsync::CANCEL,
        _ => {
            respond(stream, 403, &[]);
            return;
        }
    };
    if *delivered {
        respond(stream, 410, &[]);
        return;
    }
    if body.len() > loginsync::MAX_BODY_BYTES {
        respond(stream, 413, &[]);
        return;
    }
    let Some(plain) = loginsync::open(key, kind, false, &body) else {
        // Wrong key: answer but do not disturb the waiting QR,
        // exactly like SimpMusic's server.
        respond(stream, 403, &[]);
        return;
    };
    match kind {
        loginsync::HELLO => {
            post_status("HP terhubung. Konfirmasi login di HP...".into());
            let reply = loginsync::device_name_json(&super::ips::computer_name(), "Windows");
            respond(stream, 200, &loginsync::seal(key, kind, true, &reply));
        }
        loginsync::CANCEL => {
            post_status("Login cancelled from the phone. You can scan the QR again.".into());
            respond(stream, 200, &loginsync::seal(key, kind, true, b"{}"));
        }
        _ => match loginsync::parse_payload(&plain) {
            Ok(session) => {
                respond(
                    stream,
                    200,
                    &loginsync::seal(key, kind, true, &loginsync::ack_json()),
                );
                *delivered = true;
                if main_hwnd != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(main_hwnd as *mut core::ffi::c_void)),
                            WM_LOGIN_DONE,
                            WPARAM(0),
                            LPARAM(Box::into_raw(Box::new(session)) as isize),
                        );
                    }
                }
                post_status("Login received.".into());
            }
            Err(e) => {
                respond(stream, 500, &[]);
                post_status(format!("Payload login ditolak: {e}"));
            }
        },
    }
}

unsafe extern "system" fn qr_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_QR_READY => {
            let uri = *Box::from_raw(lparam.0 as *mut String);
            QR.with(|q| {
                if let Some(s) = q.borrow_mut().as_mut() {
                    s.uri = Some(uri);
                }
            });
            let _ = InvalidateRect(Some(hwnd), None, true);
            LRESULT(0)
        }
        WM_QR_STATUS => {
            let text = *Box::from_raw(lparam.0 as *mut String);
            QR.with(|q| {
                if let Some(s) = q.borrow_mut().as_mut() {
                    s.status = text;
                }
            });
            let _ = InvalidateRect(Some(hwnd), None, true);
            LRESULT(0)
        }
        WM_QR_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            let _ = FillRect(hdc, &client, theme::bg_brush());
            let _ = SetBkMode(hdc, TRANSPARENT);
            let _ = SetTextColor(hdc, theme::palette().text);
            QR.with(|q| {
                if let Some(state) = q.borrow().as_ref() {
                    // Status text at the top, wrapped manually by DrawText.
                    let mut rect = RECT {
                        left: 16,
                        top: 12,
                        right: 404,
                        bottom: 92,
                    };
                    let mut text = wide(&state.status);
                    DrawTextW(
                        hdc,
                        &mut text,
                        &mut rect,
                        DT_LEFT | DT_TOP | DT_WORDBREAK,
                    );
                    if let Some(uri) = &state.uri {
                        if let Ok(code) = qrcode::QrCode::new(uri.as_bytes()) {
                            let width = code.width();
                            let colors = code.to_colors();
                            let quiet = 4usize;
                            let total = width + quiet * 2;
                            let scale = (360 / total).max(1) as i32;
                            let size = scale * total as i32;
                            let ox = (420 - size) / 2;
                            let oy = 100;
                            let white = CreateSolidBrush(COLORREF(0x00FF_FFFF));
                            let black = CreateSolidBrush(COLORREF(0x0000_0000));
                            let bg = RECT {
                                left: ox,
                                top: oy,
                                right: ox + size,
                                bottom: oy + size,
                            };
                            FillRect(hdc, &bg, white);
                            for y in 0..width {
                                for x in 0..width {
                                    if colors[y * width + x] == qrcode::Color::Dark {
                                        let r = RECT {
                                            left: ox + (x + quiet) as i32 * scale,
                                            top: oy + (y + quiet) as i32 * scale,
                                            right: ox + (x + quiet + 1) as i32 * scale,
                                            bottom: oy + (y + quiet + 1) as i32 * scale,
                                        };
                                        FillRect(hdc, &r, black);
                                    }
                                }
                            }
                            let _ = DeleteObject(white.into());
                            let _ = DeleteObject(black.into());
                        }
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => theme::erase_background(hwnd, wparam),
        WM_SETTINGCHANGE => {
            let choice = QR.with(|q| {
                q.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|state| state.theme_choice))
            });
            if choice == Some(Theme::Device) {
                theme::set_current(theme::resolve(Theme::Device));
                theme::apply_and_invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            QR.with(|q| {
                if let Some(s) = q.borrow().as_ref() {
                    s.stop.store(true, Ordering::SeqCst);
                }
                *q.borrow_mut() = None;
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
