#![windows_subsystem = "windows"]

mod appbar;
mod audio_switch;
mod backdrop;
mod canvas;
mod control_center;
mod dock;
mod glass_menu;
mod gpu_glass;
mod icons;
mod keyboard;
mod lan_share;
mod macos_icons;
mod notch;
mod spotlight;
mod state;
mod theme;
mod toggle;
mod topbar;
mod topbar_popovers;
mod tray;
mod windows_style;

use appbar::{
    dpi_scale, make_bottom_bar, make_top_bar, scale_px, screen_height, screen_width,
    AppBarRegistration,
};
use backdrop::{BackdropBuffer, RawWallpaper, WallpaperFingerprint};
use control_center::{
    brightness_from_x, clamped_popover_pos, control_center_glass_cards, hit_test_control_center,
    launch_calculator, launch_screen_capture, media_next, media_prev, media_toggle,
    render_control_center_canvas, volume_from_x, CcHit, ControlCenterState, CC_H, CC_W,
};
use dock::{
    activate_dock_item, build_dock_items, close_dock_window, dock_pill_height, dock_total_width,
    dock_window_pos, effective_icon_size, get_hwnd_exe_full, hit_test_dock, is_inside_dock_pill,
    launch_new_instance, position_dock_window, refresh_running_windows, render_dock,
    render_dock_canvas, DockItem, DOCK_APP_CATALOG, DOCK_BOTTOM_MARGIN, DOCK_TOP_PAD,
    DOCK_WINDOW_GAP,
};
use glass_menu::{
    build_app_menu, build_apple_menu, build_dock_menu, build_topbar_menu, build_tray_app_menu,
    GlassOverlayKind, GlassOverlayState, MenuCommand, SettingsTab, SETTINGS_H, SETTINGS_W,
};
use gpu_glass::{GlassCardRect, GpuGlassEngine, GpuGlassPreset, GpuGlassWindow};
use keyboard::{VirtualKeyboardState, KB_H, KB_W};
use lan_share::LanShareHandle;
use notch::{
    copy_text_to_clipboard, dismiss_all_os_notifications, dismiss_os_notification,
    hit_test_notch_window, notch_body_dims, peek_clipboard_text, query_windows_notifications,
    render_notch_window, NotifFeed, NotchHit, NotchRenderCtx, NotchTab, Spring, NOTCH_COLLAPSED_W,
    NOTCH_FIXED_WIN_H, NOTCH_FIXED_WIN_W,
};
use spotlight::{execute_spot_action, SpotAction, SpotlightState, SPOT_W};
use state::{
    apply_safe_registry_tweaks, config_path, enforce_taskbar_hidden, ensure_snapshot,
    is_startup_enabled, load_config, load_snapshot, query_mic_camera_active, receive_drop_dir,
    restore_registry_defaults, restore_windows_everything, save_config, set_startup_enabled,
    set_taskbar_visible, Config, RegistrySnapshot,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use topbar::{
    hit_test_topbar, read_input_lang, read_sys_stats, render_topbar, tray_app_center_x,
    TopBarAction, TopBarLive, TOPBAR_BASE_H,
};
use topbar_popovers::{
    activate_tray_app, execute_power_lock, execute_power_restart, execute_power_shutdown,
    execute_power_sign_out, execute_power_sleep, quit_tray_app, render_tray_tooltip,
    switch_input_language, PopoverHit, TopPopoverKind, TopPopoverState,
};
use tray::{
    add_tray_icon, remove_tray_icon, shell_open, show_windows_tray_fallback_menu, ID_TRAY_CONTROL,
    ID_TRAY_EXIT, ID_TRAY_RESTORE_DEFAULT, ID_TRAY_SETTINGS, ID_TRAY_TOGGLE_MAC_MODE,
    WM_TRAY_ICON,
};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, RegisterHotKey, ReleaseCapture, SetCapture, UnregisterHotKey, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_CONTROL, VK_DOWN,
    VK_ESCAPE, VK_F11, VK_LWIN, VK_MENU, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowRect,
    IsIconic, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, HTCLIENT,
    HTTRANSPARENT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, MSG, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
    SW_SHOWNOACTIVATE, WA_ACTIVE, WA_CLICKACTIVE, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_COMMAND,
    WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_DROPFILES, WM_ENDSESSION, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};
use windows_style::{
    apply_rounded_corners_to_all, friendly_app_name, get_foreground, handle_traffic_click,
    hit_test_traffic_dot, is_desktop_or_shell_hwnd, is_excluded_for_traffic, is_fullscreen_active,
    is_valid_foreground, render_traffic_lights, TRAFFIC_H, TRAFFIC_W,
};

const TIMER_SLOW: usize = 1;
const TIMER_FAST: usize = 2;
const TIMER_ANIM: usize = 3;
const TIMER_REREG: usize = 4;
const TIMER_EQ: usize = 5;

const WM_WALLPAPER_READY: u32 = 0x802A; // WM_APP + 42

const HK_TOGGLE_MODE: i32 = 1; // Ctrl+Alt+M
const HK_TOGGLE_TRAFFIC: i32 = 2; // Alt+Shift+T

fn send_win_chord(vk_letter: u8) {
    unsafe {
        keybd_event(VK_LWIN.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk_letter, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk_letter, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(VK_LWIN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

fn send_app_ctrl(fg: HWND, vk: u8) {
    if !fg.0.is_null() {
        unsafe {
            let _ = SetForegroundWindow(fg);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    unsafe {
        keybd_event(VK_CONTROL.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(VK_CONTROL.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

fn send_app_f11(fg: HWND) {
    send_app_key(fg, VK_F11.0 as u8);
}

fn send_app_ctrl_shift(fg: HWND, vk: u8) {
    if !fg.0.is_null() {
        unsafe {
            let _ = SetForegroundWindow(fg);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    unsafe {
        keybd_event(VK_CONTROL.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(VK_SHIFT.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(VK_SHIFT.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(VK_CONTROL.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

fn send_app_alt(fg: HWND, vk: u8) {
    if !fg.0.is_null() {
        unsafe {
            let _ = SetForegroundWindow(fg);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    unsafe {
        keybd_event(VK_MENU.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

fn send_app_key(fg: HWND, vk: u8) {
    if !fg.0.is_null() {
        unsafe {
            let _ = SetForegroundWindow(fg);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    unsafe {
        keybd_event(vk, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
    }
}

unsafe extern "system" fn console_ctrl_handler(_ctrl_type: u32) -> BOOL {
    let mut snap = load_snapshot();
    restore_registry_defaults(&mut snap);
    set_taskbar_visible(true);
    BOOL(0)
}

struct AppState {
    cfg: Config,
    snap: RegistrySnapshot,
    top_hwnd: HWND,
    notch_hwnd: HWND,
    dock_hwnd: HWND,
    traffic_hwnd: HWND,
    ctrl_hwnd: HWND,
    menu_hwnd: HWND,
    popover_hwnd: HWND,
    tray_tip_hwnd: HWND,
    spot_hwnd: HWND,
    kb_hwnd: HWND,
    top_bar: Option<AppBarRegistration>,
    bottom_bar: Option<AppBarRegistration>,
    dock_items: Vec<DockItem>,
    dock_icon_cache: HashMap<String, canvas::Canvas>,
    dock_hover: i32,
    dock_context_idx: i32,
    tray_context_idx: i32,
    dock_springs: Vec<Spring>,
    dock_hide_spring: Spring,
    dock_reveal: bool,
    notch_spring: Spring,
    media_fade_spring: Spring,
    notch_canvas: canvas::Canvas,
    notch_hovered: bool,
    notch_pinned: bool,
    notch_tab: NotchTab,
    notch_hit_hover: NotchHit,
    notifs: NotifFeed,
    local_events: Vec<String>,
    lan: LanShareHandle,
    last_lan_seq: u64,
    last_lan_received: Option<String>,
    stopwatch_start: Option<Instant>,
    stopwatch_accum: u64,
    clipboard_peek: String,
    mic_active: bool,
    cam_active: bool,
    rec_active: bool,
    notif_alert: Option<(String, Instant)>,
    last_notif_sig: String,
    traffic_hover: i32,
    cc: ControlCenterState,
    cc_spring: Spring,
    cc_cached: Option<canvas::Canvas>,
    cc_dirty: bool,
    cc_win_visible: bool,
    cc_last_closed: Instant,
    glass: GlassOverlayState,
    glass_spring: Spring,
    menu_cached: Option<(canvas::Canvas, i32, i32)>,
    menu_dirty: bool,
    menu_win_visible: bool,
    menu_last_closed: Instant,
    menu_last_action: TopBarAction,
    settings_was_open_before_fs: bool,
    popover: TopPopoverState,
    popover_spring: Spring,
    popover_cached: Option<(canvas::Canvas, i32, i32)>,
    popover_dirty: bool,
    popover_win_visible: bool,
    popover_backdrop: Option<BackdropBuffer>,
    popover_last_closed: Instant,
    popover_last_kind: TopPopoverKind,
    spot: SpotlightState,
    spot_spring: Spring,
    spot_win_visible: bool,
    kb: VirtualKeyboardState,
    kb_spring: Spring,
    kb_win_visible: bool,
    input_lang: [u8; 2],
    tray_expanded: bool,
    fullscreen_hidden: bool,
    fs_hide_spring: Spring,
    fs_windows_hidden: bool,
    wallpaper_backdrop: Option<BackdropBuffer>,
    wallpaper_dock_backdrop: Option<BackdropBuffer>,
    wallpaper_raw: Option<RawWallpaper>,
    wallpaper_fp: WallpaperFingerprint,
    wallpaper_pending: Arc<Mutex<Option<(RawWallpaper, BackdropBuffer)>>>,
    wallpaper_busy: Arc<AtomicBool>,
    gpu_engine: Option<GpuGlassEngine>,
    gpu_dock: Option<GpuGlassWindow>,
    gpu_cc: Option<GpuGlassWindow>,
    gpu_menu: Option<GpuGlassWindow>,
    gpu_popover: Option<GpuGlassWindow>,
    gpu_spot: Option<GpuGlassWindow>,
    gpu_kb: Option<GpuGlassWindow>,
    cc_backdrop: Option<BackdropBuffer>,
    menu_backdrop: Option<BackdropBuffer>,
    last_menu_cap: Instant,
    topbar_hover: TopBarAction,
    topbar_active: TopBarAction,
    eq_timer_running: bool,
    start_instant: Instant,
    slow_tick_count: u32,
    fast_tick_count: u32,
    last_media_sig: String,
    last_cc_sig: String,
    last_pop_sig: String,
    cleaned_up: bool,
    last_fg: HWND,
    active_app: String,
    active_exe: String,
    anim_running: bool,
    last_anim: Instant,
    last_rereg: Instant,
    dpi: f32,
}

impl Drop for AppState {
    fn drop(&mut self) {
        self.cleanup_and_exit();
    }
}

impl AppState {
    fn own_hwnds(&self) -> [HWND; 10] {
        [
            self.top_hwnd,
            self.notch_hwnd,
            self.dock_hwnd,
            self.traffic_hwnd,
            self.ctrl_hwnd,
            self.menu_hwnd,
            self.popover_hwnd,
            self.tray_tip_hwnd,
            self.spot_hwnd,
            self.kb_hwnd,
        ]
    }

    fn top_bar_h(&self) -> i32 {
        scale_px(TOPBAR_BASE_H, self.dpi)
    }

    fn dock_appbar_h(&self) -> i32 {
        if self.cfg.dock_auto_hide {
            0
        } else {
            let eff = effective_icon_size(&self.dock_items, self.cfg.dock_icon_size, screen_width());
            dock_pill_height(eff) + DOCK_BOTTOM_MARGIN + DOCK_WINDOW_GAP
        }
    }

    fn dock_max_hide(&self) -> f32 {
        let eff = effective_icon_size(&self.dock_items, self.cfg.dock_icon_size, screen_width());
        (dock_pill_height(eff) + DOCK_BOTTOM_MARGIN + 8) as f32
    }

    /// Re-apply both AppBar rects after another AppBar (the taskbar) moved or changed state.
    fn reregister_appbars(&mut self) {
        self.last_rereg = Instant::now();
        if self.cfg.topbar_enabled {
            let h = self.top_bar_h();
            if let Some(bar) = &mut self.top_bar {
                bar.set_height_and_register(h);
            }
        }
        if self.cfg.dock_enabled {
            let h = self.dock_appbar_h();
            if let Some(bar) = &mut self.bottom_bar {
                bar.set_height_and_register(h);
            }
        }
    }

    fn dock_scales_vec(&self) -> Vec<f32> {
        self.dock_springs.iter().map(|s| s.pos.max(0.0)).collect()
    }

    fn stopwatch_total_secs(&self) -> u64 {
        let extra = self
            .stopwatch_start
            .map(|st| st.elapsed().as_secs())
            .unwrap_or(0);
        self.stopwatch_accum + extra
    }

    fn raise_notch_topmost(&self) {
        if self.cfg.notch_enabled && !self.fullscreen_hidden {
            unsafe {
                let _ = SetWindowPos(
                    self.notch_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn hide_tray_tooltip(&self) {
        unsafe {
            let _ = ShowWindow(self.tray_tip_hwnd, SW_HIDE);
        }
    }

    fn update_tray_tooltip(&self) {
        if self.fullscreen_hidden || self.popover.is_open() || self.cc.visible {
            self.hide_tray_tooltip();
            return;
        }
        if let TopBarAction::OpenTrayApp(idx) = self.topbar_hover {
            let apps = self.popover.tray_apps_snapshot();
            if let Some(app) = apps.get(idx) {
                let playing = self.cc.live.lock().map(|g| g.media_playing).unwrap_or(false);
                if let Some(cx) = tray_app_center_x(
                    idx,
                    screen_width(),
                    playing,
                    self.tray_expanded,
                    apps.len(),
                ) {
                    render_tray_tooltip(
                        self.tray_tip_hwnd,
                        cx,
                        self.top_bar_h(),
                        &app.label,
                        &self.cfg,
                        self.wallpaper_backdrop.as_ref(),
                    );
                    unsafe {
                        let _ = ShowWindow(self.tray_tip_hwnd, SW_SHOW);
                        let _ = SetWindowPos(
                            self.tray_tip_hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                    return;
                }
            }
        }
        self.hide_tray_tooltip();
    }

    fn enter_fullscreen_hide(&mut self) {
        if self.fullscreen_hidden {
            return;
        }
        self.fullscreen_hidden = true;
        self.notch_hovered = false;
        self.notch_pinned = false;
        self.notch_spring.target = 0.0;
        self.hide_tray_tooltip();
        self.close_popover();
        self.close_control_center();
        self.close_spotlight();
        self.close_keyboard();
        self.settings_was_open_before_fs =
            matches!(self.glass.kind, GlassOverlayKind::SettingsPanel { .. });
        if matches!(self.glass.kind, GlassOverlayKind::PopupMenu { .. }) {
            self.close_popup_menu();
        } else if self.settings_was_open_before_fs {
            self.menu_win_visible = false;
            unsafe {
                let _ = ShowWindow(self.menu_hwnd, SW_HIDE);
            }
        }
        unsafe {
            let _ = ShowWindow(self.traffic_hwnd, SW_HIDE);
        }
        // Smoothly glide Top Bar & Notch UP and Dock DOWN off-screen (keep AppBars intact to avoid desktop jump!)
        self.fs_hide_spring.target = 1.0;
        self.ensure_anim();
    }

    fn exit_fullscreen_restore(&mut self) {
        if !self.fullscreen_hidden {
            return;
        }
        self.fullscreen_hidden = false;
        self.notch_hovered = false;
        self.notch_pinned = false;
        self.notch_spring.target = 0.0;
        self.dock_reveal = !self.cfg.dock_auto_hide;

        let sw = screen_width();
        let sh = screen_height();
        let bar_h = self.top_bar_h();
        let fs_t = self.fs_hide_spring.pos.clamp(0.0, 1.0);

        if self.fs_windows_hidden {
            self.fs_windows_hidden = false;
            // Re-show windows at their current off-screen positions (SW_SHOWNOACTIVATE so pressing Win
            // inside a fullscreen app NEVER steals focus from the Start Menu!) then glide smoothly in.
            if self.cfg.topbar_enabled {
                self.redraw_topbar();
                let top_y = -(fs_t * (bar_h as f32 + 6.0)).round() as i32;
                unsafe {
                    let _ = SetWindowPos(
                        self.top_hwnd,
                        HWND_TOPMOST,
                        0,
                        top_y,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    let _ = ShowWindow(self.top_hwnd, SW_SHOWNOACTIVATE);
                }
            }
            if self.cfg.notch_enabled {
                self.redraw_notch();
                let notch_y = -(fs_t * 48.0).round() as i32;
                unsafe {
                    let _ = SetWindowPos(
                        self.notch_hwnd,
                        HWND_TOPMOST,
                        (sw - NOTCH_FIXED_WIN_W) / 2,
                        notch_y,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    let _ = ShowWindow(self.notch_hwnd, SW_SHOWNOACTIVATE);
                }
            }
            if self.cfg.dock_enabled {
                let eff_hide = self.dock_hide_spring.pos.max(fs_t);
                let hide_y = (eff_hide * self.dock_max_hide()).round() as i32;
                let scales = self.dock_scales_vec();
                if let (Some(ref eng), Some(ref mut gwin)) = (&self.gpu_engine, &mut self.gpu_dock) {
                    let (c, wx, wy, cards) = render_dock_canvas(
                        sw,
                        sh,
                        &self.dock_items,
                        -1,
                        &scales,
                        &self.cfg,
                        hide_y,
                        None,
                    );
                    gwin.present_canvas(eng, &c, wx, wy, &cards, (1.0 - fs_t * 0.92).clamp(0.0, 1.0), 0.0);
                } else {
                    render_dock(
                        self.dock_hwnd,
                        sw,
                        sh,
                        &self.dock_items,
                        -1,
                        &scales,
                        &self.cfg,
                        hide_y,
                        self.wallpaper_dock_backdrop.as_ref(),
                    );
                }
                unsafe {
                    let _ = ShowWindow(self.dock_hwnd, SW_SHOWNOACTIVATE);
                    let _ = SetWindowPos(
                        self.dock_hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
        self.fs_hide_spring.target = 0.0;
        self.ensure_anim();
    }

    fn sync_eq_timer(&mut self, playing: bool) {
        let want_tick = playing
            || self.rec_active
            || self.cc.timer_end.is_some()
            || self.stopwatch_start.is_some()
            || self.notif_alert.is_some();
        let want = self.cfg.notch_enabled && !self.fullscreen_hidden && want_tick && self.notch_spring.pos < 0.25;
        if want && !self.eq_timer_running {
            self.eq_timer_running = true;
            unsafe {
                // 33ms (~30 FPS) silky fluid equalizer wave with zero heap alloc!
                let _ = SetTimer(self.top_hwnd, TIMER_EQ, 33, None);
            }
        } else if !want && self.eq_timer_running {
            self.eq_timer_running = false;
            unsafe {
                let _ = KillTimer(self.top_hwnd, TIMER_EQ);
            }
        }
    }

    fn topbar_live(&self) -> TopBarLive {
        if let Ok(g) = self.cc.live.lock() {
            TopBarLive {
                wifi_on: g.wifi_connected,
                bt_on: g.bluetooth_on,
                sound_muted: g.muted,
                media_playing: g.media_playing,
                tray_expanded: self.tray_expanded,
                active_popover: self.popover.kind,
                input_lang: self.input_lang,
                search_open: self.spot.visible,
                keyboard_open: self.kb.visible,
                notif_count: self.notifs.items.len(),
            }
        } else {
            TopBarLive {
                tray_expanded: self.tray_expanded,
                active_popover: self.popover.kind,
                input_lang: self.input_lang,
                search_open: self.spot.visible,
                keyboard_open: self.kb.visible,
                notif_count: self.notifs.items.len(),
                ..TopBarLive::default()
            }
        }
    }

    fn sync_gpu_glass_params(&mut self) {
        if let Some(ref mut eng) = self.gpu_engine {
            if eng.sync_params(self.cfg.glass_tint, self.cfg.dark_mode) {
                if let Some(ref mut w) = self.gpu_dock {
                    w.rebind_brush(eng);
                }
                if let Some(ref mut w) = self.gpu_cc {
                    w.rebind_brush(eng);
                }
                if let Some(ref mut w) = self.gpu_menu {
                    w.rebind_brush(eng);
                }
                if let Some(ref mut w) = self.gpu_popover {
                    w.rebind_brush(eng);
                }
                if let Some(ref mut w) = self.gpu_spot {
                    w.rebind_brush(eng);
                }
                if let Some(ref mut w) = self.gpu_kb {
                    w.rebind_brush(eng);
                }
            }
        }
    }

    fn redraw_spotlight(&mut self) {
        if let (Some(ref eng), Some(ref mut gwin)) = (&self.gpu_engine, &mut self.gpu_spot) {
            self.spot.backdrop = None;
            let (c, wx, wy) = self.spot.render_canvas(&self.cfg);
            let cards = self.spot.glass_cards();
            let tc = self.spot_spring.pos.clamp(0.0, 1.0);
            let slide = -((1.0 - tc) * 14.0);
            gwin.present_canvas(eng, &c, wx, wy, &cards, tc, slide);
            self.spot.cached = Some((c, wx, wy));
            return;
        }
        let (c, wx, wy) = self.spot.render_canvas(&self.cfg);
        self.spot.cached = Some((c, wx, wy));
        self.spot
            .present_frame(self.spot_hwnd, &self.cfg, self.spot_spring.pos);
    }

    fn toggle_spotlight(&mut self) {
        if self.spot.visible {
            self.close_spotlight();
            return;
        }
        if self.spot.last_closed.elapsed().as_millis() < 280 {
            return;
        }
        self.close_popover();
        self.close_control_center();
        if matches!(self.glass.kind, GlassOverlayKind::PopupMenu { .. }) {
            self.close_popup_menu();
        }
        self.spot.visible = true;
        self.spot.query.clear();
        self.spot.selected = 0;
        self.spot.hovered = -1;
        self.spot.refresh_results(&self.dock_items);
        if self.gpu_spot.is_some() {
            self.spot.backdrop = None;
        } else {
            let (x, y, w, h) = self.spot.bounds();
            unsafe {
                let _ = ShowWindow(self.spot_hwnd, SW_HIDE);
                let _ = DwmFlush();
            }
            self.spot.backdrop = BackdropBuffer::capture_screen_region_tinted(
                x,
                y,
                w,
                h,
                self.cfg.glass_tint,
            );
        }
        self.spot_spring.pos = 0.08;
        self.spot_spring.vel = 0.0;
        self.spot_spring.target = 1.0;
        self.spot_win_visible = true;
        self.redraw_spotlight();
        unsafe {
            let _ = ShowWindow(self.spot_hwnd, SW_SHOW);
            let _ = SetWindowPos(
                self.spot_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            let _ = SetForegroundWindow(self.spot_hwnd);
        }
        self.redraw_topbar();
        self.ensure_anim();
    }

    fn close_spotlight(&mut self) {
        if self.spot.visible {
            self.spot.visible = false;
            self.spot.last_closed = Instant::now();
            self.spot_spring.target = 0.0;
            self.spot.backdrop = None;
            self.redraw_topbar();
            self.ensure_anim();
        }
    }

    fn redraw_keyboard(&mut self) {
        let lang = std::str::from_utf8(&self.input_lang).unwrap_or("EN");
        if let (Some(ref eng), Some(ref mut gwin)) = (&self.gpu_engine, &mut self.gpu_kb) {
            self.kb.backdrop = None;
            let (c, wx, wy) = self.kb.render_canvas(&self.cfg, lang);
            let cards = self.kb.glass_cards();
            let tc = self.kb_spring.pos.clamp(0.0, 1.0);
            let slide = (1.0 - tc) * 18.0;
            gwin.present_canvas(eng, &c, wx, wy, &cards, tc, slide);
            self.kb.cached = Some((c, wx, wy));
            return;
        }
        let (c, wx, wy) = self.kb.render_canvas(&self.cfg, lang);
        self.kb.cached = Some((c, wx, wy));
        self.kb
            .present_frame(self.kb_hwnd, &self.cfg, lang, self.kb_spring.pos);
    }

    fn toggle_keyboard(&mut self) {
        if self.kb.visible {
            self.close_keyboard();
            return;
        }
        if self.kb.last_closed.elapsed().as_millis() < 240 {
            return;
        }
        self.input_lang = read_input_lang(self.last_fg);
        self.kb.visible = true;
        self.kb.hovered = -1;
        self.kb.pressed = -1;
        if self.gpu_kb.is_some() {
            self.kb.backdrop = None;
        } else {
            let (x, y, w, h) = self.kb.bounds();
            unsafe {
                let _ = ShowWindow(self.kb_hwnd, SW_HIDE);
                let _ = DwmFlush();
            }
            self.kb.backdrop = BackdropBuffer::capture_screen_region_tinted(
                x,
                y,
                w,
                h,
                self.cfg.glass_tint,
            );
        }
        self.kb_spring.pos = 0.08;
        self.kb_spring.vel = 0.0;
        self.kb_spring.target = 1.0;
        self.kb_win_visible = true;
        self.redraw_keyboard();
        unsafe {
            let _ = ShowWindow(self.kb_hwnd, SW_SHOW);
            let _ = SetWindowPos(
                self.kb_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.redraw_topbar();
        self.ensure_anim();
    }

    fn close_keyboard(&mut self) {
        if self.kb.visible {
            self.kb.visible = false;
            self.kb.last_closed = Instant::now();
            self.kb_spring.target = 0.0;
            self.kb.backdrop = None;
            self.redraw_topbar();
            self.ensure_anim();
        }
    }

    fn redraw_topbar(&self) {
        if !self.cfg.topbar_enabled || self.fullscreen_hidden || self.fs_windows_hidden {
            return;
        }
        let tb_live = self.topbar_live();
        let tray_apps = self.popover.tray_apps_snapshot();
        render_topbar(
            self.top_hwnd,
            screen_width(),
            self.top_bar_h(),
            &self.active_app,
            &self.active_exe,
            &self.cfg,
            self.cc.visible,
            self.topbar_hover,
            self.topbar_active,
            &tb_live,
            &tray_apps,
            self.wallpaper_backdrop.as_ref(),
        );
        self.raise_notch_topmost();
    }

    fn redraw_popover(&mut self) {
        if self.popover.is_open() {
            self.popover_dirty = true;
            let use_gpu = self.gpu_engine.is_some() && self.gpu_popover.is_some();
            let bg_arg = if use_gpu { None } else { self.popover_backdrop.as_ref() };
            let wp_arg = if use_gpu { None } else { self.wallpaper_backdrop.as_ref() };
            if let Some((c, wx, wy)) = self.popover.render_canvas(
                self.top_bar_h(),
                &self.cfg,
                &self.cc,
                bg_arg,
                wp_arg,
            ) {
                let t = self.popover_spring.pos.clamp(0.0, 1.0);
                let slide_f = -((1.0 - t) * 10.0);
                if let (Some(ref eng), Some(ref mut gwin)) = (&self.gpu_engine, &mut self.gpu_popover) {
                    let cards = [GlassCardRect::new(0.0, 0.0, c.width as f32, c.height as f32, 18.0)];
                    gwin.present_canvas(eng, &c, wx, wy, &cards, t, slide_f);
                } else {
                    let alpha = (t * 255.0).round() as u8;
                    let slide = ((1.0 - t) * 10.0).round() as i32;
                    c.present_alpha(self.popover_hwnd, wx, wy - slide, alpha);
                }
                self.popover_cached = Some((c, wx, wy));
                self.popover_dirty = false;
            }
        }
    }

    fn open_or_toggle_popover(&mut self, kind: TopPopoverKind) {
        if self.popover.kind.is_same_type(kind) {
            self.close_popover();
            return;
        }
        if self.popover_last_kind.is_same_type(kind)
            && self.popover_last_closed.elapsed().as_millis() < 280
        {
            self.popover_last_kind = TopPopoverKind::None;
            return;
        }
        self.close_control_center();
        if matches!(self.glass.kind, GlassOverlayKind::PopupMenu { .. }) {
            self.glass.hide();
            self.show_glass_overlay();
        }
        self.popover.open(kind, &self.cc);
        let bh = self.top_bar_h();
        if self.gpu_popover.is_some() {
            self.popover_backdrop = None;
        } else if let Some((x, y, w, h)) = self.popover.bounds(bh) {
            unsafe {
                let _ = ShowWindow(self.popover_hwnd, SW_HIDE);
                let _ = DwmFlush();
            }
            self.popover_backdrop = BackdropBuffer::capture_screen_region_popover_tinted(
                x,
                y,
                w,
                h,
                self.cfg.glass_tint,
            );
        }
        self.popover_spring.pos = 0.08;
        self.popover_spring.vel = 0.0;
        self.popover_spring.target = 1.0;
        self.popover.open_t = 0.08;
        self.popover_win_visible = true;
        self.popover_dirty = true;
        self.redraw_popover();
        unsafe {
            let _ = ShowWindow(self.popover_hwnd, SW_SHOW);
            let _ = SetWindowPos(
                self.popover_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            let _ = SetForegroundWindow(self.popover_hwnd);
        }
        self.redraw_topbar();
        self.ensure_anim();
    }

    fn close_popover(&mut self) {
        if self.popover.is_open() {
            self.popover_last_kind = self.popover.kind;
            self.popover_last_closed = Instant::now();
            self.popover.close();
            self.popover_spring.target = 0.0;
            self.popover_backdrop = None;
            self.redraw_topbar();
            self.ensure_anim();
        }
    }

    fn open_or_toggle_topbar_menu(
        &mut self,
        act: TopBarAction,
        x: i32,
        y: i32,
        entries: Vec<glass_menu::GlassMenuEntry>,
    ) {
        if entries.is_empty() {
            return;
        }
        if self.glass.is_visible() && self.topbar_active == act {
            self.close_popup_menu();
            return;
        }
        if self.menu_last_action == act && self.menu_last_closed.elapsed().as_millis() < 280 {
            self.menu_last_action = TopBarAction::None;
            return;
        }
        self.close_popover();
        self.close_control_center();
        self.topbar_active = act;
        self.glass.open_popup(x, y, entries, false);
        self.show_glass_overlay();
    }

    fn close_popup_menu(&mut self) {
        if matches!(self.glass.kind, GlassOverlayKind::PopupMenu { .. }) {
            self.menu_last_action = self.topbar_active;
            self.menu_last_closed = Instant::now();
            self.topbar_active = TopBarAction::None;
            if let Some(cached) = self.glass.render_to_canvas(&self.cfg, self.menu_backdrop.as_ref()) {
                self.menu_cached = Some(cached);
            }
            self.glass.hide();
            self.menu_backdrop = None;
            self.glass_spring.target = 0.0;
            self.redraw_topbar();
            self.ensure_anim();
        }
    }

    fn redraw_glass(&mut self) {
        if self.glass.is_visible() {
            let t = self.glass_spring.pos.clamp(0.05, 1.0);
            let is_popup = matches!(self.glass.kind, GlassOverlayKind::PopupMenu { .. });
            if let (Some(ref eng), Some(ref mut gwin)) = (&self.gpu_engine, &mut self.gpu_menu) {
                if let Some((c, x, y)) = self.glass.render_overlay_canvas(
                    &self.cfg,
                    None,
                    None,
                    &self.dock_items,
                ) {
                    let cards = self.glass.glass_cards();
                    let slide = if is_popup { -((1.0 - t) * 9.0) } else { 0.0 };
                    gwin.present_canvas(eng, &c, x, y, &cards, t, slide);
                    self.menu_cached = Some((c, x, y));
                    self.menu_dirty = false;
                }
                return;
            }
            let alpha = (t * 255.0).round() as u8;
            if is_popup {
                if let Some((c, x, y)) = self.glass.render_to_canvas(&self.cfg, self.menu_backdrop.as_ref()) {
                    let slide = ((1.0 - t) * 9.0).round() as i32;
                    c.present_alpha(self.menu_hwnd, x, y - slide, alpha);
                    self.menu_cached = Some((c, x, y));
                    self.menu_dirty = false;
                }
            } else {
                self.glass.render(
                    self.menu_hwnd,
                    &self.cfg,
                    self.menu_backdrop.as_ref(),
                    self.wallpaper_backdrop.as_ref(),
                    &self.dock_items,
                    alpha,
                );
            }
        }
    }

    fn redraw_notch(&mut self) {
        if !self.cfg.notch_enabled || self.fullscreen_hidden {
            self.sync_eq_timer(false);
            unsafe {
                let _ = ShowWindow(self.notch_hwnd, SW_HIDE);
            }
            return;
        }
        unsafe {
            let _ = ShowWindow(self.notch_hwnd, SW_SHOW);
            let _ = SetWindowPos(
                self.notch_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        let live = self.cc.live.lock().map(|g| g.clone()).unwrap_or_default();
        self.sync_eq_timer(live.media_playing);
        let lan_snap = self.lan.state.lock().map(|s| s.clone()).unwrap_or(lan_share::LanShareStatus {
            server_url: String::new(),
            shared_files: Vec::new(),
            active_transfer: None,
            progress: 0.0,
            last_received: None,
            event_seq: 0,
        });
        let timer_lbl = self.cc.timer_short();
        let stats = read_sys_stats();
        let sw_secs = self.stopwatch_total_secs();

        let alert_text = self.notif_alert.as_ref().and_then(|(txt, until)| {
            if Instant::now() < *until {
                Some(txt.as_str())
            } else {
                None
            }
        });
        let rctx = NotchRenderCtx {
            t: self.notch_spring.pos,
            tab: self.notch_tab,
            hovered: self.notch_hit_hover,
            media_title: &live.media_title,
            media_artist: &live.media_artist,
            media_playing: live.media_playing,
            media_progress: live.media_progress,
            media_pos_label: &live.media_pos_label,
            media_dur_label: &live.media_dur_label,
            album_art: live.media_art.as_ref(),
            notifs: &self.notifs,
            lan: &lan_snap,
            qr_sprite: &self.lan.qr_sprite,
            timer_label: timer_lbl.as_deref(),
            stopwatch_secs: sw_secs,
            stopwatch_running: self.stopwatch_start.is_some(),
            clipboard_peek: &self.clipboard_peek,
            mic_active: self.mic_active,
            cam_active: self.cam_active,
            rec_active: self.rec_active,
            notif_alert: alert_text,
            battery_pct: stats.battery_pct,
            ram_pct: stats.ram_pct,
            eq_phase: self.start_instant.elapsed().as_secs_f32() * 5.2,
            media_fade: self.media_fade_spring.pos.clamp(0.0, 1.0),
            cfg: &self.cfg,
        };
        render_notch_window(self.notch_hwnd, screen_width(), &rctx, &mut self.notch_canvas);
    }

    /// Instant (<0.3ms) live GPU blur & vibrancy update for Liquid Glass slider drags.
    fn refresh_wallpaper_tint_fast(&mut self) {
        if self.gpu_engine.is_some() {
            self.sync_gpu_glass_params();
            return;
        }
        if let Some(ref raw) = self.wallpaper_raw {
            self.wallpaper_backdrop = Some(BackdropBuffer::from_raw_tinted(raw, self.cfg.glass_tint));
            self.wallpaper_dock_backdrop = Some(BackdropBuffer::from_raw_dock_crystal(raw, self.cfg.glass_tint));
        } else {
            self.spawn_wallpaper_refresh();
        }
    }

    /// Off-thread wallpaper read + WIC decode + 3-pass blur (CPU fallback only; skipped when GPU HostBackdrop is active).
    fn spawn_wallpaper_refresh(&self) {
        if self.gpu_engine.is_some() {
            return;
        }
        if self
            .wallpaper_busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let sw = screen_width();
        let sh = screen_height();
        let tint = self.cfg.glass_tint;
        let hwnd_val = self.top_hwnd.0 as usize;
        let pending = self.wallpaper_pending.clone();
        let busy = self.wallpaper_busy.clone();
        std::thread::spawn(move || {
            let mut decoded = BackdropBuffer::decode_wallpaper_raw(sw, sh);
            if decoded.is_none() {
                std::thread::sleep(std::time::Duration::from_millis(120));
                decoded = BackdropBuffer::decode_wallpaper_raw(sw, sh);
            }
            if let Some(raw) = decoded {
                let bg = BackdropBuffer::from_raw_tinted(&raw, tint);
                if let Ok(mut slot) = pending.lock() {
                    *slot = Some((raw, bg));
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_val as *mut std::ffi::c_void),
                        WM_WALLPAPER_READY,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            busy.store(false, Ordering::SeqCst);
        });
    }

    fn redraw_dock_now(&mut self) {
        if self.cfg.dock_enabled && !self.fullscreen_hidden {
            let max_hide = self.dock_max_hide();
            let hide_y = (self.dock_hide_spring.pos * max_hide).round() as i32;
            let scales = self.dock_scales_vec();
            let sw = screen_width();
            let sh = screen_height();
            if let (Some(ref eng), Some(ref mut gwin)) = (&self.gpu_engine, &mut self.gpu_dock) {
                let (c, wx, wy, cards) = render_dock_canvas(
                    sw,
                    sh,
                    &self.dock_items,
                    self.dock_hover,
                    &scales,
                    &self.cfg,
                    hide_y,
                    None,
                );
                gwin.present_canvas(eng, &c, wx, wy, &cards, 1.0, 0.0);
            } else {
                render_dock(
                    self.dock_hwnd,
                    sw,
                    sh,
                    &self.dock_items,
                    self.dock_hover,
                    &scales,
                    &self.cfg,
                    hide_y,
                    self.wallpaper_dock_backdrop.as_ref(),
                );
            }
        }
    }

    fn show_glass_overlay(&mut self) {
        if self.glass.is_visible() {
            let is_settings = matches!(self.glass.kind, GlassOverlayKind::SettingsPanel { .. });
            if self.gpu_menu.is_some() {
                self.menu_backdrop = None;
                self.glass.invalidate_cache();
            } else if let Some((x, y, w, h)) = self.glass.bounds() {
                unsafe {
                    let _ = ShowWindow(self.menu_hwnd, SW_HIDE);
                    let _ = DwmFlush();
                }
                self.menu_backdrop = if is_settings {
                    BackdropBuffer::capture_screen_region_frosted_tinted(
                        x,
                        y,
                        w,
                        h,
                        self.cfg.glass_tint,
                    )
                } else {
                    BackdropBuffer::capture_screen_region_popover_tinted(
                        x,
                        y,
                        w,
                        h,
                        self.cfg.glass_tint,
                    )
                };
                self.last_menu_cap = Instant::now();
                self.glass.invalidate_cache();
            }
            if is_settings {
                self.glass_spring.pos = 1.0;
                self.glass_spring.vel = 0.0;
                self.glass_spring.target = 1.0;
            } else {
                self.glass_spring.pos = 0.08;
                self.glass_spring.vel = 0.0;
                self.glass_spring.target = 1.0;
            }
            self.menu_win_visible = true;
            self.menu_dirty = true;
            self.redraw_glass();
            let z_after = if is_settings {
                HWND_NOTOPMOST
            } else {
                HWND_TOPMOST
            };
            unsafe {
                let _ = ShowWindow(self.menu_hwnd, SW_SHOW);
                let _ = SetWindowPos(
                    self.menu_hwnd,
                    z_after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = SetForegroundWindow(self.menu_hwnd);
            }
            self.ensure_anim();
        } else {
            self.menu_backdrop = None;
            self.menu_cached = None;
            self.menu_win_visible = false;
            self.glass.invalidate_cache();
            self.topbar_active = TopBarAction::None;
            self.glass_spring.target = 0.0;
            unsafe {
                let _ = ShowWindow(self.menu_hwnd, SW_HIDE);
            }
            self.redraw_topbar();
        }
    }

    fn refresh_settings_backdrop_now(&mut self) {
        if self.gpu_menu.is_some() {
            return; // Real-time GPU HostBackdrop tracks background windows automatically!
        }
        if !matches!(self.glass.kind, GlassOverlayKind::SettingsPanel { .. }) {
            return;
        }
        if self.last_menu_cap.elapsed().as_millis() < 350 {
            return;
        }
        if let Some((x, y, w, h)) = self.glass.bounds() {
            unsafe {
                let _ = ShowWindow(self.menu_hwnd, SW_HIDE);
                let _ = DwmFlush();
            }
            self.menu_backdrop = BackdropBuffer::capture_screen_region_frosted_tinted(
                x,
                y,
                w,
                h,
                self.cfg.glass_tint,
            );
            self.last_menu_cap = Instant::now();
            self.glass.invalidate_cache();
            self.redraw_glass();
            unsafe {
                let _ = ShowWindow(self.menu_hwnd, SW_SHOW);
            }
        }
    }

    fn open_frosted_settings(&mut self) {
        self.open_frosted_settings_tab(SettingsTab::DesktopDock);
    }

    fn open_frosted_settings_tab(&mut self, tab: SettingsTab) {
        self.close_control_center();
        let bh = self.top_bar_h();
        self.glass.open_settings_tab(bh, tab);
        self.show_glass_overlay();
        self.ensure_anim();
    }

    fn toggle_control_center(&mut self) {
        if self.cc.visible {
            self.close_control_center();
            return;
        }
        // Prevent WA_INACTIVE -> WM_LBUTTONDOWN race from re-opening Control Center when clicking its icon to close!
        if self.cc_last_closed.elapsed().as_millis() < 280 {
            return;
        }
        self.close_popover();
        self.glass.hide();
        self.show_glass_overlay();
        self.cc.visible = true;
        self.cc_spring.target = 1.0;
        {
            let bar_h = self.top_bar_h();
            let (cc_x, cc_y) = clamped_popover_pos(self.top_hwnd, bar_h, 1.0);
            if self.gpu_cc.is_some() {
                self.cc_backdrop = None;
            } else {
                unsafe {
                    let _ = ShowWindow(self.ctrl_hwnd, SW_HIDE);
                    let _ = DwmFlush();
                }
                self.cc_backdrop = BackdropBuffer::capture_screen_region_tinted(
                    cc_x,
                    cc_y,
                    CC_W,
                    CC_H,
                    self.cfg.glass_tint,
                );
            }
            self.cc.refresh_volume_sync();
            self.cc.refresh_async();
            self.cc_dirty = true;
            self.cc_spring.pos = 0.08;
            self.cc_spring.vel = 0.0;
            self.cc_win_visible = true;
            // Pre-render the single cached Control Center Liquid Glass Canvas before showing!
            let c = render_control_center_canvas(
                self.top_hwnd,
                bar_h,
                &self.cfg,
                &mut self.cc,
                self.cc_backdrop.as_ref(),
            );
            let (wx, wy) = clamped_popover_pos(self.top_hwnd, bar_h, 0.08);
            c.present_alpha(self.ctrl_hwnd, wx, wy, 20);
            self.cc_cached = Some(c);
            self.cc_dirty = false;
            unsafe {
                let _ = ShowWindow(self.ctrl_hwnd, SW_SHOW);
                let _ = SetWindowPos(
                    self.ctrl_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = SetForegroundWindow(self.ctrl_hwnd);
            }
        }
        self.redraw_topbar();
        self.ensure_anim();
    }

    fn close_control_center(&mut self) {
        if self.cc.visible {
            self.cc.visible = false;
            self.cc_last_closed = Instant::now();
            self.cc_spring.target = 0.0;
            self.cc.dragging_brightness = false;
            self.cc.dragging_volume = false;
            self.cc.hovered = CcHit::None;
            self.redraw_topbar();
            self.ensure_anim();
        }
    }

    fn ensure_anim(&mut self) {
        if !self.anim_running {
            self.anim_running = true;
            self.last_anim = Instant::now();
            unsafe {
                let _ = SetTimer(self.top_hwnd, TIMER_ANIM, 8, None);
            }
        }
    }

    fn stop_anim_if_settled(&mut self, moving: bool) {
        if !moving && self.anim_running {
            self.anim_running = false;
            unsafe {
                let _ = KillTimer(self.top_hwnd, TIMER_ANIM);
            }
        }
    }

    fn step_animations(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_anim).as_secs_f32().clamp(0.001, 0.032);
        self.last_anim = now;
        let mut any_moving = false;

        // 1. Control Center spring
        self.cc_spring.target = if self.cc.visible { 1.0 } else { 0.0 };
        let cc_moving = self.cc_spring.step(dt);
        self.cc.open_t = self.cc_spring.pos.clamp(0.0, 1.0);
        if cc_moving {
            any_moving = true;
        }

        // 2. Aya Notch spring: subtle elastic Dynamic Island overshoot on expand, smooth tuck on collapse
        let want_notch = self.cfg.notch_enabled && (self.notch_hovered || self.notch_pinned);
        if want_notch {
            self.notch_spring.omega = 19.5;
            self.notch_spring.zeta = 0.78;
        } else {
            self.notch_spring.omega = 23.5;
            self.notch_spring.zeta = 0.90;
        }
        self.notch_spring.target = if want_notch { 1.0 } else { 0.0 };
        let notch_moving = self.notch_spring.step(dt);
        if notch_moving {
            any_moving = true;
        }
        let media_playing = self.cc.live.lock().map(|g| g.media_playing).unwrap_or(false);
        self.media_fade_spring.target = if media_playing { 1.0 } else { 0.0 };
        let mf_moving = self.media_fade_spring.step(dt);
        if mf_moving {
            any_moving = true;
        }

        // 3. Custom Toggle Switches + Silky GPU transform slide+fade for Glass Menus & Status Popovers
        let glass_fade = self.glass_spring.step(dt);
        let glass_tog = self.glass.is_visible() && self.glass.step_toggles(&self.cfg, dt);
        if glass_fade || glass_tog {
            any_moving = true;
            if self.glass.is_visible() {
                if glass_tog || self.menu_dirty || !matches!(self.glass.kind, GlassOverlayKind::PopupMenu { .. }) {
                    self.redraw_glass();
                } else if let Some((ref cached, x, y)) = self.menu_cached {
                    let t = self.glass_spring.pos.clamp(0.0, 1.0);
                    let slide_f = -((1.0 - t) * 9.0);
                    if let Some(ref mut gwin) = self.gpu_menu {
                        gwin.present_transform_only(x, y, t, slide_f);
                    } else {
                        let alpha = (t * 255.0).round() as u8;
                        let slide = ((1.0 - t) * 9.0).round() as i32;
                        cached.present_alpha(self.menu_hwnd, x, y - slide, alpha);
                    }
                }
            } else if self.menu_win_visible {
                if self.glass_spring.pos > 0.02 {
                    if let Some((ref cached, x, y)) = self.menu_cached {
                        let t = self.glass_spring.pos.clamp(0.0, 1.0);
                        let slide_f = -((1.0 - t) * 9.0);
                        if let Some(ref mut gwin) = self.gpu_menu {
                            gwin.present_transform_only(x, y, t, slide_f);
                        } else {
                            let alpha = (t * 255.0).round() as u8;
                            let slide = ((1.0 - t) * 9.0).round() as i32;
                            cached.present_alpha(self.menu_hwnd, x, y - slide, alpha);
                        }
                    }
                } else {
                    self.menu_win_visible = false;
                    self.menu_cached = None;
                    unsafe {
                        let _ = ShowWindow(self.menu_hwnd, SW_HIDE);
                    }
                }
            }
        }

        let pop_fade = self.popover_spring.step(dt);
        self.popover.open_t = self.popover_spring.pos.clamp(0.0, 1.0);
        let (wifi_on, bt_on) = self
            .cc
            .live
            .lock()
            .map(|g| (g.wifi_connected, g.bluetooth_on))
            .unwrap_or((true, true));
        let pop_tog = self.popover.is_open() && self.popover.step_anims(dt, wifi_on, bt_on);
        if pop_fade || pop_tog {
            any_moving = true;
            if self.popover.is_open() {
                if pop_tog || self.popover_dirty || self.popover_cached.is_none() {
                    self.redraw_popover();
                } else if let Some((ref cached, wx, wy)) = self.popover_cached {
                    let t = self.popover_spring.pos.clamp(0.0, 1.0);
                    let slide_f = -((1.0 - t) * 10.0);
                    if let Some(ref mut gwin) = self.gpu_popover {
                        gwin.present_transform_only(wx, wy, t, slide_f);
                    } else {
                        let alpha = (t * 255.0).round() as u8;
                        let slide = ((1.0 - t) * 10.0).round() as i32;
                        cached.present_alpha(self.popover_hwnd, wx, wy - slide, alpha);
                    }
                }
            } else if self.popover_win_visible {
                if self.popover_spring.pos > 0.02 {
                    if let Some((ref cached, wx, wy)) = self.popover_cached {
                        let t = self.popover_spring.pos.clamp(0.0, 1.0);
                        let slide_f = -((1.0 - t) * 10.0);
                        if let Some(ref mut gwin) = self.gpu_popover {
                            gwin.present_transform_only(wx, wy, t, slide_f);
                        } else {
                            let alpha = (t * 255.0).round() as u8;
                            let slide = ((1.0 - t) * 10.0).round() as i32;
                            cached.present_alpha(self.popover_hwnd, wx, wy - slide, alpha);
                        }
                    }
                } else {
                    self.popover_win_visible = false;
                    self.popover_cached = None;
                    unsafe {
                        let _ = ShowWindow(self.popover_hwnd, SW_HIDE);
                    }
                }
            }
        }

        // 3b. Spotlight & Virtual Keyboard smooth cached GPU springs
        self.spot_spring.target = if self.spot.visible { 1.0 } else { 0.0 };
        if self.spot_spring.step(dt) {
            any_moving = true;
            if self.spot.visible || self.spot_spring.pos > 0.02 {
                if !self.spot_win_visible {
                    self.spot_win_visible = true;
                    unsafe {
                        let _ = ShowWindow(self.spot_hwnd, SW_SHOW);
                    }
                }
                let tc = self.spot_spring.pos.clamp(0.0, 1.0);
                if let Some(ref mut gwin) = self.gpu_spot {
                    if let Some((_, wx, wy)) = self.spot.cached {
                        gwin.present_transform_only(wx, wy, tc, -((1.0 - tc) * 14.0));
                    } else {
                        self.redraw_spotlight();
                    }
                } else {
                    self.spot
                        .present_frame(self.spot_hwnd, &self.cfg, self.spot_spring.pos);
                }
            } else if self.spot_win_visible {
                self.spot_win_visible = false;
                self.spot.cached = None;
                unsafe {
                    let _ = ShowWindow(self.spot_hwnd, SW_HIDE);
                }
            }
        }

        self.kb_spring.target = if self.kb.visible { 1.0 } else { 0.0 };
        if self.kb_spring.step(dt) {
            any_moving = true;
            let lang = std::str::from_utf8(&self.input_lang).unwrap_or("EN");
            if self.kb.visible || self.kb_spring.pos > 0.02 {
                if !self.kb_win_visible {
                    self.kb_win_visible = true;
                    unsafe {
                        let _ = ShowWindow(self.kb_hwnd, SW_SHOW);
                    }
                }
                let tc = self.kb_spring.pos.clamp(0.0, 1.0);
                if let Some(ref mut gwin) = self.gpu_kb {
                    if let Some((_, wx, wy)) = self.kb.cached {
                        gwin.present_transform_only(wx, wy, tc, (1.0 - tc) * 18.0);
                    } else {
                        self.redraw_keyboard();
                    }
                } else {
                    self.kb
                        .present_frame(self.kb_hwnd, &self.cfg, lang, self.kb_spring.pos);
                }
            } else if self.kb_win_visible {
                self.kb_win_visible = false;
                self.kb.cached = None;
                unsafe {
                    let _ = ShowWindow(self.kb_hwnd, SW_HIDE);
                }
            }
        }

        // 4. Dock magnification springs
        if self.dock_springs.len() != self.dock_items.len() {
            self.dock_springs
                .resize(self.dock_items.len(), Spring::new(0.0, 28.0, 0.82));
        }
        let mut dock_dirty = false;
        for i in 0..self.dock_items.len() {
            self.dock_springs[i].target = if self.dock_hover >= 0 && self.cfg.dock_magnification {
                match (i as i32 - self.dock_hover).abs() {
                    0 => 1.0,
                    1 => 0.55,
                    2 => 0.22,
                    _ => 0.0,
                }
            } else {
                0.0
            };
            if self.dock_springs[i].step(dt) {
                any_moving = true;
                dock_dirty = true;
            }
        }

        // 5. Dock auto-hide + Fullscreen hide/show springs (120 FPS pure GPU slide!)
        self.dock_hide_spring.target = if self.cfg.dock_auto_hide && !self.dock_reveal {
            1.0
        } else {
            0.0
        };
        let dock_hide_moved = self.dock_hide_spring.step(dt);
        if dock_hide_moved {
            any_moving = true;
        }

        let fs_moving = self.fs_hide_spring.step(dt);
        if fs_moving {
            any_moving = true;
        }
        let fs_t = self.fs_hide_spring.pos.clamp(0.0, 1.0);

        let sw = screen_width();
        let sh = screen_height();
        let bar_h = self.top_bar_h();

        if cc_moving || self.cc_dirty {
            if self.cc.open_t > 0.015 {
                let need_upload = self.cc_dirty || self.cc_cached.is_none();
                let use_gpu = self.gpu_engine.is_some() && self.gpu_cc.is_some();
                if need_upload {
                    let bg_arg = if use_gpu { None } else { self.cc_backdrop.as_ref() };
                    let c = render_control_center_canvas(
                        self.top_hwnd,
                        bar_h,
                        &self.cfg,
                        &mut self.cc,
                        bg_arg,
                    );
                    self.cc_cached = Some(c);
                    self.cc_dirty = false;
                }
                if !self.cc_win_visible {
                    self.cc_win_visible = true;
                    unsafe {
                        let _ = ShowWindow(self.ctrl_hwnd, SW_SHOW);
                    }
                }
                let t = self.cc.open_t.clamp(0.0, 1.0);
                if let (Some(ref eng), Some(ref mut gwin)) = (&self.gpu_engine, &mut self.gpu_cc) {
                    let (wx, wy) = clamped_popover_pos(self.top_hwnd, bar_h, 1.0);
                    let slide_f = -((1.0 - t) * 10.0);
                    if need_upload {
                        if let Some(ref cached) = self.cc_cached {
                            let cards = control_center_glass_cards();
                            gwin.present_canvas(eng, cached, wx, wy, &cards, t, slide_f);
                        }
                    } else {
                        gwin.present_transform_only(wx, wy, t, slide_f);
                    }
                } else if let Some(ref cached) = self.cc_cached {
                    let (wx, wy) = clamped_popover_pos(self.top_hwnd, bar_h, t);
                    let alpha = (t * 255.0).round().clamp(0.0, 255.0) as u8;
                    cached.present_alpha(self.ctrl_hwnd, wx, wy, alpha);
                }
            } else if self.cc_win_visible {
                self.cc_win_visible = false;
                self.cc_cached = None;
                self.cc_dirty = false;
                unsafe {
                    let _ = ShowWindow(self.ctrl_hwnd, SW_HIDE);
                }
            }
        }

        if (notch_moving || mf_moving) && !self.fullscreen_hidden && !self.fs_windows_hidden && fs_t < 0.02 {
            self.redraw_notch();
        }

        // Smooth Fullscreen Hide/Show glide: Top Bar & Notch glide UP, Dock glides DOWN!
        if fs_moving {
            if self.fullscreen_hidden && fs_t >= 0.985 {
                if !self.fs_windows_hidden {
                    self.fs_windows_hidden = true;
                    self.sync_eq_timer(false);
                    unsafe {
                        let _ = ShowWindow(self.top_hwnd, SW_HIDE);
                        let _ = ShowWindow(self.notch_hwnd, SW_HIDE);
                        let _ = ShowWindow(self.dock_hwnd, SW_HIDE);
                        let _ = ShowWindow(self.traffic_hwnd, SW_HIDE);
                    }
                }
            } else if !self.fs_windows_hidden {
                if self.cfg.topbar_enabled {
                    let top_y = -(fs_t * (bar_h as f32 + 6.0)).round() as i32;
                    unsafe {
                        let _ = SetWindowPos(
                            self.top_hwnd,
                            HWND_TOPMOST,
                            0,
                            top_y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                }
                if self.cfg.notch_enabled {
                    let notch_y = -(fs_t * 48.0).round() as i32;
                    unsafe {
                        let _ = SetWindowPos(
                            self.notch_hwnd,
                            HWND_TOPMOST,
                            (sw - NOTCH_FIXED_WIN_W) / 2,
                            notch_y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                }
                if !self.fullscreen_hidden && fs_t <= 0.01 {
                    if let Some(ref mut gwin) = self.gpu_dock {
                        gwin.set_opacity(1.0);
                    }
                    self.raise_notch_topmost();
                    if self.settings_was_open_before_fs
                        && matches!(self.glass.kind, GlassOverlayKind::SettingsPanel { .. })
                    {
                        self.settings_was_open_before_fs = false;
                        self.show_glass_overlay();
                    }
                }
            }
        }

        if self.cfg.dock_enabled && !self.fs_windows_hidden {
            let max_hide = self.dock_max_hide();
            let eff_hide = self.dock_hide_spring.pos.max(fs_t);
            let hide_y = (eff_hide * max_hide).round() as i32;
            if dock_dirty && !self.fullscreen_hidden && fs_t < 0.02 {
                self.redraw_dock_now();
            } else if dock_hide_moved || fs_moving {
                // Fast ~0.01ms GPU window slide — zero texture upload, live real-time GPU blur!
                if let Some(ref mut gwin) = self.gpu_dock {
                    let (wx, wy) = dock_window_pos(sw, sh, &self.dock_items, &self.cfg, hide_y);
                    gwin.move_window_only(wx, wy);
                    gwin.set_opacity((1.0 - fs_t * 0.92).clamp(0.0, 1.0));
                } else {
                    position_dock_window(self.dock_hwnd, sw, sh, &self.dock_items, &self.cfg, hide_y);
                }
            }
        }

        self.stop_anim_if_settled(any_moving);
    }

    fn redraw_cc_if_open(&mut self) {
        if self.cc.open_t > 0.015 {
            self.cc_dirty = true;
            let bar_h = self.top_bar_h();
            let use_gpu = self.gpu_engine.is_some() && self.gpu_cc.is_some();
            let bg_arg = if use_gpu { None } else { self.cc_backdrop.as_ref() };
            let c = render_control_center_canvas(
                self.top_hwnd,
                bar_h,
                &self.cfg,
                &mut self.cc,
                bg_arg,
            );
            let t = self.cc.open_t.clamp(0.0, 1.0);
            if let (Some(ref eng), Some(ref mut gwin)) = (&self.gpu_engine, &mut self.gpu_cc) {
                let (wx, wy) = clamped_popover_pos(self.top_hwnd, bar_h, 1.0);
                let slide_f = -((1.0 - t) * 10.0);
                let cards = control_center_glass_cards();
                gwin.present_canvas(eng, &c, wx, wy, &cards, t, slide_f);
            } else {
                let (wx, wy) = clamped_popover_pos(self.top_hwnd, bar_h, t);
                let alpha = (t * 255.0).round().clamp(0.0, 255.0) as u8;
                c.present_alpha(self.ctrl_hwnd, wx, wy, alpha);
            }
            self.cc_cached = Some(c);
            self.cc_dirty = false;
        }
    }

    fn execute_menu_command(&mut self, cmd: MenuCommand) {
        match cmd {
            MenuCommand::None => return,
            MenuCommand::OpenSettingsTab(tab) => {
                self.open_frosted_settings_tab(tab);
                return;
            }
            MenuCommand::OpenControlCenter => {
                self.toggle_control_center();
                return;
            }
            MenuCommand::WinQuickSettings => {
                send_win_chord(0x41);
                return;
            }
            MenuCommand::OpenWindowsSettings => {
                shell_open("ms-settings:", None);
                return;
            }
            MenuCommand::SendCtrl(vk) => {
                send_app_ctrl(self.last_fg, vk);
                return;
            }
            MenuCommand::SendCtrlShift(vk) => {
                send_app_ctrl_shift(self.last_fg, vk);
                return;
            }
            MenuCommand::SendAlt(vk) => {
                send_app_alt(self.last_fg, vk);
                return;
            }
            MenuCommand::SendKey(vk) => {
                send_app_key(self.last_fg, vk);
                return;
            }
            MenuCommand::SendF11 => {
                send_app_f11(self.last_fg);
                return;
            }
            MenuCommand::MediaToggle => {
                if let Ok(mut g) = self.cc.live.lock() {
                    g.media_playing = !g.media_playing;
                }
                media_toggle(&self.cc);
                self.redraw_notch();
                self.redraw_topbar();
                return;
            }
            MenuCommand::MediaPrev => {
                media_prev(&self.cc);
                self.redraw_notch();
                return;
            }
            MenuCommand::MediaNext => {
                media_next(&self.cc);
                self.redraw_notch();
                return;
            }
            MenuCommand::MediaMute => {
                self.cc.toggle_mute();
                self.redraw_topbar();
                return;
            }
            MenuCommand::ToggleDockAppIdx(idx) => {
                if let Some((key, _)) = DOCK_APP_CATALOG.get(idx) {
                    let norm_k = *key;
                    let exists = self.cfg.pinned_apps.iter().position(|p| {
                        let pl = p.trim().to_ascii_lowercase().replace(['-', '_', ' '], "");
                        pl == norm_k
                            || (pl == "finder" && norm_k == "libraries")
                            || (pl == "brave" && norm_k == "browser")
                            || (pl == "antigravity" && norm_k == "editor")
                    });
                    if let Some(pos) = exists {
                        self.cfg.pinned_apps.remove(pos);
                    } else {
                        self.cfg.pinned_apps.push(norm_k.to_string());
                    }
                    save_config(&self.cfg);
                    let own = self.own_hwnds();
                    self.dock_items = build_dock_items(&self.cfg, &own);
                    self.dock_springs = vec![Spring::new(0.0, 28.0, 0.82); self.dock_items.len()];
                    self.redraw_dock_now();
                    unsafe {
                        let _ = SetTimer(self.top_hwnd, TIMER_REREG, 250, None);
                    }
                    self.redraw_glass();
                }
                return;
            }
            MenuCommand::ResetDockApps => {
                self.cfg.pinned_apps = Config::default().pinned_apps;
                save_config(&self.cfg);
                let own = self.own_hwnds();
                self.dock_items = build_dock_items(&self.cfg, &own);
                self.dock_springs = vec![Spring::new(0.0, 28.0, 0.82); self.dock_items.len()];
                self.redraw_dock_now();
                self.redraw_glass();
                return;
            }
            MenuCommand::SetDockIconSize(sz) => {
                self.cfg.dock_icon_size = sz.clamp(38, 54);
                save_config(&self.cfg);
                self.redraw_dock_now();
                let bh = self.dock_appbar_h();
                if let Some(bar) = &mut self.bottom_bar {
                    bar.set_height_and_register(bh);
                }
                self.redraw_glass();
                return;
            }
            MenuCommand::SetGlassTint(v) => {
                self.cfg.glass_tint = v.clamp(0.0, 1.0);
                save_config(&self.cfg);
                self.refresh_wallpaper_tint_fast();
                self.redraw_dock_now();
                self.redraw_cc_if_open();
                self.redraw_glass();
                return;
            }
            MenuCommand::SetDarkMode(dark) => {
                if self.cfg.dark_mode != dark {
                    self.cfg.dark_mode = dark;
                    save_config(&self.cfg);
                }
            }
            MenuCommand::NewLibrariesWindow | MenuCommand::GoLibraries => {
                shell_open("explorer.exe", Some("shell:Libraries"));
                return;
            }
            MenuCommand::OpenConfigFile => {
                let p = config_path().to_string_lossy().to_string();
                shell_open("notepad.exe", Some(&p));
                return;
            }
            MenuCommand::ReloadConfig => {
                self.cfg = load_config();
                self.cfg.start_with_windows = is_startup_enabled();
                self.refresh_wallpaper_tint_fast();
                let own = self.own_hwnds();
                self.dock_items = build_dock_items(&self.cfg, &own);
                self.dock_springs = vec![Spring::new(0.0, 28.0, 0.82); self.dock_items.len()];
                self.dock_icon_cache.clear();
            }
            MenuCommand::ClipboardHistory => {
                send_win_chord(0x56);
                return;
            }
            MenuCommand::GoHome => {
                open_user_folder("");
                return;
            }
            MenuCommand::GoDesktop => {
                open_user_folder("Desktop");
                return;
            }
            MenuCommand::GoDownloads => {
                open_user_folder("Downloads");
                return;
            }
            MenuCommand::GoDocuments => {
                open_user_folder("Documents");
                return;
            }
            MenuCommand::GoMacyDrop => {
                let p = receive_drop_dir().to_string_lossy().to_string();
                shell_open("explorer.exe", Some(&p));
                return;
            }
            MenuCommand::GoTrash => {
                shell_open("explorer.exe", Some("shell:RecycleBinFolder"));
                return;
            }
            MenuCommand::WinMinimize => {
                if !self.last_fg.0.is_null() {
                    unsafe {
                        let _ = ShowWindow(self.last_fg, SW_MINIMIZE);
                    }
                }
                return;
            }
            MenuCommand::WinMaximize => {
                if !self.last_fg.0.is_null() {
                    unsafe {
                        if IsIconic(self.last_fg).as_bool() {
                            let _ = ShowWindow(self.last_fg, SW_RESTORE);
                        } else {
                            let _ = ShowWindow(self.last_fg, SW_MAXIMIZE);
                        }
                    }
                }
                return;
            }
            MenuCommand::WinClose => {
                if !self.last_fg.0.is_null() {
                    unsafe {
                        let _ = PostMessageW(self.last_fg, WM_CLOSE, None, None);
                    }
                }
                return;
            }
            MenuCommand::ToggleKeyCmd(key) => {
                key.flip(&mut self.cfg);
                if key == toggle::ToggleKey::DockAutoHide {
                    // Silky-smooth path: DO NOT run sync_all() (which synchronously resizes AppBars
                    // & re-applies DWM corners to every window mid-animation!). Slide via GPU spring!
                    self.dock_reveal = !self.cfg.dock_auto_hide;
                    save_config(&self.cfg);
                    self.ensure_anim();
                    unsafe {
                        let _ = SetTimer(self.top_hwnd, TIMER_REREG, 450, None);
                    }
                    if self.glass.is_visible() {
                        self.redraw_glass();
                    }
                    return;
                } else if key == toggle::ToggleKey::DockMagnification
                    || key == toggle::ToggleKey::NotchHoverExpand
                {
                    save_config(&self.cfg);
                    self.ensure_anim();
                    if self.glass.is_visible() {
                        self.redraw_glass();
                    }
                    return;
                } else if key == toggle::ToggleKey::StartWithWindows {
                    let ok = set_startup_enabled(self.cfg.start_with_windows);
                    if !ok {
                        self.cfg.start_with_windows = is_startup_enabled();
                    }
                }
                save_config(&self.cfg);
            }
            MenuCommand::DockOpen => {
                if let Some(item) = self.dock_items.get(self.dock_context_idx as usize).cloned() {
                    activate_dock_item(&item);
                }
                return;
            }
            MenuCommand::DockNewInstance => {
                if let Some(item) = self.dock_items.get(self.dock_context_idx as usize) {
                    launch_new_instance(item);
                }
                return;
            }
            MenuCommand::DockPinToggle => {
                if let Some(item) = self.dock_items.get_mut(self.dock_context_idx as usize) {
                    item.is_pinned = !item.is_pinned;
                    let k = item.key.clone();
                    if item.is_pinned {
                        if !self.cfg.pinned_apps.iter().any(|p| p.eq_ignore_ascii_case(&k)) {
                            self.cfg.pinned_apps.push(k);
                        }
                    } else {
                        self.cfg.pinned_apps.retain(|p| !p.eq_ignore_ascii_case(&k));
                    }
                    save_config(&self.cfg);
                }
            }
            MenuCommand::DockShowInExplorer => {
                if let Some(item) = self.dock_items.get(self.dock_context_idx as usize) {
                    if let Some(hw) = item.hwnd {
                        if let Some(full) = get_hwnd_exe_full(hw) {
                            let arg = format!("/select,\"{}\"", full);
                            shell_open("explorer.exe", Some(&arg));
                            return;
                        }
                    }
                    if !item.cmd.is_empty() && item.cmd.contains('\\') {
                        let arg = format!("/select,\"{}\"", item.cmd);
                        shell_open("explorer.exe", Some(&arg));
                    } else {
                        shell_open("explorer.exe", Some("shell:Libraries"));
                    }
                }
                return;
            }
            MenuCommand::DockCloseWin => {
                if let Some(item) = self.dock_items.get(self.dock_context_idx as usize) {
                    close_dock_window(item);
                }
                return;
            }
            MenuCommand::ToggleKeyboard => {
                self.toggle_keyboard();
                return;
            }
            MenuCommand::TrayOpenApp => {
                let apps = self.popover.tray_apps_snapshot();
                if let Some(app) = apps.get(self.tray_context_idx as usize) {
                    activate_tray_app(app);
                }
                return;
            }
            MenuCommand::TrayOpenWinTray => {
                set_taskbar_visible(true);
                send_win_chord(0x42); // Win+B focuses real Windows system tray
                return;
            }
            MenuCommand::TrayQuitApp => {
                let apps = self.popover.tray_apps_snapshot();
                if let Some(app) = apps.get(self.tray_context_idx as usize) {
                    quit_tray_app(app);
                }
                self.popover.refresh_tray_apps_async();
                return;
            }
            MenuCommand::RestoreWin11 => {
                self.restore_all_default();
                return;
            }
            MenuCommand::QuitMacyShell => {
                self.cleanup_and_exit();
                unsafe {
                    PostQuitMessage(0);
                }
                return;
            }
        }
        self.sync_all();
        if self.glass.is_visible() {
            self.redraw_glass();
        }
    }

    fn sync_all(&mut self) {
        if self.fullscreen_hidden {
            return;
        }
        self.dpi = dpi_scale(self.top_hwnd);
        let bar_h = self.top_bar_h();

        set_taskbar_visible(!self.cfg.hide_taskbar);
        // Taskbar auto-hide is applied asynchronously by Explorer; re-check AppBar rects shortly.
        unsafe {
            let _ = SetTimer(self.top_hwnd, TIMER_REREG, 700, None);
        }

        if self.cfg.safe_registry_tweaks {
            apply_safe_registry_tweaks(&mut self.snap);
        } else if self.snap.tweaks_applied {
            restore_registry_defaults(&mut self.snap);
        }

        if self.cfg.topbar_enabled {
            if let Some(bar) = &mut self.top_bar {
                bar.set_height_and_register(bar_h);
            }
            unsafe {
                let _ = ShowWindow(self.top_hwnd, SW_SHOW);
            }
            self.redraw_topbar();
        } else {
            if let Some(bar) = &mut self.top_bar {
                bar.unregister();
            }
            unsafe {
                let _ = ShowWindow(self.top_hwnd, SW_HIDE);
            }
        }

        self.redraw_notch();

        self.sync_gpu_glass_params();
        if self.cfg.dock_enabled {
            let bh = self.dock_appbar_h();
            if let Some(bar) = &mut self.bottom_bar {
                bar.set_height_and_register(bh);
            }
            unsafe {
                let _ = ShowWindow(self.dock_hwnd, SW_SHOW);
            }
            self.redraw_dock_now();
        } else {
            if let Some(bar) = &mut self.bottom_bar {
                bar.unregister();
            }
            unsafe {
                let _ = ShowWindow(self.dock_hwnd, SW_HIDE);
            }
        }

        let own = self.own_hwnds();
        apply_rounded_corners_to_all(self.cfg.rounded_corners_enabled, &own);
        self.update_traffic_overlay();
        self.redraw_cc_if_open();
        self.ensure_anim();
    }

    fn update_traffic_overlay(&self) {
        let own = self.own_hwnds();
        if self.cfg.traffic_lights_enabled
            && is_valid_foreground(self.last_fg, &own)
            && !is_excluded_for_traffic(self.last_fg, &self.cfg.traffic_exclusions)
        {
            unsafe {
                let _ = ShowWindow(self.traffic_hwnd, SW_SHOW);
            }
            render_traffic_lights(self.traffic_hwnd, self.last_fg, self.traffic_hover);
        } else {
            unsafe {
                let _ = ShowWindow(self.traffic_hwnd, SW_HIDE);
            }
        }
    }

    fn toggle_mode_hotkey(&mut self) {
        if self.cfg.active_mode && (self.cfg.topbar_enabled || self.cfg.dock_enabled) {
            self.restore_all_default();
        } else {
            self.cfg.active_mode = true;
            self.cfg.topbar_enabled = true;
            self.cfg.notch_enabled = true;
            self.cfg.dock_enabled = true;
            self.cfg.rounded_corners_enabled = true;
            self.cfg.hide_taskbar = true;
            save_config(&self.cfg);
            self.sync_all();
        }
    }

    fn restore_all_default(&mut self) {
        if let Some(bar) = &mut self.top_bar {
            bar.unregister();
        }
        if let Some(bar) = &mut self.bottom_bar {
            bar.unregister();
        }
        self.notch_pinned = false;
        self.notch_hovered = false;
        self.glass.hide();
        self.show_glass_overlay();
        let own = self.own_hwnds();
        apply_rounded_corners_to_all(false, &own);
        restore_windows_everything(&mut self.cfg, &mut self.snap);
        self.close_popover();
        self.close_control_center();
        self.sync_all();
    }

    fn cleanup_and_exit(&mut self) {
        if self.cleaned_up {
            return;
        }
        self.cleaned_up = true;
        if let Some(bar) = &mut self.top_bar {
            bar.unregister();
        }
        if let Some(bar) = &mut self.bottom_bar {
            bar.unregister();
        }
        let own = self.own_hwnds();
        apply_rounded_corners_to_all(false, &own);
        restore_registry_defaults(&mut self.snap);
        set_taskbar_visible(true);
        remove_tray_icon(self.top_hwnd);
        unsafe {
            let _ = UnregisterHotKey(self.top_hwnd, HK_TOGGLE_MODE);
            let _ = UnregisterHotKey(self.top_hwnd, HK_TOGGLE_TRAFFIC);
        }
    }
}

thread_local! {
    static STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn with_state<F: FnOnce(&mut AppState)>(f: F) {
    STATE.with(|cell| {
        if let Ok(mut borrow) = cell.try_borrow_mut() {
            if let Some(st) = borrow.as_mut() {
                f(st);
            }
        }
    });
}

fn with_state_ret<R, F: FnOnce(&mut AppState) -> R>(default: R, f: F) -> R {
    STATE.with(|cell| {
        if let Ok(mut borrow) = cell.try_borrow_mut() {
            if let Some(st) = borrow.as_mut() {
                return f(st);
            }
        }
        default
    })
}

fn loword(l: LPARAM) -> i32 {
    (l.0 as i32 & 0xFFFF) as i16 as i32
}

fn hiword(l: LPARAM) -> i32 {
    ((l.0 as i32 >> 16) & 0xFFFF) as i16 as i32
}

fn open_user_folder(sub: &str) {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = if sub.is_empty() {
            profile
        } else {
            format!(r"{}\{}", profile, sub)
        };
        shell_open(&p, None);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => {
            let sx = loword(lparam);
            let sy = hiword(lparam);
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_err() {
                return LRESULT(HTCLIENT as isize);
            }
            let lx = sx - rc.left;
            let ly = sy - rc.top;
            let pass_through = with_state_ret(false, |st| {
                if hwnd.0 == st.notch_hwnd.0 {
                    hit_test_notch_window(lx, ly, st.notch_spring.pos, st.notch_tab)
                        == NotchHit::None
                } else if hwnd.0 == st.top_hwnd.0 && st.cfg.notch_enabled {
                    // Never let top_hwnd steal hover/click events from the center Notch band!
                    let (bw, _) = notch_body_dims(st.notch_spring.pos);
                    let half = (bw * 0.5).ceil() as i32 + 12;
                    let cx = screen_width() / 2;
                    lx >= cx - half && lx <= cx + half
                } else if hwnd.0 == st.dock_hwnd.0 {
                    let scales = st.dock_scales_vec();
                    !is_inside_dock_pill(lx, ly, &st.dock_items, &scales, &st.cfg)
                } else if hwnd.0 == st.traffic_hwnd.0 {
                    hit_test_traffic_dot(lx, ly) < 0
                } else if hwnd.0 == st.menu_hwnd.0 {
                    !st.glass.is_inside(lx, ly)
                } else if hwnd.0 == st.popover_hwnd.0 {
                    !st.popover.is_inside(lx, ly, st.top_bar_h())
                } else {
                    false
                }
            });
            if pass_through {
                LRESULT(HTTRANSPARENT as isize)
            } else {
                LRESULT(HTCLIENT as isize)
            }
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut std::ffi::c_void);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            let mut paths = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if copied > 0 {
                        let s = OsString::from_wide(&buf[..copied as usize])
                            .to_string_lossy()
                            .into_owned();
                        paths.push(PathBuf::from(s));
                    }
                }
            }
            DragFinish(hdrop);
            if !paths.is_empty() {
                with_state(|st| {
                    let first_name = paths[0]
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "file".to_string());
                    st.lan.add_dropped_files(paths);
                    st.local_events
                        .push(format!("Sharing '{}' via LAN + QR", first_name));
                    st.notifs = query_windows_notifications(&st.local_events);
                    st.notch_tab = NotchTab::Drop;
                    st.notch_hovered = true;
                    st.notch_pinned = true;
                    st.redraw_notch();
                    st.ensure_anim();
                });
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if let Ok(cur) = LoadCursorW(None, IDC_ARROW) {
                let _ = SetCursor(cur);
            }
            LRESULT(1)
        }
        WM_ACTIVATE => {
            let act = (wparam.0 & 0xFFFF) as u32;
            if act == WA_INACTIVE {
                with_state(|st| {
                    if hwnd.0 == st.ctrl_hwnd.0
                        && st.cc.visible
                        && !st.cc.dragging_brightness
                        && !st.cc.dragging_volume
                    {
                        st.close_control_center();
                    } else if hwnd.0 == st.menu_hwnd.0 && st.glass.is_visible() {
                        if matches!(st.glass.kind, GlassOverlayKind::PopupMenu { .. }) {
                            st.close_popup_menu();
                        }
                    } else if hwnd.0 == st.popover_hwnd.0
                        && st.popover.is_open()
                        && !st.popover.dragging_volume
                    {
                        st.close_popover();
                    } else if hwnd.0 == st.spot_hwnd.0 && st.spot.visible {
                        st.close_spotlight();
                    }
                });
            } else if act == WA_ACTIVE || act == WA_CLICKACTIVE {
                with_state(|st| {
                    if hwnd.0 == st.menu_hwnd.0
                        && matches!(st.glass.kind, GlassOverlayKind::SettingsPanel { .. })
                        && !st.glass.is_dragging()
                    {
                        st.refresh_settings_backdrop_now();
                    }
                });
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            with_state(|st| {
                if hwnd.0 == st.ctrl_hwnd.0 && vk == VK_ESCAPE.0 {
                    st.close_control_center();
                } else if hwnd.0 == st.popover_hwnd.0 && vk == VK_ESCAPE.0 {
                    st.close_popover();
                } else if hwnd.0 == st.spot_hwnd.0 && st.spot.visible {
                    if vk == VK_ESCAPE.0 {
                        st.close_spotlight();
                    } else if vk == VK_UP.0 {
                        st.spot.move_sel(-1);
                        st.redraw_spotlight();
                    } else if vk == VK_DOWN.0 {
                        st.spot.move_sel(1);
                        st.redraw_spotlight();
                    } else if vk == VK_RETURN.0 {
                        if let Some(res) = st.spot.results.get(st.spot.selected).cloned() {
                            st.close_spotlight();
                            match res.action {
                                SpotAction::OpenSettings(tab) => st.open_frosted_settings_tab(tab),
                                SpotAction::OpenControlCenter => st.toggle_control_center(),
                                SpotAction::ToggleKeyboard => st.toggle_keyboard(),
                                SpotAction::RestoreWin11 => st.restore_all_default(),
                                other => execute_spot_action(&other, &st.dock_items),
                            }
                        }
                    }
                } else if hwnd.0 == st.menu_hwnd.0 && st.glass.is_visible() {
                    if vk == VK_ESCAPE.0 {
                        st.glass.hide();
                        st.show_glass_overlay();
                    } else if let GlassOverlayKind::SettingsPanel {
                        focused_row,
                        tab,
                        ..
                    } = &mut st.glass.kind
                    {
                        let n_rows = tab.row_keys().len().max(1) as i32;
                        if vk == VK_DOWN.0 || vk == VK_TAB.0 {
                            *focused_row = (*focused_row + 1).rem_euclid(n_rows);
                            st.redraw_glass();
                        } else if vk == VK_UP.0 {
                            *focused_row = (*focused_row - 1).rem_euclid(n_rows);
                            st.redraw_glass();
                        } else if vk == VK_SPACE.0 || vk == VK_RETURN.0 {
                            let keys = tab.row_keys();
                            if !keys.is_empty() {
                                let key = keys[(*focused_row).rem_euclid(keys.len() as i32) as usize];
                                st.execute_menu_command(MenuCommand::ToggleKeyCmd(key));
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        0x0102 /* WM_CHAR */ => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                with_state(|st| {
                    if hwnd.0 == st.spot_hwnd.0 && st.spot.visible && ch != '\r' && ch != '\n' && ch != '\x1b' {
                        st.spot.push_char(ch, &st.dock_items);
                        st.redraw_spotlight();
                    }
                });
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            let id = wparam.0 as i32;
            with_state(|st| {
                if id == HK_TOGGLE_MODE {
                    st.toggle_mode_hotkey();
                } else if id == HK_TOGGLE_TRAFFIC {
                    st.cfg.traffic_lights_enabled = !st.cfg.traffic_lights_enabled;
                    save_config(&st.cfg);
                    st.update_traffic_overlay();
                    st.redraw_cc_if_open();
                    st.ensure_anim();
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let lx = loword(lparam);
            let ly = hiword(lparam);
            with_state(|st| {
                if hwnd.0 == st.popover_hwnd.0 && st.popover.is_open() {
                    let bh = st.top_bar_h();
                    match st.popover.hit_test(lx, ly, bh) {
                        PopoverHit::WifiToggle => {
                            st.cc.toggle_wifi_radio();
                            st.popover.refresh_wifi_async();
                            st.redraw_popover();
                            st.redraw_topbar();
                            st.ensure_anim();
                        }
                        PopoverHit::WifiNetwork(idx) => {
                            st.popover.connect_wifi_network(idx);
                            st.redraw_popover();
                        }
                        PopoverHit::WifiOther | PopoverHit::WifiSettings => {
                            st.close_popover();
                            shell_open("ms-settings:network-wifi", None);
                        }
                        PopoverHit::BtToggle => {
                            st.cc.toggle_bluetooth_radio();
                            st.popover.refresh_bt_async();
                            st.redraw_popover();
                            st.redraw_topbar();
                            st.ensure_anim();
                        }
                        PopoverHit::BtDevice(idx) => {
                            // Strictly toggle ONLY this device's own state by unique ID — NEVER open Settings!
                            st.popover.toggle_bt_device(idx);
                            st.redraw_popover();
                            st.ensure_anim();
                        }
                        PopoverHit::BtSettings => {
                            st.close_popover();
                            shell_open("ms-settings:bluetooth", None);
                        }
                        PopoverHit::SoundMute => {
                            st.cc.toggle_mute();
                            st.redraw_popover();
                            st.redraw_topbar();
                        }
                        PopoverHit::SoundSlider => {
                            st.popover.dragging_volume = true;
                            let _ = SetCapture(hwnd);
                            let v = st.popover.slider_volume_from_x(lx);
                            st.cc.set_volume(v);
                            st.redraw_popover();
                            st.redraw_topbar();
                        }
                        PopoverHit::SoundOutput(idx) => {
                            // Actually switch Windows' REAL default audio output device via IPolicyConfig!
                            st.popover.select_audio_output(idx);
                            st.cc.refresh_volume_sync();
                            st.redraw_popover();
                            st.redraw_topbar();
                        }
                        PopoverHit::SoundSettings => {
                            st.close_popover();
                            shell_open("ms-settings:sound", None);
                        }
                        PopoverHit::BatterySettings => {
                            st.close_popover();
                            shell_open("ms-settings:powersleep", None);
                        }
                        PopoverHit::NotifDismiss(idx) => {
                            if let Some(id) = st.popover.notif_id_at(idx) {
                                dismiss_os_notification(id);
                            }
                            st.notifs = query_windows_notifications(&st.local_events);
                            st.popover.set_notifs(&st.notifs);
                            st.redraw_popover();
                            st.redraw_topbar();
                            st.redraw_notch();
                        }
                        PopoverHit::NotifClearAll => {
                            dismiss_all_os_notifications();
                            st.local_events.clear();
                            st.notifs = query_windows_notifications(&st.local_events);
                            st.popover.set_notifs(&st.notifs);
                            st.redraw_popover();
                            st.redraw_topbar();
                            st.redraw_notch();
                        }
                        PopoverHit::NotifCalendar => {
                            st.close_popover();
                            shell_open("outlookcal:", None);
                        }
                        PopoverHit::NotifOpenWin => {
                            st.close_popover();
                            send_win_chord(0x4E);
                        }
                        PopoverHit::NotifPrivacy => {
                            st.close_popover();
                            shell_open("ms-settings:privacy-notifications", None);
                        }
                        PopoverHit::TrayItem(idx) => {
                            let apps = st.popover.tray_apps_snapshot();
                            if let Some(app) = apps.get(idx) {
                                st.close_popover();
                                activate_tray_app(app);
                            }
                        }
                        PopoverHit::TrayOpenWin => {
                            st.close_popover();
                            set_taskbar_visible(true);
                            send_win_chord(0x42);
                        }
                        PopoverHit::PowerLock => {
                            st.close_popover();
                            execute_power_lock();
                        }
                        PopoverHit::PowerSleep => {
                            st.close_popover();
                            execute_power_sleep();
                        }
                        PopoverHit::PowerRestart => {
                            if st.popover.power_confirm == Some(PopoverHit::PowerRestart) {
                                st.close_popover();
                                execute_power_restart();
                            } else {
                                st.popover.power_confirm = Some(PopoverHit::PowerRestart);
                                st.redraw_popover();
                            }
                        }
                        PopoverHit::PowerShutdown => {
                            if st.popover.power_confirm == Some(PopoverHit::PowerShutdown) {
                                st.close_popover();
                                execute_power_shutdown();
                            } else {
                                st.popover.power_confirm = Some(PopoverHit::PowerShutdown);
                                st.redraw_popover();
                            }
                        }
                        PopoverHit::PowerSignOut => {
                            if st.popover.power_confirm == Some(PopoverHit::PowerSignOut) {
                                st.close_popover();
                                execute_power_sign_out();
                            } else {
                                st.popover.power_confirm = Some(PopoverHit::PowerSignOut);
                                st.redraw_popover();
                            }
                        }
                        PopoverHit::PowerRestoreWin => {
                            st.close_popover();
                            st.restore_all_default();
                        }
                        PopoverHit::InputLangSelect(idx) => {
                            if let Some(hkl) = st.popover.input_lang_hkl_at(idx) {
                                let target = st.last_fg;
                                st.close_popover();
                                st.input_lang = switch_input_language(target, hkl);
                                st.redraw_topbar();
                                if st.kb.visible {
                                    st.redraw_keyboard();
                                }
                            }
                        }
                        PopoverHit::InputLangKeyboard => {
                            st.close_popover();
                            st.toggle_keyboard();
                        }
                        PopoverHit::InputLangSettings => {
                            st.close_popover();
                            shell_open("ms-settings:regionlanguage", None);
                        }
                        PopoverHit::None => {}
                    }
                } else if hwnd.0 == st.spot_hwnd.0 && st.spot.visible {
                    let idx = st.spot.hit_test(lx, ly);
                    if idx >= 0 {
                        if let Some(res) = st.spot.results.get(idx as usize).cloned() {
                            st.close_spotlight();
                            match res.action {
                                SpotAction::OpenSettings(tab) => st.open_frosted_settings_tab(tab),
                                SpotAction::OpenControlCenter => st.toggle_control_center(),
                                SpotAction::ToggleKeyboard => st.toggle_keyboard(),
                                SpotAction::RestoreWin11 => st.restore_all_default(),
                                other => execute_spot_action(&other, &st.dock_items),
                            }
                        }
                    }
                } else if hwnd.0 == st.kb_hwnd.0 && st.kb.visible {
                    let idx = st.kb.hit_test(lx, ly);
                    if idx >= 0 {
                        if let Some(should_close) = st.kb.press_key(idx, st.last_fg) {
                            if should_close {
                                st.close_keyboard();
                            } else {
                                st.redraw_keyboard();
                            }
                        }
                    }
                } else if hwnd.0 == st.menu_hwnd.0 && st.glass.is_visible() {
                    let (closed, cmd, started_drag) = st.glass.on_click(lx, ly);
                    if started_drag {
                        let _ = SetCapture(hwnd);
                    }
                    if closed {
                        st.show_glass_overlay();
                    } else if st.glass.is_visible() {
                        st.redraw_glass();
                    }
                    st.execute_menu_command(cmd);
                } else if hwnd.0 == st.top_hwnd.0 {
                    let bh = st.top_bar_h();
                    let playing = st.cc.live.lock().map(|g| g.media_playing).unwrap_or(false);
                    let tray_cnt = st.popover.tray_apps_snapshot().len();
                    let act = hit_test_topbar(
                        lx,
                        screen_width(),
                        &st.active_app,
                        &st.active_exe,
                        playing,
                        st.tray_expanded,
                        tray_cnt,
                    );
                    match act {
                        TopBarAction::OpenMacyMenu => {
                            let entries = build_apple_menu(&st.cfg);
                            st.open_or_toggle_topbar_menu(act, 8, bh + 4, entries);
                        }
                        TopBarAction::OpenAppMenu(x) => {
                            let entries = build_app_menu(&st.active_app, &st.active_exe);
                            st.open_or_toggle_topbar_menu(act, x, bh + 4, entries);
                        }
                        TopBarAction::OpenFileMenu(x) => {
                            let entries = build_topbar_menu(0, &st.active_app, &st.active_exe, &st.cfg);
                            st.open_or_toggle_topbar_menu(act, x, bh + 4, entries);
                        }
                        TopBarAction::OpenEditMenu(x) => {
                            let entries = build_topbar_menu(1, &st.active_app, &st.active_exe, &st.cfg);
                            st.open_or_toggle_topbar_menu(act, x, bh + 4, entries);
                        }
                        TopBarAction::OpenViewMenu(x) => {
                            let entries = build_topbar_menu(2, &st.active_app, &st.active_exe, &st.cfg);
                            st.open_or_toggle_topbar_menu(act, x, bh + 4, entries);
                        }
                        TopBarAction::OpenGoMenu(x) => {
                            let entries = build_topbar_menu(3, &st.active_app, &st.active_exe, &st.cfg);
                            st.open_or_toggle_topbar_menu(act, x, bh + 4, entries);
                        }
                        TopBarAction::OpenWindowMenu(x) => {
                            let entries = build_topbar_menu(4, &st.active_app, &st.active_exe, &st.cfg);
                            st.open_or_toggle_topbar_menu(act, x, bh + 4, entries);
                        }
                        TopBarAction::OpenHelpMenu(x) => {
                            let entries = build_topbar_menu(5, &st.active_app, &st.active_exe, &st.cfg);
                            st.open_or_toggle_topbar_menu(act, x, bh + 4, entries);
                        }
                        TopBarAction::OpenTrayGrid(cx) => {
                            st.open_or_toggle_popover(TopPopoverKind::TrayGrid { anchor_x: cx });
                        }
                        TopBarAction::ToggleTrayExpand => {
                            st.tray_expanded = !st.tray_expanded;
                            if st.tray_expanded {
                                st.popover.refresh_tray_apps_async();
                            }
                            st.redraw_topbar();
                        }
                        TopBarAction::OpenTrayApp(idx) => {
                            let apps = st.popover.tray_apps_snapshot();
                            if let Some(app) = apps.get(idx) {
                                activate_tray_app(app);
                            }
                        }
                        TopBarAction::OpenWifi(cx) => {
                            st.open_or_toggle_popover(TopPopoverKind::Wifi { anchor_x: cx });
                        }
                        TopBarAction::OpenBluetooth(cx) => {
                            st.open_or_toggle_popover(TopPopoverKind::Bluetooth { anchor_x: cx });
                        }
                        TopBarAction::OpenSound(cx) => {
                            st.open_or_toggle_popover(TopPopoverKind::Sound { anchor_x: cx });
                        }
                        TopBarAction::ToggleMediaPlay => {
                            if let Ok(mut g) = st.cc.live.lock() {
                                g.media_playing = !g.media_playing;
                            }
                            media_toggle(&st.cc);
                            st.redraw_topbar();
                            st.redraw_notch();
                        }
                        TopBarAction::OpenPower(cx) => {
                            st.open_or_toggle_popover(TopPopoverKind::Battery { anchor_x: cx });
                        }
                        TopBarAction::OpenControls => {
                            st.toggle_control_center();
                        }
                        TopBarAction::OpenPowerMenu(cx) => {
                            st.open_or_toggle_popover(TopPopoverKind::PowerMenu { anchor_x: cx });
                        }
                        TopBarAction::OpenClock => {
                            st.notifs = query_windows_notifications(&st.local_events);
                            st.popover.set_notifs(&st.notifs);
                            st.open_or_toggle_popover(TopPopoverKind::Notifications);
                        }
                        TopBarAction::OpenInputLang(cx) => {
                            st.popover.refresh_input_langs_sync(st.last_fg, st.kb.visible);
                            st.open_or_toggle_popover(TopPopoverKind::InputLang { anchor_x: cx });
                        }
                        TopBarAction::OpenSearch => {
                            st.toggle_spotlight();
                        }
                        TopBarAction::None => {}
                    }
                    st.raise_notch_topmost();
                } else if hwnd.0 == st.notch_hwnd.0 {
                    match hit_test_notch_window(lx, ly, st.notch_spring.pos, st.notch_tab) {
                        NotchHit::TabMedia => {
                            st.notch_tab = NotchTab::Media;
                            st.redraw_notch();
                        }
                        NotchHit::TabNotifs => {
                            st.notch_tab = NotchTab::Notifs;
                            st.notifs = query_windows_notifications(&st.local_events);
                            st.redraw_notch();
                        }
                        NotchHit::TabDrop => {
                            st.notch_tab = NotchTab::Drop;
                            st.redraw_notch();
                        }
                        NotchHit::TabUtils => {
                            st.notch_tab = NotchTab::Utils;
                            st.clipboard_peek = peek_clipboard_text();
                            let (mic, cam) = query_mic_camera_active();
                            st.mic_active = mic;
                            st.cam_active = cam;
                            st.redraw_notch();
                        }
                        NotchHit::SettingsGear => {
                            st.open_frosted_settings();
                        }
                        NotchHit::MediaPrev => {
                            media_prev(&st.cc);
                            st.redraw_notch();
                        }
                        NotchHit::MediaPlayPause => {
                            if let Ok(mut g) = st.cc.live.lock() {
                                g.media_playing = !g.media_playing;
                            }
                            media_toggle(&st.cc);
                            st.redraw_notch();
                        }
                        NotchHit::MediaNext => {
                            media_next(&st.cc);
                            st.redraw_notch();
                        }
                        NotchHit::MediaArt => shell_open("mswindowsmusic:", None),
                        NotchHit::CalendarArea => shell_open("outlookcal:", None),
                        NotchHit::NotifPrivacySettings => {
                            shell_open("ms-settings:privacy-notifications", None)
                        }
                        NotchHit::NotifClearAll => {
                            if st.notifs.items.is_empty() && st.notifs.access_note.is_some() {
                                shell_open("ms-settings:privacy-notifications", None);
                            } else {
                                dismiss_all_os_notifications();
                                st.local_events.clear();
                                st.notifs = query_windows_notifications(&st.local_events);
                                st.popover.set_notifs(&st.notifs);
                                st.redraw_notch();
                                st.redraw_topbar();
                            }
                        }
                        NotchHit::NotifOpenCenter => send_win_chord(0x4E),
                        NotchHit::NotifDismiss0 => {
                            if let Some(it) = st.notifs.items.first() {
                                dismiss_os_notification(it.id);
                            }
                            st.notifs = query_windows_notifications(&st.local_events);
                            st.popover.set_notifs(&st.notifs);
                            st.redraw_notch();
                            st.redraw_topbar();
                        }
                        NotchHit::NotifDismiss1 => {
                            if let Some(it) = st.notifs.items.get(1) {
                                dismiss_os_notification(it.id);
                            }
                            st.notifs = query_windows_notifications(&st.local_events);
                            st.popover.set_notifs(&st.notifs);
                            st.redraw_notch();
                            st.redraw_topbar();
                        }
                        NotchHit::DropCopyUrl => {
                            if let Ok(lan) = st.lan.state.lock() {
                                copy_text_to_clipboard(&lan.server_url);
                            }
                            st.local_events
                                .push("Copied LAN Dropzone URL to Clipboard".to_string());
                            st.redraw_notch();
                        }
                        NotchHit::DropOpenFolder => {
                            let p = receive_drop_dir().to_string_lossy().to_string();
                            shell_open("explorer.exe", Some(&p));
                        }
                        NotchHit::DropNearbyShare => {
                            shell_open("ms-settings:crossdevice", None);
                        }
                        NotchHit::UtilTimerToggle => {
                            st.cc.toggle_timer();
                            st.redraw_notch();
                        }
                        NotchHit::UtilStopwatchToggle => {
                            if let Some(started) = st.stopwatch_start.take() {
                                st.stopwatch_accum += started.elapsed().as_secs();
                            } else {
                                st.stopwatch_start = Some(Instant::now());
                            }
                            st.redraw_notch();
                        }
                        NotchHit::UtilStopwatchReset => {
                            st.stopwatch_start = None;
                            st.stopwatch_accum = 0;
                            st.redraw_notch();
                        }
                        NotchHit::UtilClipboardHistory => send_win_chord(0x56),
                        NotchHit::CollapsedBody => {
                            if st.notch_spring.pos < 0.5 {
                                if st.notif_alert.is_some() {
                                    st.notch_tab = NotchTab::Notifs;
                                    st.notifs = query_windows_notifications(&st.local_events);
                                }
                                st.notch_hovered = true;
                                st.notch_pinned = true;
                                st.cc.refresh_media_async();
                            } else {
                                st.notch_pinned = !st.notch_pinned;
                                if !st.notch_pinned {
                                    st.notch_hovered = false;
                                }
                            }
                            st.ensure_anim();
                        }
                        NotchHit::None => {}
                    }
                } else if hwnd.0 == st.dock_hwnd.0 {
                    let scales = st.dock_scales_vec();
                    let idx = hit_test_dock(lx, ly, &st.dock_items, &scales, &st.cfg);
                    if idx >= 0 {
                        let item = st.dock_items[idx as usize].clone();
                        if item.is_settings {
                            st.open_frosted_settings();
                        } else {
                            activate_dock_item(&item);
                        }
                    }
                } else if hwnd.0 == st.traffic_hwnd.0 {
                    let dot = hit_test_traffic_dot(lx, ly);
                    handle_traffic_click(st.last_fg, dot);
                } else if hwnd.0 == st.popover_hwnd.0
                    && matches!(st.popover.kind, TopPopoverKind::TrayGrid { .. })
                {
                    if let PopoverHit::TrayItem(idx) =
                        st.popover.hit_test(lx, ly, st.top_bar_h())
                    {
                        let apps = st.popover.tray_apps_snapshot();
                        if let Some(app) = apps.get(idx) {
                            st.tray_context_idx = idx as i32;
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            st.close_popover();
                            st.glass.open_popup(
                                pt.x - 90,
                                pt.y + 4,
                                build_tray_app_menu(&app.label),
                                false,
                            );
                            st.show_glass_overlay();
                        }
                    }
                } else if hwnd.0 == st.ctrl_hwnd.0 {
                    match hit_test_control_center(lx, ly) {
                        CcHit::Wifi => {
                            st.cc.toggle_wifi_radio();
                            st.redraw_cc_if_open();
                        }
                        CcHit::Bluetooth => {
                            st.cc.toggle_bluetooth_radio();
                            st.redraw_cc_if_open();
                        }
                        CcHit::AirDrop => {
                            st.cc.toggle_nearby_share();
                            st.redraw_cc_if_open();
                        }
                        CcHit::MediaPrev => {
                            media_prev(&st.cc);
                            st.redraw_cc_if_open();
                        }
                        CcHit::MediaPlayPause => {
                            if let Ok(mut g) = st.cc.live.lock() {
                                g.media_playing = !g.media_playing;
                            }
                            media_toggle(&st.cc);
                            st.redraw_cc_if_open();
                        }
                        CcHit::MediaCard => {
                            let has_track = st
                                .cc
                                .live
                                .lock()
                                .map(|g| g.media_title != "Not Playing")
                                .unwrap_or(false);
                            if has_track {
                                if let Ok(mut g) = st.cc.live.lock() {
                                    g.media_playing = !g.media_playing;
                                }
                                media_toggle(&st.cc);
                                st.redraw_cc_if_open();
                            } else {
                                st.close_control_center();
                                shell_open("mswindowsmusic:", None);
                            }
                        }
                        CcHit::MediaNext => {
                            media_next(&st.cc);
                            st.redraw_cc_if_open();
                        }
                        CcHit::FocusDnd => {
                            st.cc.dnd_active = !st.cc.dnd_active;
                            st.redraw_cc_if_open();
                            send_win_chord(0x4E);
                        }
                        CcHit::StageTraffic => {
                            st.cfg.traffic_lights_enabled = !st.cfg.traffic_lights_enabled;
                            save_config(&st.cfg);
                            st.sync_all();
                        }
                        CcHit::OverlapDockHide => {
                            st.cfg.dock_auto_hide = !st.cfg.dock_auto_hide;
                            st.dock_reveal = !st.cfg.dock_auto_hide;
                            save_config(&st.cfg);
                            st.sync_all();
                        }
                        CcHit::BrightnessSlider => {
                            st.cc.dragging_brightness = true;
                            let _ = SetCapture(hwnd);
                            st.cc.set_brightness(brightness_from_x(lx));
                            st.redraw_cc_if_open();
                        }
                        CcHit::VolumeSlider => {
                            st.cc.dragging_volume = true;
                            let _ = SetCapture(hwnd);
                            st.cc.set_volume(volume_from_x(lx));
                            st.redraw_cc_if_open();
                        }
                        CcHit::VolumeMuteBtn => {
                            st.cc.toggle_mute();
                            st.redraw_cc_if_open();
                        }
                        CcHit::CircleTheme => {
                            st.cfg.dark_mode = !st.cfg.dark_mode;
                            save_config(&st.cfg);
                            st.sync_all();
                        }
                        CcHit::CircleCalc => {
                            st.close_control_center();
                            launch_calculator();
                        }
                        CcHit::CircleTimer => {
                            st.cc.toggle_timer();
                            st.redraw_cc_if_open();
                        }
                        CcHit::CircleCapture => {
                            st.close_control_center();
                            launch_screen_capture();
                        }
                        CcHit::EditControls => {
                            st.open_frosted_settings();
                        }
                        CcHit::None => {
                            st.close_control_center();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with_state(|st| {
                if hwnd.0 == st.popover_hwnd.0 && st.popover.dragging_volume {
                    st.popover.dragging_volume = false;
                    let _ = ReleaseCapture();
                } else if hwnd.0 == st.ctrl_hwnd.0
                    && (st.cc.dragging_brightness || st.cc.dragging_volume)
                {
                    st.cc.dragging_brightness = false;
                    st.cc.dragging_volume = false;
                    let _ = ReleaseCapture();
                } else if hwnd.0 == st.menu_hwnd.0 && st.glass.is_dragging() {
                    st.glass.stop_drag();
                    let _ = ReleaseCapture();
                    st.refresh_settings_backdrop_now();
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let lx = loword(lparam);
            let ly = hiword(lparam);
            with_state(|st| {
                if hwnd.0 == st.dock_hwnd.0 && st.cfg.dock_enabled {
                    let scales = st.dock_scales_vec();
                    let idx = hit_test_dock(lx, ly, &st.dock_items, &scales, &st.cfg);
                    if idx >= 0 {
                        st.dock_context_idx = idx;
                        if st.dock_hover >= 0 {
                            st.dock_hover = -1;
                            st.redraw_dock_now();
                        }
                        let item = &st.dock_items[idx as usize];
                        let can_pin = !item.is_settings && !item.is_libraries && !item.is_trash;
                        let entries = build_dock_menu(
                            item.hwnd.is_some(),
                            !item.cmd.is_empty(),
                            item.is_pinned,
                            can_pin,
                        );
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let mut drc = RECT::default();
                        let anchor_y = if GetWindowRect(st.dock_hwnd, &mut drc).is_ok() {
                            drc.top + DOCK_TOP_PAD
                        } else {
                            pt.y
                        };
                        st.glass.open_popup(pt.x - 100, anchor_y, entries, true);
                        st.show_glass_overlay();
                    }
                } else if hwnd.0 == st.top_hwnd.0 || hwnd.0 == st.notch_hwnd.0 {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let bh = st.top_bar_h();
                    st.hide_tray_tooltip();
                    if hwnd.0 == st.top_hwnd.0 && st.tray_expanded {
                        let playing = st.cc.live.lock().map(|g| g.media_playing).unwrap_or(false);
                        let apps = st.popover.tray_apps_snapshot();
                        if let TopBarAction::OpenTrayApp(idx) = hit_test_topbar(
                            lx,
                            screen_width(),
                            &st.active_app,
                            &st.active_exe,
                            playing,
                            st.tray_expanded,
                            apps.len(),
                        ) {
                            if let Some(app) = apps.get(idx) {
                                st.tray_context_idx = idx as i32;
                                let cx = tray_app_center_x(
                                    idx,
                                    screen_width(),
                                    playing,
                                    st.tray_expanded,
                                    apps.len(),
                                )
                                .unwrap_or(pt.x);
                                st.glass.open_popup(
                                    cx - 90,
                                    bh + 4,
                                    build_tray_app_menu(&app.label),
                                    false,
                                );
                                st.show_glass_overlay();
                                return;
                            }
                        }
                    }
                    st.glass
                        .open_popup(pt.x - 80, bh + 4, build_apple_menu(&st.cfg), false);
                    st.show_glass_overlay();
                } else if hwnd.0 == st.popover_hwnd.0
                    && matches!(st.popover.kind, TopPopoverKind::TrayGrid { .. })
                {
                    if let PopoverHit::TrayItem(idx) =
                        st.popover.hit_test(lx, ly, st.top_bar_h())
                    {
                        let apps = st.popover.tray_apps_snapshot();
                        if let Some(app) = apps.get(idx) {
                            st.tray_context_idx = idx as i32;
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            st.close_popover();
                            st.glass.open_popup(
                                pt.x - 90,
                                pt.y + 4,
                                build_tray_app_menu(&app.label),
                                false,
                            );
                            st.show_glass_overlay();
                        }
                    }
                } else if hwnd.0 == st.ctrl_hwnd.0 {
                    match hit_test_control_center(lx, ly) {
                        CcHit::Wifi => shell_open("ms-settings:network-wifi", None),
                        CcHit::Bluetooth => shell_open("ms-settings:bluetooth", None),
                        CcHit::AirDrop => shell_open("ms-settings:crossdevice", None),
                        CcHit::FocusDnd => shell_open("ms-settings:quiethours", None),
                        CcHit::BrightnessSlider => shell_open("ms-settings:display", None),
                        CcHit::VolumeSlider | CcHit::VolumeMuteBtn => {
                            shell_open("ms-settings:sound", None)
                        }
                        CcHit::CircleTimer => shell_open("ms-clock:", None),
                        _ => st.open_frosted_settings(),
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let lx = loword(lparam);
            let ly = hiword(lparam);
            with_state(|st| {
                if hwnd.0 == st.popover_hwnd.0 && st.popover.is_open() {
                    if st.popover.dragging_volume {
                        let v = st.popover.slider_volume_from_x(lx);
                        st.cc.set_volume(v);
                        st.redraw_popover();
                    } else {
                        let nh = st.popover.hit_test(lx, ly, st.top_bar_h());
                        if nh != st.popover.hovered {
                            st.popover.hovered = nh;
                            st.redraw_popover();
                        }
                    }
                } else if hwnd.0 == st.spot_hwnd.0 && st.spot.visible {
                    let idx = st.spot.hit_test(lx, ly);
                    if idx != st.spot.hovered {
                        st.spot.hovered = idx;
                        st.redraw_spotlight();
                    }
                } else if hwnd.0 == st.kb_hwnd.0 && st.kb.visible {
                    let idx = st.kb.hit_test(lx, ly);
                    if idx != st.kb.hovered {
                        st.kb.hovered = idx;
                        st.redraw_keyboard();
                    }
                } else if hwnd.0 == st.menu_hwnd.0 && st.glass.is_visible() {
                    if st.glass.is_dragging() {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let (moved, cmd) = st.glass.on_drag_move(pt.x, pt.y, lx);
                        if moved {
                            if cmd != MenuCommand::None {
                                st.execute_menu_command(cmd);
                            } else {
                                st.redraw_glass();
                            }
                        }
                    } else if st.glass.on_mouse_move(lx, ly) {
                        st.redraw_glass();
                    }
                } else if hwnd.0 == st.top_hwnd.0 && st.cfg.topbar_enabled {
                    let playing = st.cc.live.lock().map(|g| g.media_playing).unwrap_or(false);
                    let tray_cnt = st.popover.tray_apps_snapshot().len();
                    let h = hit_test_topbar(
                        lx,
                        screen_width(),
                        &st.active_app,
                        &st.active_exe,
                        playing,
                        st.tray_expanded,
                        tray_cnt,
                    );
                    if h != st.topbar_hover {
                        st.topbar_hover = h;
                        st.redraw_topbar();
                        st.update_tray_tooltip();
                    }
                } else if hwnd.0 == st.notch_hwnd.0 && st.cfg.notch_enabled {
                    if st.cfg.notch_auto_expand && !st.notch_hovered {
                        st.notch_hovered = true;
                        st.cc.refresh_media_async();
                        st.clipboard_peek = peek_clipboard_text();
                        let (mic, cam) = query_mic_camera_active();
                        st.mic_active = mic;
                        st.cam_active = cam;
                        st.ensure_anim();
                    }
                    let nh = hit_test_notch_window(lx, ly, st.notch_spring.pos, st.notch_tab);
                    if nh != st.notch_hit_hover {
                        st.notch_hit_hover = nh;
                        if !st.anim_running {
                            st.redraw_notch();
                        }
                    }
                } else if hwnd.0 == st.ctrl_hwnd.0 && st.cc.visible {
                    if st.cc.dragging_brightness {
                        st.cc.set_brightness(brightness_from_x(lx));
                        st.redraw_cc_if_open();
                    } else if st.cc.dragging_volume {
                        st.cc.set_volume(volume_from_x(lx));
                        st.redraw_cc_if_open();
                    } else {
                        let hit = hit_test_control_center(lx, ly);
                        if hit != st.cc.hovered {
                            st.cc.hovered = hit;
                            st.redraw_cc_if_open();
                        }
                    }
                } else if hwnd.0 == st.dock_hwnd.0 && st.cfg.dock_enabled {
                    let scales = st.dock_scales_vec();
                    let h = hit_test_dock(lx, ly, &st.dock_items, &scales, &st.cfg);
                    if h != st.dock_hover {
                        st.dock_hover = h;
                        st.ensure_anim();
                    }
                } else if hwnd.0 == st.traffic_hwnd.0 && st.cfg.traffic_lights_enabled {
                    let h = hit_test_traffic_dot(lx, ly);
                    if h != st.traffic_hover {
                        st.traffic_hover = h;
                        render_traffic_lights(st.traffic_hwnd, st.last_fg, st.traffic_hover);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            let id = wparam.0;
            with_state(|st| {
                if id == TIMER_ANIM {
                    st.step_animations();
                } else if id == TIMER_EQ {
                    if st.cfg.notch_enabled && st.notch_spring.pos < 0.25 {
                        st.redraw_notch();
                    } else {
                        st.sync_eq_timer(false);
                    }
                } else if id == TIMER_SLOW {
                    if st.fullscreen_hidden {
                        return;
                    }
                    st.slow_tick_count = st.slow_tick_count.wrapping_add(1);
                    if st.slow_tick_count % 2 == 0 {
                        st.cc.refresh_media_async();
                    }
                    if st.slow_tick_count % 4 == 0 {
                        st.popover.refresh_tray_apps_async();
                    }
                    // Lightweight stat()-only wallpaper check (0.02ms) catches Slideshow/Spotlight/Photos
                    // in-place overwrites without any UI thread decode stall.
                    if st.gpu_engine.is_none() && st.slow_tick_count % 2 == 0 {
                        let cur_fp = backdrop::wallpaper_fingerprint();
                        if !cur_fp.path.is_empty() && cur_fp != st.wallpaper_fp {
                            st.wallpaper_fp = cur_fp;
                            st.spawn_wallpaper_refresh();
                        }
                    }
                    let playing = st.cc.live.lock().map(|g| g.media_playing).unwrap_or(false);
                    if (playing && st.media_fade_spring.pos < 0.99)
                        || (!playing && st.media_fade_spring.pos > 0.01)
                    {
                        st.ensure_anim();
                    }
                    st.sync_eq_timer(playing);
                    st.redraw_topbar();
                    if st.popover.is_open() {
                        st.redraw_popover();
                    }
                    let (mic, cam) = query_mic_camera_active();
                    let rec = st.dock_items.iter().any(|it| {
                        let m = it.exe_match.to_ascii_lowercase();
                        it.hwnd.is_some()
                            && (m == "obs64.exe" || m == "obs32.exe" || m == "screenclippinghost.exe")
                    });
                    let priv_changed = mic != st.mic_active || cam != st.cam_active || rec != st.rec_active;
                    st.mic_active = mic;
                    st.cam_active = cam;
                    st.rec_active = rec;

                    // Expire transient notification alert badge on collapsed Notch
                    if let Some((_, until)) = &st.notif_alert {
                        if Instant::now() >= *until {
                            st.notif_alert = None;
                            if st.notch_spring.pos < 0.25 && !st.anim_running {
                                st.redraw_notch();
                            }
                        }
                    }

                    // Poll notifications lightly every 3s to flash new alerts in minimized Notch
                    if st.slow_tick_count % 3 == 0 {
                        let feed = query_windows_notifications(&st.local_events);
                        if let Some(top) = feed.items.first() {
                            let sig = format!("{}:{}", top.app, top.text);
                            if !st.last_notif_sig.is_empty() && sig != st.last_notif_sig {
                                st.notif_alert = Some((
                                    top.app.clone(),
                                    Instant::now() + std::time::Duration::from_secs(6),
                                ));
                                st.sync_eq_timer(playing);
                                if st.notch_spring.pos < 0.25 && !st.anim_running {
                                    st.redraw_notch();
                                }
                            }
                            st.last_notif_sig = sig;
                        }
                        st.notifs = feed;
                        if matches!(st.popover.kind, TopPopoverKind::Notifications) {
                            st.popover.set_notifs(&st.notifs);
                        }
                    }

                    // Auto-pop Notch when a mobile LAN upload arrives or progresses!
                    let lan_snap = st.lan.state.lock().ok().map(|lan| {
                        (
                            lan.event_seq,
                            lan.last_received.clone(),
                            lan.active_transfer.is_some(),
                        )
                    });
                    let mut lan_changed = false;
                    if let Some((ev_seq, last_recv, has_active)) = lan_snap {
                        if ev_seq != st.last_lan_seq || has_active {
                            st.last_lan_seq = ev_seq;
                            lan_changed = true;
                            if last_recv != st.last_lan_received {
                                if let Some(ref fname) = last_recv {
                                    st.local_events.push(format!(
                                        "Received '{}' in Downloads\\MacyDrop",
                                        fname
                                    ));
                                    st.notifs = query_windows_notifications(&st.local_events);
                                }
                                st.last_lan_received = last_recv;
                            }
                            if has_active {
                                st.notch_tab = NotchTab::Drop;
                                st.notch_hovered = true;
                                st.ensure_anim();
                            }
                        }
                    }

                    if st.cc.visible || st.notch_spring.pos > 0.3 {
                        st.cc.refresh_media_async();
                        if st.notch_tab == NotchTab::Utils {
                            st.clipboard_peek = peek_clipboard_text();
                        } else if st.notch_tab == NotchTab::Notifs {
                            st.notifs = query_windows_notifications(&st.local_events);
                        }
                        if st.cc.visible {
                            st.redraw_cc_if_open();
                        }
                        if st.notch_spring.pos > 0.3 && !st.anim_running {
                            st.redraw_notch();
                        }
                    } else if (priv_changed || lan_changed) && !st.anim_running {
                        st.redraw_notch();
                    }
                } else if id == TIMER_REREG {
                    let _ = KillTimer(hwnd, TIMER_REREG);
                    if !st.fullscreen_hidden {
                        st.reregister_appbars();
                    }
                } else if id == TIMER_FAST {
                    let own = st.own_hwnds();
                    let is_fs = is_fullscreen_active(&own);
                    if is_fs {
                        st.enter_fullscreen_hide();
                        return;
                    } else if st.fullscreen_hidden {
                        st.exit_fullscreen_restore();
                    }
                    // Fast ~450ms SMTC media polling (guarded by AtomicBool) so Notch never feels delayed!
                    st.fast_tick_count = st.fast_tick_count.wrapping_add(1);
                    if st.fast_tick_count % 3 == 0 {
                        st.cc.refresh_media_async();
                    }
                    let msig = st.cc.media_signature();
                    if msig != st.last_media_sig {
                        st.last_media_sig = msig;
                        let playing = st.cc.live.lock().map(|g| g.media_playing).unwrap_or(false);
                        st.sync_eq_timer(playing);
                        st.ensure_anim();
                        if st.cfg.notch_enabled && !st.anim_running {
                            st.redraw_notch();
                        }
                        if st.cc.visible {
                            st.redraw_cc_if_open();
                        }
                    }
                    // Instant real-time sync for Control Center & Popovers when Windows state changes!
                    if st.cc.visible {
                        let csig = st.cc.live_sig();
                        if csig != st.last_cc_sig {
                            st.last_cc_sig = csig;
                            st.redraw_cc_if_open();
                        }
                    }
                    if st.popover.is_open() {
                        let psig = st.popover.data_sig();
                        let csig = st.cc.live_sig();
                        if psig != st.last_pop_sig || csig != st.last_cc_sig {
                            st.last_pop_sig = psig;
                            st.last_cc_sig = csig;
                            st.redraw_popover();
                        }
                    }
                    if st.cfg.hide_taskbar && st.cfg.active_mode {
                        enforce_taskbar_hidden();
                    }
                    let fg = get_foreground();
                    let mut topbar_needs_redraw = false;
                    if is_valid_foreground(fg, &own) {
                        st.last_fg = fg;
                        let name = friendly_app_name(fg);
                        let exe = get_hwnd_exe_full(fg)
                            .and_then(|p| p.rsplit('\\').next().map(|s| s.to_lowercase()))
                            .unwrap_or_default();
                        if name != st.active_app || exe != st.active_exe {
                            st.active_app = name;
                            st.active_exe = exe;
                            topbar_needs_redraw = true;
                        }
                    } else {
                        let fg_is_own = !fg.0.is_null() && own.iter().any(|h| h.0 == fg.0);
                        let last_still_valid = is_valid_foreground(st.last_fg, &own);
                        // Switch cleanly to "Desktop" when user focuses Desktop/Shell OR when last app was closed/minimized!
                        if (!fg_is_own && is_desktop_or_shell_hwnd(fg)) || !last_still_valid {
                            if !st.last_fg.0.is_null()
                                || st.active_app != "Desktop"
                                || !st.active_exe.is_empty()
                            {
                                st.last_fg = HWND::default();
                                st.active_app = "Desktop".to_string();
                                st.active_exe.clear();
                                topbar_needs_redraw = true;
                            }
                        }
                    }
                    // Always sync active keyboard layout every 150ms (works on apps AND Desktop AND Win+Space!)
                    let new_lang = read_input_lang(st.last_fg);
                    if new_lang != st.input_lang {
                        st.input_lang = new_lang;
                        topbar_needs_redraw = true;
                        if st.kb.visible {
                            st.redraw_keyboard();
                        }
                        if matches!(st.popover.kind, TopPopoverKind::InputLang { .. }) {
                            st.popover.refresh_input_langs_sync(st.last_fg, st.kb.visible);
                            st.redraw_popover();
                        }
                    }
                    if topbar_needs_redraw {
                        st.redraw_topbar();
                    }
                    if st.kb.visible && st.kb.clear_press_if_expired() {
                        st.redraw_keyboard();
                    }
                    let count_changed = refresh_running_windows(
                        &mut st.dock_items,
                        &own,
                        &mut st.dock_icon_cache,
                    );
                    if count_changed && st.cfg.dock_enabled {
                        st.dock_springs
                            .resize(st.dock_items.len(), Spring::new(0.0, 28.0, 0.82));
                        st.redraw_dock_now();
                    }
                    st.update_traffic_overlay();

                    let mut pt = POINT::default();
                    if GetCursorPos(&mut pt).is_ok() {
                        let sw = screen_width();
                        // Clear Top Bar hover pill when pointer leaves the top bar
                        if st.topbar_hover != TopBarAction::None && pt.y > st.top_bar_h() {
                            st.topbar_hover = TopBarAction::None;
                            st.redraw_topbar();
                            st.hide_tray_tooltip();
                        }

                        // Belt-and-suspenders hover recovery & Z-order guard for collapsed Notch!
                        if st.cfg.notch_enabled && !st.cc.visible && !st.glass.is_visible() {
                            if pt.y <= st.top_bar_h() + 4 {
                                st.raise_notch_topmost();
                            }
                            if st.cfg.notch_auto_expand
                                && !st.notch_hovered
                                && pt.y >= 0
                                && pt.y <= 30
                                && (pt.x - sw / 2).abs() <= (NOTCH_COLLAPSED_W as i32 / 2 + 6)
                            {
                                st.notch_hovered = true;
                                st.raise_notch_topmost();
                                st.cc.refresh_media_async();
                                st.clipboard_peek = peek_clipboard_text();
                                let (mic, cam) = query_mic_camera_active();
                                st.mic_active = mic;
                                st.cam_active = cam;
                                st.ensure_anim();
                            }
                        }

                        if st.cfg.notch_enabled && st.notch_hovered && !st.notch_pinned {
                            let (bw, bh) = notch_body_dims(st.notch_spring.pos);
                            let half_w = (bw * 0.5).ceil() as i32 + 20;
                            let cx = sw / 2;
                            if pt.x < cx - half_w
                                || pt.x > cx + half_w
                                || pt.y > bh.ceil() as i32 + 20
                            {
                                st.notch_hovered = false;
                                st.notch_hit_hover = NotchHit::None;
                                st.ensure_anim();
                            }
                        }

                        if st.cfg.dock_enabled {
                            if st.dock_hover >= 0 {
                                let mut rc = RECT::default();
                                if GetWindowRect(st.dock_hwnd, &mut rc).is_ok()
                                    && (pt.x < rc.left
                                        || pt.x > rc.right
                                        || pt.y < rc.top + DOCK_TOP_PAD - 8
                                        || pt.y > rc.bottom)
                                {
                                    st.dock_hover = -1;
                                    st.ensure_anim();
                                }
                            }
                            if st.cfg.dock_auto_hide {
                                let sh = screen_height();
                                let want_reveal =
                                    pt.y >= sh - 4 || (st.dock_reveal && pt.y >= sh - 92);
                                if want_reveal != st.dock_reveal {
                                    st.dock_reveal = want_reveal;
                                    st.ensure_anim();
                                }
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let ev = lparam.0 as u32;
            if ev == WM_LBUTTONUP {
                with_state(|st| st.open_frosted_settings());
            } else if ev == WM_RBUTTONUP {
                with_state(|st| show_windows_tray_fallback_menu(hwnd, &st.cfg));
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            with_state(|st| match cmd {
                ID_TRAY_SETTINGS => st.open_frosted_settings(),
                ID_TRAY_CONTROL => st.toggle_control_center(),
                ID_TRAY_TOGGLE_MAC_MODE => st.toggle_mode_hotkey(),
                ID_TRAY_RESTORE_DEFAULT => st.restore_all_default(),
                ID_TRAY_EXIT => {
                    st.cleanup_and_exit();
                    PostQuitMessage(0);
                }
                _ => {}
            });
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with_state(|st| {
                st.spawn_wallpaper_refresh();
                st.sync_all();
            });
            LRESULT(0)
        }
        0x001A /* WM_SETTINGCHANGE */ => {
            let spi = wparam.0 as u32;
            with_state(|st| {
                let cur_fp = backdrop::wallpaper_fingerprint();
                if spi == 0x0014 /* SPI_SETDESKWALLPAPER */
                    || (!cur_fp.path.is_empty() && cur_fp != st.wallpaper_fp)
                {
                    st.wallpaper_fp = cur_fp;
                    st.spawn_wallpaper_refresh();
                }
            });
            LRESULT(0)
        }
        WM_WALLPAPER_READY => {
            with_state(|st| {
                let ready = st.wallpaper_pending.lock().ok().and_then(|mut s| s.take());
                if let Some((raw, bg)) = ready {
                    st.wallpaper_fp = raw.fp.clone();
                    st.wallpaper_dock_backdrop = Some(BackdropBuffer::from_raw_dock_crystal(&raw, st.cfg.glass_tint));
                    st.wallpaper_raw = Some(raw);
                    st.wallpaper_backdrop = Some(bg);
                    st.redraw_dock_now();
                    st.redraw_cc_if_open();
                    if st.glass.is_visible() {
                        st.redraw_glass();
                    }
                }
            });
            LRESULT(0)
        }
        appbar::WM_APPBAR_CALLBACK => {
            // ABN_POSCHANGED (1) / ABN_STATECHANGE (0): taskbar or another AppBar moved.
            let code = wparam.0 as u32;
            if code == 0 || code == 1 {
                with_state(|st| {
                    if st.last_rereg.elapsed().as_millis() > 400 {
                        let _ = SetTimer(st.top_hwnd, TIMER_REREG, 60, None);
                    }
                });
            }
            LRESULT(0)
        }
        WM_ENDSESSION | WM_DESTROY => {
            with_state(|st| st.cleanup_and_exit());
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_overlay_window(
    hinst: windows::Win32::Foundation::HINSTANCE,
    class_name: PCWSTR,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    no_activate: bool,
) -> HWND {
    let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
    if no_activate {
        ex |= WS_EX_NOACTIVATE;
    }
    unsafe {
        CreateWindowExW(
            ex,
            class_name,
            w!("MacyShell"),
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None,
            hinst,
            None,
        )
        .unwrap_or_default()
    }
}

fn create_gpu_overlay_window(
    hinst: windows::Win32::Foundation::HINSTANCE,
    class_name: PCWSTR,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    no_activate: bool,
) -> HWND {
    let mut ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
    if no_activate {
        ex |= WS_EX_NOACTIVATE;
    }
    unsafe {
        CreateWindowExW(
            ex,
            class_name,
            w!("MacyShell"),
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None,
            hinst,
            None,
        )
        .unwrap_or_default()
    }
}

fn main() {
    std::panic::set_hook(Box::new(|_| {
        let mut snap = load_snapshot();
        restore_registry_defaults(&mut snap);
        set_taskbar_visible(true);
    }));

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = SetConsoleCtrlHandler(Some(console_ctrl_handler), true);

        let _mutex = CreateMutexW(None, false, w!("Local\\MacyShell_SingleInstance_Mutex"));
        if windows::Win32::Foundation::GetLastError().0 == 183 {
            return;
        }

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("MacyShellOverlayClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let mut cfg = load_config();
        cfg.start_with_windows = is_startup_enabled();
        let mut snap = load_snapshot();
        ensure_snapshot(&mut snap);

        if !cfg.active_mode && !cfg.topbar_enabled && !cfg.dock_enabled {
            cfg.active_mode = true;
            cfg.topbar_enabled = true;
            cfg.notch_enabled = true;
            cfg.dock_enabled = true;
            cfg.hide_taskbar = true;
            save_config(&cfg);
        }

        if cfg.dock_icon_size < 38 || cfg.dock_icon_size > 54 {
            cfg.dock_icon_size = 44;
        }

        let sw = screen_width();
        let sh = screen_height();
        let bar_h = TOPBAR_BASE_H;

        let top_hwnd = create_overlay_window(hinst.into(), class_name, 0, 0, sw, bar_h, true);
        let init_nw = NOTCH_FIXED_WIN_W;
        let init_nh = NOTCH_FIXED_WIN_H;
        let notch_hwnd = create_overlay_window(
            hinst.into(),
            class_name,
            (sw - init_nw) / 2,
            0,
            init_nw,
            init_nh,
            true,
        );
        // Enable drag-and-drop file sharing directly onto the Aya Notch!
        DragAcceptFiles(notch_hwnd, true);

        let gpu_engine = GpuGlassEngine::new(cfg.glass_tint, cfg.dark_mode).ok();
        let make_glass_hwnd = |x: i32, y: i32, w: i32, h: i32, no_act: bool| -> HWND {
            if gpu_engine.is_some() {
                create_gpu_overlay_window(hinst.into(), class_name, x, y, w, h, no_act)
            } else {
                create_overlay_window(hinst.into(), class_name, x, y, w, h, no_act)
            }
        };

        let traffic_hwnd =
            create_overlay_window(hinst.into(), class_name, 12, 8, TRAFFIC_W, TRAFFIC_H, true);
        let (cc_x, cc_y) = clamped_popover_pos(top_hwnd, bar_h, 1.0);
        let ctrl_hwnd = make_glass_hwnd(cc_x, cc_y, CC_W, CC_H, false);
        let menu_hwnd = make_glass_hwnd(
            (sw - SETTINGS_W) / 2,
            (sh - SETTINGS_H) / 2,
            SETTINGS_W,
            SETTINGS_H,
            false,
        );
        let popover_hwnd = make_glass_hwnd(sw - 320, bar_h + 6, 276, 300, false);
        let tray_tip_hwnd =
            create_overlay_window(hinst.into(), class_name, sw - 400, bar_h + 5, 110, 24, true);
        let spot_hwnd = make_glass_hwnd(
            (sw - SPOT_W) / 2,
            (sh as f32 * 0.22) as i32,
            SPOT_W,
            360,
            false,
        );
        let kb_hwnd = make_glass_hwnd(
            (sw - KB_W) / 2,
            sh - KB_H - 92,
            KB_W,
            KB_H,
            true,
        );

        let temp_own = [
            top_hwnd,
            notch_hwnd,
            HWND::default(),
            traffic_hwnd,
            ctrl_hwnd,
            menu_hwnd,
            popover_hwnd,
            tray_tip_hwnd,
            spot_hwnd,
            kb_hwnd,
        ];
        let dock_items = build_dock_items(&cfg, &temp_own);
        let eff_icon_sz = effective_icon_size(&dock_items, cfg.dock_icon_size, sw);
        let dock_w = dock_total_width(&dock_items, eff_icon_sz) + 64;
        let dock_pill_h = dock_pill_height(eff_icon_sz);
        let dock_h_win = dock_pill_h + DOCK_TOP_PAD + 8;
        let dock_hwnd = make_glass_hwnd(
            (sw - dock_w) / 2,
            sh - (dock_pill_h + DOCK_TOP_PAD + DOCK_BOTTOM_MARGIN),
            dock_w,
            dock_h_win,
            true,
        );
        let (gpu_dock, gpu_cc, gpu_menu, gpu_popover, gpu_spot, gpu_kb) =
            if let Some(ref eng) = gpu_engine {
                (
                    eng.create_window(dock_hwnd, GpuGlassPreset::Dock, dock_w, dock_h_win).ok(),
                    eng.create_window(ctrl_hwnd, GpuGlassPreset::ControlCenter, CC_W, CC_H).ok(),
                    eng.create_window(menu_hwnd, GpuGlassPreset::Popover, SETTINGS_W, SETTINGS_H).ok(),
                    eng.create_window(popover_hwnd, GpuGlassPreset::Popover, 276, 300).ok(),
                    eng.create_window(spot_hwnd, GpuGlassPreset::Popover, SPOT_W, 360).ok(),
                    eng.create_window(kb_hwnd, GpuGlassPreset::Popover, KB_W, KB_H).ok(),
                )
            } else {
                (None, None, None, None, None, None)
            };
        let dock_springs = vec![Spring::new(0.0, 28.0, 0.82); dock_items.len()];

        let top_bar = make_top_bar(top_hwnd, bar_h);
        let init_dock_res = if cfg.dock_auto_hide {
            0
        } else {
            dock_pill_h + DOCK_BOTTOM_MARGIN + DOCK_WINDOW_GAP
        };
        let bottom_bar = make_bottom_bar(dock_hwnd, init_dock_res);

        add_tray_icon(top_hwnd);
        let _ = RegisterHotKey(
            top_hwnd,
            HK_TOGGLE_MODE,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            0x4D,
        );
        let _ = RegisterHotKey(
            top_hwnd,
            HK_TOGGLE_TRAFFIC,
            MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            0x54,
        );

        let cc = ControlCenterState::new();
        let (init_wifi, init_bt) = cc
            .live
            .lock()
            .map(|g| (g.wifi_connected, g.bluetooth_on))
            .unwrap_or((true, true));
        let popover = TopPopoverState::new(init_wifi, init_bt);
        let lan = LanShareHandle::start();
        let glass = GlassOverlayState::new(&cfg);
        let notifs = query_windows_notifications(&[]);
        let (mic_active, cam_active) = query_mic_camera_active();
        let (wallpaper_raw, wallpaper_backdrop, wallpaper_dock_backdrop, wallpaper_fp) =
            if gpu_engine.is_some() {
                // Zero full-screen wallpaper bitmaps in RAM! GPU HostBackdropBrush reads live desktop directly.
                (None, None, None, WallpaperFingerprint::default())
            } else {
                match BackdropBuffer::decode_wallpaper_raw(sw, sh) {
                    Some(raw) => {
                        let fp = raw.fp.clone();
                        let bg = BackdropBuffer::from_raw_tinted(&raw, cfg.glass_tint);
                        let dock_bg = BackdropBuffer::from_raw_dock_crystal(&raw, cfg.glass_tint);
                        (Some(raw), Some(bg), Some(dock_bg), fp)
                    }
                    None => (None, None, None, WallpaperFingerprint::default()),
                }
            };
        let wallpaper_pending = Arc::new(Mutex::new(None));
        let wallpaper_busy = Arc::new(AtomicBool::new(false));

        let mut app = AppState {
            cfg,
            snap,
            top_hwnd,
            notch_hwnd,
            dock_hwnd,
            traffic_hwnd,
            ctrl_hwnd,
            menu_hwnd,
            popover_hwnd,
            tray_tip_hwnd,
            spot_hwnd,
            kb_hwnd,
            top_bar: Some(top_bar),
            bottom_bar: Some(bottom_bar),
            dock_items,
            dock_icon_cache: HashMap::new(),
            dock_hover: -1,
            dock_context_idx: -1,
            tray_context_idx: -1,
            dock_springs,
            dock_hide_spring: Spring::new(0.0, 20.0, 0.88),
            dock_reveal: true,
            notch_spring: Spring::new(0.0, 19.5, 0.78),
            media_fade_spring: Spring::new(0.0, 18.0, 0.95),
            notch_canvas: canvas::Canvas::new(NOTCH_FIXED_WIN_W, NOTCH_FIXED_WIN_H),
            notch_hovered: false,
            notch_pinned: false,
            notch_tab: NotchTab::Media,
            notch_hit_hover: NotchHit::None,
            notifs,
            local_events: Vec::new(),
            lan,
            last_lan_seq: 0,
            last_lan_received: None,
            stopwatch_start: None,
            stopwatch_accum: 0,
            clipboard_peek: peek_clipboard_text(),
            mic_active,
            cam_active,
            rec_active: false,
            notif_alert: None,
            last_notif_sig: String::new(),
            traffic_hover: -1,
            cc,
            cc_spring: Spring::new(0.0, 24.0, 0.92),
            cc_cached: None,
            cc_dirty: true,
            cc_win_visible: false,
            cc_last_closed: Instant::now() - std::time::Duration::from_secs(5),
            glass,
            glass_spring: Spring::new(0.0, 26.0, 0.90),
            menu_cached: None,
            menu_dirty: false,
            menu_win_visible: false,
            menu_last_closed: Instant::now() - std::time::Duration::from_secs(5),
            menu_last_action: TopBarAction::None,
            settings_was_open_before_fs: false,
            popover,
            popover_spring: Spring::new(0.0, 26.0, 0.90),
            popover_cached: None,
            popover_dirty: false,
            popover_win_visible: false,
            popover_backdrop: None,
            popover_last_closed: Instant::now() - std::time::Duration::from_secs(5),
            popover_last_kind: TopPopoverKind::None,
            spot: SpotlightState::new(),
            spot_spring: Spring::new(0.0, 28.0, 0.90),
            spot_win_visible: false,
            kb: VirtualKeyboardState::new(),
            kb_spring: Spring::new(0.0, 26.0, 0.88),
            kb_win_visible: false,
            input_lang: read_input_lang(HWND::default()),
            tray_expanded: false,
            fullscreen_hidden: false,
            fs_hide_spring: Spring::new(0.0, 18.0, 0.90),
            fs_windows_hidden: false,
            wallpaper_backdrop,
            wallpaper_dock_backdrop,
            wallpaper_raw,
            wallpaper_fp,
            wallpaper_pending,
            wallpaper_busy,
            gpu_engine,
            gpu_dock,
            gpu_cc,
            gpu_menu,
            gpu_popover,
            gpu_spot,
            gpu_kb,
            cc_backdrop: None,
            menu_backdrop: None,
            last_menu_cap: Instant::now() - std::time::Duration::from_secs(5),
            topbar_hover: TopBarAction::None,
            topbar_active: TopBarAction::None,
            eq_timer_running: false,
            start_instant: Instant::now(),
            slow_tick_count: 0,
            fast_tick_count: 0,
            last_media_sig: String::new(),
            last_cc_sig: String::new(),
            last_pop_sig: String::new(),
            cleaned_up: false,
            last_fg: HWND::default(),
            active_app: "Desktop".to_string(),
            active_exe: String::new(),
            anim_running: false,
            last_anim: Instant::now(),
            last_rereg: Instant::now(),
            dpi: dpi_scale(top_hwnd),
        };
        app.sync_all();

        STATE.with(|cell| {
            *cell.borrow_mut() = Some(app);
        });

        let _ = SetTimer(top_hwnd, TIMER_SLOW, 1000, None);
        let _ = SetTimer(top_hwnd, TIMER_FAST, 150, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        with_state(|st| st.cleanup_and_exit());
        set_taskbar_visible(true);
    }
}
