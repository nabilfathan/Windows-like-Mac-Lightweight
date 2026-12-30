use crate::canvas::{Canvas, Rgba};
use crate::state::Config;
use crate::theme::Theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToggleKey {
    TopBar,
    Notch,
    NotchHoverExpand,
    Dock,
    DockAutoHide,
    DockMagnification,
    RoundedCorners,
    TrafficLights,
    HideTaskbar,
    DarkMode,
    SafeRegistryTweaks,
    StartWithWindows,
}

impl ToggleKey {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::TopBar => "Top Menu Bar",
            Self::Notch => "Aya Dynamic Notch",
            Self::NotchHoverExpand => "Notch Hover Expand",
            Self::Dock => "Floating Dock",
            Self::DockAutoHide => "Dock Auto-Hide",
            Self::DockMagnification => "Dock Magnification",
            Self::RoundedCorners => "DWM Rounded Corners",
            Self::TrafficLights => "Traffic Lights Overlay",
            Self::HideTaskbar => "Hide Windows Taskbar",
            Self::DarkMode => "Dark Liquid Glass",
            Self::SafeRegistryTweaks => "Safe Registry Tweaks",
            Self::StartWithWindows => "Open when Windows signs in",
        }
    }

    pub fn read(self, cfg: &Config) -> bool {
        match self {
            Self::TopBar => cfg.topbar_enabled,
            Self::Notch => cfg.notch_enabled,
            Self::NotchHoverExpand => cfg.notch_auto_expand,
            Self::Dock => cfg.dock_enabled,
            Self::DockAutoHide => cfg.dock_auto_hide,
            Self::DockMagnification => cfg.dock_magnification,
            Self::RoundedCorners => cfg.rounded_corners_enabled,
            Self::TrafficLights => cfg.traffic_lights_enabled,
            Self::HideTaskbar => cfg.hide_taskbar,
            Self::DarkMode => cfg.dark_mode,
            Self::SafeRegistryTweaks => cfg.safe_registry_tweaks,
            Self::StartWithWindows => cfg.start_with_windows,
        }
    }

    pub fn flip(self, cfg: &mut Config) {
        match self {
            Self::TopBar => cfg.topbar_enabled = !cfg.topbar_enabled,
            Self::Notch => cfg.notch_enabled = !cfg.notch_enabled,
            Self::NotchHoverExpand => cfg.notch_auto_expand = !cfg.notch_auto_expand,
            Self::Dock => cfg.dock_enabled = !cfg.dock_enabled,
            Self::DockAutoHide => cfg.dock_auto_hide = !cfg.dock_auto_hide,
            Self::DockMagnification => cfg.dock_magnification = !cfg.dock_magnification,
            Self::RoundedCorners => cfg.rounded_corners_enabled = !cfg.rounded_corners_enabled,
            Self::TrafficLights => cfg.traffic_lights_enabled = !cfg.traffic_lights_enabled,
            Self::HideTaskbar => cfg.hide_taskbar = !cfg.hide_taskbar,
            Self::DarkMode => cfg.dark_mode = !cfg.dark_mode,
            Self::SafeRegistryTweaks => cfg.safe_registry_tweaks = !cfg.safe_registry_tweaks,
            Self::StartWithWindows => cfg.start_with_windows = !cfg.start_with_windows,
        }
    }
}

/// Custom iOS / macOS pill toggle switch with dt-driven thumb glide, pill-stretch, and hover/focus ring.
#[derive(Clone, Copy)]
pub struct ToggleSwitch {
    pub key: ToggleKey,
    pub pos: f32, // 0.0 (off) ..= 1.0 (on)
    pub vel: f32,
}

impl ToggleSwitch {
    pub fn new(key: ToggleKey, cfg: &Config) -> Self {
        let init = if key.read(cfg) { 1.0 } else { 0.0 };
        Self {
            key,
            pos: init,
            vel: 0.0,
        }
    }

    /// Step smooth second-order damped transition toward `Config` state; returns `true` while animating.
    pub fn step(&mut self, cfg: &Config, dt: f32) -> bool {
        let target = if self.key.read(cfg) { 1.0 } else { 0.0 };
        let dt = dt.clamp(0.001, 0.032);
        let omega = 28.0f32;
        let zeta = 0.84f32;
        let h = dt * 0.5;
        for _ in 0..2 {
            let force = -omega * omega * (self.pos - target) - 2.0 * zeta * omega * self.vel;
            self.vel += force * h;
            self.pos += self.vel * h;
        }
        if (self.pos - target).abs() < 0.002 && self.vel.abs() < 0.01 {
            self.pos = target;
            self.vel = 0.0;
            false
        } else {
            true
        }
    }

    pub fn draw(&self, c: &mut Canvas, x: f32, y: f32, hovered: bool, focused: bool, theme: &Theme) {
        let w = 38.0;
        let h = 22.0;
        let r = h * 0.5;
        let t = self.pos.clamp(0.0, 1.0);

        // Hover / keyboard focus outer halo ring
        if hovered || focused {
            let ring_col = if focused {
                theme.accent
            } else {
                Rgba::new(255, 255, 255, 68)
            };
            c.stroke_rounded_rect(x - 2.0, y - 2.0, w + 4.0, h + 4.0, r + 2.0, 1.3, ring_col);
        }

        // Smooth track color transition
        let track_col = Rgba::lerp(theme.track_off, theme.accent, t);
        c.fill_rounded_rect(x, y, w, h, r, track_col);
        c.stroke_rounded_rect(x, y, w, h, r, 1.0, Rgba::new(255, 255, 255, 36));

        // Subtle mid-travel pill thumb stretch (authentic iOS / macOS physical feel)
        let stretch = (1.0 - (2.0 * t - 1.0).abs()) * 3.2;
        let pad = 2.2;
        let base_d = h - pad * 2.0;
        let thumb_w = base_d + stretch;
        let travel = w - pad * 2.0 - thumb_w;
        let tx = x + pad + travel * t;
        let ty = y + pad;
        let tr = base_d * 0.5;

        c.fill_rounded_rect(tx, ty + 0.9, thumb_w, base_d, tr, Rgba::new(0, 0, 0, 72));
        c.fill_rounded_rect(tx, ty, thumb_w, base_d, tr, Rgba::rgb(253, 253, 255));
    }
}
