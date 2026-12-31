use crate::appbar::{screen_height, screen_width};
use crate::backdrop::BackdropBuffer;
use crate::canvas::{Canvas, Rgba};
use crate::dock::{DockItem, DOCK_APP_CATALOG};
use crate::gpu_glass::GlassCardRect;
use crate::state::Config;
use crate::theme::{Theme, TOKENS};
use crate::toggle::{ToggleKey, ToggleSwitch};
use std::cell::RefCell;
use windows::Win32::Foundation::HWND;

pub const SETTINGS_W: i32 = 760;
pub const SETTINGS_H: i32 = 520;
const SIDEBAR_W: i32 = 212;
const HEADER_H: i32 = 50;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Appearance,
    DesktopDock,
    MenuBarNotch,
    AboutRestore,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 5] = [
        SettingsTab::General,
        SettingsTab::Appearance,
        SettingsTab::DesktopDock,
        SettingsTab::MenuBarNotch,
        SettingsTab::AboutRestore,
    ];

    pub fn index(self) -> usize {
        match self {
            SettingsTab::General => 0,
            SettingsTab::Appearance => 1,
            SettingsTab::DesktopDock => 2,
            SettingsTab::MenuBarNotch => 3,
            SettingsTab::AboutRestore => 4,
        }
    }

    pub fn from_index(idx: i32) -> Self {
        Self::ALL[idx.rem_euclid(5) as usize]
    }

    pub fn title(self) -> &'static str {
        match self {
            SettingsTab::General => "General",
            SettingsTab::Appearance => "Appearance",
            SettingsTab::DesktopDock => "Desktop & Dock",
            SettingsTab::MenuBarNotch => "Menu Bar & Notch",
            SettingsTab::AboutRestore => "About & Restore",
        }
    }

    fn badge_color(self) -> Rgba {
        match self {
            SettingsTab::General => Rgba::rgb(138, 142, 152),
            SettingsTab::Appearance => Rgba::rgb(52, 56, 68),
            SettingsTab::DesktopDock => Rgba::rgb(10, 132, 255),
            SettingsTab::MenuBarNotch => Rgba::rgb(94, 92, 230),
            SettingsTab::AboutRestore => Rgba::rgb(255, 69, 58),
        }
    }

    pub fn row_keys(self) -> &'static [ToggleKey] {
        match self {
            SettingsTab::General => &[
                ToggleKey::TopBar,
                ToggleKey::HideTaskbar,
                ToggleKey::SafeRegistryTweaks,
                ToggleKey::StartWithWindows,
            ],
            SettingsTab::Appearance => &[
                ToggleKey::DarkMode,
                ToggleKey::RoundedCorners,
                ToggleKey::TrafficLights,
            ],
            SettingsTab::DesktopDock => &[
                ToggleKey::Dock,
                ToggleKey::DockAutoHide,
                ToggleKey::DockMagnification,
            ],
            SettingsTab::MenuBarNotch => &[
                ToggleKey::TopBar,
                ToggleKey::Notch,
                ToggleKey::NotchHoverExpand,
            ],
            SettingsTab::AboutRestore => &[],
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum MenuCommand {
    None,
    OpenSettingsTab(SettingsTab),
    OpenControlCenter,
    WinQuickSettings,
    OpenWindowsSettings,
    NewLibrariesWindow,
    OpenConfigFile,
    ReloadConfig,
    ClipboardHistory,
    SendCtrl(u8),
    SendCtrlShift(u8),
    SendAlt(u8),
    SendKey(u8),
    SendF11,
    MediaToggle,
    MediaPrev,
    MediaNext,
    MediaMute,
    GoHome,
    GoLibraries,
    GoDesktop,
    GoDownloads,
    GoDocuments,
    GoMacyDrop,
    GoTrash,
    WinMinimize,
    WinMaximize,
    WinClose,
    ToggleKeyCmd(ToggleKey),
    SetDockIconSize(i32),
    SetGlassTint(f32),
    SetDarkMode(bool),
    ToggleDockAppIdx(usize),
    ResetDockApps,
    DockOpen,
    DockNewInstance,
    DockPinToggle,
    DockShowInExplorer,
    DockCloseWin,
    ToggleKeyboard,
    TrayOpenApp,
    TrayOpenWinTray,
    TrayQuitApp,
    RestoreWin11,
    QuitMacyShell,
}

#[derive(Clone)]
pub struct GlassMenuEntry {
    pub label: String,
    pub shortcut: &'static str,
    pub checked: bool,
    pub separator_before: bool,
    pub danger: bool,
    pub cmd: MenuCommand,
}

#[derive(Clone)]
pub enum GlassOverlayKind {
    Hidden,
    PopupMenu {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        pointer_x: Option<f32>,
        entries: Vec<GlassMenuEntry>,
        hovered: i32,
    },
    SettingsPanel {
        x: i32,
        y: i32,
        tab: SettingsTab,
        dock_apps_mode: bool,
        hovered_tab: i32,
        hovered_row: i32,
        hovered_chip: i32,
        focused_row: i32,
        hovered_btn: i32,
        hovered_traffic: i32,
        dragging_window: bool,
        drag_off_x: i32,
        drag_off_y: i32,
        dragging_size_slider: bool,
        dragging_glass_slider: bool,
    },
}

struct GlassBaseCache {
    x: i32,
    y: i32,
    dark_mode: bool,
    tint_bits: u32,
    backdrop_ver: u64,
    canvas: Canvas,
}

pub struct GlassOverlayState {
    pub kind: GlassOverlayKind,
    pub toggles: [ToggleSwitch; 12],
    base_cache: RefCell<Option<GlassBaseCache>>,
}

fn toggle_subtitle(key: ToggleKey) -> &'static str {
    match key {
        ToggleKey::TopBar => "Transparent floating bar with live indicators",
        ToggleKey::Notch => "Media, notifications, LAN/QR dropzone & utils",
        ToggleKey::NotchHoverExpand => "Morph open smoothly when hovering top center",
        ToggleKey::Dock => "Show the macOS Liquid Glass dock at the bottom",
        ToggleKey::DockAutoHide => "Only appear when pointer touches bottom edge",
        ToggleKey::DockMagnification => "Smooth spring zoom on icon hover",
        ToggleKey::RoundedCorners => "Apply rounded DWM corners to Windows 11 apps",
        ToggleKey::TrafficLights => "Show macOS window buttons on safe apps (Alt+Shift+T)",
        ToggleKey::HideTaskbar => "Runtime auto-hide Windows taskbar (restorable)",
        ToggleKey::DarkMode => "Switch between dark and light Liquid Glass",
        ToggleKey::SafeRegistryTweaks => "Align snapshot-protected taskbar tweaks",
        ToggleKey::StartWithWindows => "Launch MacyShell automatically on startup",
    }
}

fn toggle_title(key: ToggleKey) -> &'static str {
    match key {
        ToggleKey::TopBar => "Show Top Menu Bar",
        ToggleKey::Notch => "Show Aya Dynamic Notch",
        ToggleKey::NotchHoverExpand => "Auto-expand Notch on hover",
        ToggleKey::Dock => "Show Floating Dock",
        ToggleKey::DockAutoHide => "Hide the Dock automatically",
        ToggleKey::DockMagnification => "Icon magnification",
        ToggleKey::RoundedCorners => "Rounded window corners",
        ToggleKey::TrafficLights => "Traffic Lights overlay",
        ToggleKey::HideTaskbar => "Hide Windows taskbar",
        ToggleKey::DarkMode => "Dark Liquid Glass",
        ToggleKey::SafeRegistryTweaks => "Safe registry tweaks",
        ToggleKey::StartWithWindows => "Open when Windows signs in",
    }
}

fn dock_size_from_lx(lx: i32) -> i32 {
    let sx = (SIDEBAR_W + 38) as f32;
    let sw = 216.0f32;
    let t = ((lx as f32 - sx) / sw).clamp(0.0, 1.0);
    (38.0 + t * 16.0).round() as i32
}

fn glass_tint_from_lx(lx: i32) -> f32 {
    let sx = (SIDEBAR_W + 38) as f32;
    let sw = 280.0f32;
    ((lx as f32 - sx) / sw).clamp(0.0, 1.0)
}

impl GlassOverlayState {
    pub fn new(cfg: &Config) -> Self {
        let keys = [
            ToggleKey::TopBar,
            ToggleKey::Notch,
            ToggleKey::NotchHoverExpand,
            ToggleKey::Dock,
            ToggleKey::DockAutoHide,
            ToggleKey::DockMagnification,
            ToggleKey::RoundedCorners,
            ToggleKey::TrafficLights,
            ToggleKey::HideTaskbar,
            ToggleKey::DarkMode,
            ToggleKey::SafeRegistryTweaks,
            ToggleKey::StartWithWindows,
        ];
        Self {
            kind: GlassOverlayKind::Hidden,
            toggles: keys.map(|k| ToggleSwitch::new(k, cfg)),
            base_cache: RefCell::new(None),
        }
    }

    pub fn invalidate_cache(&self) {
        *self.base_cache.borrow_mut() = None;
    }

    pub fn is_visible(&self) -> bool {
        !matches!(self.kind, GlassOverlayKind::Hidden)
    }

    pub fn is_dragging(&self) -> bool {
        matches!(
            self.kind,
            GlassOverlayKind::SettingsPanel {
                dragging_window: true,
                ..
            } | GlassOverlayKind::SettingsPanel {
                dragging_size_slider: true,
                ..
            } | GlassOverlayKind::SettingsPanel {
                dragging_glass_slider: true,
                ..
            }
        )
    }

    pub fn hide(&mut self) {
        self.kind = GlassOverlayKind::Hidden;
    }

    pub fn find_toggle(&self, key: ToggleKey) -> &ToggleSwitch {
        self.toggles
            .iter()
            .find(|t| t.key == key)
            .unwrap_or(&self.toggles[0])
    }

    pub fn step_toggles(&mut self, cfg: &Config, dt: f32) -> bool {
        let mut moving = false;
        for t in &mut self.toggles {
            if t.step(cfg, dt) {
                moving = true;
            }
        }
        moving
    }

    pub fn open_settings(&mut self, bar_h: i32) {
        self.open_settings_tab(bar_h, SettingsTab::DesktopDock);
    }

    pub fn open_settings_tab(&mut self, bar_h: i32, tab: SettingsTab) {
        let sw = screen_width();
        let sh = screen_height();
        let x = ((sw - SETTINGS_W) / 2).max(12);
        let y = ((sh - SETTINGS_H) / 2).max(bar_h + 16);
        self.invalidate_cache();
        self.kind = GlassOverlayKind::SettingsPanel {
            x,
            y,
            tab,
            dock_apps_mode: false,
            hovered_tab: -1,
            hovered_row: -1,
            hovered_chip: -1,
            focused_row: 0,
            hovered_btn: -1,
            hovered_traffic: -1,
            dragging_window: false,
            drag_off_x: 0,
            drag_off_y: 0,
            dragging_size_slider: false,
            dragging_glass_slider: false,
        };
    }

    pub fn open_popup(
        &mut self,
        desired_x: i32,
        desired_y: i32,
        entries: Vec<GlassMenuEntry>,
        anchor_bottom: bool,
    ) {
        let w = 258;
        let mut h = 20;
        for e in &entries {
            if e.separator_before {
                h += 9;
            }
            h += 28;
        }
        if anchor_bottom {
            h += 9;
        }
        let sw = screen_width();
        let sh = screen_height();
        let x = desired_x.clamp(8, (sw - w - 8).max(8));
        let raw_y = if anchor_bottom {
            desired_y - h - 8
        } else {
            desired_y
        };
        let y = raw_y.clamp(8, (sh - h - 8).max(8));
        let pointer_x = if anchor_bottom {
            Some(((desired_x + 100 - x) as f32).clamp(24.0, (w - 24) as f32))
        } else {
            None
        };
        self.kind = GlassOverlayKind::PopupMenu {
            x,
            y,
            w,
            h,
            pointer_x,
            entries,
            hovered: -1,
        };
    }

    pub fn bounds(&self) -> Option<(i32, i32, i32, i32)> {
        match &self.kind {
            GlassOverlayKind::Hidden => None,
            GlassOverlayKind::PopupMenu { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
            GlassOverlayKind::SettingsPanel { x, y, .. } => Some((*x, *y, SETTINGS_W, SETTINGS_H)),
        }
    }

    pub fn stop_drag(&mut self) {
        if let GlassOverlayKind::SettingsPanel {
            dragging_window,
            dragging_size_slider,
            dragging_glass_slider,
            ..
        } = &mut self.kind
        {
            *dragging_window = false;
            *dragging_size_slider = false;
            *dragging_glass_slider = false;
        }
    }

    pub fn on_drag_move(&mut self, screen_x: i32, screen_y: i32, lx: i32) -> (bool, MenuCommand) {
        if let GlassOverlayKind::SettingsPanel {
            x,
            y,
            dragging_window,
            drag_off_x,
            drag_off_y,
            dragging_size_slider,
            dragging_glass_slider,
            ..
        } = &mut self.kind
        {
            if *dragging_window {
                let sw = screen_width();
                let sh = screen_height();
                *x = (screen_x - *drag_off_x).clamp(-SETTINGS_W + 120, sw - 120);
                *y = (screen_y - *drag_off_y).clamp(32, sh - 60);
                return (true, MenuCommand::None);
            }
            if *dragging_size_slider {
                return (true, MenuCommand::SetDockIconSize(dock_size_from_lx(lx)));
            }
            if *dragging_glass_slider {
                return (true, MenuCommand::SetGlassTint(glass_tint_from_lx(lx)));
            }
        }
        (false, MenuCommand::None)
    }

    #[allow(dead_code)]
    pub fn active_tab_toggle_key(&self, row_idx: i32) -> Option<ToggleKey> {
        if let GlassOverlayKind::SettingsPanel { tab, .. } = &self.kind {
            let keys = tab.row_keys();
            if !keys.is_empty() {
                return Some(keys[row_idx.rem_euclid(keys.len() as i32) as usize]);
            }
        }
        None
    }

    pub fn render_to_canvas(
        &self,
        cfg: &Config,
        backdrop: Option<&BackdropBuffer>,
    ) -> Option<(Canvas, i32, i32)> {
        let theme = Theme::from_dark(cfg.dark_mode);
        let GlassOverlayKind::PopupMenu {
            x,
            y,
            w,
            h,
            pointer_x,
            entries,
            hovered,
        } = &self.kind
        else {
            return None;
        };
        let panel_h = if pointer_x.is_some() { *h - 9 } else { *h };
        let mut c = Canvas::new(*w, *h);
        c.clear(Rgba::new(0, 0, 0, 0));
        c.draw_liquid_glass_panel(
            2.0,
            2.0,
            (*w - 4) as f32,
            (panel_h - 4) as f32,
            TOKENS.r_menu,
            *x,
            *y,
            backdrop,
            theme.menu_body,
            theme.glass_sheen,
            theme.glass_border,
            theme.glass_shadow,
            cfg.dark_mode,
        );
        if let Some(px) = pointer_x {
            let py0 = (panel_h - 3) as f32;
            c.fill_triangle(*px - 8.0, py0, *px + 8.0, py0, *px, py0 + 9.0, theme.menu_body);
        }
        let mut cy = 8;
        for (idx, e) in entries.iter().enumerate() {
            if e.separator_before {
                c.fill_rect(14, cy + 4, *w - 28, 1, theme.divider);
                cy += 9;
            }
            let is_hov = *hovered == idx as i32;
            if is_hov {
                let pill_col = if e.danger {
                    theme.danger
                } else {
                    theme.menu_hover
                };
                c.fill_rounded_rect(7.0, cy as f32, (*w - 14) as f32, 26.0, 8.0, pill_col);
            }
            let fg = if is_hov {
                Rgba::rgb(255, 255, 255)
            } else if e.danger {
                theme.danger
            } else {
                theme.text_primary
            };
            if e.checked {
                c.fill_circle(
                    17.0,
                    cy as f32 + 13.0,
                    3.0,
                    if is_hov {
                        Rgba::rgb(255, 255, 255)
                    } else {
                        theme.accent
                    },
                );
            }
            // Authentic macOS 13pt clean CoreText typography (NO black 1px drop shadow inside menus!)
            c.draw_text(&e.label, 24, cy, *w - 94, 26, 13, 1, 0, fg);
            if !e.shortcut.is_empty() {
                let sc_col = if is_hov {
                    Rgba::new(255, 255, 255, 225)
                } else {
                    theme.text_secondary
                };
                c.draw_text(e.shortcut, *w - 86, cy, 70, 26, 11, 0, 2, sc_col);
            }
            cy += 28;
        }
        Some((c, *x, *y))
    }

    pub fn glass_cards(&self) -> Vec<GlassCardRect> {
        match &self.kind {
            GlassOverlayKind::Hidden => Vec::new(),
            GlassOverlayKind::PopupMenu { w, h, pointer_x, .. } => {
                let panel_h = if pointer_x.is_some() { *h - 9 } else { *h };
                vec![GlassCardRect::new(
                    2.0,
                    2.0,
                    (*w - 4) as f32,
                    (panel_h - 4) as f32,
                    TOKENS.r_menu,
                )]
            }
            GlassOverlayKind::SettingsPanel { .. } => {
                vec![GlassCardRect::new(
                    2.0,
                    2.0,
                    (SETTINGS_W - 4) as f32,
                    (SETTINGS_H - 4) as f32,
                    14.0,
                )]
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        hwnd: HWND,
        cfg: &Config,
        backdrop: Option<&BackdropBuffer>,
        wallpaper_bg: Option<&BackdropBuffer>,
        dock_items: &[DockItem],
        master_alpha: u8,
    ) {
        if master_alpha <= 2 {
            return;
        }
        let is_popup = matches!(self.kind, GlassOverlayKind::PopupMenu { .. });
        if let Some((c, x, y)) = self.render_overlay_canvas(cfg, backdrop, wallpaper_bg, dock_items) {
            let slide = if is_popup {
                ((255 - master_alpha) as f32 / 255.0 * 9.0).round() as i32
            } else {
                0
            };
            c.present_alpha(hwnd, x, y - slide, master_alpha);
        }
    }

    pub fn render_overlay_canvas(
        &self,
        cfg: &Config,
        backdrop: Option<&BackdropBuffer>,
        wallpaper_bg: Option<&BackdropBuffer>,
        dock_items: &[DockItem],
    ) -> Option<(Canvas, i32, i32)> {
        let theme = Theme::from_dark(cfg.dark_mode);
        match &self.kind {
            GlassOverlayKind::Hidden => None,
            GlassOverlayKind::PopupMenu { .. } => self.render_to_canvas(cfg, backdrop),
            GlassOverlayKind::SettingsPanel {
                x,
                y,
                tab,
                dock_apps_mode,
                hovered_tab,
                hovered_row,
                hovered_chip,
                focused_row,
                hovered_btn,
                hovered_traffic,
                ..
            } => {
                // Unified heavy-frosted glassmorphism across BOTH left sidebar & right pane
                let (pane_overlay, card_bg, card_border, txt_main, txt_sub, div_col, sidebar_tint) =
                    if cfg.dark_mode {
                        (
                            Rgba::new(22, 28, 40, 114),
                            Rgba::new(255, 250, 242, 16),
                            Rgba::new(255, 244, 228, 34),
                            Rgba::rgb(252, 250, 247),
                            Rgba::rgb(178, 186, 202),
                            Rgba::new(255, 244, 228, 28),
                            Rgba::new(34, 42, 58, 118),
                        )
                    } else {
                        (
                            Rgba::new(248, 248, 252, 116),
                            Rgba::new(255, 255, 255, 180),
                            Rgba::new(20, 24, 34, 18),
                            Rgba::rgb(22, 26, 36),
                            Rgba::rgb(92, 100, 116),
                            Rgba::new(20, 24, 34, 18),
                            Rgba::new(240, 244, 252, 158),
                        )
                    };

                // Reuse cached optical Liquid Glass sheet so toggles, hover & fade run at 120 FPS (<0.2ms)!
                let tint_bits = cfg.glass_tint.to_bits();
                let bg_ver = backdrop.map(|b| b.version).unwrap_or(0);
                let mut cache_ref = self.base_cache.borrow_mut();
                let need_rebuild = !matches!(
                    cache_ref.as_ref(),
                    Some(bc)
                        if bc.x == *x
                            && bc.y == *y
                            && bc.dark_mode == cfg.dark_mode
                            && bc.tint_bits == tint_bits
                            && bc.backdrop_ver == bg_ver
                );
                if need_rebuild {
                    let mut base = Canvas::new(SETTINGS_W, SETTINGS_H);
                    base.clear(Rgba::new(0, 0, 0, 0));
                    base.draw_liquid_glass_panel(
                        2.0,
                        2.0,
                        (SETTINGS_W - 4) as f32,
                        (SETTINGS_H - 4) as f32,
                        14.0,
                        *x,
                        *y,
                        backdrop,
                        sidebar_tint,
                        theme.glass_sheen,
                        theme.glass_border,
                        theme.glass_shadow,
                        cfg.dark_mode,
                    );
                    // Slightly deeper translucent glass tint on the right content pane (zero double-blend seam!)
                    let pane_x0 = SIDEBAR_W as f32;
                    let pane_r = 13.0f32;
                    let pane_right = (SETTINGS_W - 3) as f32;
                    let pane_bot = (SETTINGS_H - 3) as f32;
                    for py in 3..(SETTINGS_H - 3) {
                        let row = (py * SETTINGS_W) as usize;
                        let pyf = py as f32 + 0.5;
                        for px in SIDEBAR_W..(SETTINGS_W - 3) {
                            let pxf = px as f32 + 0.5;
                            let mut cov = 1.0f32;
                            if pxf > pane_right - pane_r && pyf < 3.0 + pane_r {
                                let dx = pxf - (pane_right - pane_r);
                                let dy = pyf - (3.0 + pane_r);
                                cov = (0.5 - ((dx * dx + dy * dy).sqrt() - pane_r)).clamp(0.0, 1.0);
                            } else if pxf > pane_right - pane_r && pyf > pane_bot - pane_r {
                                let dx = pxf - (pane_right - pane_r);
                                let dy = pyf - (pane_bot - pane_r);
                                cov = (0.5 - ((dx * dx + dy * dy).sqrt() - pane_r)).clamp(0.0, 1.0);
                            }
                            if cov > 0.002 && pxf >= pane_x0 {
                                let idx = row + px as usize;
                                base.pixels[idx] =
                                    crate::canvas::blend_pixel(base.pixels[idx], pane_overlay, cov);
                            }
                        }
                    }
                    base.fill_rect(SIDEBAR_W, 3, 1, SETTINGS_H - 6, div_col);
                    *cache_ref = Some(GlassBaseCache {
                        x: *x,
                        y: *y,
                        dark_mode: cfg.dark_mode,
                        tint_bits,
                        backdrop_ver: bg_ver,
                        canvas: base,
                    });
                }
                let mut c = cache_ref.as_ref().unwrap().canvas.clone();
                drop(cache_ref);

                // --- Left Sidebar: macOS Traffic Lights ---
                let lights = [
                    (20.0f32, Rgba::rgb(255, 95, 87)),
                    (40.0, Rgba::rgb(255, 189, 46)),
                    (60.0, Rgba::rgb(40, 200, 64)),
                ];
                for (i, (lx, col)) in lights.iter().enumerate() {
                    let is_h = *hovered_traffic == i as i32;
                    c.fill_circle(*lx, 22.0, 6.0, *col);
                    c.stroke_circle(*lx, 22.0, 6.0, 0.7, Rgba::new(0, 0, 0, 42));
                    if is_h && i == 0 {
                        c.draw_line(*lx - 2.6, 19.4, *lx + 2.6, 24.6, 1.2, Rgba::rgb(90, 12, 8));
                        c.draw_line(*lx + 2.6, 19.4, *lx - 2.6, 24.6, 1.2, Rgba::rgb(90, 12, 8));
                    } else if is_h && i == 1 {
                        c.draw_line(*lx - 3.0, 22.0, *lx + 3.0, 22.0, 1.2, Rgba::rgb(110, 74, 0));
                    }
                }

                // Sidebar Brand Badge
                c.fill_rounded_rect(
                    14.0,
                    44.0,
                    (SIDEBAR_W - 28) as f32,
                    30.0,
                    9.0,
                    Rgba::new(255, 255, 255, if cfg.dark_mode { 28 } else { 150 }),
                );
                c.draw_text("MacyShell", 26, 44, 120, 30, 12, 3, 0, theme.text_primary);
                c.draw_text("v0.4", SIDEBAR_W - 58, 44, 34, 30, 10, 1, 2, theme.text_secondary);

                // Sidebar 5 Category Rows
                for (i, stab) in SettingsTab::ALL.iter().enumerate() {
                    let ry = 88 + i as i32 * 36;
                    let active = *tab == *stab;
                    let hov = *hovered_tab == i as i32;
                    if active {
                        c.fill_rounded_rect(
                            10.0,
                            ry as f32,
                            (SIDEBAR_W - 20) as f32,
                            30.0,
                            8.0,
                            theme.accent,
                        );
                    } else if hov {
                        c.fill_rounded_rect(
                            10.0,
                            ry as f32,
                            (SIDEBAR_W - 20) as f32,
                            30.0,
                            8.0,
                            Rgba::new(255, 255, 255, if cfg.dark_mode { 26 } else { 110 }),
                        );
                    }
                    c.draw_rounded_icon_badge(18.0, (ry + 5) as f32, 20.0, stab.badge_color());
                    // Tiny white glyph inside each colored badge
                    let icx = 28.0;
                    let icy = ry as f32 + 15.0;
                    let wg = Rgba::rgb(255, 255, 255);
                    match stab {
                        SettingsTab::General => c.draw_gear_icon(icx, icy, 5.4, wg),
                        SettingsTab::Appearance => c.draw_contrast_icon(icx, icy, wg),
                        SettingsTab::DesktopDock => {
                            c.fill_rounded_rect(icx - 5.5, icy + 1.5, 11.0, 3.2, 1.4, wg);
                            c.stroke_rounded_rect(icx - 6.0, icy - 5.0, 12.0, 9.5, 2.0, 1.1, wg);
                        }
                        SettingsTab::MenuBarNotch => {
                            c.fill_rounded_rect(icx - 5.0, icy - 4.0, 10.0, 3.4, 1.7, wg);
                            c.fill_circle(icx, icy + 3.0, 1.5, wg);
                        }
                        SettingsTab::AboutRestore => {
                            c.stroke_circle(icx, icy, 4.6, 1.3, wg);
                            c.fill_circle(icx, icy - 1.8, 0.9, wg);
                            c.draw_line(icx, icy + 0.2, icx, icy + 2.8, 1.3, wg);
                        }
                    }

                    let row_fg = if active {
                        Rgba::rgb(255, 255, 255)
                    } else {
                        theme.text_primary
                    };
                    if cfg.dark_mode && !active {
                        c.draw_text_shadow(stab.title(), 46, ry, SIDEBAR_W - 60, 30, 12, 2, 0, row_fg);
                    } else {
                        c.draw_text(
                            stab.title(),
                            46,
                            ry,
                            SIDEBAR_W - 60,
                            30,
                            12,
                            if active { 2 } else { 1 },
                            0,
                            row_fg,
                        );
                    }
                }

                // --- Right Content Header (Draggable Titlebar + < > arrows) ---
                let px = SIDEBAR_W + 22;
                let pw = SETTINGS_W - SIDEBAR_W - 44;
                // `<` and `>` nav pills
                c.fill_rounded_rect(px as f32, 12.0, 56.0, 26.0, 13.0, card_bg);
                c.stroke_rounded_rect(px as f32, 12.0, 56.0, 26.0, 13.0, 0.9, card_border);
                c.fill_rect(px + 28, 18, 1, 14, div_col);
                c.draw_line((px + 16) as f32, 21.0, (px + 11) as f32, 25.0, 1.4, txt_sub);
                c.draw_line((px + 11) as f32, 25.0, (px + 16) as f32, 29.0, 1.4, txt_sub);
                c.draw_line((px + 40) as f32, 21.0, (px + 45) as f32, 25.0, 1.4, txt_sub);
                c.draw_line((px + 45) as f32, 25.0, (px + 40) as f32, 29.0, 1.4, txt_sub);

                c.draw_text(tab.title(), px + 70, 0, pw - 70, HEADER_H, 16, 3, 0, txt_main);

                // --- Tab Body ---
                let mut cur_y = HEADER_H + 6;
                if *tab == SettingsTab::DesktopDock && *dock_apps_mode {
                    // Clean In-App Dock App Manager (toggle any of 43 curated apps live, zero JSON editing!)
                    let pinned_count = DOCK_APP_CATALOG
                        .iter()
                        .filter(|(k, _)| {
                            cfg.pinned_apps.iter().any(|p| {
                                let pl = p.trim().to_ascii_lowercase().replace(['-', '_', ' '], "");
                                pl == *k || (pl == "finder" && *k == "libraries") || (pl == "brave" && *k == "browser") || (pl == "antigravity" && *k == "editor")
                            })
                        })
                        .count();
                    c.draw_text(
                        &format!("Dock Apps  ({} pinned)", pinned_count),
                        px + 2,
                        cur_y,
                        260,
                        28,
                        13,
                        3,
                        0,
                        txt_main,
                    );
                    // Reset & Done buttons aligned right
                    let rst_hov = *hovered_btn == 31;
                    let done_hov = *hovered_btn == 32;
                    c.fill_rounded_rect(
                        (px + pw - 142) as f32,
                        (cur_y + 1) as f32,
                        66.0,
                        26.0,
                        8.0,
                        if rst_hov { Rgba::new(255, 69, 58, 52) } else { card_bg },
                    );
                    c.stroke_rounded_rect(
                        (px + pw - 142) as f32,
                        (cur_y + 1) as f32,
                        66.0,
                        26.0,
                        8.0,
                        0.9,
                        card_border,
                    );
                    c.draw_text("Reset", px + pw - 142, cur_y + 1, 66, 26, 11, 2, 1, txt_main);

                    c.fill_rounded_rect(
                        (px + pw - 68) as f32,
                        (cur_y + 1) as f32,
                        68.0,
                        26.0,
                        8.0,
                        if done_hov { Rgba::rgb(30, 148, 255) } else { theme.accent },
                    );
                    c.draw_text("Done", px + pw - 68, cur_y + 1, 68, 26, 11, 2, 1, Rgba::rgb(255, 255, 255));
                    cur_y += 36;

                    let cols = 3i32;
                    let gap_x = 8i32;
                    let gap_y = 5i32;
                    let chip_w = (pw - gap_x * (cols - 1)) / cols;
                    let chip_h = 22i32;
                    for (idx, (key, label)) in DOCK_APP_CATALOG.iter().enumerate() {
                        let col = (idx as i32) % cols;
                        let row = (idx as i32) / cols;
                        let cx = px + col * (chip_w + gap_x);
                        let cy = cur_y + row * (chip_h + gap_y);
                        let on = cfg.pinned_apps.iter().any(|p| {
                            let pl = p.trim().to_ascii_lowercase().replace(['-', '_', ' '], "");
                            pl == *key
                                || (pl == "finder" && *key == "libraries")
                                || (pl == "brave" && *key == "browser")
                                || (pl == "antigravity" && *key == "editor")
                        });
                        let hov = *hovered_chip == idx as i32;
                        let bg = if on {
                            if hov {
                                Rgba::new(10, 132, 255, 76)
                            } else {
                                Rgba::new(10, 132, 255, 48)
                            }
                        } else if hov {
                            Rgba::new(255, 255, 255, if cfg.dark_mode { 30 } else { 145 })
                        } else {
                            card_bg
                        };
                        let brd = if on {
                            Rgba::new(10, 132, 255, 135)
                        } else {
                            card_border
                        };
                        c.fill_rounded_rect(cx as f32, cy as f32, chip_w as f32, chip_h as f32, 7.0, bg);
                        c.stroke_rounded_rect(cx as f32, cy as f32, chip_w as f32, chip_h as f32, 7.0, 0.8, brd);
                        let dot_col = if on {
                            Rgba::rgb(48, 209, 88)
                        } else {
                            Rgba::new(160, 168, 182, 110)
                        };
                        c.fill_circle(cx as f32 + 11.0, cy as f32 + chip_h as f32 * 0.5, 3.6, dot_col);
                        c.draw_text(
                            label,
                            cx + 21,
                            cy,
                            chip_w - 25,
                            chip_h,
                            11,
                            if on { 2 } else { 0 },
                            0,
                            if on { txt_main } else { txt_sub },
                        );
                    }
                    return Some((c, *x, *y));
                }

                if *tab == SettingsTab::DesktopDock {
                    // Live Mini-Dock Preview Banner (inspired by Yadokari Image 3!)
                    let pv_h = 104.0;
                    if let Some(wb) = wallpaper_bg {
                        let pv_x0 = px;
                        let pv_y0 = cur_y;
                        let pv_w = pw;
                        let pv_hi = pv_h as i32;
                        let mut banner = Canvas::new(pv_w, pv_hi);
                        for by in 0..pv_hi {
                            let wy_src = (wb.height as f32 * (0.58 + (by as f32 / pv_h) * 0.42)) * wb.scale;
                            let row = (by * pv_w) as usize;
                            for bx in 0..pv_w {
                                let wx_src = (bx as f32 / pv_w as f32) * (wb.width as f32 * wb.scale);
                                let (r, g, b) = wb.sample_rgb(wx_src, wy_src);
                                banner.pixels[row + bx as usize] = 0xFF00_0000
                                    | ((r.round().clamp(0.0, 255.0) as u32) << 16)
                                    | ((g.round().clamp(0.0, 255.0) as u32) << 8)
                                    | (b.round().clamp(0.0, 255.0) as u32);
                            }
                        }
                        c.blit_scaled_rounded(&banner, pv_x0 as f32, pv_y0 as f32, pv_w as f32, pv_h, 12.0);
                    } else {
                        c.fill_rounded_rect_grad(
                            px as f32,
                            cur_y as f32,
                            pw as f32,
                            pv_h,
                            12.0,
                            Rgba::rgb(26, 78, 120),
                            Rgba::rgb(12, 34, 58),
                        );
                    }
                    // Miniature Liquid Glass Dock capsule scaled to cfg.dock_icon_size!
                    let preview_icons = dock_items.len().min(8).max(4);
                    let mini_sz = 20.0 + ((cfg.dock_icon_size.clamp(38, 54) - 38) as f32 / 16.0) * 14.0;
                    let mini_gap = 6.0;
                    let mini_pw = preview_icons as f32 * mini_sz + (preview_icons as f32 - 1.0) * mini_gap + 18.0;
                    let mini_ph = mini_sz + 12.0;
                    let mini_px = px as f32 + (pw as f32 - mini_pw) * 0.5;
                    let mini_py = cur_y as f32 + pv_h - mini_ph - 10.0;
                    c.fill_rounded_rect(
                        mini_px,
                        mini_py,
                        mini_pw,
                        mini_ph,
                        mini_ph * 0.34,
                        if cfg.dark_mode {
                            Rgba::new(34, 42, 58, 136)
                        } else {
                            Rgba::new(240, 244, 252, 164)
                        },
                    );
                    c.stroke_rounded_rect(
                        mini_px,
                        mini_py,
                        mini_pw,
                        mini_ph,
                        mini_ph * 0.34,
                        1.0,
                        Rgba::new(255, 244, 228, if cfg.dark_mode { 72 } else { 142 }),
                    );
                    for k in 0..preview_icons {
                        let ix = mini_px + 9.0 + k as f32 * (mini_sz + mini_gap);
                        let iy = mini_py + 6.0;
                        c.blit_scaled(&dock_items[k].sprite, ix, iy, mini_sz, mini_sz);
                    }
                    c.stroke_rounded_rect(px as f32, cur_y as f32, pw as f32, pv_h, 12.0, 1.0, card_border);
                    cur_y += pv_h as i32 + 16;

                    // Size Slider Card
                    c.fill_rounded_rect(px as f32, cur_y as f32, pw as f32, 66.0, 12.0, card_bg);
                    c.stroke_rounded_rect(px as f32, cur_y as f32, pw as f32, 66.0, 12.0, 0.9, card_border);
                    let sz_txt = format!("Dock Icon Size  ({} px)", cfg.dock_icon_size);
                    c.draw_text(&sz_txt, px + 16, cur_y + 6, 220, 20, 12, 2, 0, txt_main);
                    let t_sz = ((cfg.dock_icon_size.clamp(38, 54) - 38) as f32 / 16.0).clamp(0.0, 1.0);
                    let sl_x = (px + 16) as f32;
                    let sl_w = 216.0f32;
                    let sl_cy = cur_y as f32 + 37.0;
                    let track_off = if cfg.dark_mode {
                        Rgba::new(255, 255, 255, 42)
                    } else {
                        Rgba::new(0, 0, 0, 26)
                    };
                    c.fill_rounded_rect(sl_x, sl_cy - 2.0, sl_w, 4.0, 2.0, track_off);
                    c.fill_rounded_rect(sl_x, sl_cy - 2.0, (sl_w * t_sz).max(4.0), 4.0, 2.0, theme.accent);
                    let kx = sl_x + sl_w * t_sz;
                    c.fill_circle(kx, sl_cy + 1.0, 8.0, Rgba::new(0, 0, 0, 50));
                    c.fill_circle(kx, sl_cy, 7.6, Rgba::rgb(255, 255, 255));
                    c.stroke_circle(kx, sl_cy, 7.6, 0.8, Rgba::new(0, 0, 0, 34));
                    c.draw_text("Small", px + 16, cur_y + 46, 60, 16, 10, 0, 0, txt_sub);
                    c.draw_text("Large", px + 16 + sl_w as i32 - 50, cur_y + 46, 50, 16, 10, 0, 2, txt_sub);

                    // Quick live badge + Manage Apps pill on right of slider card
                    c.draw_text(
                        if cfg.dock_auto_hide { "Auto-Hide ON" } else { "Always Visible" },
                        px + 260,
                        cur_y + 10,
                        pw - 276,
                        20,
                        11,
                        2,
                        2,
                        theme.accent,
                    );
                    let mb_w = 136i32;
                    let mb_x = px + pw - mb_w - 14;
                    let mb_y = cur_y + 34;
                    let mb_hov = *hovered_btn == 30;
                    c.fill_rounded_rect(
                        mb_x as f32,
                        mb_y as f32,
                        mb_w as f32,
                        24.0,
                        7.0,
                        if mb_hov { theme.accent } else { theme.accent_soft },
                    );
                    c.stroke_rounded_rect(
                        mb_x as f32,
                        mb_y as f32,
                        mb_w as f32,
                        24.0,
                        7.0,
                        0.9,
                        Rgba::new(10, 132, 255, 130),
                    );
                    c.draw_text(
                        &format!("Manage Apps ({})", cfg.pinned_apps.len()),
                        mb_x,
                        mb_y,
                        mb_w,
                        24,
                        11,
                        2,
                        1,
                        if mb_hov { Rgba::rgb(255, 255, 255) } else { txt_main },
                    );
                    cur_y += 80;
                }

                // Grouped Toggle Card for current tab
                let keys = tab.row_keys();
                if !keys.is_empty() {
                    let row_h = 56;
                    let card_h = keys.len() as i32 * row_h;
                    c.fill_rounded_rect(px as f32, cur_y as f32, pw as f32, card_h as f32, 12.0, card_bg);
                    c.stroke_rounded_rect(px as f32, cur_y as f32, pw as f32, card_h as f32, 12.0, 0.9, card_border);

                    for (i, key) in keys.iter().enumerate() {
                        let ry = cur_y + i as i32 * row_h;
                        if i > 0 {
                            c.fill_rect(px + 16, ry, pw - 32, 1, div_col);
                        }
                        let is_hov = *hovered_row == i as i32;
                        let is_foc = *focused_row == i as i32;
                        if is_hov {
                            c.fill_rounded_rect(
                                (px + 4) as f32,
                                (ry + 4) as f32,
                                (pw - 8) as f32,
                                (row_h - 8) as f32,
                                9.0,
                                Rgba::new(128, 134, 148, if cfg.dark_mode { 26 } else { 18 }),
                            );
                        }
                        c.draw_text(toggle_title(*key), px + 16, ry + 10, pw - 96, 18, 13, 2, 0, txt_main);
                        c.draw_text(toggle_subtitle(*key), px + 16, ry + 29, pw - 96, 16, 11, 0, 0, txt_sub);
                        let sw_item = self.find_toggle(*key);
                        sw_item.draw(
                            &mut c,
                            (px + pw - 56) as f32,
                            (ry + 17) as f32,
                            is_hov,
                            is_foc,
                            &theme,
                        );
                    }
                    cur_y += card_h + 16;
                }

                // Tab-specific extra cards & action buttons
                match tab {
                    SettingsTab::Appearance => {
                        // macOS 27 Golden Gate Liquid Glass Slider (Clear <-> Regular <-> Tinted)
                        c.fill_rounded_rect(px as f32, cur_y as f32, pw as f32, 72.0, 12.0, card_bg);
                        c.stroke_rounded_rect(px as f32, cur_y as f32, pw as f32, 72.0, 12.0, 0.9, card_border);
                        let g_t = cfg.glass_tint.clamp(0.0, 1.0);
                        let g_mode = if g_t < 0.30 {
                            "Clear"
                        } else if g_t < 0.70 {
                            "Regular"
                        } else {
                            "Tinted"
                        };
                        c.draw_text("Liquid Glass", px + 16, cur_y + 7, 160, 20, 12, 2, 0, txt_main);
                        c.draw_text(g_mode, px + pw - 96, cur_y + 7, 80, 20, 11, 2, 2, theme.accent);
                        let sl_x = (px + 16) as f32;
                        let sl_w = 280.0f32;
                        let sl_cy = cur_y as f32 + 40.0;
                        let track_off = Rgba::new(255, 255, 255, 42);
                        c.fill_rounded_rect(sl_x, sl_cy - 2.0, sl_w, 4.0, 2.0, track_off);
                        c.fill_rounded_rect(sl_x, sl_cy - 2.0, (sl_w * g_t).max(4.0), 4.0, 2.0, theme.accent);
                        let kx = sl_x + sl_w * g_t;
                        c.fill_circle(kx, sl_cy + 1.0, 8.0, Rgba::new(0, 0, 0, 50));
                        c.fill_circle(kx, sl_cy, 7.6, Rgba::rgb(255, 255, 255));
                        c.stroke_circle(kx, sl_cy, 7.6, 0.8, Rgba::new(0, 0, 0, 34));
                        c.draw_text("Clear", px + 16, cur_y + 50, 60, 16, 10, 0, 0, txt_sub);
                        c.draw_text("Tinted", px + 16 + sl_w as i32 - 50, cur_y + 50, 50, 16, 10, 0, 2, txt_sub);
                        cur_y += 86;

                        let half = (pw - 12) / 2;
                        let draw_choice = |cv: &mut Canvas, bx: i32, active: bool, hovered: bool, lbl: &str| {
                            let bg = if active {
                                theme.accent_soft
                            } else if hovered {
                                Rgba::new(128, 134, 148, if cfg.dark_mode { 40 } else { 26 })
                            } else {
                                card_bg
                            };
                            cv.fill_rounded_rect(bx as f32, cur_y as f32, half as f32, 46.0, 12.0, bg);
                            cv.stroke_rounded_rect(
                                bx as f32,
                                cur_y as f32,
                                half as f32,
                                46.0,
                                12.0,
                                if active { 1.6 } else { 0.9 },
                                if active { theme.accent } else { card_border },
                            );
                            cv.draw_text(lbl, bx, cur_y, half, 46, 12, 2, 1, txt_main);
                        };
                        draw_choice(&mut c, px, cfg.dark_mode, *hovered_btn == 10, "Dark Liquid Glass");
                        draw_choice(&mut c, px + half + 12, !cfg.dark_mode, *hovered_btn == 11, "Light Liquid Glass");
                    }
                    SettingsTab::General | SettingsTab::AboutRestore => {
                        if *tab == SettingsTab::AboutRestore {
                            c.fill_rounded_rect(px as f32, cur_y as f32, pw as f32, 92.0, 12.0, card_bg);
                            c.stroke_rounded_rect(px as f32, cur_y as f32, pw as f32, 92.0, 12.0, 0.9, card_border);
                            c.draw_text("MacyShell v0.4.1  (Golden Gate Edition)", px + 18, cur_y + 14, pw - 36, 22, 15, 3, 0, txt_main);
                            c.draw_text(
                                "Pure Rust · Win32 / WIC / SMTC · Zero DLL Injection",
                                px + 18,
                                cur_y + 39,
                                pw - 36,
                                18,
                                12,
                                0,
                                0,
                                txt_sub,
                            );
                            c.draw_text(
                                "Snapshot-backed restore saves Taskbar & registry state to %APPDATA%\\MacyShell\\snapshot.json",
                                px + 18,
                                cur_y + 61,
                                pw - 36,
                                18,
                                10,
                                0,
                                0,
                                txt_sub,
                            );
                            cur_y += 108;
                        }
                        let hw = (pw - 10) / 2;
                        let draw_btn = |cv: &mut Canvas, bx: i32, by: i32, bw: i32, bh: i32, lbl: &str, hov: bool, danger: bool| {
                            let bg = if danger {
                                if hov { theme.danger } else { Rgba::new(255, 69, 58, 32) }
                            } else if hov {
                                theme.accent_soft
                            } else {
                                card_bg
                            };
                            let brd = if danger { theme.danger } else { card_border };
                            let fg = if danger && !hov {
                                theme.danger
                            } else if danger {
                                Rgba::rgb(255, 255, 255)
                            } else {
                                txt_main
                            };
                            cv.fill_rounded_rect(bx as f32, by as f32, bw as f32, bh as f32, 10.0, bg);
                            cv.stroke_rounded_rect(bx as f32, by as f32, bw as f32, bh as f32, 10.0, 1.0, brd);
                            cv.draw_text(lbl, bx, by, bw, bh, 12, 2, 1, fg);
                        };
                        draw_btn(&mut c, px, cur_y, hw, 36, "Edit config.json", *hovered_btn == 0, false);
                        draw_btn(&mut c, px + hw + 10, cur_y, hw, 36, "Reload Config", *hovered_btn == 1, false);
                        draw_btn(&mut c, px, cur_y + 46, hw, 38, "1-Click Restore Win11", *hovered_btn == 2, true);
                        draw_btn(&mut c, px + hw + 10, cur_y + 46, hw, 38, "Quit MacyShell", *hovered_btn == 3, false);
                        if *tab == SettingsTab::General {
                            draw_btn(&mut c, px, cur_y + 94, pw, 34, "Open Windows Settings", *hovered_btn == 4, false);
                        }
                    }
                    SettingsTab::MenuBarNotch => {
                        let bg = if *hovered_btn == 20 { theme.accent_soft } else { card_bg };
                        c.fill_rounded_rect(px as f32, cur_y as f32, pw as f32, 38.0, 10.0, bg);
                        c.stroke_rounded_rect(px as f32, cur_y as f32, pw as f32, 38.0, 10.0, 1.0, card_border);
                        c.draw_text("Open MacyDrop Transfer Folder (Downloads\\MacyDrop)", px, cur_y, pw, 38, 12, 2, 1, txt_main);
                    }
                    SettingsTab::DesktopDock => {}
                }

                Some((c, *x, *y))
            }
        }
    }

    pub fn is_inside(&self, lx: i32, ly: i32) -> bool {
        match &self.kind {
            GlassOverlayKind::Hidden => false,
            GlassOverlayKind::PopupMenu { w, h, .. } => {
                lx >= 2 && lx <= *w - 2 && ly >= 2 && ly <= *h - 2
            }
            GlassOverlayKind::SettingsPanel { .. } => {
                lx >= 2 && lx <= SETTINGS_W - 2 && ly >= 2 && ly <= SETTINGS_H - 2
            }
        }
    }

    pub fn on_mouse_move(&mut self, lx: i32, ly: i32) -> bool {
        match &mut self.kind {
            GlassOverlayKind::Hidden => false,
            GlassOverlayKind::PopupMenu {
                w,
                entries,
                hovered,
                ..
            } => {
                let mut new_hov = -1;
                if lx >= 6 && lx <= *w - 6 {
                    let mut cy = 7;
                    for (idx, e) in entries.iter().enumerate() {
                        if e.separator_before {
                            cy += 9;
                        }
                        if ly >= cy && ly < cy + 28 {
                            new_hov = idx as i32;
                            break;
                        }
                        cy += 28;
                    }
                }
                if new_hov != *hovered {
                    *hovered = new_hov;
                    return true;
                }
                false
            }
            GlassOverlayKind::SettingsPanel {
                tab,
                dock_apps_mode,
                hovered_tab,
                hovered_row,
                hovered_chip,
                hovered_btn,
                hovered_traffic,
                ..
            } => {
                let mut nt = -1;
                if (10..SIDEBAR_W - 10).contains(&lx) {
                    for i in 0..5 {
                        let ry = 88 + i * 36;
                        if ly >= ry && ly < ry + 30 {
                            nt = i;
                            break;
                        }
                    }
                }
                let mut ntr = -1;
                for (i, cx) in [20, 40, 60].iter().enumerate() {
                    if (lx - cx).abs() <= 8 && (ly - 22).abs() <= 8 {
                        ntr = i as i32;
                    }
                }

                let px = SIDEBAR_W + 22;
                let pw = SETTINGS_W - SIDEBAR_W - 44;
                let mut cur_y = HEADER_H + 6;
                let mut nchip = -1i32;
                let mut nr = -1;
                let mut nb = -1;

                if *tab == SettingsTab::DesktopDock && *dock_apps_mode {
                    if ly >= cur_y + 1 && ly <= cur_y + 27 {
                        if lx >= px + pw - 142 && lx <= px + pw - 76 {
                            nb = 31;
                        } else if lx >= px + pw - 68 && lx <= px + pw {
                            nb = 32;
                        }
                    }
                    cur_y += 36;
                    let cols = 3i32;
                    let gap_x = 8i32;
                    let gap_y = 5i32;
                    let chip_w = (pw - gap_x * (cols - 1)) / cols;
                    let chip_h = 22i32;
                    for idx in 0..DOCK_APP_CATALOG.len() {
                        let col = (idx as i32) % cols;
                        let row = (idx as i32) / cols;
                        let cx = px + col * (chip_w + gap_x);
                        let cy = cur_y + row * (chip_h + gap_y);
                        if lx >= cx && lx <= cx + chip_w && ly >= cy && ly <= cy + chip_h {
                            nchip = idx as i32;
                            break;
                        }
                    }
                } else {
                    if *tab == SettingsTab::DesktopDock {
                        let mb_w = 136i32;
                        let mb_x = px + pw - mb_w - 14;
                        let mb_y = cur_y + 104 + 16 + 34;
                        if lx >= mb_x && lx <= mb_x + mb_w && ly >= mb_y && ly <= mb_y + 24 {
                            nb = 30;
                        }
                        cur_y += 104 + 16 + 80;
                    }
                    let keys = tab.row_keys();
                    let row_h = 56;
                    if !keys.is_empty() && lx >= px && lx <= px + pw && ly >= cur_y && ly < cur_y + keys.len() as i32 * row_h {
                        nr = (ly - cur_y) / row_h;
                    }
                    if !keys.is_empty() {
                        cur_y += keys.len() as i32 * row_h + 16;
                    }

                    match tab {
                        SettingsTab::Appearance => {
                            cur_y += 86;
                            let half = (pw - 12) / 2;
                            if ly >= cur_y && ly <= cur_y + 46 {
                                if lx >= px && lx <= px + half {
                                    nb = 10;
                                } else if lx >= px + half + 12 && lx <= px + pw {
                                    nb = 11;
                                }
                            }
                        }
                        SettingsTab::General | SettingsTab::AboutRestore => {
                            if *tab == SettingsTab::AboutRestore {
                                cur_y += 108;
                            }
                            let hw = (pw - 10) / 2;
                            if ly >= cur_y && ly <= cur_y + 36 {
                                if lx >= px && lx <= px + hw {
                                    nb = 0;
                                } else if lx >= px + hw + 10 && lx <= px + pw {
                                    nb = 1;
                                }
                            } else if ly >= cur_y + 46 && ly <= cur_y + 84 {
                                if lx >= px && lx <= px + hw {
                                    nb = 2;
                                } else if lx >= px + hw + 10 && lx <= px + pw {
                                    nb = 3;
                                }
                            } else if *tab == SettingsTab::General
                                && lx >= px
                                && lx <= px + pw
                                && ly >= cur_y + 94
                                && ly <= cur_y + 128
                            {
                                nb = 4;
                            }
                        }
                        SettingsTab::MenuBarNotch => {
                            if lx >= px && lx <= px + pw && ly >= cur_y && ly <= cur_y + 38 {
                                nb = 20;
                            }
                        }
                        SettingsTab::DesktopDock => {}
                    }
                }

                let changed = nt != *hovered_tab
                    || nr != *hovered_row
                    || nchip != *hovered_chip
                    || nb != *hovered_btn
                    || ntr != *hovered_traffic;
                *hovered_tab = nt;
                *hovered_row = nr;
                *hovered_chip = nchip;
                *hovered_btn = nb;
                *hovered_traffic = ntr;
                changed
            }
        }
    }

    /// Returns `(closed, cmd, started_drag)`.
    pub fn on_click(&mut self, lx: i32, ly: i32) -> (bool, MenuCommand, bool) {
        match &mut self.kind {
            GlassOverlayKind::Hidden => (false, MenuCommand::None, false),
            GlassOverlayKind::PopupMenu { w, entries, .. } => {
                if lx >= 6 && lx <= *w - 6 {
                    let mut cy = 7;
                    for e in entries.iter() {
                        if e.separator_before {
                            cy += 9;
                        }
                        if ly >= cy && ly < cy + 28 {
                            let cmd = e.cmd;
                            self.hide();
                            return (true, cmd, false);
                        }
                        cy += 28;
                    }
                }
                self.hide();
                (true, MenuCommand::None, false)
            }
            GlassOverlayKind::SettingsPanel {
                tab,
                dock_apps_mode,
                focused_row,
                dragging_window,
                drag_off_x,
                drag_off_y,
                dragging_size_slider,
                dragging_glass_slider,
                ..
            } => {
                // Traffic Lights (Red closes)
                if (lx - 20).abs() <= 8 && (ly - 22).abs() <= 8 {
                    self.hide();
                    return (true, MenuCommand::None, false);
                }
                if (lx - 40).abs() <= 8 && (ly - 22).abs() <= 8 {
                    self.hide();
                    return (true, MenuCommand::None, false);
                }

                let px = SIDEBAR_W + 22;
                let pw = SETTINGS_W - SIDEBAR_W - 44;

                // `< >` Tab Navigation Arrows
                if ly >= 12 && ly <= 38 && lx >= px && lx <= px + 56 {
                    let idx = tab.index() as i32;
                    *tab = if lx < px + 28 {
                        SettingsTab::from_index(idx - 1)
                    } else {
                        SettingsTab::from_index(idx + 1)
                    };
                    *dock_apps_mode = false;
                    *focused_row = 0;
                    return (false, MenuCommand::None, false);
                }

                // Titlebar drag region
                if ly >= 0 && ly <= HEADER_H && lx > 72 {
                    *dragging_window = true;
                    *drag_off_x = lx;
                    *drag_off_y = ly;
                    return (false, MenuCommand::None, true);
                }

                // Sidebar tab rows
                if (10..SIDEBAR_W - 10).contains(&lx) {
                    for i in 0..5 {
                        let ry = 88 + i * 36;
                        if ly >= ry && ly < ry + 30 {
                            *tab = SettingsTab::from_index(i);
                            *dock_apps_mode = false;
                            *focused_row = 0;
                            return (false, MenuCommand::None, false);
                        }
                    }
                }

                // Right pane contents
                let mut cur_y = HEADER_H + 6;
                if *tab == SettingsTab::DesktopDock && *dock_apps_mode {
                    if ly >= cur_y + 1 && ly <= cur_y + 27 {
                        if lx >= px + pw - 142 && lx <= px + pw - 76 {
                            return (false, MenuCommand::ResetDockApps, false);
                        }
                        if lx >= px + pw - 68 && lx <= px + pw {
                            *dock_apps_mode = false;
                            return (false, MenuCommand::None, false);
                        }
                    }
                    cur_y += 36;
                    let cols = 3i32;
                    let gap_x = 8i32;
                    let gap_y = 5i32;
                    let chip_w = (pw - gap_x * (cols - 1)) / cols;
                    let chip_h = 22i32;
                    for idx in 0..DOCK_APP_CATALOG.len() {
                        let col = (idx as i32) % cols;
                        let row = (idx as i32) / cols;
                        let cx = px + col * (chip_w + gap_x);
                        let cy = cur_y + row * (chip_h + gap_y);
                        if lx >= cx && lx <= cx + chip_w && ly >= cy && ly <= cy + chip_h {
                            return (false, MenuCommand::ToggleDockAppIdx(idx), false);
                        }
                    }
                    return (false, MenuCommand::None, false);
                }

                if *tab == SettingsTab::DesktopDock {
                    cur_y += 104 + 16;
                    // Manage Apps button
                    let mb_w = 136i32;
                    let mb_x = px + pw - mb_w - 14;
                    let mb_y = cur_y + 34;
                    if lx >= mb_x && lx <= mb_x + mb_w && ly >= mb_y && ly <= mb_y + 24 {
                        *dock_apps_mode = true;
                        return (false, MenuCommand::None, false);
                    }
                    // Dock Size slider hit area
                    if lx >= px + 10 && lx <= px + 244 && ly >= cur_y + 20 && ly <= cur_y + 52 {
                        *dragging_size_slider = true;
                        return (false, MenuCommand::SetDockIconSize(dock_size_from_lx(lx)), true);
                    }
                    cur_y += 80;
                }

                let keys = tab.row_keys();
                let row_h = 56;
                if !keys.is_empty() && lx >= px && lx <= px + pw && ly >= cur_y && ly < cur_y + keys.len() as i32 * row_h {
                    let idx = ((ly - cur_y) / row_h) as usize;
                    if idx < keys.len() {
                        *focused_row = idx as i32;
                        return (false, MenuCommand::ToggleKeyCmd(keys[idx]), false);
                    }
                }
                if !keys.is_empty() {
                    cur_y += keys.len() as i32 * row_h + 16;
                }

                match tab {
                    SettingsTab::Appearance => {
                        if lx >= px + 10 && lx <= px + 306 && ly >= cur_y + 22 && ly <= cur_y + 56 {
                            *dragging_glass_slider = true;
                            return (false, MenuCommand::SetGlassTint(glass_tint_from_lx(lx)), true);
                        }
                        cur_y += 86;
                        let half = (pw - 12) / 2;
                        if ly >= cur_y && ly <= cur_y + 46 {
                            if lx >= px && lx <= px + half {
                                return (false, MenuCommand::SetDarkMode(true), false);
                            }
                            if lx >= px + half + 12 && lx <= px + pw {
                                return (false, MenuCommand::SetDarkMode(false), false);
                            }
                        }
                    }
                    SettingsTab::General | SettingsTab::AboutRestore => {
                        if *tab == SettingsTab::AboutRestore {
                            cur_y += 108;
                        }
                        let hw = (pw - 10) / 2;
                        if ly >= cur_y && ly <= cur_y + 36 {
                            if lx >= px && lx <= px + hw {
                                return (false, MenuCommand::OpenConfigFile, false);
                            }
                            if lx >= px + hw + 10 && lx <= px + pw {
                                return (false, MenuCommand::ReloadConfig, false);
                            }
                        } else if ly >= cur_y + 46 && ly <= cur_y + 84 {
                            if lx >= px && lx <= px + hw {
                                self.hide();
                                return (true, MenuCommand::RestoreWin11, false);
                            }
                            if lx >= px + hw + 10 && lx <= px + pw {
                                self.hide();
                                return (true, MenuCommand::QuitMacyShell, false);
                            }
                        } else if *tab == SettingsTab::General
                            && lx >= px
                            && lx <= px + pw
                            && ly >= cur_y + 94
                            && ly <= cur_y + 128
                        {
                            return (false, MenuCommand::OpenWindowsSettings, false);
                        }
                    }
                    SettingsTab::MenuBarNotch => {
                        if lx >= px && lx <= px + pw && ly >= cur_y && ly <= cur_y + 38 {
                            return (false, MenuCommand::GoMacyDrop, false);
                        }
                    }
                    SettingsTab::DesktopDock => {}
                }
                (false, MenuCommand::None, false)
            }
        }
    }
}

// --- Menu Entry Builders (Frosted Glass Top Bar & Dock Context Menus) ---

fn entry(
    label: &str,
    shortcut: &'static str,
    checked: bool,
    sep: bool,
    danger: bool,
    cmd: MenuCommand,
) -> GlassMenuEntry {
    GlassMenuEntry {
        label: label.to_string(),
        shortcut,
        checked,
        separator_before: sep,
        danger,
        cmd,
    }
}

pub fn build_apple_menu(cfg: &Config) -> Vec<GlassMenuEntry> {
    vec![
        entry("MacyShell Settings...", "", false, false, false, MenuCommand::OpenSettingsTab(SettingsTab::General)),
        entry("Appearance & Glass...", "", false, false, false, MenuCommand::OpenSettingsTab(SettingsTab::Appearance)),
        entry("Desktop & Dock...", "", false, false, false, MenuCommand::OpenSettingsTab(SettingsTab::DesktopDock)),
        entry("Windows Settings...", "", false, true, false, MenuCommand::OpenWindowsSettings),
        entry("Control Center", "", false, false, false, MenuCommand::OpenControlCenter),
        entry("On-Screen Keyboard", "", false, false, false, MenuCommand::ToggleKeyboard),
        entry("Aya Dynamic Notch", "", cfg.notch_enabled, true, false, MenuCommand::ToggleKeyCmd(ToggleKey::Notch)),
        entry("Floating Dock", "", cfg.dock_enabled, false, false, MenuCommand::ToggleKeyCmd(ToggleKey::Dock)),
        entry("Traffic Lights", "Alt+Shift+T", cfg.traffic_lights_enabled, false, false, MenuCommand::ToggleKeyCmd(ToggleKey::TrafficLights)),
        entry("Dark Liquid Glass", "", cfg.dark_mode, false, false, MenuCommand::ToggleKeyCmd(ToggleKey::DarkMode)),
        entry("Switch to Windows 11", "Ctrl+Alt+M", false, true, true, MenuCommand::RestoreWin11),
        entry("Quit MacyShell", "", false, false, false, MenuCommand::QuitMacyShell),
    ]
}

pub fn build_app_menu(active_app: &str, active_exe: &str) -> Vec<GlassMenuEntry> {
    if detect_app_category(active_app, active_exe) == AppCategory::Desktop {
        return vec![
            entry("MacyShell Settings...", "", false, false, false, MenuCommand::OpenSettingsTab(SettingsTab::General)),
            entry("Appearance & Glass...", "", false, false, false, MenuCommand::OpenSettingsTab(SettingsTab::Appearance)),
            entry("Desktop & Dock...", "", false, false, false, MenuCommand::OpenSettingsTab(SettingsTab::DesktopDock)),
            entry("Control Center", "", false, true, false, MenuCommand::OpenControlCenter),
            entry("Switch to Windows 11", "Ctrl+Alt+M", false, true, true, MenuCommand::RestoreWin11),
        ];
    }
    let app_lbl = if active_app.is_empty() { "Window" } else { active_app };
    vec![
        entry(&format!("Minimize {}", app_lbl), "", false, false, false, MenuCommand::WinMinimize),
        entry("Zoom / Maximize", "", false, false, false, MenuCommand::WinMaximize),
        entry(&format!("Close {}", app_lbl), "Alt+F4", false, true, true, MenuCommand::WinClose),
    ]
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppCategory {
    Desktop,
    Ide,
    Browser,
    Explorer,
    Terminal,
    Office,
    Creative,
    Messaging,
    Media,
    Generic,
}

fn detect_app_category(active_app: &str, active_exe: &str) -> AppCategory {
    let exe = active_exe.trim().to_ascii_lowercase();
    let app = active_app.trim().to_ascii_lowercase();
    if app.is_empty() || app == "desktop" || (exe.is_empty() && app != "libraries" && app != "file explorer") {
        return AppCategory::Desktop;
    }
    if exe.contains("antigravity")
        || exe == "code.exe"
        || exe == "cursor.exe"
        || app.contains("antigravity")
        || app.contains("vs code")
        || app.contains("visual studio code")
        || app.contains("cursor")
    {
        AppCategory::Ide
    } else if matches!(
        exe.as_str(),
        "brave.exe" | "chrome.exe" | "msedge.exe" | "firefox.exe" | "arc.exe" | "zen.exe" | "opera.exe"
    ) || app.contains("brave")
        || app.contains("chrome")
        || app.contains("edge")
        || app.contains("firefox")
    {
        AppCategory::Browser
    } else if exe == "explorer.exe" || app.contains("explorer") || app == "libraries" {
        AppCategory::Explorer
    } else if matches!(
        exe.as_str(),
        "windowsterminal.exe" | "wt.exe" | "powershell.exe" | "pwsh.exe" | "cmd.exe"
    ) || app.contains("terminal")
        || app.contains("powershell")
    {
        AppCategory::Terminal
    } else if matches!(
        exe.as_str(),
        "winword.exe" | "excel.exe" | "powerpnt.exe" | "onenote.exe" | "notepad.exe" | "notion.exe"
    ) || matches!(app.as_str(), "word" | "excel" | "powerpoint" | "onenote" | "notepad" | "notion")
    {
        AppCategory::Office
    } else if matches!(
        exe.as_str(),
        "photoshop.exe"
            | "illustrator.exe"
            | "afterfx.exe"
            | "adobe premiere pro.exe"
            | "blender.exe"
            | "figma.exe"
            | "capcut.exe"
            | "resolve.exe"
            | "mspaint.exe"
    ) || app.contains("photoshop")
        || app.contains("after effects")
        || app.contains("blender")
        || app.contains("figma")
        || app.contains("capcut")
        || app.contains("davinci")
    {
        AppCategory::Creative
    } else if matches!(
        exe.as_str(),
        "discord.exe" | "whatsapp.exe" | "whatsapp.root.exe" | "telegram.exe" | "slack.exe" | "teams.exe" | "ms-teams.exe"
    ) || matches!(app.as_str(), "discord" | "whatsapp" | "telegram" | "slack" | "teams")
    {
        AppCategory::Messaging
    } else if matches!(exe.as_str(), "spotify.exe" | "applemusic.exe" | "vlc.exe")
        || app.contains("spotify")
        || app.contains("apple music")
        || app.contains("vlc")
    {
        AppCategory::Media
    } else {
        AppCategory::Generic
    }
}

/// Returns ONLY the Top Bar menu indices (0=File, 1=Edit, 2=View, 3=Go, 4=Window, 5=Help)
/// that have real, functional actions in the current context (Desktop vs specific active app).
pub fn visible_topbar_menu_indices(active_app: &str, active_exe: &str) -> &'static [usize] {
    match detect_app_category(active_app, active_exe) {
        AppCategory::Desktop => &[0, 2, 3, 5],       // File, View (MacyShell), Go (Folders), Help (MacyShell)
        AppCategory::Ide => &[0, 1, 2, 3, 4],        // File, Edit, View, Go, Window
        AppCategory::Browser => &[0, 1, 2, 3, 4],    // File, Edit, View, Go, Window
        AppCategory::Explorer => &[0, 1, 2, 3, 4],   // File, Edit, View, Go, Window
        AppCategory::Terminal => &[0, 1, 2, 4],      // File, Edit, View, Window
        AppCategory::Office => &[0, 1, 2, 4],        // File, Edit, View, Window
        AppCategory::Creative => &[0, 1, 2, 4],      // File, Edit, View, Window
        AppCategory::Messaging => &[1, 2, 4],        // Edit, View, Window
        AppCategory::Media => &[1, 2, 4],            // Edit (Playback), View, Window
        AppCategory::Generic => &[1, 4],             // Edit (Copy/Paste/Select All), Window
    }
}

pub fn build_topbar_menu(menu_idx: usize, active_app: &str, active_exe: &str, cfg: &Config) -> Vec<GlassMenuEntry> {
    let cat = detect_app_category(active_app, active_exe);
    match menu_idx {
        // 0: File — strictly actions that genuinely work in the active context
        0 => match cat {
            AppCategory::Desktop => vec![
                entry("New Explorer Window", "", false, false, false, MenuCommand::GoLibraries),
                entry("Open Desktop Folder", "", false, false, false, MenuCommand::GoDesktop),
                entry("Open Downloads", "", false, false, false, MenuCommand::GoDownloads),
                entry("Open MacyDrop Folder", "", false, true, false, MenuCommand::GoMacyDrop),
            ],
            AppCategory::Ide => vec![
                entry("New File", "Ctrl+N", false, false, false, MenuCommand::SendCtrl(0x4E)),
                entry("New Window", "Ctrl+Shift+N", false, false, false, MenuCommand::SendCtrlShift(0x4E)),
                entry("Open File...", "Ctrl+O", false, true, false, MenuCommand::SendCtrl(0x4F)),
                entry("Save", "Ctrl+S", false, true, false, MenuCommand::SendCtrl(0x53)),
                entry("Save As...", "Ctrl+Shift+S", false, false, false, MenuCommand::SendCtrlShift(0x53)),
                entry("Close Editor", "Ctrl+W", false, true, false, MenuCommand::SendCtrl(0x57)),
                entry("Close Window", "Alt+F4", false, false, true, MenuCommand::WinClose),
            ],
            AppCategory::Browser => vec![
                entry("New Tab", "Ctrl+T", false, false, false, MenuCommand::SendCtrl(0x54)),
                entry("New Window", "Ctrl+N", false, false, false, MenuCommand::SendCtrl(0x4E)),
                entry("New Private Window", "Ctrl+Shift+N", false, false, false, MenuCommand::SendCtrlShift(0x4E)),
                entry("Reopen Closed Tab", "Ctrl+Shift+T", false, true, false, MenuCommand::SendCtrlShift(0x54)),
                entry("Save Page As...", "Ctrl+S", false, false, false, MenuCommand::SendCtrl(0x53)),
                entry("Print...", "Ctrl+P", false, false, false, MenuCommand::SendCtrl(0x50)),
                entry("Close Tab", "Ctrl+W", false, true, false, MenuCommand::SendCtrl(0x57)),
            ],
            AppCategory::Explorer => vec![
                entry("New Tab", "Ctrl+T", false, false, false, MenuCommand::SendCtrl(0x54)),
                entry("New Window", "Ctrl+N", false, false, false, MenuCommand::SendCtrl(0x4E)),
                entry("New Folder", "Ctrl+Shift+N", false, true, false, MenuCommand::SendCtrlShift(0x4E)),
                entry("Close Tab", "Ctrl+W", false, true, false, MenuCommand::SendCtrl(0x57)),
            ],
            AppCategory::Terminal => vec![
                entry("New Tab", "Ctrl+Shift+T", false, false, false, MenuCommand::SendCtrlShift(0x54)),
                entry("New Window", "Ctrl+Shift+N", false, false, false, MenuCommand::SendCtrlShift(0x4E)),
                entry("Close Tab", "Ctrl+Shift+W", false, true, false, MenuCommand::SendCtrlShift(0x57)),
            ],
            AppCategory::Office | AppCategory::Creative => vec![
                entry("New", "Ctrl+N", false, false, false, MenuCommand::SendCtrl(0x4E)),
                entry("Open...", "Ctrl+O", false, false, false, MenuCommand::SendCtrl(0x4F)),
                entry("Save", "Ctrl+S", false, true, false, MenuCommand::SendCtrl(0x53)),
                entry("Save As...", "Ctrl+Shift+S", false, false, false, MenuCommand::SendCtrlShift(0x53)),
                entry("Close Window", "Alt+F4", false, true, true, MenuCommand::WinClose),
            ],
            _ => Vec::new(),
        },
        // 1: Edit — strictly actions that genuinely work in the active app
        1 => match cat {
            AppCategory::Desktop => Vec::new(),
            AppCategory::Ide => vec![
                entry("Undo", "Ctrl+Z", false, false, false, MenuCommand::SendCtrl(0x5A)),
                entry("Redo", "Ctrl+Y", false, false, false, MenuCommand::SendCtrl(0x59)),
                entry("Cut", "Ctrl+X", false, true, false, MenuCommand::SendCtrl(0x58)),
                entry("Copy", "Ctrl+C", false, false, false, MenuCommand::SendCtrl(0x43)),
                entry("Paste", "Ctrl+V", false, false, false, MenuCommand::SendCtrl(0x56)),
                entry("Find", "Ctrl+F", false, true, false, MenuCommand::SendCtrl(0x46)),
                entry("Replace", "Ctrl+H", false, false, false, MenuCommand::SendCtrl(0x48)),
                entry("Find in Files", "Ctrl+Shift+F", false, false, false, MenuCommand::SendCtrlShift(0x46)),
            ],
            AppCategory::Terminal => vec![
                entry("Copy", "Ctrl+Shift+C", false, false, false, MenuCommand::SendCtrlShift(0x43)),
                entry("Paste", "Ctrl+Shift+V", false, false, false, MenuCommand::SendCtrlShift(0x56)),
                entry("Find...", "Ctrl+Shift+F", false, true, false, MenuCommand::SendCtrlShift(0x46)),
                entry("Clipboard History", "Win+V", false, true, false, MenuCommand::ClipboardHistory),
            ],
            AppCategory::Explorer => vec![
                entry("Undo", "Ctrl+Z", false, false, false, MenuCommand::SendCtrl(0x5A)),
                entry("Cut", "Ctrl+X", false, true, false, MenuCommand::SendCtrl(0x58)),
                entry("Copy", "Ctrl+C", false, false, false, MenuCommand::SendCtrl(0x43)),
                entry("Paste", "Ctrl+V", false, false, false, MenuCommand::SendCtrl(0x56)),
                entry("Select All", "Ctrl+A", false, true, false, MenuCommand::SendCtrl(0x41)),
                entry("Rename", "F2", false, false, false, MenuCommand::SendKey(0x71)),
            ],
            AppCategory::Media => vec![
                entry("Play / Pause", "", false, false, false, MenuCommand::MediaToggle),
                entry("Previous Track", "", false, false, false, MenuCommand::MediaPrev),
                entry("Next Track", "", false, false, false, MenuCommand::MediaNext),
                entry("Mute / Unmute", "", false, true, false, MenuCommand::MediaMute),
            ],
            AppCategory::Creative => vec![
                entry("Undo", "Ctrl+Z", false, false, false, MenuCommand::SendCtrl(0x5A)),
                entry("Redo", "Ctrl+Shift+Z", false, false, false, MenuCommand::SendCtrlShift(0x5A)),
                entry("Cut", "Ctrl+X", false, true, false, MenuCommand::SendCtrl(0x58)),
                entry("Copy", "Ctrl+C", false, false, false, MenuCommand::SendCtrl(0x43)),
                entry("Paste", "Ctrl+V", false, false, false, MenuCommand::SendCtrl(0x56)),
                entry("Select All", "Ctrl+A", false, true, false, MenuCommand::SendCtrl(0x41)),
            ],
            AppCategory::Office | AppCategory::Browser => vec![
                entry("Undo", "Ctrl+Z", false, false, false, MenuCommand::SendCtrl(0x5A)),
                entry("Redo", "Ctrl+Y", false, false, false, MenuCommand::SendCtrl(0x59)),
                entry("Cut", "Ctrl+X", false, true, false, MenuCommand::SendCtrl(0x58)),
                entry("Copy", "Ctrl+C", false, false, false, MenuCommand::SendCtrl(0x43)),
                entry("Paste", "Ctrl+V", false, false, false, MenuCommand::SendCtrl(0x56)),
                entry("Select All", "Ctrl+A", false, true, false, MenuCommand::SendCtrl(0x41)),
                entry("Find...", "Ctrl+F", false, false, false, MenuCommand::SendCtrl(0x46)),
            ],
            AppCategory::Messaging => vec![
                entry("Undo", "Ctrl+Z", false, false, false, MenuCommand::SendCtrl(0x5A)),
                entry("Cut", "Ctrl+X", false, true, false, MenuCommand::SendCtrl(0x58)),
                entry("Copy", "Ctrl+C", false, false, false, MenuCommand::SendCtrl(0x43)),
                entry("Paste", "Ctrl+V", false, false, false, MenuCommand::SendCtrl(0x56)),
                entry("Select All", "Ctrl+A", false, true, false, MenuCommand::SendCtrl(0x41)),
                entry("Find...", "Ctrl+F", false, false, false, MenuCommand::SendCtrl(0x46)),
            ],
            AppCategory::Generic => vec![
                entry("Copy", "Ctrl+C", false, false, false, MenuCommand::SendCtrl(0x43)),
                entry("Paste", "Ctrl+V", false, false, false, MenuCommand::SendCtrl(0x56)),
                entry("Select All", "Ctrl+A", false, true, false, MenuCommand::SendCtrl(0x41)),
            ],
        },
        // 2: View — MacyShell toggles ONLY on Desktop; pure app view actions inside apps!
        2 => match cat {
            AppCategory::Desktop => vec![
                entry("Show Aya Notch", "", cfg.notch_enabled, false, false, MenuCommand::ToggleKeyCmd(ToggleKey::Notch)),
                entry("Show Floating Dock", "", cfg.dock_enabled, false, false, MenuCommand::ToggleKeyCmd(ToggleKey::Dock)),
                entry("Traffic Lights Overlay", "Alt+Shift+T", cfg.traffic_lights_enabled, true, false, MenuCommand::ToggleKeyCmd(ToggleKey::TrafficLights)),
                entry("DWM Rounded Corners", "", cfg.rounded_corners_enabled, false, false, MenuCommand::ToggleKeyCmd(ToggleKey::RoundedCorners)),
                entry("Dark Liquid Glass", "", cfg.dark_mode, true, false, MenuCommand::ToggleKeyCmd(ToggleKey::DarkMode)),
            ],
            AppCategory::Ide => vec![
                entry("Command Palette...", "Ctrl+Shift+P", false, false, false, MenuCommand::SendCtrlShift(0x50)),
                entry("Toggle Sidebar", "Ctrl+B", false, true, false, MenuCommand::SendCtrl(0x42)),
                entry("Toggle Terminal", "Ctrl+`", false, false, false, MenuCommand::SendCtrl(0xC0)),
                entry("Zoom In", "Ctrl++", false, true, false, MenuCommand::SendCtrl(0xBB)),
                entry("Zoom Out", "Ctrl+-", false, false, false, MenuCommand::SendCtrl(0xBD)),
                entry("Toggle Full Screen", "F11", false, true, false, MenuCommand::SendF11),
            ],
            AppCategory::Browser => vec![
                entry("Reload Page", "Ctrl+R", false, false, false, MenuCommand::SendCtrl(0x52)),
                entry("Hard Reload", "Ctrl+Shift+R", false, false, false, MenuCommand::SendCtrlShift(0x52)),
                entry("Zoom In", "Ctrl++", false, true, false, MenuCommand::SendCtrl(0xBB)),
                entry("Zoom Out", "Ctrl+-", false, false, false, MenuCommand::SendCtrl(0xBD)),
                entry("Actual Size", "Ctrl+0", false, false, false, MenuCommand::SendCtrl(0x30)),
                entry("Developer Tools", "Ctrl+Shift+I", false, true, false, MenuCommand::SendCtrlShift(0x49)),
                entry("Toggle Full Screen", "F11", false, false, false, MenuCommand::SendF11),
            ],
            AppCategory::Explorer => vec![
                entry("Refresh", "F5", false, false, false, MenuCommand::SendKey(0x74)),
                entry("Zoom In", "Ctrl++", false, true, false, MenuCommand::SendCtrl(0xBB)),
                entry("Zoom Out", "Ctrl+-", false, false, false, MenuCommand::SendCtrl(0xBD)),
                entry("Toggle Full Screen", "F11", false, true, false, MenuCommand::SendF11),
            ],
            AppCategory::Terminal | AppCategory::Messaging => vec![
                entry("Zoom In", "Ctrl++", false, false, false, MenuCommand::SendCtrl(0xBB)),
                entry("Zoom Out", "Ctrl+-", false, false, false, MenuCommand::SendCtrl(0xBD)),
                entry("Actual Size", "Ctrl+0", false, false, false, MenuCommand::SendCtrl(0x30)),
            ],
            AppCategory::Office | AppCategory::Creative => vec![
                entry("Zoom In", "Ctrl++", false, false, false, MenuCommand::SendCtrl(0xBB)),
                entry("Zoom Out", "Ctrl+-", false, false, false, MenuCommand::SendCtrl(0xBD)),
                entry("Actual Size", "Ctrl+0", false, false, false, MenuCommand::SendCtrl(0x30)),
            ],
            AppCategory::Media => vec![
                entry("Toggle Full Screen", "F11", false, false, false, MenuCommand::SendF11),
            ],
            AppCategory::Generic => Vec::new(),
        },
        // 3: Go — ONLY for Desktop, IDE, Browser, and Explorer!
        3 => match cat {
            AppCategory::Desktop => vec![
                entry("Libraries", "", false, false, false, MenuCommand::GoLibraries),
                entry("Home", "", false, false, false, MenuCommand::GoHome),
                entry("Desktop", "", false, false, false, MenuCommand::GoDesktop),
                entry("Downloads", "", false, false, false, MenuCommand::GoDownloads),
                entry("Documents", "", false, false, false, MenuCommand::GoDocuments),
                entry("MacyDrop Transfers", "", false, true, false, MenuCommand::GoMacyDrop),
                entry("Recycle Bin", "", false, false, false, MenuCommand::GoTrash),
            ],
            AppCategory::Ide => vec![
                entry("Go to File...", "Ctrl+P", false, false, false, MenuCommand::SendCtrl(0x50)),
                entry("Go to Symbol...", "Ctrl+T", false, false, false, MenuCommand::SendCtrl(0x54)),
                entry("Go to Line...", "Ctrl+G", false, false, false, MenuCommand::SendCtrl(0x47)),
                entry("Back", "Alt+Left", false, true, false, MenuCommand::SendAlt(0x25)),
                entry("Forward", "Alt+Right", false, false, false, MenuCommand::SendAlt(0x27)),
            ],
            AppCategory::Browser => vec![
                entry("Back", "Alt+Left", false, false, false, MenuCommand::SendAlt(0x25)),
                entry("Forward", "Alt+Right", false, false, false, MenuCommand::SendAlt(0x27)),
                entry("History", "Ctrl+H", false, true, false, MenuCommand::SendCtrl(0x48)),
                entry("Downloads", "Ctrl+J", false, false, false, MenuCommand::SendCtrl(0x4A)),
                entry("Bookmarks", "Ctrl+Shift+O", false, false, false, MenuCommand::SendCtrlShift(0x4F)),
            ],
            AppCategory::Explorer => vec![
                entry("Back", "Alt+Left", false, false, false, MenuCommand::SendAlt(0x25)),
                entry("Forward", "Alt+Right", false, false, false, MenuCommand::SendAlt(0x27)),
                entry("Enclosing Folder", "Alt+Up", false, false, false, MenuCommand::SendAlt(0x26)),
                entry("Libraries", "", false, true, false, MenuCommand::GoLibraries),
                entry("Home", "", false, false, false, MenuCommand::GoHome),
                entry("Desktop", "", false, false, false, MenuCommand::GoDesktop),
                entry("Downloads", "", false, false, false, MenuCommand::GoDownloads),
                entry("Documents", "", false, false, false, MenuCommand::GoDocuments),
                entry("Recycle Bin", "", false, true, false, MenuCommand::GoTrash),
            ],
            _ => Vec::new(),
        },
        // 4: Window — pure active window controls (NO MacyShell options inside apps!)
        4 => match cat {
            AppCategory::Desktop => Vec::new(),
            _ => vec![
                entry("Minimize Window", "", false, false, false, MenuCommand::WinMinimize),
                entry("Zoom / Maximize", "", false, false, false, MenuCommand::WinMaximize),
                entry("Close Window", "Alt+F4", false, true, true, MenuCommand::WinClose),
            ],
        },
        // 5: Help — MacyShell settings/restore ONLY when on Desktop!
        _ => match cat {
            AppCategory::Desktop => vec![
                entry("About & Restore...", "", false, false, false, MenuCommand::OpenSettingsTab(SettingsTab::AboutRestore)),
                entry("Manage Dock Apps...", "", false, false, false, MenuCommand::OpenSettingsTab(SettingsTab::DesktopDock)),
                entry("Reload config.json", "", false, true, false, MenuCommand::ReloadConfig),
                entry("Restore Windows 11", "Ctrl+Alt+M", false, true, true, MenuCommand::RestoreWin11),
                entry("Quit MacyShell", "", false, false, false, MenuCommand::QuitMacyShell),
            ],
            _ => Vec::new(),
        },
    }
}

pub fn build_dock_menu(
    has_hwnd: bool,
    has_cmd: bool,
    is_pinned: bool,
    can_pin: bool,
) -> Vec<GlassMenuEntry> {
    let mut v = Vec::new();
    v.push(entry(
        if has_hwnd { "Focus / Minimize" } else { "Open" },
        "",
        false,
        false,
        false,
        MenuCommand::DockOpen,
    ));
    if has_cmd {
        v.push(entry("New Instance", "", false, false, false, MenuCommand::DockNewInstance));
    }
    if can_pin {
        v.push(entry(
            if is_pinned { "Remove from Dock" } else { "Keep in Dock" },
            "",
            false,
            true,
            false,
            MenuCommand::DockPinToggle,
        ));
    }
    if has_cmd {
        v.push(entry("Show in Explorer", "", false, false, false, MenuCommand::DockShowInExplorer));
    }
    v.push(entry("On-Screen Keyboard", "", false, true, false, MenuCommand::ToggleKeyboard));
    if has_hwnd {
        v.push(entry("Close Window", "", false, true, true, MenuCommand::DockCloseWin));
    }
    v
}

pub fn build_tray_app_menu(app_label: &str) -> Vec<GlassMenuEntry> {
    vec![
        GlassMenuEntry {
            label: format!("Open {}", app_label),
            shortcut: "",
            checked: false,
            separator_before: false,
            danger: false,
            cmd: MenuCommand::TrayOpenApp,
        },
        GlassMenuEntry {
            label: "Windows System Tray...".to_string(),
            shortcut: "",
            checked: false,
            separator_before: true,
            danger: false,
            cmd: MenuCommand::TrayOpenWinTray,
        },
        GlassMenuEntry {
            label: format!("Quit {}", app_label),
            shortcut: "",
            checked: false,
            separator_before: true,
            danger: true,
            cmd: MenuCommand::TrayQuitApp,
        },
    ]
}
