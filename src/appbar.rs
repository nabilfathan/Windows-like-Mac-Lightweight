use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

pub const WM_APPBAR_CALLBACK: u32 = 0x8000 + 101;

pub struct AppBarRegistration {
    pub hwnd: HWND,
    pub edge: u32,
    pub height: i32,
    pub active: bool,
}

impl AppBarRegistration {
    pub fn new(hwnd: HWND, edge: u32, height: i32) -> Self {
        Self {
            hwnd,
            edge,
            height,
            active: false,
        }
    }

    pub fn set_height_and_register(&mut self, height: i32) -> RECT {
        self.height = height.max(0);
        if self.height == 0 {
            self.unregister();
            return RECT::default();
        }
        self.register()
    }

    pub fn register(&mut self) -> RECT {
        if self.height <= 0 {
            self.unregister();
            return RECT::default();
        }
        unsafe {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                uCallbackMessage: WM_APPBAR_CALLBACK,
                uEdge: self.edge,
                ..Default::default()
            };
            if !self.active {
                let _ = SHAppBarMessage(ABM_NEW, &mut abd);
                self.active = true;
            }
            let mon = primary_monitor_rect();
            abd.rc = if self.edge == ABE_TOP {
                RECT {
                    left: mon.left,
                    top: mon.top,
                    right: mon.right,
                    bottom: mon.top + self.height,
                }
            } else {
                RECT {
                    left: mon.left,
                    top: mon.bottom - self.height,
                    right: mon.right,
                    bottom: mon.bottom,
                }
            };
            let _ = SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            if self.edge == ABE_TOP {
                abd.rc.bottom = abd.rc.top + self.height;
            } else {
                abd.rc.top = abd.rc.bottom - self.height;
            }
            let _ = SHAppBarMessage(ABM_SETPOS, &mut abd);
            abd.rc
        }
    }

    pub fn unregister(&mut self) {
        if !self.active {
            return;
        }
        unsafe {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                ..Default::default()
            };
            let _ = SHAppBarMessage(ABM_REMOVE, &mut abd);
            self.active = false;
        }
    }
}

impl Drop for AppBarRegistration {
    fn drop(&mut self) {
        self.unregister();
    }
}

pub fn primary_monitor_rect() -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcMonitor
        } else {
            RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN),
                bottom: GetSystemMetrics(SM_CYSCREEN),
            }
        }
    }
}

pub fn dpi_scale(hwnd: HWND) -> f32 {
    unsafe {
        let dpi = if !hwnd.0.is_null() {
            GetDpiForWindow(hwnd)
        } else {
            GetDpiForSystem()
        };
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }
}

pub fn scale_px(px: i32, scale: f32) -> i32 {
    ((px as f32) * scale).round() as i32
}

pub fn screen_width() -> i32 {
    let r = primary_monitor_rect();
    (r.right - r.left).max(1)
}

pub fn screen_height() -> i32 {
    let r = primary_monitor_rect();
    (r.bottom - r.top).max(1)
}

pub fn make_top_bar(hwnd: HWND, height: i32) -> AppBarRegistration {
    AppBarRegistration::new(hwnd, ABE_TOP, height)
}

pub fn make_bottom_bar(hwnd: HWND, height: i32) -> AppBarRegistration {
    AppBarRegistration::new(hwnd, ABE_BOTTOM, height)
}
