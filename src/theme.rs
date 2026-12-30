use crate::canvas::Rgba;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::OnceLock;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, EnumFontFamiliesExW, DEFAULT_CHARSET, LOGFONTW,
};

/// Unified design tokens: radii, spacing, layered frosted-glass alpha, typography, and palette.
#[derive(Clone, Copy)]
pub struct DesignTokens {
    #[allow(dead_code)]
    pub r_card: f32,
    pub r_pill: f32,
    pub r_tile: f32,
    pub r_menu: f32,
    pub r_dock: f32,
    pub pad_outer: i32,
    pub pad_inner: i32,
    pub gap: i32,
    pub dock_gap: i32,
}

pub const TOKENS: DesignTokens = DesignTokens {
    r_card: 16.0,
    r_pill: 33.0,
    r_tile: 14.0,
    r_menu: 16.0,
    r_dock: 22.0,
    pad_outer: 14,
    pad_inner: 12,
    gap: 10,
    dock_gap: 8,
};

#[derive(Clone, Copy)]
pub struct Theme {
    pub glass_body: Rgba,
    #[allow(dead_code)]
    pub glass_elevated: Rgba,
    pub glass_sheen: Rgba,
    pub glass_border: Rgba,
    pub glass_shadow: Rgba,
    pub dock_body: Rgba,
    pub dock_border: Rgba,
    pub menu_body: Rgba,
    pub menu_hover: Rgba,
    pub divider: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub accent: Rgba,
    pub accent_soft: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    pub danger: Rgba,
    pub track_off: Rgba,
    pub icon_fg: Rgba,
}

impl Theme {
    pub const fn dark() -> Self {
        Self {
            // Dark Mode Liquid Glass: smoked obsidian crystal (~42% deep slate-black tint)
            // with the exact same clear radius-3 meniscus refraction & Fresnel crystal rim!
            glass_body: Rgba::new(14, 18, 26, 108),
            glass_elevated: Rgba::new(20, 26, 36, 134),
            glass_sheen: Rgba::new(255, 248, 238, 28),
            glass_border: Rgba::new(255, 255, 255, 74),
            glass_shadow: Rgba::new(2, 4, 10, 82),
            dock_body: Rgba::new(14, 18, 26, 108),
            dock_border: Rgba::new(255, 255, 255, 76),
            menu_body: Rgba::new(12, 16, 24, 158),
            menu_hover: Rgba::new(10, 132, 255, 215),
            divider: Rgba::new(255, 255, 255, 42),
            text_primary: Rgba::rgb(252, 250, 248),
            text_secondary: Rgba::new(214, 220, 234, 216),
            accent: Rgba::rgb(10, 132, 255),
            accent_soft: Rgba::new(10, 132, 255, 76),
            success: Rgba::rgb(48, 209, 88),
            warning: Rgba::rgb(255, 174, 72),
            danger: Rgba::rgb(255, 69, 58),
            track_off: Rgba::new(255, 255, 255, 52),
            icon_fg: Rgba::rgb(252, 252, 255),
        }
    }

    pub const fn light() -> Self {
        Self {
            // Light Mode Liquid Glass: the ultra-clear bright optical crystal glass (v16 look)
            // (~7% crystal sheen, maximum wallpaper clarity through the lens, bright Fresnel rim!)
            glass_body: Rgba::new(238, 242, 252, 18),
            glass_elevated: Rgba::new(242, 246, 255, 32),
            glass_sheen: Rgba::new(255, 252, 246, 38),
            glass_border: Rgba::new(255, 255, 255, 98),
            glass_shadow: Rgba::new(4, 6, 12, 66),
            dock_body: Rgba::new(238, 242, 252, 18),
            dock_border: Rgba::new(255, 255, 255, 100),
            menu_body: Rgba::new(34, 42, 56, 114),
            menu_hover: Rgba::new(10, 132, 255, 215),
            divider: Rgba::new(255, 255, 255, 50),
            text_primary: Rgba::rgb(254, 253, 252),
            text_secondary: Rgba::new(234, 238, 248, 228),
            accent: Rgba::rgb(10, 132, 255),
            accent_soft: Rgba::new(10, 132, 255, 76),
            success: Rgba::rgb(48, 209, 88),
            warning: Rgba::rgb(255, 174, 72),
            danger: Rgba::rgb(255, 69, 58),
            track_off: Rgba::new(255, 255, 255, 60),
            icon_fg: Rgba::rgb(255, 255, 255),
        }
    }

    pub fn from_dark(dark: bool) -> Self {
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }
}

fn font_exists(name: &str) -> bool {
    unsafe extern "system" fn enum_cb(
        _lpelfe: *const LOGFONTW,
        _lpntme: *const windows::Win32::Graphics::Gdi::TEXTMETRICW,
        _font_type: u32,
        lparam: LPARAM,
    ) -> i32 {
        let found = &mut *(lparam.0 as *mut bool);
        *found = true;
        0 // stop enumeration immediately
    }
    unsafe {
        let hdc = CreateCompatibleDC(None);
        if hdc.0.is_null() {
            return false;
        }
        let mut lf = LOGFONTW {
            lfCharSet: DEFAULT_CHARSET,
            ..Default::default()
        };
        let wide: Vec<u16> = OsStr::new(name).encode_wide().collect();
        let len = wide.len().min(lf.lfFaceName.len() - 1);
        lf.lfFaceName[..len].copy_from_slice(&wide[..len]);
        let mut found = false;
        EnumFontFamiliesExW(
            hdc,
            &lf,
            Some(enum_cb),
            LPARAM(&mut found as *mut bool as isize),
            0,
        );
        let _ = DeleteDC(hdc);
        found
    }
}

/// Probe installed UI font once: SF Pro Text -> Segoe UI Variable Text -> Inter -> Segoe UI.
pub fn ui_font_family() -> &'static str {
    static FONT: OnceLock<&'static str> = OnceLock::new();
    FONT.get_or_init(|| {
        for candidate in [
            "SF Pro Text",
            "SF Pro Display",
            "Segoe UI Variable Text",
            "Inter",
            "Segoe UI",
        ] {
            if font_exists(candidate) {
                return candidate;
            }
        }
        "Segoe UI"
    })
}

/// Format clock / timer / percentage strings with consistent zero-padded width (tabular alignment).
pub fn tabular_time(mins: u64, secs: u64) -> String {
    format!("{:02}:{:02}", mins, secs)
}

pub fn tabular_pct(pct: u32) -> String {
    format!("{:>3}%", pct.min(100))
}
