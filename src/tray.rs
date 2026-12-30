use crate::state::Config;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, SW_SHOWNORMAL, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
};

pub const WM_TRAY_ICON: u32 = 0x8000 + 202;

pub const ID_TRAY_SETTINGS: usize = 1001;
pub const ID_TRAY_CONTROL: usize = 1002;
pub const ID_TRAY_TOGGLE_MAC_MODE: usize = 1003;
pub const ID_TRAY_RESTORE_DEFAULT: usize = 1008;
pub const ID_TRAY_EXIT: usize = 1009;

/// Reliable Win32 ShellExecuteW launcher for URIs, shell folders, and executables.
pub fn shell_open(target: &str, params: Option<&str>) {
    unsafe {
        let wide_target: Vec<u16> = OsStr::new(target)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let wide_params: Option<Vec<u16>> = params.map(|p| {
            OsStr::new(p)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        });
        let p_ptr = wide_params
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide_target.as_ptr()),
            p_ptr,
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn create_tray_hicon() -> HICON {
    unsafe {
        let hdc = CreateCompatibleDC(None);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 32,
                biHeight: -32,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbmp_color) = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(hdc);
            return HICON::default();
        };
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, 32 * 32);
        for y in 0..32 {
            for x in 0..32 {
                let dx = (x as f32 + 0.5 - 16.0).abs() - 9.0;
                let dy = (y as f32 + 0.5 - 16.0).abs() - 9.0;
                let d =
                    (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - 5.0;
                if d <= 0.5 {
                    let in_bar = (x >= 8 && x <= 23 && y >= 20 && y <= 23)
                        || (x >= 10 && x <= 14 && y >= 10 && y <= 16)
                        || (x >= 17 && x <= 21 && y >= 10 && y <= 16);
                    px[y * 32 + x] = if in_bar {
                        0xFFFF_FFFF
                    } else {
                        let b = 255u32;
                        let g = (145 - y * 2) as u32;
                        let r = 16u32;
                        (0xFF << 24) | (r << 16) | (g << 8) | b
                    };
                } else {
                    px[y * 32 + x] = 0;
                }
            }
        }
        let hbmp_mask = CreateBitmap(32, 32, 1, 1, None);
        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbmp_mask,
            hbmColor: hbmp_color,
        };
        let hicon = CreateIconIndirect(&ii).unwrap_or_default();
        let _ = DeleteObject(hbmp_mask);
        let _ = DeleteObject(hbmp_color);
        let _ = DeleteDC(hdc);
        hicon
    }
}

pub fn add_tray_icon(hwnd: HWND) {
    unsafe {
        let hicon = create_tray_hicon();
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_ICON,
            hIcon: hicon,
            ..Default::default()
        };
        let tip = "MacyShell — Click: Preferences | Right-click: Restore / Mode (Ctrl+Alt+M)";
        let wide: Vec<u16> = tip.encode_utf16().collect();
        let len = wide.len().min(nid.szTip.len() - 1);
        nid.szTip[..len].copy_from_slice(&wide[..len]);

        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        if !hicon.0.is_null() {
            let _ = DestroyIcon(hicon);
        }
    }
}

pub fn remove_tray_icon(hwnd: HWND) {
    unsafe {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

/// Fallback native tray menu strictly for the Windows System Tray icon when Windows Taskbar is visible.
pub fn show_windows_tray_fallback_menu(hwnd: HWND, cfg: &Config) {
    unsafe {
        let Ok(hmenu) = CreatePopupMenu() else {
            return;
        };
        let _ = AppendMenuW(hmenu, MF_STRING, ID_TRAY_SETTINGS, w!("MacyShell Preferences..."));
        let _ = AppendMenuW(hmenu, MF_STRING, ID_TRAY_CONTROL, w!("Toggle Control Center"));
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(
            hmenu,
            MF_STRING | if cfg.active_mode { MF_CHECKED } else { MF_UNCHECKED },
            ID_TRAY_TOGGLE_MAC_MODE,
            w!("macOS Shell Active (Ctrl+Alt+M)"),
        );
        let _ = AppendMenuW(
            hmenu,
            MF_STRING,
            ID_TRAY_RESTORE_DEFAULT,
            w!("1-Click Restore Windows 11"),
        );
        let _ = AppendMenuW(hmenu, MF_STRING, ID_TRAY_EXIT, w!("Restore & Quit"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(hmenu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(hmenu);
    }
}
