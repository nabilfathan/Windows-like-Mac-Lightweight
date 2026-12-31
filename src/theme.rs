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
            // Dark Mode Liquid Glass: expensive Yadokari optical crystal
            // (airy smoked veil, environment-coupled whisper rim, ZERO harsh white stroke!)
            glass_body: Rgba::new(14, 20, 30, 54),
            glass_elevated: Rgba::new(18, 26, 38, 72),
            glass_sheen: Rgba::new(238, 248, 255, 22),
            glass_border: Rgba::new(240, 248, 255, 48),
            glass_shadow: Rgba::new(2, 5, 12, 68),
            dock_body: Rgba::new(14, 20, 30, 44),
            dock_border: Rgba::new(240, 248, 255, 48),
            menu_body: Rgba::new(16, 22, 34, 96),
            menu_hover: Rgba::new(10, 132, 255, 220),
            divider: Rgba::new(255, 255, 255, 26),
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
            // Light Mode Liquid Glass: ultra-clean crystal with whisper-soft edge sheen
            glass_body: Rgba::new(238, 244, 252, 22),
            glass_elevated: Rgba::new(242, 246, 255, 36),
            glass_sheen: Rgba::new(255, 253, 250, 26),
            glass_border: Rgba::new(255, 255, 255, 56),
            glass_shadow: Rgba::new(4, 6, 12, 52),
            dock_body: Rgba::new(238, 244, 252, 20),
            dock_border: Rgba::new(255, 255, 255, 56),
            menu_body: Rgba::new(30, 38, 52, 92),
            menu_hover: Rgba::new(10, 132, 255, 220),
            divider: Rgba::new(255, 255, 255, 32),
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

/// Privately load Apple SF Pro (if placed in `%APPDATA%\MacyShell\fonts\`) or local `Inter`
/// (the neo-grotesque twin of Apple SF Pro) strictly into this process (`FR_PRIVATE`, zero Registry!).
fn register_private_macos_fonts() {
    const FR_PRIVATE: u32 = 0x10;
    #[link(name = "gdi32")]
    extern "system" {
        fn AddFontResourceExW(name: *const u16, fl: u32, res: *const std::ffi::c_void) -> i32;
    }
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        let user_font_dir = std::path::PathBuf::from(appdata).join("MacyShell").join("fonts");
        if let Ok(rd) = std::fs::read_dir(user_font_dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                    if ext.eq_ignore_ascii_case("otf") || ext.eq_ignore_ascii_case("ttf") {
                        candidates.push(p);
                    }
                }
            }
        }
    }
    for known in [
        r"C:\Program Files\Android\Android Studio\jbr\lib\fonts\Inter-Regular.otf",
        r"C:\Program Files\Android\Android Studio\jbr\lib\fonts\Inter-SemiBold.otf",
        r"C:\Program Files\Android\Android Studio\jbr\lib\fonts\Inter-Italic.otf",
    ] {
        let p = std::path::PathBuf::from(known);
        if p.exists() {
            candidates.push(p);
        }
    }
    for path in candidates {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = AddFontResourceExW(wide.as_ptr(), FR_PRIVATE, std::ptr::null());
        }
    }
}

/// Probe installed/private UI font once: SF Pro Text -> SF Pro Display -> Inter -> Segoe UI Variable Text -> Segoe UI.
pub fn ui_font_family() -> &'static str {
    static FONT: OnceLock<&'static str> = OnceLock::new();
    FONT.get_or_init(|| {
        register_private_macos_fonts();
        for candidate in [
            "SF Pro Text",
            "SF Pro Display",
            "SF Pro",
            "Inter",
            "Segoe UI Variable Text",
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
