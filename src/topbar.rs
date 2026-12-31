use crate::backdrop::BackdropBuffer;
use crate::canvas::{Canvas, Rgba};
use crate::state::Config;
use crate::theme::Theme;
use crate::topbar_popovers::{read_battery_details, TopPopoverKind, TrayAppInfo, TrayGlyphKind};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::SystemInformation::{
    GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_MEDIA_PLAY_PAUSE,
};

pub const TOPBAR_BASE_H: i32 = 28;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TopBarAction {
    None,
    OpenMacyMenu,
    OpenAppMenu(i32),
    OpenFileMenu(i32),
    OpenEditMenu(i32),
    OpenViewMenu(i32),
    OpenGoMenu(i32),
    OpenWindowMenu(i32),
    OpenHelpMenu(i32),
    OpenTrayApp(usize),
    ToggleTrayExpand,
    OpenTrayGrid(i32),
    OpenWifi(i32),
    OpenBluetooth(i32),
    OpenSound(i32),
    ToggleMediaPlay,
    OpenPower(i32),
    OpenInputLang(i32),
    OpenSearch,
    OpenControls,
    OpenPowerMenu(i32),
    OpenClock,
}

#[derive(Clone, Copy)]
pub struct TopBarLive {
    pub wifi_on: bool,
    pub bt_on: bool,
    pub sound_muted: bool,
    pub media_playing: bool,
    pub tray_expanded: bool,
    pub active_popover: TopPopoverKind,
    pub input_lang: [u8; 2],
    pub search_open: bool,
    pub keyboard_open: bool,
    pub notif_count: usize,
}

impl Default for TopBarLive {
    fn default() -> Self {
        Self {
            wifi_on: true,
            bt_on: true,
            sound_muted: false,
            media_playing: false,
            tray_expanded: false,
            active_popover: TopPopoverKind::None,
            input_lang: *b"EN",
            search_open: false,
            keyboard_open: false,
            notif_count: 0,
        }
    }
}

/// Reads the TRUE active keyboard layout `HKL` using `GetGUIThreadInfo(0)` (catches UWP, Chromium,
/// Electron, child focus controls, and Desktop!) with fallback to `target_fg` / foreground window.
pub fn active_input_hkl(target_fg: HWND) -> isize {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
    };
    unsafe {
        let mut gti = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(0, &mut gti).is_ok() {
            let focus_hw = if !gti.hwndFocus.0.is_null() {
                gti.hwndFocus
            } else {
                gti.hwndActive
            };
            if !focus_hw.0.is_null() {
                let tid = GetWindowThreadProcessId(focus_hw, None);
                if tid != 0 {
                    let hkl = GetKeyboardLayout(tid);
                    if !hkl.0.is_null() {
                        return hkl.0 as isize;
                    }
                }
            }
        }
        let fg = if !target_fg.0.is_null() {
            target_fg
        } else {
            GetForegroundWindow()
        };
        let tid = if fg.0.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, None)
        };
        GetKeyboardLayout(tid).0 as isize
    }
}

pub fn hkl_lang_code(hkl: isize) -> [u8; 2] {
    const LOCALE_SISO639LANGNAME: u32 = 0x0059;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocaleInfoW(locale: u32, lctype: u32, lp_lc_data: *mut u16, cch_data: i32) -> i32;
    }
    let lang_id = (hkl as usize & 0xFFFF) as u32;
    if lang_id == 0 {
        return *b"EN";
    }
    unsafe {
        let mut buf = [0u16; 8];
        let len = GetLocaleInfoW(lang_id, LOCALE_SISO639LANGNAME, buf.as_mut_ptr(), buf.len() as i32);
        if len >= 2 {
            let b0 = (buf[0] as u8).to_ascii_uppercase();
            let b1 = (buf[1] as u8).to_ascii_uppercase();
            if b0.is_ascii_alphabetic() && b1.is_ascii_alphabetic() {
                return [b0, b1];
            }
        }
        *b"EN"
    }
}

/// Instant 0ms Win32 read of active foreground thread's keyboard layout language (`EN`, `ID`, etc.).
pub fn read_input_lang(target_fg: HWND) -> [u8; 2] {
    hkl_lang_code(active_input_hkl(target_fg))
}

pub struct SysStats {
    pub mac_datetime: String,
    pub ram_pct: u32,
    pub battery_pct: u8,
    pub charging: bool,
}

pub fn read_sys_stats() -> SysStats {
    unsafe {
        let st = GetLocalTime();
        let wday = match st.wDayOfWeek {
            0 => "Sun",
            1 => "Mon",
            2 => "Tue",
            3 => "Wed",
            4 => "Thu",
            5 => "Fri",
            _ => "Sat",
        };
        let mon = match st.wMonth {
            1 => "Jan",
            2 => "Feb",
            3 => "Mar",
            4 => "Apr",
            5 => "May",
            6 => "Jun",
            7 => "Jul",
            8 => "Aug",
            9 => "Sep",
            10 => "Oct",
            11 => "Nov",
            _ => "Dec",
        };
        let mac_datetime = format!(
            "{} {:02} {}  {:02}:{:02}",
            wday, st.wDay, mon, st.wHour, st.wMinute
        );

        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let ram_pct = if GlobalMemoryStatusEx(&mut mem).is_ok() {
            mem.dwMemoryLoad
        } else {
            0
        };

        let bat = read_battery_details();

        SysStats {
            mac_datetime,
            ram_pct,
            battery_pct: bat.pct,
            charging: bat.charging,
        }
    }
}

pub fn send_media_key(vk: u8) {
    unsafe {
        keybd_event(vk, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
    }
}

pub fn media_play_pause() {
    send_media_key(VK_MEDIA_PLAY_PAUSE.0 as u8);
}

fn app_name_width(app_label: &str) -> i32 {
    (app_label.chars().count().min(18) as i32 * 7 + 18).max(56)
}

const MENU_ITEMS: [(&str, i32); 6] = [
    ("File", 34),
    ("Edit", 34),
    ("View", 40),
    ("Go", 30),
    ("Window", 58),
    ("Help", 40),
];

pub fn normalize_top_app_label(active_app: &str) -> &str {
    if active_app.is_empty() {
        "Desktop"
    } else if active_app == "File Explorer" {
        "Libraries"
    } else {
        active_app
    }
}

#[derive(Clone, Copy)]
struct RightSlot {
    x: i32,
    w: i32,
    action: TopBarAction,
}

/// Full macOS 27 Golden Gate right status strip matching user reference:
/// `[Tray Apps...]  «/»  [Wi-Fi]  [Bluetooth]  [Sound]  [(▶)/(⏸)]  [XX% Battery+⚡]  [Search]  [Control Center]  [Tue 29 Dec  22:34]`
fn right_slots(
    screen_w: i32,
    media_playing: bool,
    tray_expanded: bool,
    tray_count: usize,
) -> Vec<RightSlot> {
    let mut rx = screen_w - 8;
    let mut slots = Vec::with_capacity(10 + tray_count);
    let mut push = |w: i32, act_fn: fn(i32) -> TopBarAction| {
        rx -= w;
        let cx = rx + w / 2;
        slots.push(RightSlot {
            x: rx,
            w,
            action: act_fn(cx),
        });
        rx -= 2;
    };

    push(132, |_| TopBarAction::OpenClock);
    push(24, TopBarAction::OpenPowerMenu);
    push(26, |_| TopBarAction::OpenControls);
    push(24, |_| TopBarAction::OpenSearch);
    push(26, TopBarAction::OpenInputLang);
    push(58, TopBarAction::OpenPower);
    if media_playing {
        push(24, |_| TopBarAction::ToggleMediaPlay);
    }
    push(24, TopBarAction::OpenSound);
    push(22, TopBarAction::OpenBluetooth);
    push(24, TopBarAction::OpenWifi);
    push(24, TopBarAction::OpenTrayGrid);

    if tray_expanded {
        for i in (0..tray_count.min(5)).rev() {
            rx -= 24;
            slots.push(RightSlot {
                x: rx,
                w: 22,
                action: TopBarAction::OpenTrayApp(i),
            });
            rx -= 2;
        }
    }
    slots
}

/// Borderless, whisper-subtle Apple-style hover fill (ZERO outline/border stroke!).
fn draw_bar_hover(
    c: &mut Canvas,
    x: i32,
    w: i32,
    bar_h: i32,
    hovered: bool,
    active: bool,
    _dark_mode: bool,
    subtle: bool,
) {
    if !hovered && !active {
        return;
    }
    let y = 3.0;
    let h = (bar_h - 6).max(16) as f32;
    let r = 5.0;
    let col = if active {
        Rgba::new(255, 255, 255, 42)
    } else if subtle {
        Rgba::new(255, 255, 255, 16)
    } else {
        Rgba::new(255, 255, 255, 24)
    };
    c.fill_rounded_rect(x as f32, y, w as f32, h, r, col);
}

fn action_matches_same_kind(a: TopBarAction, b: TopBarAction) -> bool {
    match (a, b) {
        (TopBarAction::OpenTrayApp(i), TopBarAction::OpenTrayApp(j)) => i == j,
        _ => std::mem::discriminant(&a) == std::mem::discriminant(&b),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_topbar(
    hwnd: HWND,
    screen_w: i32,
    bar_h: i32,
    active_app: &str,
    active_exe: &str,
    cfg: &Config,
    cc_open: bool,
    hovered: TopBarAction,
    active_menu: TopBarAction,
    live: &TopBarLive,
    tray_apps: &[TrayAppInfo],
    _backdrop: Option<&BackdropBuffer>,
) {
    let stats = read_sys_stats();
    let theme = Theme::from_dark(cfg.dark_mode);
    let mut c = Canvas::new(screen_w, bar_h);

    // Pure seamless invisible top menu bar: alpha=1 (0.39%) is completely invisible
    // visually (ZERO dark tint strip, ZERO hairline) while guaranteeing 100% solid
    // click/hover hit-testing across empty gaps inside Wi-Fi, Battery, Sound, and text!
    c.clear(Rgba::new(0, 0, 0, 1));

    let mid_y = (bar_h as f32 * 0.5).round();
    let fg = theme.text_primary;
    let fg_muted = theme.text_secondary;
    let fg_dim = Rgba::new(236, 236, 240, 128);

    // --- Left: Minimalist Vector Cat Logo ---
    draw_bar_hover(
        &mut c,
        6,
        26,
        bar_h,
        hovered == TopBarAction::OpenMacyMenu,
        active_menu == TopBarAction::OpenMacyMenu,
        cfg.dark_mode,
        false,
    );
    c.draw_cat_logo(19.0, mid_y + 0.5, Rgba::new(0, 0, 0, 110));
    c.draw_cat_logo(19.0, mid_y - 0.1, fg);

    // --- Left: Bold Active App Name ---
    let app_label = normalize_top_app_label(active_app);
    let app_w = app_name_width(app_label);
    let app_x = 34;
    draw_bar_hover(
        &mut c,
        app_x,
        app_w,
        bar_h,
        matches!(hovered, TopBarAction::OpenAppMenu(_)),
        matches!(active_menu, TopBarAction::OpenAppMenu(_)),
        cfg.dark_mode,
        false,
    );
    if cfg.dark_mode {
        c.draw_text_shadow(app_label, app_x, 0, app_w, bar_h, 13, 2, 1, fg);
    } else {
        c.draw_text(app_label, app_x, 0, app_w, bar_h, 13, 2, 1, fg);
    }

    // --- Left: Context-Aware Menu Items (ONLY menus with real working actions!) ---
    let mut mx = app_x + app_w + 2;
    let visible_menus = crate::glass_menu::visible_topbar_menu_indices(active_app, active_exe);
    for &i in visible_menus {
        let (label, w) = MENU_ITEMS[i];
        let act = match i {
            0 => TopBarAction::OpenFileMenu(mx),
            1 => TopBarAction::OpenEditMenu(mx),
            2 => TopBarAction::OpenViewMenu(mx),
            3 => TopBarAction::OpenGoMenu(mx),
            4 => TopBarAction::OpenWindowMenu(mx),
            _ => TopBarAction::OpenHelpMenu(mx),
        };
        draw_bar_hover(
            &mut c,
            mx,
            w,
            bar_h,
            action_matches_same_kind(hovered, act),
            action_matches_same_kind(active_menu, act),
            cfg.dark_mode,
            false,
        );
        if cfg.dark_mode {
            c.draw_text_shadow(label, mx, 0, w, bar_h, 13, 1, 1, fg);
        } else {
            c.draw_text(label, mx, 0, w, bar_h, 13, 1, 1, fg);
        }
        mx += w + 2;
    }

    // --- Right: Complete Functional macOS 27 Status Strip + Background Tray Icons ---
    let slots = right_slots(screen_w, live.media_playing, live.tray_expanded, tray_apps.len());
    for slot in &slots {
        let is_hov = action_matches_same_kind(hovered, slot.action);
        match slot.action {
            TopBarAction::OpenClock => {
                let is_act = matches!(live.active_popover, TopPopoverKind::Notifications);
                draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, is_act, cfg.dark_mode, true);
                if cfg.dark_mode {
                    c.draw_text_shadow(&stats.mac_datetime, slot.x, 0, slot.w - 6, bar_h, 12, 1, 1, fg);
                } else {
                    c.draw_text(&stats.mac_datetime, slot.x, 0, slot.w - 6, bar_h, 12, 1, 1, fg);
                }
                if live.notif_count > 0 {
                    c.fill_circle((slot.x + slot.w - 5) as f32, mid_y, 2.7, theme.accent);
                }
            }
            TopBarAction::OpenPowerMenu(_) => {
                let is_act = matches!(live.active_popover, TopPopoverKind::PowerMenu { .. });
                draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, is_act, cfg.dark_mode, false);
                c.draw_power_icon(slot.x as f32 + slot.w as f32 * 0.5, mid_y, fg);
            }
            TopBarAction::OpenControls => {
                draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, cc_open, cfg.dark_mode, false);
                c.draw_control_center_icon_themed(
                    (slot.x + 5) as f32,
                    mid_y - 6.6,
                    fg,
                    if cfg.dark_mode {
                        Rgba::new(24, 28, 36, 220)
                    } else {
                        Rgba::new(244, 246, 250, 220)
                    },
                );
            }
            TopBarAction::OpenSearch => {
                draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, live.search_open, cfg.dark_mode, false);
                c.draw_search_icon_themed(slot.x as f32 + 11.0, mid_y, fg);
            }
            TopBarAction::OpenInputLang(_) => {
                let is_act = matches!(live.active_popover, TopPopoverKind::InputLang { .. })
                    || live.keyboard_open;
                draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, is_act, cfg.dark_mode, false);
                let lang = std::str::from_utf8(&live.input_lang).unwrap_or("EN");
                if cfg.dark_mode {
                    c.draw_text_shadow(lang, slot.x, 0, slot.w, bar_h, 12, 1, 1, fg);
                } else {
                    c.draw_text(lang, slot.x, 0, slot.w, bar_h, 12, 1, 1, fg);
                }
            }
            TopBarAction::OpenPower(_) => {
                let is_act = matches!(live.active_popover, TopPopoverKind::Battery { .. });
                draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, is_act, cfg.dark_mode, false);
                let bat_txt = format!("{}%", stats.battery_pct);
                if cfg.dark_mode {
                    c.draw_text_shadow(&bat_txt, slot.x - 1, 0, 30, bar_h, 11, 1, 2, fg_muted);
                } else {
                    c.draw_text(&bat_txt, slot.x - 1, 0, 30, bar_h, 11, 1, 2, fg_muted);
                }
                c.draw_battery_icon_themed(
                    slot.x as f32 + 33.0,
                    mid_y - 5.2,
                    stats.battery_pct,
                    stats.charging,
                    fg,
                    theme.success,
                    theme.danger,
                );
            }
            TopBarAction::ToggleMediaPlay => {
                if live.media_playing {
                    draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, false, cfg.dark_mode, false);
                    c.draw_play_circle_icon(slot.x as f32 + 12.0, mid_y, 6.2, true, fg);
                }
            }
            TopBarAction::OpenSound(_) => {
                let is_act = matches!(live.active_popover, TopPopoverKind::Sound { .. });
                draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, is_act, cfg.dark_mode, false);
                c.draw_volume_icon(
                    slot.x as f32 + 5.5,
                    mid_y - 5.7,
                    if live.sound_muted { fg_dim } else { fg },
                    !live.sound_muted,
                );
            }
            TopBarAction::OpenBluetooth(_) => {
                let is_act = matches!(live.active_popover, TopPopoverKind::Bluetooth { .. });
                draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, is_act, cfg.dark_mode, false);
                c.draw_bluetooth_icon_scaled(
                    slot.x as f32 + 11.0,
                    mid_y,
                    0.76,
                    if live.bt_on { fg } else { fg_dim },
                );
            }
            TopBarAction::OpenWifi(_) => {
                let is_act = matches!(live.active_popover, TopPopoverKind::Wifi { .. });
                draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, is_act, cfg.dark_mode, false);
                c.draw_wifi_icon_themed(
                    slot.x as f32 + 12.0,
                    mid_y + 4.8,
                    if live.wifi_on { fg } else { fg_dim },
                );
            }
            TopBarAction::OpenTrayGrid(_) => {
                let is_act = matches!(live.active_popover, TopPopoverKind::TrayGrid { .. });
                draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, is_act, cfg.dark_mode, false);
                c.draw_tray_grid_icon(slot.x as f32 + slot.w as f32 * 0.5, mid_y, fg_muted);
            }
            TopBarAction::ToggleTrayExpand => {
                draw_bar_hover(
                    &mut c,
                    slot.x,
                    slot.w,
                    bar_h,
                    is_hov,
                    live.tray_expanded,
                    cfg.dark_mode,
                    false,
                );
                c.draw_chevron_pair(slot.x as f32 + 11.0, mid_y, !live.tray_expanded, fg_muted);
            }
            TopBarAction::OpenTrayApp(idx) => {
                if let Some(app) = tray_apps.get(idx) {
                    draw_bar_hover(&mut c, slot.x, slot.w, bar_h, is_hov, false, cfg.dark_mode, false);
                    let cx = slot.x as f32 + 11.0;
                    match app.glyph {
                        TrayGlyphKind::Gamepad => c.draw_gamepad_glyph(cx, mid_y, fg_muted),
                        TrayGlyphKind::Discord => c.draw_tray_discord_glyph(cx, mid_y, fg_muted),
                        TrayGlyphKind::Chat => c.draw_tray_chat_glyph(cx, mid_y, fg_muted),
                        TrayGlyphKind::Cloud => c.draw_tray_cloud_glyph(cx, mid_y, fg_muted),
                        TrayGlyphKind::Plane => c.draw_tray_plane_glyph(cx, mid_y, fg_muted),
                        TrayGlyphKind::Music => c.draw_tray_music_glyph(cx, mid_y, fg_muted),
                        TrayGlyphKind::DockBar => c.draw_tray_dockbar_glyph(cx, mid_y, fg_muted),
                        TrayGlyphKind::Nvidia => c.draw_tray_nvidia_glyph(cx, mid_y, fg_muted),
                        TrayGlyphKind::Drop => c.draw_tray_drop_glyph(cx, mid_y, fg_muted),
                    }
                }
            }
            _ => {}
        }
    }

    c.present(hwnd, 0, 0);
}

pub fn tray_app_center_x(
    idx: usize,
    screen_w: i32,
    media_playing: bool,
    tray_expanded: bool,
    tray_count: usize,
) -> Option<i32> {
    if !tray_expanded {
        return None;
    }
    for slot in right_slots(screen_w, media_playing, tray_expanded, tray_count) {
        if slot.action == TopBarAction::OpenTrayApp(idx) {
            return Some(slot.x + slot.w / 2);
        }
    }
    None
}

pub fn hit_test_topbar(
    lx: i32,
    screen_w: i32,
    active_app: &str,
    active_exe: &str,
    media_playing: bool,
    tray_expanded: bool,
    tray_count: usize,
) -> TopBarAction {
    if (6..=32).contains(&lx) {
        return TopBarAction::OpenMacyMenu;
    }
    let app_label = normalize_top_app_label(active_app);
    let app_x = 34;
    let app_w = app_name_width(app_label);
    if lx >= app_x && lx <= app_x + app_w {
        return TopBarAction::OpenAppMenu(app_x);
    }
    let mut mx = app_x + app_w + 2;
    let visible_menus = crate::glass_menu::visible_topbar_menu_indices(active_app, active_exe);
    for &i in visible_menus {
        let (_, w) = MENU_ITEMS[i];
        if lx >= mx && lx <= mx + w {
            return match i {
                0 => TopBarAction::OpenFileMenu(mx),
                1 => TopBarAction::OpenEditMenu(mx),
                2 => TopBarAction::OpenViewMenu(mx),
                3 => TopBarAction::OpenGoMenu(mx),
                4 => TopBarAction::OpenWindowMenu(mx),
                _ => TopBarAction::OpenHelpMenu(mx),
            };
        }
        mx += w + 2;
    }

    for slot in right_slots(screen_w, media_playing, tray_expanded, tray_count) {
        if lx >= slot.x && lx <= slot.x + slot.w {
            return slot.action;
        }
    }
    TopBarAction::None
}
