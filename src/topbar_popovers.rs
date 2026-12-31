use crate::appbar::screen_width;
use crate::backdrop::BackdropBuffer;
use crate::canvas::{Canvas, Rgba};
use crate::control_center::{query_wifi_ssid, ControlCenterState};
use crate::state::Config;
use crate::theme::Theme;
use crate::tray::shell_open;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE,
    SW_SHOW,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TopPopoverKind {
    None,
    Wifi { anchor_x: i32 },
    Bluetooth { anchor_x: i32 },
    Sound { anchor_x: i32 },
    Battery { anchor_x: i32 },
    InputLang { anchor_x: i32 },
    TrayGrid { anchor_x: i32 },
    PowerMenu { anchor_x: i32 },
    Notifications,
}

impl TopPopoverKind {
    pub fn is_open(self) -> bool {
        !matches!(self, Self::None)
    }

    pub fn is_same_type(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PopoverHit {
    None,
    WifiToggle,
    WifiNetwork(usize),
    WifiOther,
    WifiSettings,
    BtToggle,
    BtDevice(usize),
    BtSettings,
    SoundMute,
    SoundSlider,
    SoundOutput(usize),
    SoundSettings,
    BatterySettings,
    NotifDismiss(usize),
    NotifClearAll,
    NotifCalendar,
    NotifOpenWin,
    NotifPrivacy,
    TrayItem(usize),
    TrayOpenWin,
    PowerLock,
    PowerSleep,
    PowerRestart,
    PowerShutdown,
    PowerSignOut,
    PowerRestoreWin,
    InputLangSelect(usize),
    InputLangKeyboard,
    InputLangSettings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrayGlyphKind {
    Gamepad,
    Discord,
    Chat,
    Cloud,
    Plane,
    Music,
    DockBar,
    Nvidia,
    Drop,
}

#[derive(Clone)]
pub struct TrayAppInfo {
    pub exe_key: String,
    pub label: String,
    pub glyph: TrayGlyphKind,
    pub cmd: String,
    pub args: String,
}

#[derive(Clone)]
pub struct WifiNetwork {
    pub ssid: String,
    pub secured: bool,
    pub connected: bool,
}

#[derive(Clone)]
pub struct BtDevice {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub pending: bool,
    pub kind: BtDeviceKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtDeviceKind {
    Audio,
    Controller,
    Other,
}

#[derive(Clone)]
pub struct AudioEndpoint {
    pub id: String,
    pub name: String,
    pub kind: AudioKind,
    pub active: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AudioKind {
    Display,
    Headphones,
    Speakers,
}

#[derive(Clone)]
pub struct NotifRow {
    pub id: u32,
    pub app: String,
    pub text: String,
}

#[derive(Clone)]
pub struct InputLangItem {
    pub hkl: isize,
    pub code: String,
    pub name: String,
    pub active: bool,
}

#[derive(Clone, Default)]
pub struct PopoverData {
    pub wifi_networks: Vec<WifiNetwork>,
    pub wifi_loaded: bool,
    pub input_langs: Vec<InputLangItem>,
    pub kb_visible: bool,
    pub bt_devices: Vec<BtDevice>,
    pub bt_loaded: bool,
    pub audio_outputs: Vec<AudioEndpoint>,
    pub audio_loaded: bool,
    pub tray_apps: Vec<TrayAppInfo>,
    pub notifs: Vec<NotifRow>,
    pub notifs_accessible: bool,
}

#[derive(Clone, Copy)]
pub struct BatteryDetails {
    pub pct: u8,
    pub charging: bool,
    pub ac_online: bool,
    pub life_secs: Option<u32>,
}

pub fn read_battery_details() -> BatteryDetails {
    unsafe {
        let mut pwr = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut pwr).is_ok() && pwr.BatteryLifePercent <= 100 {
            let ac_online = pwr.ACLineStatus == 1;
            let charging = ac_online && ((pwr.BatteryFlag & 8) != 0 || pwr.BatteryLifePercent < 100);
            let life_secs = if pwr.BatteryLifeTime != u32::MAX && pwr.BatteryLifeTime > 0 {
                Some(pwr.BatteryLifeTime)
            } else {
                None
            };
            BatteryDetails {
                pct: pwr.BatteryLifePercent,
                charging,
                ac_online,
                life_secs,
            }
        } else {
            BatteryDetails {
                pct: 100,
                charging: false,
                ac_online: true,
                life_secs: None,
            }
        }
    }
}

pub struct TopPopoverState {
    pub kind: TopPopoverKind,
    pub hovered: PopoverHit,
    pub power_confirm: Option<PopoverHit>,
    pub dragging_volume: bool,
    pub wifi_toggle_pos: f32,
    pub bt_toggle_pos: f32,
    pub open_t: f32,
    pub data: Arc<Mutex<PopoverData>>,
}

impl TopPopoverState {
    pub fn new(wifi_on: bool, bt_on: bool) -> Self {
        let s = Self {
            kind: TopPopoverKind::None,
            hovered: PopoverHit::None,
            power_confirm: None,
            dragging_volume: false,
            wifi_toggle_pos: if wifi_on { 1.0 } else { 0.0 },
            bt_toggle_pos: if bt_on { 1.0 } else { 0.0 },
            open_t: 0.0,
            data: Arc::new(Mutex::new(PopoverData::default())),
        };
        s.refresh_tray_apps_async();
        s
    }

    pub fn is_open(&self) -> bool {
        self.kind.is_open()
    }

    pub fn close(&mut self) {
        self.kind = TopPopoverKind::None;
        self.hovered = PopoverHit::None;
        self.power_confirm = None;
        self.dragging_volume = false;
        self.open_t = 0.0;
    }

    pub fn open(&mut self, kind: TopPopoverKind, cc: &ControlCenterState) {
        self.kind = kind;
        self.hovered = PopoverHit::None;
        self.power_confirm = None;
        self.dragging_volume = false;
        // Start fully opaque so raw unblurred background NEVER flickers through frame 1!
        self.open_t = 1.0;
        if let Ok(g) = cc.live.lock() {
            self.wifi_toggle_pos = if g.wifi_connected { 1.0 } else { 0.0 };
            self.bt_toggle_pos = if g.bluetooth_on { 1.0 } else { 0.0 };
        }
        match kind {
            TopPopoverKind::Wifi { .. } => self.refresh_wifi_async(),
            TopPopoverKind::Bluetooth { .. } => self.refresh_bt_async(),
            TopPopoverKind::TrayGrid { .. } => self.refresh_tray_apps_async(),
            TopPopoverKind::Sound { .. } => {
                cc.refresh_volume_sync();
                // Instant (<1ms) COM read right on open — no "Loading audio outputs..." flash!
                let outs = query_audio_outputs();
                if let Ok(mut d) = self.data.lock() {
                    d.audio_outputs = outs;
                    d.audio_loaded = true;
                }
            }
            TopPopoverKind::Battery { .. }
            | TopPopoverKind::InputLang { .. }
            | TopPopoverKind::PowerMenu { .. }
            | TopPopoverKind::Notifications
            | TopPopoverKind::None => {}
        }
    }

    pub fn refresh_input_langs_sync(&self, target_fg: HWND, kb_visible: bool) {
        let langs = query_input_languages(target_fg);
        if let Ok(mut d) = self.data.lock() {
            d.input_langs = langs;
            d.kb_visible = kb_visible;
        }
    }

    pub fn input_lang_hkl_at(&self, idx: usize) -> Option<isize> {
        self.data
            .lock()
            .ok()
            .and_then(|d| d.input_langs.get(idx).map(|l| l.hkl))
    }

    pub fn set_notifs(&self, feed: &crate::notch::NotifFeed) {
        if let Ok(mut d) = self.data.lock() {
            d.notifs_accessible = feed.access_note.is_none();
            d.notifs = feed
                .items
                .iter()
                .take(4)
                .map(|it| {
                    let text_clean: String = it
                        .text
                        .chars()
                        .filter(|&ch| ch.is_ascii() || ('\u{00C0}'..='\u{024F}').contains(&ch) || matches!(ch, '·' | '—' | '–' | '•' | '…' | '’' | '‘' | '“' | '”'))
                        .collect::<String>()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    NotifRow {
                        id: it.id,
                        app: it.app.clone(),
                        text: text_clean,
                    }
                })
                .collect();
        }
    }

    pub fn notif_id_at(&self, idx: usize) -> Option<u32> {
        self.data
            .lock()
            .ok()
            .and_then(|d| d.notifs.get(idx).map(|n| n.id))
    }

    pub fn data_sig(&self) -> String {
        let Ok(d) = self.data.lock() else {
            return String::new();
        };
        let wifi_s: String = d
            .wifi_networks
            .iter()
            .take(4)
            .map(|n| format!("{}:{}", n.ssid, n.connected as u8))
            .collect::<Vec<_>>()
            .join(",");
        let bt_s: String = d
            .bt_devices
            .iter()
            .take(5)
            .map(|b| format!("{}:{}:{}", b.id, b.connected as u8, b.pending as u8))
            .collect::<Vec<_>>()
            .join(",");
        let aud_s: String = d
            .audio_outputs
            .iter()
            .take(4)
            .map(|a| format!("{}:{}", a.id, a.active as u8))
            .collect::<Vec<_>>()
            .join(",");
        let not_s: String = d
            .notifs
            .iter()
            .take(4)
            .map(|n| format!("{}:{}", n.id, n.text.len()))
            .collect::<Vec<_>>()
            .join(",");
        let tray_s: String = d
            .tray_apps
            .iter()
            .take(12)
            .map(|t| t.exe_key.as_str())
            .collect::<Vec<_>>()
            .join(",");
        format!("{}|{}|{}|{}|{}|{}|{}", d.wifi_loaded as u8, wifi_s, bt_s, aud_s, d.notifs_accessible as u8, not_s, tray_s)
    }

    pub fn step_anims(&mut self, dt: f32, wifi_on: bool, bt_on: bool) -> bool {
        let mut moving = false;
        if self.is_open() && self.open_t < 1.0 {
            self.open_t = (self.open_t + dt * 6.5).min(1.0);
            if self.open_t < 1.0 {
                moving = true;
            }
        }
        let wt = if wifi_on { 1.0 } else { 0.0 };
        if (self.wifi_toggle_pos - wt).abs() > 0.005 {
            self.wifi_toggle_pos += (wt - self.wifi_toggle_pos) * (dt * 18.0).min(1.0);
            moving = true;
        } else {
            self.wifi_toggle_pos = wt;
        }
        let bt = if bt_on { 1.0 } else { 0.0 };
        if (self.bt_toggle_pos - bt).abs() > 0.005 {
            self.bt_toggle_pos += (bt - self.bt_toggle_pos) * (dt * 18.0).min(1.0);
            moving = true;
        } else {
            self.bt_toggle_pos = bt;
        }
        moving
    }

    pub fn bounds(&self, bar_h: i32) -> Option<(i32, i32, i32, i32)> {
        let (ax, w, h) = match self.kind {
            TopPopoverKind::None => return None,
            TopPopoverKind::Battery { anchor_x } => (anchor_x, 256, 152),
            TopPopoverKind::InputLang { anchor_x } => {
                let rows = self
                    .data
                    .lock()
                    .map(|d| d.input_langs.len().clamp(1, 8))
                    .unwrap_or(1) as i32;
                (anchor_x, 256, 126 + rows * 34)
            }
            TopPopoverKind::TrayGrid { anchor_x } => {
                let cnt = self
                    .data
                    .lock()
                    .map(|d| d.tray_apps.len().min(12))
                    .unwrap_or(0) as i32;
                let rows = ((cnt.max(1) + 3) / 4).clamp(1, 3);
                (anchor_x, 232, 92 + rows * 52)
            }
            TopPopoverKind::PowerMenu { anchor_x } => (anchor_x, 254, 240),
            TopPopoverKind::Notifications => {
                let rows = self
                    .data
                    .lock()
                    .map(|d| d.notifs.len().clamp(1, 4))
                    .unwrap_or(1) as i32;
                let w = 316;
                let h = 266 + rows * 52;
                (screen_width() - w / 2 - 8, w, h)
            }
            TopPopoverKind::Bluetooth { anchor_x } => {
                let rows = self
                    .data
                    .lock()
                    .map(|d| d.bt_devices.len().clamp(1, 5))
                    .unwrap_or(1) as i32;
                (anchor_x, 272, 108 + rows * 38)
            }
            TopPopoverKind::Sound { anchor_x } => {
                let rows = self
                    .data
                    .lock()
                    .map(|d| d.audio_outputs.len().clamp(1, 4))
                    .unwrap_or(1) as i32;
                (anchor_x, 276, 148 + rows * 34)
            }
            TopPopoverKind::Wifi { anchor_x } => {
                let rows = self
                    .data
                    .lock()
                    .map(|d| d.wifi_networks.len().clamp(1, 4))
                    .unwrap_or(1) as i32;
                (anchor_x, 274, 156 + rows * 34)
            }
        };
        let sw = screen_width();
        let x = (ax - w / 2).clamp(8, (sw - w - 8).max(8));
        let y = bar_h + 6;
        Some((x, y, w, h))
    }

    pub fn is_inside(&self, lx: i32, ly: i32, bar_h: i32) -> bool {
        let Some((_, _, w, h)) = self.bounds(bar_h) else {
            return false;
        };
        lx >= 0 && ly >= 0 && lx <= w && ly <= h
    }

    pub fn slider_volume_from_x(&self, lx: i32) -> f32 {
        let x0 = 40.0f32;
        let w = 192.0f32;
        ((lx as f32 - x0) / w).clamp(0.0, 1.0)
    }

    pub fn hit_test(&self, lx: i32, ly: i32, bar_h: i32) -> PopoverHit {
        let Some((_, _, w, h)) = self.bounds(bar_h) else {
            return PopoverHit::None;
        };
        if lx < 0 || ly < 0 || lx > w || ly > h {
            return PopoverHit::None;
        }
        match self.kind {
            TopPopoverKind::None => PopoverHit::None,
            TopPopoverKind::Battery { .. } => {
                if ly >= h - 40 {
                    PopoverHit::BatterySettings
                } else {
                    PopoverHit::None
                }
            }
            TopPopoverKind::InputLang { .. } => {
                if ly >= h - 40 {
                    return PopoverHit::InputLangSettings;
                }
                if ly >= h - 74 && ly < h - 42 {
                    return PopoverHit::InputLangKeyboard;
                }
                let rows = self
                    .data
                    .lock()
                    .map(|d| d.input_langs.len().min(8))
                    .unwrap_or(0);
                if rows > 0 && ly >= 46 && ly < 46 + (rows as i32) * 34 {
                    let idx = ((ly - 46) / 34) as usize;
                    return PopoverHit::InputLangSelect(idx);
                }
                PopoverHit::None
            }
            TopPopoverKind::TrayGrid { .. } => {
                if ly >= h - 40 {
                    return PopoverHit::TrayOpenWin;
                }
                let cnt = self
                    .data
                    .lock()
                    .map(|d| d.tray_apps.len().min(12))
                    .unwrap_or(0);
                if cnt > 0 && ly >= 42 && ly < h - 44 {
                    let col = (lx - 14) / 51;
                    let row = (ly - 42) / 52;
                    if (0..4).contains(&col) && row >= 0 {
                        let idx = (row * 4 + col) as usize;
                        if idx < cnt {
                            return PopoverHit::TrayItem(idx);
                        }
                    }
                }
                PopoverHit::None
            }
            TopPopoverKind::PowerMenu { .. } => {
                let rows: [(i32, PopoverHit); 6] = [
                    (12, PopoverHit::PowerLock),
                    (46, PopoverHit::PowerSleep),
                    (86, PopoverHit::PowerRestart),
                    (120, PopoverHit::PowerShutdown),
                    (154, PopoverHit::PowerSignOut),
                    (196, PopoverHit::PowerRestoreWin),
                ];
                for (ry, hit) in rows {
                    if ly >= ry && ly < ry + 32 {
                        return hit;
                    }
                }
                PopoverHit::None
            }
            TopPopoverKind::Notifications => {
                if ly >= h - 40 {
                    return PopoverHit::NotifOpenWin;
                }
                let (accessible, count) = self
                    .data
                    .lock()
                    .map(|d| (d.notifs_accessible, d.notifs.len().min(4)))
                    .unwrap_or((true, 0));
                if count > 0 && (189..=212).contains(&ly) && lx >= w - 74 && lx <= w - 12 {
                    return PopoverHit::NotifClearAll;
                }
                if (12..=188).contains(&ly) {
                    return PopoverHit::NotifCalendar;
                }
                if count > 0 {
                    for i in 0..count {
                        let ry = 216 + (i as i32) * 52;
                        if ly >= ry && ly < ry + 46 {
                            if lx >= w - 42 {
                                return PopoverHit::NotifDismiss(i);
                            }
                            return PopoverHit::NotifOpenWin;
                        }
                    }
                } else if !accessible && ly >= 216 && ly <= 262 {
                    return PopoverHit::NotifPrivacy;
                }
                PopoverHit::None
            }
            TopPopoverKind::Bluetooth { .. } => {
                if (12..=44).contains(&ly) && lx >= w - 62 {
                    return PopoverHit::BtToggle;
                }
                if ly >= h - 40 {
                    return PopoverHit::BtSettings;
                }
                let rows = self
                    .data
                    .lock()
                    .map(|d| d.bt_devices.len().min(5))
                    .unwrap_or(0);
                if rows > 0 && ly >= 56 && ly < 56 + (rows as i32) * 38 {
                    let idx = ((ly - 56) / 38) as usize;
                    return PopoverHit::BtDevice(idx);
                }
                PopoverHit::None
            }
            TopPopoverKind::Sound { .. } => {
                if (38..=68).contains(&ly) {
                    if lx <= 38 {
                        return PopoverHit::SoundMute;
                    }
                    if lx >= 38 && lx <= w - 34 {
                        return PopoverHit::SoundSlider;
                    }
                }
                if ly >= h - 40 {
                    return PopoverHit::SoundSettings;
                }
                let rows = self
                    .data
                    .lock()
                    .map(|d| d.audio_outputs.len().min(4))
                    .unwrap_or(0);
                if rows > 0 && ly >= 102 && ly < 102 + (rows as i32) * 34 {
                    let idx = ((ly - 102) / 34) as usize;
                    return PopoverHit::SoundOutput(idx);
                }
                PopoverHit::None
            }
            TopPopoverKind::Wifi { .. } => {
                if (12..=44).contains(&ly) && lx >= w - 62 {
                    return PopoverHit::WifiToggle;
                }
                if ly >= h - 40 {
                    return PopoverHit::WifiSettings;
                }
                if ly >= h - 72 && ly < h - 42 {
                    return PopoverHit::WifiOther;
                }
                let rows = self
                    .data
                    .lock()
                    .map(|d| d.wifi_networks.len().min(4))
                    .unwrap_or(0);
                if rows > 0 && ly >= 78 && ly < 78 + (rows as i32) * 34 {
                    let idx = ((ly - 78) / 34) as usize;
                    return PopoverHit::WifiNetwork(idx);
                }
                PopoverHit::None
            }
        }
    }

    pub fn tray_apps_snapshot(&self) -> Vec<TrayAppInfo> {
        self.data
            .lock()
            .map(|d| d.tray_apps.clone())
            .unwrap_or_default()
    }

    pub fn refresh_wifi_async(&self) {
        let data = Arc::clone(&self.data);
        std::thread::spawn(move || {
            let nets = query_wifi_networks();
            if let Ok(mut d) = data.lock() {
                d.wifi_networks = nets;
                d.wifi_loaded = true;
            }
        });
    }

    pub fn refresh_bt_async(&self) {
        let data = Arc::clone(&self.data);
        std::thread::spawn(move || {
            let devs = query_bt_devices();
            if let Ok(mut d) = data.lock() {
                d.bt_devices = devs;
                d.bt_loaded = true;
            }
        });
    }

    pub fn refresh_audio_async(&self) {
        let data = Arc::clone(&self.data);
        std::thread::spawn(move || {
            let outs = query_audio_outputs();
            if let Ok(mut d) = data.lock() {
                d.audio_outputs = outs;
                d.audio_loaded = true;
            }
        });
    }

    pub fn refresh_tray_apps_async(&self) {
        let data = Arc::clone(&self.data);
        std::thread::spawn(move || {
            let apps = query_running_tray_apps();
            if let Ok(mut d) = data.lock() {
                d.tray_apps = apps;
            }
        });
    }

    pub fn render(
        &self,
        hwnd: HWND,
        bar_h: i32,
        cfg: &Config,
        cc: &ControlCenterState,
        backdrop: Option<&BackdropBuffer>,
        wallpaper_bg: Option<&BackdropBuffer>,
    ) {
        if let Some((c, wx, wy)) = self.render_canvas(bar_h, cfg, cc, backdrop, wallpaper_bg) {
            let alpha = (self.open_t.clamp(0.0, 1.0) * 255.0).round() as u8;
            let slide = ((1.0 - self.open_t.clamp(0.0, 1.0)) * 10.0).round() as i32;
            c.present_alpha(hwnd, wx, wy - slide, alpha);
        }
    }

    pub fn render_canvas(
        &self,
        bar_h: i32,
        cfg: &Config,
        cc: &ControlCenterState,
        backdrop: Option<&BackdropBuffer>,
        wallpaper_bg: Option<&BackdropBuffer>,
    ) -> Option<(Canvas, i32, i32)> {
        let (wx, wy, w, h) = self.bounds(bar_h)?;
        let bg_ref = backdrop.or(wallpaper_bg);
        let theme = Theme::from_dark(cfg.dark_mode);
        let mut c = Canvas::new(w, h);
        c.clear(Rgba::new(0, 0, 0, 0));

        // Unified Golden Gate frosted liquid glass surface (matching Control Center luminosity!)
        c.draw_liquid_glass_panel(
            0.0,
            0.0,
            w as f32,
            h as f32,
            18.0,
            wx,
            wy,
            bg_ref,
            theme.glass_body,
            theme.glass_sheen,
            theme.glass_border,
            theme.glass_shadow,
            cfg.dark_mode,
        );

        let fg = theme.text_primary;
        let fg_sec = theme.text_secondary;
        // Authentic macOS popover typography: clean crisp anti-aliased glyphs (NO black 1px shadow!)
        let draw_lbl = |cv: &mut Canvas, txt: &str, x: i32, y: i32, tw: i32, th: i32, sz: i32, wt: u8, col: Rgba| {
            cv.draw_text(txt, x, y, tw, th, sz, wt, 0, col);
        };

        let draw_switch = |cv: &mut Canvas, x: f32, y: f32, pos: f32, hov: bool| {
            let sw = 40.0f32;
            let sh = 23.0f32;
            let r = sh * 0.5;
            let t = pos.clamp(0.0, 1.0);
            if hov {
                cv.stroke_rounded_rect(x - 1.5, y - 1.5, sw + 3.0, sh + 3.0, r + 1.5, 1.1, Rgba::new(255, 255, 255, 80));
            }
            let track = Rgba::lerp(theme.track_off, theme.accent, t);
            cv.fill_rounded_rect(x, y, sw, sh, r, track);
            let pad = 2.2;
            let d = sh - pad * 2.0;
            let tx = x + pad + (sw - pad * 2.0 - d) * t;
            cv.fill_circle(tx + d * 0.5, y + sh * 0.5 + 0.8, d * 0.5, Rgba::new(0, 0, 0, 65));
            cv.fill_circle(tx + d * 0.5, y + sh * 0.5, d * 0.5, Rgba::rgb(255, 255, 255));
        };

        let draw_hover_row = |cv: &mut Canvas, y: i32, rh: i32| {
            let col = if cfg.dark_mode {
                Rgba::new(255, 255, 255, 26)
            } else {
                Rgba::new(0, 0, 0, 16)
            };
            cv.fill_rounded_rect(8.0, y as f32, (w - 16) as f32, rh as f32, 9.0, col);
        };

        let footer_line_y = h - 42;
        let data = self.data.lock().map(|d| d.clone()).unwrap_or_default();
        let live = cc.live.lock().map(|g| g.clone()).unwrap_or_default();

        match self.kind {
            TopPopoverKind::None => return None,
            TopPopoverKind::Battery { .. } => {
                let bat = read_battery_details();
                draw_lbl(&mut c, "Battery", 16, 14, 160, 22, 13, 3, fg);
                let lvl = format!("Battery level: {}%", bat.pct);
                draw_lbl(&mut c, &lvl, 16, 44, w - 32, 20, 12, 1, fg);
                let src = if bat.charging {
                    "Power Source: Power Adapter (Charging)"
                } else if bat.ac_online {
                    "Power Source: Power Adapter"
                } else {
                    "Power Source: Battery"
                };
                draw_lbl(&mut c, src, 16, 68, w - 32, 18, 11, 0, fg_sec);
                let rem = if bat.charging {
                    "Charging in progress".to_string()
                } else if bat.ac_online && bat.pct >= 99 {
                    "Fully charged on AC power".to_string()
                } else if let Some(secs) = bat.life_secs {
                    let hrs = secs / 3600;
                    let mins = (secs % 3600) / 60;
                    if hrs > 0 {
                        format!("About {}h {:02}m remaining", hrs, mins)
                    } else {
                        format!("About {} min remaining", mins.max(1))
                    }
                } else if bat.ac_online {
                    "Connected to AC power".to_string()
                } else {
                    "Calculating time remaining...".to_string()
                };
                draw_lbl(&mut c, &rem, 16, 88, w - 32, 18, 11, 0, fg_sec);

                c.fill_rect(14, footer_line_y, w - 28, 1, theme.divider);
                if self.hovered == PopoverHit::BatterySettings {
                    draw_hover_row(&mut c, footer_line_y + 5, 30);
                }
                draw_lbl(&mut c, "Battery Settings...", 16, footer_line_y + 10, w - 32, 20, 12, 1, fg);
            }
            TopPopoverKind::InputLang { .. } => {
                draw_lbl(&mut c, "Input Sources", 16, 13, w - 32, 22, 13, 3, fg);
                c.fill_rect(14, 40, w - 28, 1, theme.divider);

                if data.input_langs.is_empty() {
                    draw_lbl(&mut c, "English (US)", 16, 54, w - 32, 22, 12, 1, fg);
                } else {
                    for (i, lang) in data.input_langs.iter().take(8).enumerate() {
                        let ry = 46 + (i as i32) * 34;
                        if self.hovered == PopoverHit::InputLangSelect(i) {
                            draw_hover_row(&mut c, ry, 30);
                        }
                        let badge_bg = if lang.active {
                            theme.accent
                        } else if cfg.dark_mode {
                            Rgba::new(255, 255, 255, 28)
                        } else {
                            Rgba::new(0, 0, 0, 18)
                        };
                        c.fill_rounded_rect(16.0, (ry + 5) as f32, 28.0, 20.0, 6.0, badge_bg);
                        let badge_fg = if lang.active {
                            Rgba::rgb(255, 255, 255)
                        } else {
                            fg
                        };
                        c.draw_text(&lang.code, 16, ry + 5, 28, 20, 10, 3, 1, badge_fg);
                        let lbl = truncate_str(&lang.name, 22);
                        draw_lbl(
                            &mut c,
                            &lbl,
                            52,
                            ry + 5,
                            w - 78,
                            20,
                            12,
                            if lang.active { 2 } else { 1 },
                            fg,
                        );
                        if lang.active {
                            c.fill_circle((w - 20) as f32, (ry + 15) as f32, 3.2, theme.accent);
                        }
                    }
                }

                let kb_row_y = footer_line_y - 34;
                c.fill_rect(14, kb_row_y - 4, w - 28, 1, theme.divider);
                if self.hovered == PopoverHit::InputLangKeyboard {
                    draw_hover_row(&mut c, kb_row_y, 30);
                }
                let kb_lbl = if data.kb_visible {
                    "Hide On-Screen Keyboard"
                } else {
                    "Show On-Screen Keyboard"
                };
                draw_lbl(&mut c, kb_lbl, 16, kb_row_y + 5, w - 32, 20, 12, 1, fg);

                c.fill_rect(14, footer_line_y, w - 28, 1, theme.divider);
                if self.hovered == PopoverHit::InputLangSettings {
                    draw_hover_row(&mut c, footer_line_y + 5, 30);
                }
                draw_lbl(&mut c, "Keyboard & Language Settings...", 16, footer_line_y + 10, w - 32, 20, 12, 1, fg);
            }
            TopPopoverKind::Notifications => {
                let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
                let mon_name = match st.wMonth {
                    1 => "January", 2 => "February", 3 => "March", 4 => "April",
                    5 => "May", 6 => "June", 7 => "July", 8 => "August",
                    9 => "September", 10 => "October", 11 => "November", _ => "December",
                };
                let wday_full = match st.wDayOfWeek {
                    0 => "Sunday", 1 => "Monday", 2 => "Tuesday", 3 => "Wednesday",
                    4 => "Thursday", 5 => "Friday", _ => "Saturday",
                };
                // Header: Month Year + weekday badge
                let header = format!("{} {}", mon_name, st.wYear);
                draw_lbl(&mut c, &header, 16, 14, 180, 22, 14, 3, fg);
                draw_lbl(&mut c, wday_full, w - 108, 15, 92, 20, 11, 1, fg_sec);

                // Mini Month Calendar Grid (click opens Windows Calendar)
                let cal_hov = self.hovered == PopoverHit::NotifCalendar;
                if cal_hov {
                    c.fill_rounded_rect(10.0, 40.0, (w - 20) as f32, 142.0, 12.0, Rgba::new(255, 255, 255, 16));
                }
                let hdrs = ["S", "M", "T", "W", "T", "F", "S"];
                let cell_w = (w - 32) / 7;
                for (i, hd) in hdrs.iter().enumerate() {
                    c.draw_text(hd, 16 + i as i32 * cell_w, 42, cell_w, 16, 10, 2, 1, fg_sec);
                }
                let days_in_month = match st.wMonth {
                    1 | 3 | 5 | 7 | 8 | 10 | 12 => 31u32,
                    4 | 6 | 9 | 11 => 30,
                    2 => {
                        let y = st.wYear as u32;
                        if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 29 } else { 28 }
                    }
                    _ => 30,
                };
                let first_dow = ((st.wDayOfWeek as i32) - ((st.wDay as i32 - 1) % 7)).rem_euclid(7) as u32;
                let mut col = first_dow;
                let mut row_i = 0i32;
                for day in 1..=days_in_month {
                    if row_i >= 6 {
                        break;
                    }
                    let dx = 16 + col as i32 * cell_w;
                    let dy = 60 + row_i * 20;
                    let is_today = day == st.wDay as u32;
                    if is_today {
                        c.fill_circle(dx as f32 + cell_w as f32 * 0.5, dy as f32 + 10.0, 9.5, theme.accent);
                    }
                    let ds = day.to_string();
                    c.draw_text(
                        &ds,
                        dx,
                        dy,
                        cell_w,
                        20,
                        11,
                        if is_today { 3 } else { 1 },
                        1,
                        if is_today { Rgba::rgb(255, 255, 255) } else { fg },
                    );
                    col += 1;
                    if col >= 7 {
                        col = 0;
                        row_i += 1;
                    }
                }

                // Live System Mini Readout + Notifications Divider + Clear All pill
                c.fill_rect(14, 186, w - 28, 1, theme.divider);
                let sys_stats = crate::topbar::read_sys_stats();
                let live_lbl = format!(
                    "Notifications  ·  RAM {}%  ·  BAT {}%",
                    sys_stats.ram_pct, sys_stats.battery_pct
                );
                let lbl_w = if data.notifs.is_empty() { w - 32 } else { w - 94 };
                draw_lbl(&mut c, &live_lbl, 16, 193, lbl_w, 18, 11, 2, fg_sec);
                if !data.notifs.is_empty() {
                    let clr_bg = if self.hovered == PopoverHit::NotifClearAll {
                        Rgba::new(255, 69, 58, 185)
                    } else {
                        Rgba::new(255, 255, 255, 24)
                    };
                    c.fill_rounded_rect((w - 72) as f32, 192.0, 58.0, 19.0, 9.5, clr_bg);
                    c.draw_text("Clear All", w - 72, 192, 58, 19, 10, 2, 1, fg);
                }

                if data.notifs.is_empty() {
                    let msg = if data.notifs_accessible {
                        "No new notifications"
                    } else {
                        "Enable toast access in Privacy Settings..."
                    };
                    let hov = !data.notifs_accessible && self.hovered == PopoverHit::NotifPrivacy;
                    if hov {
                        draw_hover_row(&mut c, 218, 36);
                    }
                    draw_lbl(&mut c, msg, 16, 224, w - 32, 24, 11, 0, fg_sec);
                } else {
                    for (i, n) in data.notifs.iter().take(4).enumerate() {
                        let ry = 216 + (i as i32) * 52;
                        let card_bg = if cfg.dark_mode {
                            Rgba::new(255, 255, 255, 22)
                        } else {
                            Rgba::new(255, 255, 255, 110)
                        };
                        c.fill_rounded_rect(12.0, ry as f32, (w - 24) as f32, 46.0, 12.0, card_bg);
                        c.stroke_rounded_rect(12.0, ry as f32, (w - 24) as f32, 46.0, 12.0, 0.8, Rgba::new(240, 248, 255, 22));
                        c.fill_circle(24.0, (ry + 16) as f32, 3.2, theme.accent);
                        let app_short = truncate_str(&n.app, 28);
                        let txt_short = truncate_str(&n.text, 38);
                        draw_lbl(&mut c, &app_short, 34, ry + 6, w - 78, 16, 10, 2, fg_sec);
                        draw_lbl(&mut c, &txt_short, 20, ry + 23, w - 62, 18, 11, 1, fg);
                        let x_hov = self.hovered == PopoverHit::NotifDismiss(i);
                        let x_bg = if x_hov {
                            Rgba::new(255, 69, 58, 180)
                        } else {
                            Rgba::new(255, 255, 255, 36)
                        };
                        c.fill_circle((w - 28) as f32, (ry + 23) as f32, 9.5, x_bg);
                        c.draw_text("×", w - 38, ry + 13, 20, 20, 12, 2, 1, Rgba::rgb(255, 255, 255));
                    }
                }

                c.fill_rect(14, footer_line_y, w - 28, 1, theme.divider);
                if self.hovered == PopoverHit::NotifOpenWin {
                    draw_hover_row(&mut c, footer_line_y + 5, 30);
                }
                draw_lbl(&mut c, "Notification Center (Win+N)...", 16, footer_line_y + 10, w - 32, 20, 12, 1, fg);
            }
            TopPopoverKind::TrayGrid { .. } => {
                let header = if let PopoverHit::TrayItem(idx) = self.hovered {
                    data.tray_apps
                        .get(idx)
                        .map(|a| format!("{}  ·  Right-click menu", a.label))
                        .unwrap_or_else(|| "System Tray".to_string())
                } else {
                    format!("System Tray ({})", data.tray_apps.len())
                };
                draw_lbl(&mut c, &header, 14, 12, w - 28, 22, 12, 2, fg);
                c.fill_rect(14, 36, w - 28, 1, theme.divider);

                if data.tray_apps.is_empty() {
                    draw_lbl(&mut c, "No background tray apps detected", 14, 54, w - 28, 24, 11, 0, fg_sec);
                } else {
                    for (idx, app) in data.tray_apps.iter().take(12).enumerate() {
                        let col = (idx % 4) as i32;
                        let row = (idx / 4) as i32;
                        let tx = 14 + col * 51;
                        let ty = 44 + row * 52;
                        let is_hov = self.hovered == PopoverHit::TrayItem(idx);
                        let tile_bg = if is_hov {
                            Rgba::new(255, 255, 255, if cfg.dark_mode { 42 } else { 150 })
                        } else {
                            Rgba::new(255, 255, 255, if cfg.dark_mode { 14 } else { 64 })
                        };
                        c.fill_rounded_rect(tx as f32, ty as f32, 44.0, 44.0, 11.0, tile_bg);
                        if is_hov {
                            c.stroke_rounded_rect(
                                tx as f32,
                                ty as f32,
                                44.0,
                                44.0,
                                11.0,
                                1.0,
                                Rgba::new(240, 248, 255, 86),
                            );
                        }
                        if let Some(sprite) = tray_app_sprite(&app.exe_key) {
                            c.blit_scaled(&sprite, tx as f32 + 7.0, ty as f32 + 7.0, 30.0, 30.0);
                        } else {
                            let gx = tx as f32 + 22.0;
                            let gy = ty as f32 + 22.0;
                            match app.glyph {
                                TrayGlyphKind::Gamepad => c.draw_gamepad_glyph(gx, gy, fg),
                                TrayGlyphKind::Discord => c.draw_tray_discord_glyph(gx, gy, fg),
                                TrayGlyphKind::Chat => c.draw_tray_chat_glyph(gx, gy, fg),
                                TrayGlyphKind::Cloud => c.draw_tray_cloud_glyph(gx, gy, fg),
                                TrayGlyphKind::Plane => c.draw_tray_plane_glyph(gx, gy, fg),
                                TrayGlyphKind::Music => c.draw_tray_music_glyph(gx, gy, fg),
                                TrayGlyphKind::DockBar => c.draw_tray_dockbar_glyph(gx, gy, fg),
                                TrayGlyphKind::Nvidia => c.draw_tray_nvidia_glyph(gx, gy, Rgba::rgb(118, 185, 0)),
                                TrayGlyphKind::Drop => c.draw_tray_drop_glyph(gx, gy, fg),
                            }
                        }
                    }
                }

                c.fill_rect(14, footer_line_y, w - 28, 1, theme.divider);
                if self.hovered == PopoverHit::TrayOpenWin {
                    draw_hover_row(&mut c, footer_line_y + 5, 30);
                }
                draw_lbl(&mut c, "Windows Tray (Win+B)...", 14, footer_line_y + 10, w - 28, 20, 12, 1, fg);
            }
            TopPopoverKind::PowerMenu { .. } => {
                let items: [(i32, PopoverHit, &str, &str, bool); 6] = [
                    (12, PopoverHit::PowerLock, "Lock Screen", "Win+L", false),
                    (46, PopoverHit::PowerSleep, "Sleep", "", false),
                    (86, PopoverHit::PowerRestart, "Restart...", "Confirm Restart?", true),
                    (120, PopoverHit::PowerShutdown, "Shut Down...", "Confirm Shut Down?", true),
                    (154, PopoverHit::PowerSignOut, "Sign Out...", "Confirm Sign Out?", true),
                    (196, PopoverHit::PowerRestoreWin, "Switch to Windows 11", "Ctrl+Alt+M", false),
                ];
                c.fill_rect(14, 81, w - 28, 1, theme.divider);
                c.fill_rect(14, 190, w - 28, 1, theme.divider);
                for (ry, hit, label, confirm_or_sc, is_danger) in items {
                    let armed = self.power_confirm == Some(hit);
                    let hov = self.hovered == hit;
                    if armed {
                        c.fill_rounded_rect(8.0, ry as f32, (w - 16) as f32, 30.0, 9.0, theme.danger);
                    } else if hov {
                        draw_hover_row(&mut c, ry, 30);
                    }
                    let txt = if armed && is_danger { confirm_or_sc } else { label };
                    let col = if armed {
                        Rgba::rgb(255, 255, 255)
                    } else if hit == PopoverHit::PowerShutdown || hit == PopoverHit::PowerRestoreWin {
                        if hov { Rgba::rgb(255, 110, 102) } else { theme.danger }
                    } else {
                        fg
                    };
                    draw_lbl(&mut c, txt, 16, ry + 4, w - 32, 22, 13, if armed { 2 } else { 1 }, col);
                    if !is_danger && !confirm_or_sc.is_empty() {
                        c.draw_text(confirm_or_sc, w - 82, ry + 4, 68, 22, 10, 0, 2, fg_sec);
                    }
                }
            }
            TopPopoverKind::Bluetooth { .. } => {
                draw_lbl(&mut c, "Bluetooth", 16, 15, 160, 22, 13, 3, fg);
                draw_switch(
                    &mut c,
                    (w - 56) as f32,
                    15.0,
                    self.bt_toggle_pos,
                    self.hovered == PopoverHit::BtToggle,
                );
                c.fill_rect(14, 48, w - 28, 1, theme.divider);

                if !live.bluetooth_on {
                    draw_lbl(&mut c, "Bluetooth is turned off", 16, 62, w - 32, 24, 12, 0, fg_sec);
                } else if data.bt_devices.is_empty() {
                    let msg = if data.bt_loaded {
                        "No paired devices found"
                    } else {
                        "Scanning Bluetooth devices..."
                    };
                    draw_lbl(&mut c, msg, 16, 62, w - 32, 24, 12, 0, fg_sec);
                } else {
                    for (i, dev) in data.bt_devices.iter().take(5).enumerate() {
                        let ry = 56 + (i as i32) * 38;
                        if self.hovered == PopoverHit::BtDevice(i) {
                            draw_hover_row(&mut c, ry, 34);
                        }
                        let bx = 28.0f32;
                        let by = (ry + 17) as f32;
                        let badge = if dev.connected {
                            theme.accent
                        } else if cfg.dark_mode {
                            Rgba::new(255, 255, 255, 40)
                        } else {
                            Rgba::new(0, 0, 0, 24)
                        };
                        c.fill_circle(bx, by, 13.0, badge);
                        let icon_col = if dev.connected {
                            Rgba::rgb(255, 255, 255)
                        } else {
                            fg
                        };
                        match dev.kind {
                            BtDeviceKind::Audio => c.draw_headphones_glyph(bx, by, icon_col),
                            BtDeviceKind::Controller => c.draw_gamepad_glyph(bx, by, icon_col),
                            BtDeviceKind::Other => c.draw_bluetooth_icon_scaled(bx, by, 0.80, icon_col),
                        }
                        let short = truncate_str(&dev.name, 22);
                        draw_lbl(&mut c, &short, 49, ry + 3, w - 104, 18, 12, 1, fg);
                        let status_lbl = if dev.pending {
                            "Updating..."
                        } else if dev.connected {
                            "Connected"
                        } else {
                            "Paired"
                        };
                        draw_lbl(&mut c, status_lbl, 49, ry + 18, w - 104, 14, 10, 0, fg_sec);
                    }
                }

                c.fill_rect(14, footer_line_y, w - 28, 1, theme.divider);
                if self.hovered == PopoverHit::BtSettings {
                    draw_hover_row(&mut c, footer_line_y + 5, 30);
                }
                draw_lbl(&mut c, "Bluetooth Settings...", 16, footer_line_y + 10, w - 32, 20, 12, 1, fg);
            }
            TopPopoverKind::Sound { .. } => {
                draw_lbl(&mut c, "Sound", 16, 12, 160, 22, 13, 3, fg);
                let eff_vol = if live.muted { 0.0 } else { live.volume };
                let vol_col = if self.hovered == PopoverHit::SoundMute {
                    theme.accent
                } else {
                    fg_sec
                };
                c.draw_volume_icon(16.0, 47.0, vol_col, false);
                c.draw_thin_slider(40.0, 52.5, 192.0, eff_vol, theme.track_off);
                c.draw_volume_icon(242.0, 47.0, fg_sec, !live.muted && live.volume > 0.02);

                c.fill_rect(14, 74, w - 28, 1, theme.divider);
                draw_lbl(&mut c, "Output", 16, 80, 160, 18, 11, 2, fg_sec);

                if data.audio_outputs.is_empty() {
                    let msg = if data.audio_loaded {
                        "Default Audio Device"
                    } else {
                        "Loading audio outputs..."
                    };
                    draw_lbl(&mut c, msg, 16, 104, w - 32, 24, 12, 0, fg_sec);
                } else {
                    for (i, ep) in data.audio_outputs.iter().take(4).enumerate() {
                        let ry = 102 + (i as i32) * 34;
                        if self.hovered == PopoverHit::SoundOutput(i) {
                            draw_hover_row(&mut c, ry, 30);
                        }
                        let bx = 28.0f32;
                        let by = (ry + 15) as f32;
                        let badge = if ep.active {
                            theme.accent
                        } else if cfg.dark_mode {
                            Rgba::new(255, 255, 255, 40)
                        } else {
                            Rgba::new(0, 0, 0, 24)
                        };
                        c.fill_circle(bx, by, 12.0, badge);
                        let icon_col = if ep.active {
                            Rgba::rgb(255, 255, 255)
                        } else {
                            fg
                        };
                        match ep.kind {
                            AudioKind::Display => c.draw_display_glyph(bx, by, icon_col),
                            AudioKind::Headphones => c.draw_headphones_glyph(bx, by, icon_col),
                            AudioKind::Speakers => c.draw_speaker_box_glyph(bx, by, icon_col),
                        }
                        let short = truncate_str(&ep.name, 25);
                        draw_lbl(&mut c, &short, 48, ry + 6, w - 64, 18, 12, if ep.active { 2 } else { 0 }, fg);
                    }
                }

                c.fill_rect(14, footer_line_y, w - 28, 1, theme.divider);
                if self.hovered == PopoverHit::SoundSettings {
                    draw_hover_row(&mut c, footer_line_y + 5, 30);
                }
                draw_lbl(&mut c, "Sound Settings...", 16, footer_line_y + 10, w - 32, 20, 12, 1, fg);
            }
            TopPopoverKind::Wifi { .. } => {
                draw_lbl(&mut c, "Wi-Fi", 16, 15, 160, 22, 13, 3, fg);
                draw_switch(
                    &mut c,
                    (w - 56) as f32,
                    15.0,
                    self.wifi_toggle_pos,
                    self.hovered == PopoverHit::WifiToggle,
                );
                c.fill_rect(14, 48, w - 28, 1, theme.divider);
                draw_lbl(&mut c, "Known Networks", 16, 55, 180, 18, 11, 2, fg_sec);

                if !live.wifi_connected {
                    draw_lbl(&mut c, "Wi-Fi is turned off", 16, 82, w - 32, 22, 12, 0, fg_sec);
                } else if data.wifi_networks.is_empty() {
                    let fallback = if !live.wifi_ssid.is_empty() && live.wifi_ssid != "Off" {
                        live.wifi_ssid.as_str()
                    } else if data.wifi_loaded {
                        "No networks detected"
                    } else {
                        "Scanning networks..."
                    };
                    draw_lbl(&mut c, fallback, 16, 82, w - 32, 22, 12, 0, fg_sec);
                } else {
                    for (i, net) in data.wifi_networks.iter().take(4).enumerate() {
                        let ry = 78 + (i as i32) * 34;
                        if self.hovered == PopoverHit::WifiNetwork(i) {
                            draw_hover_row(&mut c, ry, 30);
                        }
                        let bx = 28.0f32;
                        let by = (ry + 15) as f32;
                        let badge = if net.connected {
                            theme.accent
                        } else if cfg.dark_mode {
                            Rgba::new(255, 255, 255, 40)
                        } else {
                            Rgba::new(0, 0, 0, 24)
                        };
                        c.fill_circle(bx, by, 12.0, badge);
                        c.draw_wifi_icon_themed(
                            bx,
                            by + 5.0,
                            if net.connected {
                                Rgba::rgb(255, 255, 255)
                            } else {
                                fg
                            },
                        );
                        let short = truncate_str(&net.ssid, 22);
                        draw_lbl(
                            &mut c,
                            &short,
                            48,
                            ry + 6,
                            w - 86,
                            18,
                            12,
                            if net.connected { 2 } else { 0 },
                            fg,
                        );
                        if net.secured {
                            c.draw_lock_icon((w - 22) as f32, by, fg_sec);
                        }
                    }
                }

                let other_y = footer_line_y - 30;
                if self.hovered == PopoverHit::WifiOther {
                    draw_hover_row(&mut c, other_y - 2, 28);
                }
                draw_lbl(&mut c, "Other Networks", 16, other_y + 2, w - 50, 20, 12, 0, fg_sec);
                c.draw_chevron_right((w - 22) as f32, (other_y + 12) as f32, fg_sec);

                c.fill_rect(14, footer_line_y, w - 28, 1, theme.divider);
                if self.hovered == PopoverHit::WifiSettings {
                    draw_hover_row(&mut c, footer_line_y + 5, 30);
                }
                draw_lbl(&mut c, "Wi-Fi Settings...", 16, footer_line_y + 10, w - 32, 20, 12, 1, fg);
            }
        }

        Some((c, wx, wy))
    }

    pub fn toggle_bt_device(&self, idx: usize) {
        let target = self
            .data
            .lock()
            .ok()
            .and_then(|d| d.bt_devices.get(idx).map(|dv| (dv.id.clone(), dv.connected)));
        let Some((target_id, was_connected)) = target else {
            return;
        };
        // Mutate ONLY the device whose unique `id` matches — NEVER affect sibling devices!
        if let Ok(mut d) = self.data.lock() {
            if let Some(dv) = d.bt_devices.iter_mut().find(|dv| dv.id == target_id) {
                dv.pending = true;
                dv.connected = !was_connected;
            }
        }
        let data = Arc::clone(&self.data);
        std::thread::spawn(move || {
            // Re-check real Windows DEVPKEY_Device_IsConnected state for this single device
            std::thread::sleep(std::time::Duration::from_millis(450));
            let refreshed = query_bt_devices();
            if let Ok(mut d) = data.lock() {
                if !refreshed.is_empty() {
                    // Merge strictly by unique `id` while preserving our UI selection if OS keeps state read-only
                    for nd in refreshed {
                        if let Some(existing) = d.bt_devices.iter_mut().find(|x| x.id == nd.id) {
                            existing.name = nd.name;
                            existing.kind = nd.kind;
                            if existing.id == target_id {
                                existing.pending = false;
                                // Keep OS truth when Bluetooth radio actually changed; otherwise leave only this device toggled off pending
                                existing.connected = nd.connected;
                            } else {
                                existing.connected = nd.connected;
                                existing.pending = false;
                            }
                        } else {
                            d.bt_devices.push(nd);
                        }
                    }
                    d.bt_devices.sort_by(|a, b| a.id.cmp(&b.id));
                } else if let Some(dv) = d.bt_devices.iter_mut().find(|dv| dv.id == target_id) {
                    dv.pending = false;
                }
                d.bt_loaded = true;
            }
        });
    }

    pub fn select_audio_output(&self, idx: usize) {
        let maybe_id = self
            .data
            .lock()
            .ok()
            .and_then(|d| d.audio_outputs.get(idx).map(|ep| ep.id.clone()));
        let Some(target_id) = maybe_id else {
            return;
        };
        // Actually switch Windows' REAL system default audio render endpoint via IPolicyConfig!
        let switched = crate::audio_switch::set_default_audio_output(&target_id);
        let real_list = query_audio_outputs();
        if let Ok(mut d) = self.data.lock() {
            if !real_list.is_empty() {
                d.audio_outputs = real_list;
            } else if switched {
                for ep in &mut d.audio_outputs {
                    ep.active = ep.id == target_id;
                }
            }
            d.audio_loaded = true;
        }
    }

    pub fn connect_wifi_network(&self, idx: usize) {
        let maybe_ssid = self
            .data
            .lock()
            .ok()
            .and_then(|d| d.wifi_networks.get(idx).map(|n| (n.ssid.clone(), n.connected)));
        let Some((ssid, already)) = maybe_ssid else {
            return;
        };
        if already {
            return;
        }
        let data = Arc::clone(&self.data);
        std::thread::spawn(move || {
            let arg = format!("name={}", ssid);
            let out = Command::new("netsh")
                .args(["wlan", "connect", &arg])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            let ok = out
                .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).contains("not available"))
                .unwrap_or(false);
            if !ok {
                shell_open("ms-settings:network-wifi", None);
            } else {
                std::thread::sleep(std::time::Duration::from_millis(900));
                let nets = query_wifi_networks();
                if let Ok(mut d) = data.lock() {
                    d.wifi_networks = nets;
                    d.wifi_loaded = true;
                }
            }
        });
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn query_wifi_networks() -> Vec<WifiNetwork> {
    let (active_ssid, connected) = query_wifi_ssid();
    let mut out: Vec<WifiNetwork> = Vec::new();
    if connected && !active_ssid.is_empty() && active_ssid != "Off" {
        out.push(WifiNetwork {
            ssid: active_ssid.clone(),
            secured: true,
            connected: true,
        });
    }

    if let Ok(res) = Command::new("netsh")
        .args(["wlan", "show", "networks"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        let txt = String::from_utf8_lossy(&res.stdout);
        let mut cur_ssid: Option<String> = None;
        let mut cur_sec = true;
        let flush = |ssid_opt: &mut Option<String>, sec: bool, list: &mut Vec<WifiNetwork>| {
            if let Some(ssid) = ssid_opt.take() {
                if !ssid.is_empty()
                    && !list.iter().any(|n| n.ssid.eq_ignore_ascii_case(&ssid))
                {
                    let is_conn = connected && ssid.eq_ignore_ascii_case(&active_ssid);
                    list.push(WifiNetwork {
                        ssid,
                        secured: sec,
                        connected: is_conn,
                    });
                }
            }
        };

        for line in txt.lines() {
            let t = line.trim();
            if t.starts_with("SSID ") && t.contains(':') {
                flush(&mut cur_ssid, cur_sec, &mut out);
                if let Some((_, val)) = t.split_once(':') {
                    let s = val.trim();
                    if !s.is_empty() {
                        cur_ssid = Some(s.to_string());
                        cur_sec = true;
                    }
                }
            } else if t.starts_with("Authentication") {
                if let Some((_, val)) = t.split_once(':') {
                    cur_sec = !val.trim().eq_ignore_ascii_case("Open");
                }
            }
        }
        flush(&mut cur_ssid, cur_sec, &mut out);
    }

    out.truncate(4);
    out
}

fn query_bt_devices() -> Vec<BtDevice> {
    // Use UTF-8 output encoding + real DEVPKEY_Device_IsConnected ({83DA6326-...} 15)!
    // NOTE: PnP `Status == 'OK'` only means driver is installed, NOT actively connected.
    let script = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Get-PnpDevice -Class Bluetooth -ErrorAction SilentlyContinue | Where-Object { $_.FriendlyName -and $_.InstanceId -like 'BTHENUM*' -and $_.FriendlyName -notmatch 'Enumerator|Protocol|Avrcp|RFCOMM|Generic|Service|Network Access' } | Select-Object -First 8 | ForEach-Object { $c = (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{83DA6326-97A6-4088-9453-A1923F573B29} 15' -ErrorAction SilentlyContinue).Data; Write-Output ($_.InstanceId + '|' + $_.FriendlyName + '|' + $c) }";
    let Ok(res) = Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    let txt = String::from_utf8_lossy(&res.stdout);
    let mut out = Vec::new();
    for line in txt.lines() {
        let mut parts = line.trim().splitn(3, '|');
        let (Some(id), Some(name), Some(conn_raw)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let id = id.trim();
        let name = name.trim();
        if id.is_empty()
            || name.is_empty()
            || name.trim_matches(|c: char| c == '?' || c.is_whitespace()).is_empty()
            || out.iter().any(|d: &BtDevice| d.id == id)
        {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let kind = if lower.contains("airpod")
            || lower.contains("head")
            || lower.contains("bud")
            || lower.contains("tws")
            || lower.contains("speaker")
            || lower.contains("audio")
            || lower.contains("sony")
            || lower.contains("jbl")
            || lower.contains("bose")
            || lower.contains("sound")
        {
            BtDeviceKind::Audio
        } else if lower.contains("controller")
            || lower.contains("xbox")
            || lower.contains("dualsense")
            || lower.contains("dualshock")
            || lower.contains("gamepad")
        {
            BtDeviceKind::Controller
        } else {
            BtDeviceKind::Other
        };
        let connected = conn_raw.trim().eq_ignore_ascii_case("True");
        out.push(BtDevice {
            id: id.to_string(),
            name: name.to_string(),
            connected,
            pending: false,
            kind,
        });
    }
    // Stable sort by unique InstanceId so devices NEVER shuffle array indices between refreshes!
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out.truncate(5);
    out
}

fn query_audio_outputs() -> Vec<AudioEndpoint> {
    // Instant (<1ms) pure-COM IMMDeviceEnumerator — returns real MMDevice IDs & true active default!
    let real = crate::audio_switch::list_active_audio_outputs();
    let mut out = Vec::with_capacity(real.len().min(4));
    for ep in real.into_iter().take(4) {
        let lower = ep.name.to_ascii_lowercase();
        let kind = if lower.contains("head")
            || lower.contains("ear")
            || lower.contains("pod")
            || lower.contains("tws")
            || lower.contains("hands-free")
            || lower.contains("wireless")
            || lower.contains("stereo") && lower.contains("bt")
        {
            AudioKind::Headphones
        } else if lower.contains("hdmi")
            || lower.contains("display")
            || lower.contains("monitor")
            || lower.contains("nvidia")
            || lower.contains("digital")
        {
            AudioKind::Display
        } else {
            AudioKind::Speakers
        };
        out.push(AudioEndpoint {
            id: ep.id,
            name: ep.name,
            kind,
            active: ep.is_default,
        });
    }
    out
}

fn query_running_tray_apps() -> Vec<TrayAppInfo> {
    let candidates: &[(&str, &str, TrayGlyphKind, &str, &str)] = &[
        ("steam", "Steam", TrayGlyphKind::Gamepad, "steam://open/main", ""),
        ("discord", "Discord", TrayGlyphKind::Discord, "discord://", ""),
        ("spotify", "Spotify", TrayGlyphKind::Music, "spotify:", ""),
        ("whatsapp.root", "WhatsApp", TrayGlyphKind::Chat, "whatsapp:", ""),
        ("whatsapp", "WhatsApp", TrayGlyphKind::Chat, "whatsapp:", ""),
        ("telegram", "Telegram", TrayGlyphKind::Plane, "tg://", ""),
        ("applemusic", "Apple Music", TrayGlyphKind::Music, "shell:AppsFolder\\AppleInc.AppleMusicWin_nzyj5cx40ttqa!App", ""),
        ("localsend_app", "LocalSend", TrayGlyphKind::Plane, "localsend_app.exe", ""),
        ("obs64", "OBS Studio", TrayGlyphKind::Drop, "obs64.exe", ""),
        ("riotclientservices", "Riot Client", TrayGlyphKind::Gamepad, "RiotClientServices.exe", ""),
        ("onedrive", "OneDrive", TrayGlyphKind::Cloud, "explorer.exe", "shell:OneDrive"),
        ("rainmeter", "Rainmeter", TrayGlyphKind::Drop, "Rainmeter.exe", ""),
        ("translucenttb", "TranslucentTB", TrayGlyphKind::DockBar, "TranslucentTB.exe", ""),
        ("nvidia overlay", "NVIDIA", TrayGlyphKind::Nvidia, "nvidia:", ""),
        ("nvcontainer", "NVIDIA", TrayGlyphKind::Nvidia, "nvidia:", ""),
        ("securityhealthsystray", "Windows Security", TrayGlyphKind::Cloud, "windowsdefender:", ""),
        ("powertoys", "PowerToys", TrayGlyphKind::DockBar, "PowerToys.exe", ""),
        ("sharex", "ShareX", TrayGlyphKind::Drop, "ShareX.exe", ""),
    ];

    let script = "Get-Process -ErrorAction SilentlyContinue | Select-Object -ExpandProperty ProcessName -Unique";
    let Ok(res) = Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    let procs: Vec<String> = String::from_utf8_lossy(&res.stdout)
        .lines()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut found = Vec::new();
    for (exe_key, label, glyph, cmd, args) in candidates {
        if found.iter().any(|a: &TrayAppInfo| a.label.eq_ignore_ascii_case(label)) {
            continue;
        }
        if procs.iter().any(|p| p == *exe_key) {
            found.push(TrayAppInfo {
                exe_key: (*exe_key).to_string(),
                label: (*label).to_string(),
                glyph: *glyph,
                cmd: (*cmd).to_string(),
                args: (*args).to_string(),
            });
        }
        if found.len() >= 12 {
            break;
        }
    }
    found
}

fn tray_app_sprite(exe_key: &str) -> Option<Canvas> {
    match exe_key.to_ascii_lowercase().as_str() {
        "steam" => Some(crate::macos_icons::steam_icon()),
        "discord" => Some(crate::macos_icons::discord_icon()),
        "spotify" => Some(crate::macos_icons::spotify_icon()),
        "whatsapp" | "whatsapp.root" => Some(crate::macos_icons::whatsapp_icon()),
        "telegram" => Some(crate::macos_icons::telegram_icon()),
        "applemusic" => Some(crate::macos_icons::apple_music_icon()),
        "localsend_app" => Some(crate::macos_icons::localsend_icon()),
        "obs64" => Some(crate::macos_icons::obs_icon()),
        "riotclientservices" => Some(crate::macos_icons::riot_icon()),
        _ => None,
    }
}

/// Real Windows Power actions for the SupremacyUI-style Top Bar Power menu.
pub fn execute_power_lock() {
    #[link(name = "user32")]
    extern "system" {
        fn LockWorkStation() -> i32;
    }
    unsafe {
        let _ = LockWorkStation();
    }
}

pub fn execute_power_sleep() {
    let _ = Command::new("rundll32.exe")
        .args(["powrprof.dll,SetSuspendState", "0,1,0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub fn execute_power_restart() {
    let _ = Command::new("shutdown")
        .args(["/r", "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub fn execute_power_shutdown() {
    let _ = Command::new("shutdown")
        .args(["/s", "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub fn execute_power_sign_out() {
    let _ = Command::new("shutdown")
        .args(["/l"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Focus an existing window belonging to `exe_key` if present, otherwise launch via shell.
pub fn activate_tray_app(app: &TrayAppInfo) {
    struct SearchCtx {
        exe_key: String,
        found: HWND,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut SearchCtx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return BOOL(1);
        }
        if let Ok(proc_h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                proc_h,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = windows::Win32::Foundation::CloseHandle(proc_h);
            if ok {
                let path = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
                if path.contains(&ctx.exe_key) {
                    let mut rect = windows::Win32::Foundation::RECT::default();
                    if windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rect)
                        .is_ok()
                        && (rect.right - rect.left) >= 120
                        && (rect.bottom - rect.top) >= 80
                    {
                        ctx.found = hwnd;
                        return BOOL(0);
                    }
                }
            }
        }
        BOOL(1)
    }

    let mut ctx = SearchCtx {
        exe_key: app.exe_key.to_ascii_lowercase(),
        found: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut _ as isize));
        if !ctx.found.0.is_null() {
            if IsIconic(ctx.found).as_bool() {
                let _ = ShowWindow(ctx.found, SW_RESTORE);
            } else {
                let _ = ShowWindow(ctx.found, SW_SHOW);
            }
            let _ = SetForegroundWindow(ctx.found);
            return;
        }
    }
    let args_opt = if app.args.is_empty() {
        None
    } else {
        Some(app.args.as_str())
    };
    shell_open(&app.cmd, args_opt);
}

/// Terminate a background/tray process cleanly via `taskkill`.
pub fn quit_tray_app(app: &TrayAppInfo) {
    let exe_img = if app.exe_key.to_ascii_lowercase().ends_with(".exe") {
        app.exe_key.clone()
    } else {
        format!("{}.exe", app.exe_key)
    };
    std::thread::spawn(move || {
        let _ = Command::new("taskkill")
            .args(["/IM", &exe_img, "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    });
}

/// Render a crisp Liquid Glass pill tooltip directly under a hovered Top Bar tray icon.
pub fn render_tray_tooltip(
    hwnd: HWND,
    anchor_cx: i32,
    bar_h: i32,
    label: &str,
    cfg: &Config,
    wallpaper_bg: Option<&BackdropBuffer>,
) {
    let w = (label.chars().count() as i32 * 7 + 26).max(64);
    let h = 24;
    let sw = screen_width();
    let wx = (anchor_cx - w / 2).clamp(8, (sw - w - 8).max(8));
    let wy = bar_h + 5;
    let theme = Theme::from_dark(cfg.dark_mode);
    let mut c = Canvas::new(w, h);
    c.clear(Rgba::new(0, 0, 0, 0));
    c.draw_liquid_glass_panel(
        0.0,
        0.0,
        w as f32,
        h as f32,
        12.0,
        wx,
        wy,
        wallpaper_bg,
        theme.menu_body,
        theme.glass_sheen,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    c.draw_text_shadow(label, 0, 0, w, h, 11, 2, 1, theme.text_primary);
    c.present(hwnd, wx, wy);
}

/// Enumerate all installed Windows keyboard layouts (`GetKeyboardLayoutList`) and mark the active one.
pub fn query_input_languages(target_fg: HWND) -> Vec<InputLangItem> {
    const LOCALE_SENGLISHLANGUAGENAME: u32 = 0x1001;
    const LOCALE_SENGLISHCOUNTRYNAME: u32 = 0x1002;
    #[link(name = "user32")]
    extern "system" {
        fn GetKeyboardLayoutList(nbuff: i32, lplist: *mut isize) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocaleInfoW(locale: u32, lctype: u32, lp_lc_data: *mut u16, cch_data: i32) -> i32;
    }

    let active_hkl = crate::topbar::active_input_hkl(target_fg);
    let mut out = Vec::new();
    unsafe {
        let count = GetKeyboardLayoutList(0, std::ptr::null_mut());
        if count <= 0 {
            return out;
        }
        let mut hkls = vec![0isize; count as usize];
        let got = GetKeyboardLayoutList(count, hkls.as_mut_ptr());
        for &hkl in hkls.iter().take(got.max(0) as usize) {
            let lang_id = (hkl as usize & 0xFFFF) as u32;
            let code_bytes = crate::topbar::hkl_lang_code(hkl);
            let code = std::str::from_utf8(&code_bytes).unwrap_or("EN").to_string();

            let mut lang_buf = [0u16; 64];
            let l_len = GetLocaleInfoW(
                lang_id,
                LOCALE_SENGLISHLANGUAGENAME,
                lang_buf.as_mut_ptr(),
                lang_buf.len() as i32,
            );
            let lang_name = if l_len > 1 {
                String::from_utf16_lossy(&lang_buf[..(l_len - 1) as usize])
            } else {
                code.clone()
            };

            let mut ctry_buf = [0u16; 64];
            let c_len = GetLocaleInfoW(
                lang_id,
                LOCALE_SENGLISHCOUNTRYNAME,
                ctry_buf.as_mut_ptr(),
                ctry_buf.len() as i32,
            );
            let country = if c_len > 1 {
                String::from_utf16_lossy(&ctry_buf[..(c_len - 1) as usize])
            } else {
                String::new()
            };

            let display = if !country.is_empty() && !lang_name.eq_ignore_ascii_case(&country) {
                let short_ctry = match country.as_str() {
                    "United States" => "US",
                    "United Kingdom" => "UK",
                    other => other,
                };
                format!("{} ({})", lang_name, short_ctry)
            } else {
                lang_name
            };

            let is_active = hkl == active_hkl
                || ((hkl as usize & 0xFFFF) == (active_hkl as usize & 0xFFFF) && out.iter().all(|x: &InputLangItem| !x.active));
            out.push(InputLangItem {
                hkl,
                code,
                name: display,
                active: is_active,
            });
        }
    }
    // Deduplicate exact identical HKL values if any
    out.dedup_by_key(|x| x.hkl);
    // Ensure at most one exact active match
    if let Some(exact_idx) = out.iter().position(|x| x.hkl == active_hkl) {
        for (i, it) in out.iter_mut().enumerate() {
            it.active = i == exact_idx;
        }
    }
    out
}

/// Actually switch the active Windows keyboard layout on the target foreground app + child focus control!
pub fn switch_input_language(target_fg: HWND, hkl_raw: isize) -> [u8; 2] {
    use windows::Win32::Foundation::WPARAM;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetGUIThreadInfo, GetShellWindow, PostMessageW, GUITHREADINFO,
    };
    const WM_INPUTLANGCHANGEREQUEST: u32 = 0x0050;
    const KLF_ACTIVATE: u32 = 0x0000_0001;
    const KLF_SETFORPROCESS: u32 = 0x0000_0100;
    #[link(name = "user32")]
    extern "system" {
        fn ActivateKeyboardLayout(hkl: isize, flags: u32) -> isize;
    }

    unsafe {
        let _ = ActivateKeyboardLayout(hkl_raw, KLF_ACTIVATE | KLF_SETFORPROCESS);
        let target = if !target_fg.0.is_null() {
            target_fg
        } else {
            let fg = GetForegroundWindow();
            if !fg.0.is_null() {
                fg
            } else {
                GetShellWindow()
            }
        };
        if !target.0.is_null() {
            let _ = SetForegroundWindow(target);
            let _ = PostMessageW(target, WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl_raw));
            let tid = GetWindowThreadProcessId(target, None);
            if tid != 0 {
                let mut gti = GUITHREADINFO {
                    cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                if GetGUIThreadInfo(tid, &mut gti).is_ok()
                    && !gti.hwndFocus.0.is_null()
                    && gti.hwndFocus.0 != target.0
                {
                    let _ = PostMessageW(
                        gti.hwndFocus,
                        WM_INPUTLANGCHANGEREQUEST,
                        WPARAM(0),
                        LPARAM(hkl_raw),
                    );
                }
            }
        }
    }
    crate::topbar::hkl_lang_code(hkl_raw)
}
