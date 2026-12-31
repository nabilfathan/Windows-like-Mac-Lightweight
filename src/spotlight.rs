use crate::appbar::{screen_height, screen_width};
use crate::backdrop::BackdropBuffer;
use crate::canvas::{Canvas, Rgba};
use crate::dock::{activate_dock_item, DockItem};
use crate::glass_menu::SettingsTab;
use crate::state::Config;
use crate::theme::Theme;
use crate::tray::shell_open;
use std::time::Instant;
use windows::Win32::Foundation::HWND;

pub const SPOT_W: i32 = 560;
const BAR_H: i32 = 56;
const ROW_H: i32 = 40;
const MAX_RESULTS: usize = 7;

#[derive(Clone)]
pub enum SpotAction {
    DockIdx(usize),
    OpenSettings(SettingsTab),
    OpenControlCenter,
    ToggleKeyboard,
    OpenUrl(&'static str),
    OpenFolder(&'static str),
    RestoreWin11,
}

#[derive(Clone)]
pub struct SpotResult {
    pub title: String,
    pub subtitle: String,
    pub badge: &'static str,
    pub badge_col: Rgba,
    pub action: SpotAction,
}

pub struct SpotlightState {
    pub visible: bool,
    pub query: String,
    pub selected: usize,
    pub hovered: i32,
    pub results: Vec<SpotResult>,
    pub last_closed: Instant,
    pub backdrop: Option<BackdropBuffer>,
    pub cached: Option<(Canvas, i32, i32)>,
}

impl SpotlightState {
    pub fn new() -> Self {
        Self {
            visible: false,
            query: String::new(),
            selected: 0,
            hovered: -1,
            results: Vec::new(),
            last_closed: Instant::now() - std::time::Duration::from_secs(5),
            backdrop: None,
            cached: None,
        }
    }

    pub fn window_height(&self) -> i32 {
        if self.results.is_empty() {
            BAR_H + 8
        } else {
            BAR_H + 10 + (self.results.len() as i32 * ROW_H) + 8
        }
    }

    pub fn bounds(&self) -> (i32, i32, i32, i32) {
        let sw = screen_width();
        let sh = screen_height();
        let h = self.window_height();
        let x = (sw - SPOT_W) / 2;
        let y = (sh as f32 * 0.22).round() as i32;
        (x.clamp(12, sw - SPOT_W - 12), y.clamp(44, sh - h - 80), SPOT_W, h)
    }

    pub fn refresh_results(&mut self, dock_items: &[DockItem]) {
        let q = self.query.trim().to_ascii_lowercase();
        let mut out = Vec::new();

        let builtins: &[(&str, &str, &str, Rgba, SpotAction)] = &[
            ("MacyShell Settings", "General, Appearance, Dock & Notch", "SYS", Rgba::rgb(138, 142, 152), SpotAction::OpenSettings(SettingsTab::General)),
            ("Manage Dock Apps", "Add or remove apps from Dock", "DCK", Rgba::rgb(10, 132, 255), SpotAction::OpenSettings(SettingsTab::DesktopDock)),
            ("Control Center", "Wi-Fi, Bluetooth, Brightness & Sound", "CC", Rgba::rgb(94, 92, 230), SpotAction::OpenControlCenter),
            ("On-Screen Keyboard", "Frosted glass virtual keyboard", "KEY", Rgba::rgb(255, 174, 72), SpotAction::ToggleKeyboard),
            ("Windows Settings", "Open ms-settings:", "WIN", Rgba::rgb(10, 132, 255), SpotAction::OpenUrl("ms-settings:")),
            ("Libraries", "Open Windows File Explorer", "DIR", Rgba::rgb(48, 176, 255), SpotAction::OpenFolder("shell:Libraries")),
            ("Recycle Bin", "Open deleted files folder", "BIN", Rgba::rgb(142, 148, 160), SpotAction::OpenFolder("shell:RecycleBinFolder")),
            ("Restore Windows 11", "1-Click restore stock taskbar", "RST", Rgba::rgb(255, 69, 58), SpotAction::RestoreWin11),
        ];

        // Match Dock/installed apps first when searching
        for (i, item) in dock_items.iter().enumerate() {
            if item.is_trash {
                continue;
            }
            let lbl_low = item.label.to_ascii_lowercase();
            let key_low = item.key.to_ascii_lowercase();
            if q.is_empty() && out.len() >= 4 {
                break;
            }
            if q.is_empty() || lbl_low.contains(&q) || key_low.contains(&q) {
                let sub = if item.hwnd.is_some() {
                    "Running · Focus window"
                } else {
                    "Application"
                };
                out.push(SpotResult {
                    title: item.label.clone(),
                    subtitle: sub.to_string(),
                    badge: if item.hwnd.is_some() { "RUN" } else { "APP" },
                    badge_col: if item.hwnd.is_some() {
                        Rgba::rgb(48, 209, 88)
                    } else {
                        Rgba::rgb(10, 132, 255)
                    },
                    action: SpotAction::DockIdx(i),
                });
                if out.len() >= MAX_RESULTS {
                    break;
                }
            }
        }

        if out.len() < MAX_RESULTS {
            for (title, sub, badge, col, act) in builtins {
                if q.is_empty()
                    || title.to_ascii_lowercase().contains(&q)
                    || sub.to_ascii_lowercase().contains(&q)
                {
                    out.push(SpotResult {
                        title: (*title).to_string(),
                        subtitle: (*sub).to_string(),
                        badge,
                        badge_col: *col,
                        action: act.clone(),
                    });
                    if out.len() >= MAX_RESULTS {
                        break;
                    }
                }
            }
        }

        self.results = out;
        if self.selected >= self.results.len() {
            self.selected = self.results.len().saturating_sub(1);
        }
        self.cached = None;
    }

    pub fn push_char(&mut self, ch: char, dock_items: &[DockItem]) {
        if ch == '\x08' {
            self.query.pop();
        } else if ch >= ' ' && self.query.chars().count() < 48 {
            self.query.push(ch);
        }
        self.selected = 0;
        self.refresh_results(dock_items);
    }

    pub fn move_sel(&mut self, delta: i32) {
        if self.results.is_empty() {
            return;
        }
        let n = self.results.len() as i32;
        self.selected = (self.selected as i32 + delta).rem_euclid(n) as usize;
        self.cached = None;
    }

    pub fn hit_test(&self, lx: i32, ly: i32) -> i32 {
        if lx < 8 || lx > SPOT_W - 8 || ly < BAR_H + 8 {
            return -1;
        }
        let idx = (ly - (BAR_H + 8)) / ROW_H;
        if idx >= 0 && (idx as usize) < self.results.len() {
            idx
        } else {
            -1
        }
    }

    pub fn render_canvas(&self, cfg: &Config) -> (Canvas, i32, i32) {
        let (wx, wy, w, h) = self.bounds();
        let theme = Theme::from_dark(cfg.dark_mode);
        let mut c = Canvas::new(w, h);
        c.clear(Rgba::new(0, 0, 0, 0));

        c.draw_liquid_glass_panel(
            2.0,
            2.0,
            (w - 4) as f32,
            (h - 4) as f32,
            20.0,
            wx,
            wy,
            self.backdrop.as_ref(),
            theme.glass_body,
            theme.glass_sheen,
            theme.glass_border,
            theme.glass_shadow,
            cfg.dark_mode,
        );

        let fg = theme.text_primary;
        let fg_sub = theme.text_secondary;
        c.draw_search_icon_themed(28.0, 29.0, fg_sub);

        if self.query.is_empty() {
            c.draw_text("Spotlight Search — apps, settings & commands", 52, 8, w - 120, 42, 16, 0, 0, fg_sub);
        } else {
            let txt = format!("{}|", self.query);
            c.draw_text_shadow(&txt, 52, 8, w - 120, 42, 17, 1, 0, fg);
        }
        c.draw_text("ESC", w - 54, 16, 38, 24, 9, 2, 1, fg_sub);

        if !self.results.is_empty() {
            c.fill_rect(18, BAR_H, w - 36, 1, Rgba::new(255, 255, 255, 22));
            for (i, r) in self.results.iter().enumerate() {
                let ry = BAR_H + 8 + i as i32 * ROW_H;
                let active = i == self.selected || self.hovered == i as i32;
                if active {
                    c.fill_rounded_rect(
                        10.0,
                        ry as f32,
                        (w - 20) as f32,
                        (ROW_H - 4) as f32,
                        10.0,
                        theme.accent,
                    );
                }
                c.fill_rounded_rect(20.0, (ry + 6) as f32, 34.0, 24.0, 7.0, if active {
                    Rgba::new(255, 255, 255, 48)
                } else {
                    r.badge_col
                });
                c.draw_text(r.badge, 20, ry + 6, 34, 24, 9, 3, 1, Rgba::rgb(255, 255, 255));
                let title_col = if active { Rgba::rgb(255, 255, 255) } else { fg };
                let sub_col = if active { Rgba::new(255, 255, 255, 220) } else { fg_sub };
                c.draw_text(&r.title, 64, ry + 2, w - 110, 18, 13, 2, 0, title_col);
                c.draw_text(&r.subtitle, 64, ry + 19, w - 110, 14, 10, 0, 0, sub_col);
                if active {
                    c.draw_text("↵", w - 42, ry, 24, ROW_H - 4, 13, 2, 1, Rgba::rgb(255, 255, 255));
                }
            }
        }

        (c, wx, wy)
    }

    pub fn glass_cards(&self) -> Vec<crate::gpu_glass::GlassCardRect> {
        let (_, _, w, h) = self.bounds();
        vec![crate::gpu_glass::GlassCardRect::new(
            2.0,
            2.0,
            (w - 4) as f32,
            (h - 4) as f32,
            20.0,
        )]
    }

    pub fn present_frame(&self, hwnd: HWND, cfg: &Config, t: f32) {
        let tc = t.clamp(0.0, 1.0);
        let alpha = (tc * 255.0).round() as u8;
        let slide = ((1.0 - tc) * 14.0).round() as i32;
        if let Some((ref c, wx, wy)) = self.cached {
            c.present_alpha(hwnd, wx, wy - slide, alpha);
        } else {
            let (c, wx, wy) = self.render_canvas(cfg);
            c.present_alpha(hwnd, wx, wy - slide, alpha);
        }
    }
}

pub fn execute_spot_action(action: &SpotAction, dock_items: &[DockItem]) {
    match action {
        SpotAction::DockIdx(idx) => {
            if let Some(item) = dock_items.get(*idx) {
                activate_dock_item(item);
            }
        }
        SpotAction::OpenUrl(url) => shell_open(url, None),
        SpotAction::OpenFolder(f) => shell_open("explorer.exe", Some(f)),
        _ => {}
    }
}
