use crate::canvas::{Canvas, Rgba};
use crate::dock::get_hwnd_exe_full;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DEFAULT, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    PostMessageW, ShowWindow, GWL_EXSTYLE, GWL_STYLE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    WM_CLOSE, WS_CAPTION, WS_EX_TOOLWINDOW, WS_VISIBLE,
};

/// Detect true fullscreen games (e.g. Valorant, CS2, exclusive/borderless D3D) and
/// fullscreen videos (YouTube F11, Netflix, VLC) WITHOUT false-triggering on normal
/// maximized desktop windows (which fit inside `rcWork`, not `rcMonitor`).
pub fn is_fullscreen_active(own_hwnds: &[HWND]) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || own_hwnds.iter().any(|h| h.0 == fg.0) {
            return false;
        }
        if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }

        // Ignore desktop shell windows so idle desktop never hides the shell
        let mut cls_buf = [0u16; 64];
        let cls_len = GetClassNameW(fg, &mut cls_buf);
        if cls_len > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Core.CoreWindow"
            ) {
                return false;
            }
        }

        // 1. Check foreground executable FIRST so screenshot/snipping tools NEVER trigger fullscreen hide
        //    (preventing AppBar unregister/re-register window jumps on Win+Shift+S / PrintScreen!)
        let mut fg_base = String::new();
        if let Some(exe) = get_hwnd_exe_full(fg) {
            fg_base = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
            let is_overlay_tool = matches!(
                fg_base.as_str(),
                "screenclippinghost.exe"
                    | "snippingtool.exe"
                    | "shellexperiencehost.exe"
                    | "startmenuexperiencehost.exe"
                    | "searchhost.exe"
                    | "searchapp.exe"
                    | "shellhost.exe"
                    | "lockapp.exe"
                    | "sharex.exe"
                    | "lightshot.exe"
                    | "greenshot.exe"
                    | "flameshot.exe"
                    | "picpick.exe"
                    | "powertoys.colorpickerui.exe"
                    | "powertoys.cropandlock.exe"
                    | "textinputhost.exe"
            );
            if is_overlay_tool {
                return false;
            }
        }

        // Check monitor once so a fullscreen app on a secondary monitor never hides our primary shell
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return false;
        }
        let mr = mi.rcMonitor;
        // Primary monitor only (`0,0` origin)
        if mr.left != 0 || mr.top != 0 {
            return false;
        }

        // 2. Official Windows Shell API check for exclusive D3D / presentation fullscreen
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE {
                return true;
            }
        }

        // 3. Foreground game executable check (instant 0ms hide for Valorant / borderless shooters)
        if !fg_base.is_empty() {
            let is_game = matches!(
                fg_base.as_str(),
                "valorant-win64-shipping.exe"
                    | "valorant.exe"
                    | "cs2.exe"
                    | "dota2.exe"
                    | "league of legends.exe"
                    | "r5apex.exe"
                    | "fortniteclient-win64-shipping.exe"
                    | "genshinimpact.exe"
                    | "starrail.exe"
                    | "eldenring.exe"
                    | "cyberpunk2077.exe"
                    | "gta5.exe"
                    | "rocketleague.exe"
                    | "overwatch.exe"
                    | "pubg.exe"
                    | "tslgame.exe"
                    | "minecraft.windows.exe"
            );
            if is_game {
                return true;
            }
        }

        // 4. Exact monitor-coverage check for borderless fullscreen games, F11 browsers & video players
        let mut wr = RECT::default();
        if GetWindowRect(fg, &mut wr).is_err() {
            return false;
        }
        // Guard: ignore standard maximized desktop apps (e.g. Antigravity IDE, Brave, Explorer)
        // when the shell just restarted or WorkArea briefly expanded to rcMonitor.
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        if IsZoomed(fg).as_bool()
            && (style & WS_CAPTION.0) == WS_CAPTION.0
            && (wr.left < mr.left || wr.top < mr.top)
        {
            return false;
        }
        wr.left <= mr.left + 2
            && wr.top <= mr.top + 2
            && wr.right >= mr.right - 2
            && wr.bottom >= mr.bottom - 2
    }
}

pub const TRAFFIC_W: i32 = 60;
pub const TRAFFIC_H: i32 = 20;

pub fn get_window_title(hwnd: HWND) -> String {
    unsafe {
        if hwnd.0.is_null() {
            return String::new();
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return String::new();
        }
        OsString::from_wide(&buf[..copied as usize])
            .to_string_lossy()
            .into_owned()
    }
}

pub fn friendly_app_name(hwnd: HWND) -> String {
    if let Some(exe) = get_hwnd_exe_full(hwnd) {
        let base = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
        let known = match base.as_str() {
            "antigravity.exe" | "antigravity ide.exe" => Some("Antigravity"),
            "whatsapp.root.exe" | "whatsapp.exe" => Some("WhatsApp"),
            "code.exe" => Some("VS Code"),
            "brave.exe" => Some("Brave"),
            "chrome.exe" => Some("Chrome"),
            "msedge.exe" => Some("Edge"),
            "firefox.exe" => Some("Firefox"),
            "explorer.exe" => Some("Libraries"),
            "windowsterminal.exe" => Some("Terminal"),
            "powershell.exe" | "pwsh.exe" => Some("PowerShell"),
            "notepad.exe" => Some("Notepad"),
            "taskmgr.exe" => Some("Task Manager"),
            "figma.exe" => Some("Figma"),
            "discord.exe" => Some("Discord"),
            "spotify.exe" => Some("Spotify"),
            "notion.exe" => Some("Notion"),
            "telegram.exe" => Some("Telegram"),
            "winword.exe" => Some("Word"),
            "excel.exe" => Some("Excel"),
            "powerpnt.exe" => Some("PowerPoint"),
            "onenote.exe" => Some("OneNote"),
            "outlook.exe" | "hxoutlook.exe" => Some("Outlook"),
            "teams.exe" | "ms-teams.exe" => Some("Teams"),
            "blender.exe" | "blender-launcher.exe" => Some("Blender"),
            "afterfx.exe" => Some("After Effects"),
            "photoshop.exe" => Some("Photoshop"),
            "illustrator.exe" => Some("Illustrator"),
            "capcut.exe" => Some("CapCut"),
            "resolve.exe" => Some("DaVinci Resolve"),
            "vlc.exe" => Some("VLC"),
            "steam.exe" | "steamwebhelper.exe" => Some("Steam"),
            "obs64.exe" | "obs32.exe" => Some("OBS Studio"),
            "calculatorapp.exe" | "calc.exe" => Some("Calculator"),
            "systemsettings.exe" => Some("Settings"),
            "mspaint.exe" => Some("Paint"),
            "snippingtool.exe" => Some("Snipping Tool"),
            "tradingview.exe" => Some("TradingView"),
            "localsend_app.exe" => Some("LocalSend"),
            "cursor.exe" => Some("Cursor"),
            "slack.exe" => Some("Slack"),
            _ => None,
        };
        if let Some(name) = known {
            return name.to_string();
        }
    }
    let title = get_window_title(hwnd);
    if title.is_empty() {
        return "Libraries".to_string();
    }
    let looks_like_filename = |s: &str| {
        let low = s.to_lowercase();
        [".rs", ".ts", ".tsx", ".js", ".jsx", ".py", ".json", ".toml", ".md", ".txt", ".html", ".css"]
            .iter()
            .any(|ext| low.ends_with(ext))
    };
    for sep in [" — ", " - "] {
        if let Some(last) = title.rsplit(sep).next() {
            let trimmed = last.trim();
            if !trimmed.is_empty() && trimmed.len() <= 24 && !looks_like_filename(trimmed) {
                return trimmed.to_string();
            }
        }
        if let Some(first) = title.split(sep).next() {
            let trimmed = first.trim();
            if !trimmed.is_empty() && trimmed.len() <= 24 && !looks_like_filename(trimmed) {
                return trimmed.to_string();
            }
        }
    }
    title.chars().take(24).collect()
}

/// Safe custom-titlebar exclusion check matching BOTH process `.exe` name and window title!
pub fn is_excluded_for_traffic(hwnd: HWND, exclusions: &[String]) -> bool {
    let title = get_window_title(hwnd).to_lowercase();
    let exe_name = get_hwnd_exe_full(hwnd)
        .and_then(|f| f.rsplit('\\').next().map(|s| s.to_lowercase()))
        .unwrap_or_default();

    exclusions.iter().any(|ex| {
        let e = ex.trim().to_lowercase();
        if e.is_empty() {
            return false;
        }
        if e.ends_with(".exe") {
            exe_name == e || title.contains(e.trim_end_matches(".exe"))
        } else {
            exe_name.contains(&e) || title.contains(&e)
        }
    })
}

pub fn apply_rounded_corners_to_all(enable: bool, own_hwnds: &[HWND]) {
    let pref = if enable {
        DWMWCP_ROUND.0 as u32
    } else {
        DWMWCP_DEFAULT.0 as u32
    };
    struct Ctx<'a> {
        pref: u32,
        own: &'a [HWND],
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &*(lparam.0 as *const Ctx);
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        if ctx.own.iter().any(|h| h.0 == hwnd.0) {
            return BOOL(1);
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if (style & WS_VISIBLE.0) == 0 {
            return BOOL(1);
        }
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &ctx.pref as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        BOOL(1)
    }
    let ctx = Ctx {
        pref,
        own: own_hwnds,
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&ctx as *const Ctx as isize));
    }
}

pub fn hit_test_traffic_dot(lx: i32, ly: i32) -> i32 {
    let centers = [11.0f32, 30.0, 49.0];
    for (idx, cx) in centers.iter().enumerate() {
        let dx = lx as f32 - *cx;
        let dy = ly as f32 - 10.0;
        if dx * dx + dy * dy <= 7.5 * 7.5 {
            return idx as i32;
        }
    }
    -1
}

pub fn render_traffic_lights(hwnd: HWND, target_hwnd: HWND, hovered: i32) {
    if target_hwnd.0.is_null() {
        return;
    }
    let mut rc = RECT::default();
    unsafe {
        if GetWindowRect(target_hwnd, &mut rc).is_err() {
            return;
        }
    }
    let mut canvas = Canvas::new(TRAFFIC_W, TRAFFIC_H);
    canvas.clear(Rgba::new(0, 0, 0, 0));

    let dots = [
        (
            11.0,
            if hovered == 0 {
                Rgba::rgb(255, 114, 106)
            } else {
                Rgba::rgb(255, 95, 87)
            },
        ),
        (
            30.0,
            if hovered == 1 {
                Rgba::rgb(255, 204, 72)
            } else {
                Rgba::rgb(254, 188, 46)
            },
        ),
        (
            49.0,
            if hovered == 2 {
                Rgba::rgb(58, 218, 82)
            } else {
                Rgba::rgb(40, 200, 64)
            },
        ),
    ];
    for (cx, col) in dots {
        canvas.fill_circle(cx, 10.0, 5.5, col);
        canvas.stroke_circle(cx, 10.0, 5.5, 0.75, Rgba::new(0, 0, 0, 65));
    }

    canvas.present(hwnd, rc.left + 12, rc.top + 8);
}

pub fn handle_traffic_click(target: HWND, dot_idx: i32) {
    if target.0.is_null() || dot_idx < 0 {
        return;
    }
    unsafe {
        match dot_idx {
            0 => {
                let _ = PostMessageW(target, WM_CLOSE, None, None);
            }
            1 => {
                let _ = ShowWindow(target, SW_MINIMIZE);
            }
            _ => {
                if IsIconic(target).as_bool() {
                    let _ = ShowWindow(target, SW_RESTORE);
                } else {
                    let _ = ShowWindow(target, SW_MAXIMIZE);
                }
            }
        }
    }
}

fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
    }
}

fn hwnd_class_name(hwnd: HWND) -> String {
    let mut cls_buf = [0u16; 96];
    let len = unsafe { GetClassNameW(hwnd, &mut cls_buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&cls_buf[..len as usize])
}

/// Returns true when the foreground HWND is the Windows Desktop (`Progman` / `WorkerW`)
/// or an OS shell surface (Start Menu, Taskbar, Lock Screen, Search) rather than an app window.
pub fn is_desktop_or_shell_hwnd(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return true;
    }
    let cls = hwnd_class_name(hwnd);
    if matches!(
        cls.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
    ) {
        return true;
    }
    if let Some(exe) = get_hwnd_exe_full(hwnd) {
        let base = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
        if matches!(
            base.as_str(),
            "lockapp.exe"
                | "searchhost.exe"
                | "searchapp.exe"
                | "startmenuexperiencehost.exe"
                | "shellexperiencehost.exe"
                | "shellhost.exe"
                | "textinputhost.exe"
                | "screenclippinghost.exe"
                | "macy-shell.exe"
        ) {
            return true;
        }
    }
    false
}

pub fn is_valid_foreground(hwnd: HWND, own_hwnds: &[HWND]) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    if own_hwnds.iter().any(|h| h.0 == hwnd.0) {
        return false;
    }
    unsafe {
        if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return false;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 {
            return false;
        }
    }
    if is_window_cloaked(hwnd) || is_desktop_or_shell_hwnd(hwnd) {
        return false;
    }
    let title = get_window_title(hwnd);
    if title.is_empty() {
        return false;
    }
    let tl = title.to_lowercase();
    !matches!(
        tl.as_str(),
        "program manager"
            | "windows input experience"
            | "windows default lock screen"
            | "default ime"
            | "msctfime ui"
            | "search"
            | "start"
    )
}

pub fn get_foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}
