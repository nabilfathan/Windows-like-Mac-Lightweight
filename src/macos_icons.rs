use crate::canvas::{blend_pixel, Canvas, Rgba};
use crate::icons::{
    compose_dock_icon, downsample_half, extract_recycle_bin_icon, extract_settings_icon,
    extract_shell_icon_canvas, finder_dock_icon, DockIconStyle, DOCK_ICON_WORK,
};

const N: i32 = DOCK_ICON_WORK; // 128x128 supersampled -> 64x64 anti-aliased final sprite
const S: f32 = N as f32;
const P: f32 = 2.0;
const SZ: f32 = S - P * 2.0; // 124
const R: f32 = SZ * 0.225; // ~27.9 (native macOS superellipse ratio)
const CTR: f32 = S * 0.5;
const HALF: f32 = SZ * 0.5;

#[inline]
fn sd_squircle(px: f32, py: f32, cx: f32, cy: f32, h: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (h - r);
    let qy = (py - cy).abs() - (h - r);
    let mx = qx.max(0.0);
    let my = qy.max(0.0);
    (mx * mx + my * my).sqrt() + qx.max(qy).min(0.0) - r
}

/// Base uniform macOS squircle with vertical gradient, subtle top-third glossy sheen,
/// crisp 1px inner top highlight, and delicate dark outer edge for unity across every icon.
fn base_squircle(top: Rgba, bot: Rgba) -> Canvas {
    let mut c = Canvas::new(N, N);
    c.clear(Rgba::new(0, 0, 0, 0));
    for py in 0..N {
        let fy = py as f32 + 0.5;
        let v = ((fy - P) / SZ).clamp(0.0, 1.0);
        let col = Rgba::lerp(top, bot, v);
        let row = (py * N) as usize;
        for px in 0..N {
            let fx = px as f32 + 0.5;
            let cov = (0.5 - sd_squircle(fx, fy, CTR, CTR, HALF, R)).clamp(0.0, 1.0);
            if cov > 0.0 {
                c.pixels[row + px as usize] = blend_pixel(c.pixels[row + px as usize], col, cov);
            }
        }
    }
    c
}

fn finish_squircle(c: &mut Canvas, rim_alpha: u8) -> Canvas {
    // Whisper-soft top glossy sheen
    c.fill_rounded_rect_grad(
        P + 2.0,
        P + 2.0,
        SZ - 4.0,
        SZ * 0.36,
        R - 2.0,
        Rgba::new(255, 255, 255, 52),
        Rgba::new(255, 255, 255, 0),
    );
    // Subtle inner light rim + delicate outer edge so every icon shares identical craft
    c.stroke_rounded_rect(
        P + 1.2,
        P + 1.2,
        SZ - 2.4,
        SZ - 2.4,
        R - 1.2,
        1.1,
        Rgba::new(255, 255, 255, rim_alpha),
    );
    c.stroke_rounded_rect(
        P + 0.5,
        P + 0.5,
        SZ - 1.0,
        SZ - 1.0,
        R,
        1.0,
        Rgba::new(0, 0, 0, 34),
    );
    downsample_half(c)
}

pub fn libraries_icon() -> Canvas {
    finder_dock_icon()
}

/// Studio-grade macOS Brave squircle (pearl studio plate + warm ambient shadow + crisp glossy sheen).
pub fn brave_icon(path: &str) -> Canvas {
    let mut c = base_squircle(Rgba::rgb(254, 254, 255), Rgba::rgb(224, 228, 238));
    if let Some(raw) = extract_shell_icon_canvas(path, 96) {
        // Warm soft drop shadow under the lion shield for authentic macosicons.com 3D depth
        c.fill_circle(64.0, 68.0, 32.0, Rgba::new(210, 68, 28, 42));
        c.fill_circle(64.0, 66.0, 26.0, Rgba::new(140, 38, 12, 28));
        c.blit_scaled(&raw, 16.0, 14.0, 96.0, 96.0);
        return finish_squircle(&mut c, 126);
    }
    c.fill_triangle(64.0, 24.0, 30.0, 42.0, 98.0, 42.0, Rgba::rgb(251, 84, 43));
    c.fill_triangle(30.0, 42.0, 98.0, 42.0, 64.0, 104.0, Rgba::rgb(226, 48, 24));
    finish_squircle(&mut c, 126)
}

/// Real Antigravity IDE icon clipped seamlessly to the exact same macOS squircle.
pub fn antigravity_icon(path: &str) -> Canvas {
    if let Some(raw) = extract_shell_icon_canvas(path, N) {
        return compose_dock_icon(&raw, DockIconStyle::Plate);
    }
    let mut c = base_squircle(Rgba::rgb(34, 38, 48), Rgba::rgb(14, 16, 22));
    c.draw_text("A", 0, 0, N, N, 62, 3, 1, Rgba::rgb(138, 180, 255));
    finish_squircle(&mut c, 70)
}

/// Authentic macOS obsidian Terminal squircle (`>_` prompt).
pub fn terminal_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(52, 58, 70), Rgba::rgb(20, 23, 29));
    // Crisp dark inner screen bevel
    c.fill_rounded_rect(12.0, 12.0, S - 24.0, S - 24.0, 19.0, Rgba::rgb(18, 20, 26));
    c.stroke_rounded_rect(12.0, 12.0, S - 24.0, S - 24.0, 19.0, 1.2, Rgba::new(255, 255, 255, 28));
    let white = Rgba::rgb(245, 248, 252);
    // `>` chevron
    c.draw_line(30.0, 38.0, 50.0, 52.0, 7.5, white);
    c.draw_line(50.0, 52.0, 30.0, 66.0, 7.5, white);
    // `_` cursor
    c.fill_rounded_rect(58.0, 62.0, 28.0, 7.5, 3.7, Rgba::rgb(120, 226, 152));
    finish_squircle(&mut c, 72)
}

/// Authentic macOS Figma dark squircle with the 5 official colored shapes.
pub fn figma_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(38, 40, 48), Rgba::rgb(18, 19, 24));
    let r = 13.5;
    let lx = 50.5;
    let rx = 77.5;
    let y0 = 37.0;
    let y1 = 64.0;
    let y2 = 91.0;

    // Top-left (coral-red) capsule-left + circle
    c.fill_rounded_rect(lx - r, y0 - r, r * 2.0 + 13.5, r * 2.0, r, Rgba::rgb(242, 78, 30));
    // Top-right (salmon)
    c.fill_rounded_rect(rx - r, y0 - r, r * 2.0, r * 2.0, r, Rgba::rgb(255, 114, 98));
    c.fill_rounded_rect(63.5, y0 - r, 14.0, r * 2.0, 0.0, Rgba::rgb(255, 114, 98));
    // Mid-left (purple)
    c.fill_rounded_rect(lx - r, y1 - r, r * 2.0 + 13.5, r * 2.0, r, Rgba::rgb(162, 89, 255));
    // Mid-right (cyan circle)
    c.fill_circle(rx, y1, r, Rgba::rgb(26, 188, 254));
    // Bottom-left (teardrop emerald: rounded except top-right square)
    c.fill_rounded_rect(lx - r, y2 - r, r * 2.0, r * 2.0, r, Rgba::rgb(10, 207, 131));
    c.fill_rounded_rect(lx, y2 - r, r, r, 0.0, Rgba::rgb(10, 207, 131));

    finish_squircle(&mut c, 68)
}

/// Authentic macOS Discord Blurple squircle with clean Clyde glyph.
pub fn discord_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(112, 124, 248), Rgba::rgb(72, 84, 212));
    let white = Rgba::rgb(252, 252, 255);
    let eye_col = Rgba::rgb(88, 101, 242);

    // Clyde body silhouette (clean rounded headset/controller shape)
    c.fill_rounded_rect(26.0, 42.0, 76.0, 46.0, 22.0, white);
    // Upper ear bumps
    c.fill_circle(44.0, 44.0, 14.0, white);
    c.fill_circle(84.0, 44.0, 14.0, white);
    // Bottom side legs
    c.fill_circle(42.0, 81.0, 12.5, white);
    c.fill_circle(86.0, 81.0, 12.5, white);
    // Carve top-center gentle dip + bottom-center gentle arch
    let top_cut = Rgba::lerp(Rgba::rgb(112, 124, 248), Rgba::rgb(72, 84, 212), 0.30);
    let bot_cut = Rgba::lerp(Rgba::rgb(112, 124, 248), Rgba::rgb(72, 84, 212), 0.72);
    c.fill_rounded_rect(51.0, 31.0, 26.0, 14.0, 7.0, top_cut);
    c.fill_circle(64.0, 96.0, 16.0, bot_cut);

    // Iconic dark Blurple oval eyes
    c.fill_rounded_rect(44.0, 56.0, 12.5, 16.0, 6.2, eye_col);
    c.fill_rounded_rect(71.5, 56.0, 12.5, 16.0, 6.2, eye_col);

    finish_squircle(&mut c, 82)
}

/// Authentic macOS LinkedIn blue squircle with bold crisp `in`.
pub fn linkedin_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(26, 136, 224), Rgba::rgb(8, 86, 166));
    c.draw_text("in", 0, -3, N, N, 68, 3, 1, Rgba::rgb(255, 255, 255));
    finish_squircle(&mut c, 86)
}

/// Authentic macOS WhatsApp emerald squircle with crisp white speech bubble & phone silhouette.
pub fn whatsapp_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(76, 232, 128), Rgba::rgb(22, 168, 76));
    let white = Rgba::rgb(255, 255, 255);
    let mid_g = Rgba::lerp(Rgba::rgb(76, 232, 128), Rgba::rgb(22, 168, 76), 0.52);

    // Outer white bubble + tail
    c.fill_circle(64.0, 62.0, 34.0, white);
    c.fill_triangle(34.0, 76.0, 28.0, 98.0, 52.0, 90.0, white);
    // Inner green circle
    c.fill_circle(64.0, 62.0, 26.5, mid_g);
    c.fill_triangle(39.0, 76.0, 36.0, 90.0, 52.0, 84.0, mid_g);

    // Crisp phone handset arc inside bubble
    c.draw_line(50.0, 52.0, 58.0, 44.0, 7.2, white);
    c.draw_line(50.0, 52.0, 57.0, 67.0, 7.8, white);
    c.draw_line(57.0, 67.0, 73.0, 75.0, 7.8, white);
    c.draw_line(73.0, 75.0, 81.0, 67.0, 7.2, white);
    c.fill_circle(54.0, 48.0, 5.2, white);
    c.fill_circle(77.0, 71.0, 5.2, white);

    finish_squircle(&mut c, 86)
}

/// Authentic macOS Microsoft Word layered royal-blue squircle with crisp `W` badge.
pub fn word_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(68, 162, 240), Rgba::rgb(22, 74, 162));
    // Layered horizontal document color bands on right side (signature Office 365 look)
    c.fill_rounded_rect(34.0, 22.0, 74.0, 84.0, 10.0, Rgba::rgb(16, 63, 145));
    c.fill_rounded_rect(34.0, 22.0, 74.0, 63.0, 10.0, Rgba::rgb(24, 90, 189));
    c.fill_rounded_rect(34.0, 22.0, 74.0, 42.0, 10.0, Rgba::rgb(43, 124, 211));
    c.fill_rounded_rect(34.0, 22.0, 74.0, 22.0, 10.0, Rgba::rgb(65, 165, 238));
    // Elevated dark-blue `W` badge overlapping left edge
    c.fill_rounded_rect(18.0, 40.0, 54.0, 54.0, 10.0, Rgba::new(0, 0, 0, 58));
    c.fill_rounded_rect_grad(
        18.0,
        37.0,
        54.0,
        54.0,
        10.0,
        Rgba::rgb(26, 98, 198),
        Rgba::rgb(14, 58, 134),
    );
    c.stroke_rounded_rect(18.0, 37.0, 54.0, 54.0, 10.0, 1.0, Rgba::new(255, 255, 255, 58));
    c.draw_text("W", 18, 37, 54, 54, 34, 3, 1, Rgba::rgb(255, 255, 255));
    finish_squircle(&mut c, 84)
}

/// Authentic macOS Microsoft Excel layered emerald squircle with crisp `X` badge.
pub fn excel_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(58, 200, 134), Rgba::rgb(14, 106, 56));
    // Layered green cell blocks on right side
    c.fill_rounded_rect(34.0, 22.0, 74.0, 84.0, 10.0, Rgba::rgb(11, 90, 46));
    c.fill_rounded_rect(34.0, 22.0, 74.0, 63.0, 10.0, Rgba::rgb(16, 124, 65));
    c.fill_rounded_rect(34.0, 22.0, 74.0, 42.0, 10.0, Rgba::rgb(33, 163, 102));
    c.fill_rounded_rect(34.0, 22.0, 74.0, 22.0, 10.0, Rgba::rgb(51, 196, 129));
    // Lighter upper-right cell highlight
    c.fill_rounded_rect(72.0, 44.0, 36.0, 20.0, 0.0, Rgba::rgb(68, 212, 142));
    // Elevated dark-green `X` badge overlapping left edge
    c.fill_rounded_rect(18.0, 40.0, 54.0, 54.0, 10.0, Rgba::new(0, 0, 0, 58));
    c.fill_rounded_rect_grad(
        18.0,
        37.0,
        54.0,
        54.0,
        10.0,
        Rgba::rgb(22, 138, 72),
        Rgba::rgb(12, 86, 44),
    );
    c.stroke_rounded_rect(18.0, 37.0, 54.0, 54.0, 10.0, 1.0, Rgba::new(255, 255, 255, 58));
    c.draw_text("X", 18, 37, 54, 54, 34, 3, 1, Rgba::rgb(255, 255, 255));
    finish_squircle(&mut c, 84)
}

/// Real high-DPI Blender 4.3 icon normalized onto a clean pearlescent macOS squircle plate.
pub fn blender_icon(path: &str) -> Canvas {
    if let Some(raw) = extract_shell_icon_canvas(path, N) {
        return compose_dock_icon(&raw, DockIconStyle::Plate);
    }
    let mut c = base_squircle(Rgba::rgb(250, 251, 254), Rgba::rgb(228, 232, 238));
    c.fill_circle(64.0, 68.0, 24.0, Rgba::rgb(232, 125, 13));
    c.fill_circle(64.0, 68.0, 13.0, Rgba::rgb(250, 251, 254));
    c.fill_circle(64.0, 68.0, 8.0, Rgba::rgb(38, 120, 189));
    finish_squircle(&mut c, 120)
}

/// Authentic macOS Adobe After Effects deep-indigo squircle with crisp `Ae` typography.
pub fn after_effects_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(26, 12, 74), Rgba::rgb(4, 2, 54));
    let lav = Rgba::rgb(162, 162, 255);
    c.stroke_rounded_rect(12.0, 12.0, S - 24.0, S - 24.0, 20.0, 2.2, Rgba::new(153, 153, 255, 58));
    c.draw_text("Ae", 0, -2, N, N, 58, 3, 1, lav);
    finish_squircle(&mut c, 72)
}

/// Authentic macOS Adobe Photoshop deep-navy squircle with crisp `Ps` typography.
pub fn photoshop_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(4, 52, 92), Rgba::rgb(0, 24, 48));
    let cyan = Rgba::rgb(52, 174, 255);
    c.stroke_rounded_rect(12.0, 12.0, S - 24.0, S - 24.0, 20.0, 2.2, Rgba::new(49, 168, 255, 58));
    c.draw_text("Ps", 0, -2, N, N, 58, 3, 1, cyan);
    finish_squircle(&mut c, 72)
}

/// Bespoke MacyShell identity squircle: twilight indigo-slate glass with crisp white cat silhouette
/// (matches the top-left menu bar cat emblem so it's unmistakably MacyShell — NOT Windows Settings!).
pub fn macyshell_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(68, 76, 138), Rgba::rgb(26, 28, 56));
    // Soft luminous halo behind the minimalist cat mark
    c.fill_circle(64.0, 66.0, 34.0, Rgba::new(124, 152, 255, 44));
    // Crisp high-res minimalist cat silhouette matching the top-left menu bar mark
    let white = Rgba::rgb(252, 252, 255);
    c.fill_circle(64.0, 72.0, 26.0, white);
    // Rounded wider feline cheek fullness
    c.fill_rounded_rect(36.0, 56.0, 56.0, 40.0, 20.0, white);
    // Left & right crisp cat ears
    c.fill_triangle(36.0, 68.0, 40.0, 30.0, 62.0, 54.0, white);
    c.fill_triangle(92.0, 68.0, 88.0, 30.0, 66.0, 54.0, white);
    // Subtle twilight inner-ear cutouts for instant feline charm
    let ear_in = Rgba::rgb(96, 108, 192);
    c.fill_triangle(43.0, 58.0, 44.0, 41.0, 55.0, 53.0, ear_in);
    c.fill_triangle(85.0, 58.0, 84.0, 41.0, 73.0, 53.0, ear_in);
    // Tiny sleek eyes (gives adorable life without looking cartoonish)
    let eye = Rgba::rgb(34, 38, 74);
    c.fill_circle(53.0, 73.0, 3.8, eye);
    c.fill_circle(75.0, 73.0, 3.8, eye);
    finish_squircle(&mut c, 98)
}

/// Clean macOS Settings squircle using Windows 11 Settings gear on a matching brushed-silver plate.
#[allow(dead_code)]
pub fn settings_icon() -> Canvas {
    compose_dock_icon(&extract_settings_icon(N), DockIconStyle::Plate)
}

/// Clean free-standing Recycle Bin icon (matching macOS Trash silhouette).
pub fn recycle_icon() -> Canvas {
    compose_dock_icon(&extract_recycle_bin_icon(N), DockIconStyle::Bare)
}

// ---------------------------------------------------------------------------------------------
// Pre-styled uniform macOS squircle icons for all other apps detected on this laptop
// ---------------------------------------------------------------------------------------------

fn adobe_tile(top: Rgba, bot: Rgba, fg: Rgba, border_rgb: Rgba, code: &str) -> Canvas {
    let mut c = base_squircle(top, bot);
    c.stroke_rounded_rect(
        12.0,
        12.0,
        S - 24.0,
        S - 24.0,
        20.0,
        2.2,
        Rgba::new(border_rgb.r, border_rgb.g, border_rgb.b, 62),
    );
    c.draw_text(code, 0, -2, N, N, 58, 3, 1, fg);
    finish_squircle(&mut c, 72)
}

fn office_tile(
    base_top: Rgba,
    base_bot: Rgba,
    b0: Rgba,
    b1: Rgba,
    b2: Rgba,
    b3: Rgba,
    badge_top: Rgba,
    badge_bot: Rgba,
    letter: &str,
) -> Canvas {
    let mut c = base_squircle(base_top, base_bot);
    c.fill_rounded_rect(34.0, 22.0, 74.0, 84.0, 10.0, b3);
    c.fill_rounded_rect(34.0, 22.0, 74.0, 63.0, 10.0, b2);
    c.fill_rounded_rect(34.0, 22.0, 74.0, 42.0, 10.0, b1);
    c.fill_rounded_rect(34.0, 22.0, 74.0, 22.0, 10.0, b0);
    c.fill_rounded_rect(18.0, 40.0, 54.0, 54.0, 10.0, Rgba::new(0, 0, 0, 58));
    c.fill_rounded_rect_grad(18.0, 37.0, 54.0, 54.0, 10.0, badge_top, badge_bot);
    c.stroke_rounded_rect(18.0, 37.0, 54.0, 54.0, 10.0, 1.0, Rgba::new(255, 255, 255, 58));
    c.draw_text(letter, 18, 37, 54, 54, 34, 3, 1, Rgba::rgb(255, 255, 255));
    finish_squircle(&mut c, 84)
}

pub fn illustrator_icon() -> Canvas {
    adobe_tile(
        Rgba::rgb(64, 24, 6),
        Rgba::rgb(46, 10, 0),
        Rgba::rgb(255, 154, 0),
        Rgba::rgb(255, 154, 0),
        "Ai",
    )
}

pub fn premiere_icon() -> Canvas {
    adobe_tile(
        Rgba::rgb(28, 12, 74),
        Rgba::rgb(6, 2, 54),
        Rgba::rgb(168, 162, 255),
        Rgba::rgb(153, 153, 255),
        "Pr",
    )
}

pub fn media_encoder_icon() -> Canvas {
    adobe_tile(
        Rgba::rgb(24, 14, 68),
        Rgba::rgb(6, 4, 48),
        Rgba::rgb(158, 158, 255),
        Rgba::rgb(150, 150, 255),
        "Me",
    )
}

pub fn powerpoint_icon() -> Canvas {
    office_tile(
        Rgba::rgb(238, 106, 62),
        Rgba::rgb(172, 52, 24),
        Rgba::rgb(255, 143, 107),
        Rgba::rgb(237, 108, 71),
        Rgba::rgb(210, 71, 38),
        Rgba::rgb(164, 48, 22),
        Rgba::rgb(220, 76, 38),
        Rgba::rgb(156, 44, 18),
        "P",
    )
}

pub fn onenote_icon() -> Canvas {
    office_tile(
        Rgba::rgb(172, 78, 206),
        Rgba::rgb(102, 28, 134),
        Rgba::rgb(202, 100, 234),
        Rgba::rgb(174, 71, 210),
        Rgba::rgb(147, 50, 191),
        Rgba::rgb(119, 25, 170),
        Rgba::rgb(146, 54, 188),
        Rgba::rgb(96, 20, 138),
        "N",
    )
}

pub fn outlook_icon() -> Canvas {
    office_tile(
        Rgba::rgb(52, 158, 242),
        Rgba::rgb(12, 86, 172),
        Rgba::rgb(80, 217, 254),
        Rgba::rgb(40, 168, 234),
        Rgba::rgb(0, 120, 212),
        Rgba::rgb(16, 94, 174),
        Rgba::rgb(20, 126, 212),
        Rgba::rgb(8, 78, 156),
        "O",
    )
}

pub fn teams_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(106, 114, 224), Rgba::rgb(62, 68, 166));
    c.fill_circle(84.0, 44.0, 12.0, Rgba::rgb(146, 154, 244));
    c.fill_rounded_rect(70.0, 58.0, 28.0, 32.0, 10.0, Rgba::rgb(124, 132, 232));
    c.fill_rounded_rect(22.0, 38.0, 58.0, 58.0, 12.0, Rgba::rgb(78, 84, 184));
    c.stroke_rounded_rect(22.0, 38.0, 58.0, 58.0, 12.0, 1.0, Rgba::new(255, 255, 255, 55));
    c.draw_text("T", 22, 38, 58, 58, 36, 3, 1, Rgba::rgb(255, 255, 255));
    finish_squircle(&mut c, 84)
}

pub fn spotify_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(42, 228, 108), Rgba::rgb(20, 172, 74));
    let ink = Rgba::rgb(16, 20, 18);
    c.fill_circle(64.0, 64.0, 38.0, ink);
    let g = Rgba::rgb(30, 215, 96);
    for (cy, w, th) in [(51.0, 24.0, 6.2), (63.0, 20.0, 5.4), (75.0, 16.0, 4.6)] {
        c.draw_line(64.0 - w, cy + 2.0, 64.0 - w * 0.25, cy - 3.0, th, g);
        c.draw_line(64.0 - w * 0.25, cy - 3.0, 64.0 + w * 0.45, cy - 2.0, th, g);
        c.draw_line(64.0 + w * 0.45, cy - 2.0, 64.0 + w, cy + 3.0, th, g);
    }
    finish_squircle(&mut c, 84)
}

pub fn apple_music_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(255, 94, 114), Rgba::rgb(236, 40, 68));
    let w = Rgba::rgb(255, 255, 255);
    c.fill_circle(48.0, 82.0, 10.5, w);
    c.fill_circle(80.0, 75.0, 10.5, w);
    c.fill_rounded_rect(52.0, 36.0, 6.5, 47.0, 2.5, w);
    c.fill_rounded_rect(84.0, 29.0, 6.5, 47.0, 2.5, w);
    c.draw_line(54.0, 38.0, 88.0, 31.0, 11.0, w);
    finish_squircle(&mut c, 90)
}

pub fn telegram_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(58, 184, 248), Rgba::rgb(22, 134, 206));
    let w = Rgba::rgb(255, 255, 255);
    c.fill_triangle(26.0, 64.0, 94.0, 36.0, 56.0, 76.0, w);
    c.fill_triangle(94.0, 36.0, 80.0, 92.0, 56.0, 76.0, w);
    c.fill_triangle(50.0, 72.0, 56.0, 92.0, 66.0, 82.0, Rgba::rgb(212, 232, 248));
    finish_squircle(&mut c, 90)
}

pub fn notion_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(252, 252, 252), Rgba::rgb(232, 234, 238));
    let ink = Rgba::rgb(22, 24, 28);
    c.stroke_rounded_rect(26.0, 26.0, 76.0, 76.0, 12.0, 5.5, ink);
    c.draw_text("N", 26, 28, 76, 74, 52, 3, 1, ink);
    finish_squircle(&mut c, 120)
}

pub fn vscode_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(248, 250, 254), Rgba::rgb(226, 232, 242));
    c.draw_line(30.0, 44.0, 76.0, 86.0, 12.0, Rgba::rgb(0, 122, 204));
    c.draw_line(30.0, 84.0, 76.0, 42.0, 12.0, Rgba::rgb(34, 152, 236));
    c.fill_rounded_rect(76.0, 26.0, 20.0, 76.0, 7.0, Rgba::rgb(0, 102, 184));
    finish_squircle(&mut c, 120)
}

pub fn chrome_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(250, 252, 255), Rgba::rgb(230, 234, 242));
    c.fill_circle(64.0, 64.0, 36.0, Rgba::rgb(234, 67, 53));
    c.fill_rounded_rect(64.0, 50.0, 36.0, 50.0, 18.0, Rgba::rgb(251, 188, 5));
    c.fill_rounded_rect(28.0, 64.0, 38.0, 36.0, 18.0, Rgba::rgb(52, 168, 83));
    c.fill_circle(64.0, 64.0, 19.0, Rgba::rgb(255, 255, 255));
    c.fill_circle(64.0, 64.0, 14.5, Rgba::rgb(66, 133, 244));
    finish_squircle(&mut c, 120)
}

pub fn edge_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(248, 252, 255), Rgba::rgb(226, 238, 250));
    c.fill_circle(64.0, 64.0, 36.0, Rgba::rgb(0, 120, 212));
    c.fill_circle(68.0, 56.0, 22.0, Rgba::rgb(46, 204, 152));
    c.fill_circle(68.0, 66.0, 15.0, Rgba::rgb(242, 248, 255));
    finish_squircle(&mut c, 120)
}

/// Sleek macOS Microsoft Store squircle (pearl plate + crisp colorful shopping bag).
pub fn microsoft_store_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(252, 253, 255), Rgba::rgb(226, 232, 242));
    // Bag handle
    c.stroke_circle(64.0, 42.0, 14.0, 5.5, Rgba::rgb(78, 128, 224));
    // Main shopping bag body
    c.fill_rounded_rect_grad(
        26.0,
        44.0,
        76.0,
        56.0,
        12.0,
        Rgba::rgb(52, 152, 246),
        Rgba::rgb(24, 98, 212),
    );
    // 4-pane Microsoft Store emblem centered on the bag
    c.fill_rounded_rect(48.0, 58.0, 14.0, 14.0, 2.5, Rgba::rgb(242, 80, 34));
    c.fill_rounded_rect(66.0, 58.0, 14.0, 14.0, 2.5, Rgba::rgb(127, 186, 0));
    c.fill_rounded_rect(48.0, 76.0, 14.0, 14.0, 2.5, Rgba::rgb(0, 164, 239));
    c.fill_rounded_rect(66.0, 76.0, 14.0, 14.0, 2.5, Rgba::rgb(255, 185, 0));
    finish_squircle(&mut c, 122)
}

/// Sleek macOS Control Panel squircle (deep slate-blue glass + clean equalizer sliders).
pub fn control_panel_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(64, 118, 210), Rgba::rgb(28, 62, 142));
    let track = Rgba::new(255, 255, 255, 76);
    let knob = Rgba::rgb(255, 255, 255);
    for (y, kx) in [(40.0f32, 78.0f32), (64.0f32, 48.0f32), (88.0f32, 70.0f32)] {
        c.fill_rounded_rect(26.0, y - 4.0, 76.0, 8.0, 4.0, track);
        c.fill_rounded_rect(26.0, y - 4.0, kx - 26.0, 8.0, 4.0, Rgba::rgb(120, 206, 255));
        c.fill_circle(kx, y + 1.5, 10.5, Rgba::new(0, 0, 0, 52));
        c.fill_circle(kx, y, 10.0, knob);
    }
    finish_squircle(&mut c, 90)
}

/// Sleek macOS Dolby Access obsidian squircle with crisp double-D Dolby emblem.
pub fn dolby_access_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(34, 38, 48), Rgba::rgb(12, 14, 20));
    let w = Rgba::rgb(250, 252, 255);
    // Left `D`
    c.fill_rounded_rect(22.0, 34.0, 36.0, 60.0, 28.0, w);
    c.fill_rounded_rect(22.0, 34.0, 18.0, 60.0, 0.0, w);
    // Right mirrored `D`
    c.fill_rounded_rect(70.0, 34.0, 36.0, 60.0, 28.0, w);
    c.fill_rounded_rect(88.0, 34.0, 18.0, 60.0, 0.0, w);
    // Subtle dark vertical split between the two D arches
    c.fill_rounded_rect(58.0, 32.0, 12.0, 64.0, 0.0, Rgba::rgb(20, 24, 32));
    finish_squircle(&mut c, 74)
}

/// Sleek macOS Windows Settings squircle (deep royal-blue brushed plate + crisp silver gear).
pub fn windows_settings_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(46, 134, 232), Rgba::rgb(18, 72, 168));
    let w = Rgba::rgb(248, 250, 255);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::FRAC_PI_4;
        c.draw_line(
            64.0 + a.cos() * 20.0,
            64.0 + a.sin() * 20.0,
            64.0 + a.cos() * 34.0,
            64.0 + a.sin() * 34.0,
            13.0,
            w,
        );
    }
    c.fill_circle(64.0, 64.0, 27.0, w);
    c.fill_circle(64.0, 64.0, 12.5, Rgba::rgb(26, 98, 198));
    finish_squircle(&mut c, 94)
}

pub fn capcut_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(252, 252, 254), Rgba::rgb(228, 232, 238));
    let ink = Rgba::rgb(18, 20, 24);
    c.draw_line(32.0, 42.0, 96.0, 74.0, 9.5, ink);
    c.draw_line(32.0, 86.0, 96.0, 54.0, 9.5, ink);
    c.stroke_rounded_rect(28.0, 38.0, 72.0, 52.0, 12.0, 5.5, ink);
    finish_squircle(&mut c, 118)
}

pub fn vlc_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(255, 162, 42), Rgba::rgb(224, 96, 12));
    c.fill_triangle(64.0, 26.0, 38.0, 92.0, 90.0, 92.0, Rgba::rgb(255, 255, 255));
    c.fill_triangle(64.0, 26.0, 52.0, 54.0, 76.0, 54.0, Rgba::rgb(255, 128, 0));
    c.fill_rounded_rect(32.0, 88.0, 64.0, 12.0, 5.0, Rgba::rgb(255, 128, 0));
    finish_squircle(&mut c, 90)
}

pub fn steam_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(24, 62, 112), Rgba::rgb(14, 24, 48));
    let w = Rgba::rgb(245, 248, 252);
    c.stroke_circle(76.0, 48.0, 16.0, 6.5, w);
    c.fill_circle(76.0, 48.0, 7.0, w);
    c.draw_line(36.0, 78.0, 66.0, 54.0, 10.0, w);
    c.stroke_circle(38.0, 78.0, 11.0, 5.0, w);
    finish_squircle(&mut c, 82)
}

pub fn valorant_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(255, 76, 88), Rgba::rgb(196, 36, 52));
    let w = Rgba::rgb(255, 255, 255);
    c.fill_triangle(28.0, 40.0, 60.0, 88.0, 44.0, 88.0, w);
    c.fill_triangle(28.0, 40.0, 60.0, 88.0, 28.0, 60.0, w);
    c.fill_triangle(100.0, 40.0, 100.0, 60.0, 76.0, 74.0, w);
    c.fill_triangle(100.0, 40.0, 76.0, 74.0, 70.0, 60.0, w);
    finish_squircle(&mut c, 92)
}

pub fn tradingview_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(28, 32, 42), Rgba::rgb(12, 14, 20));
    let w = Rgba::rgb(250, 252, 255);
    c.fill_rounded_rect(22.0, 44.0, 36.0, 14.0, 3.0, w);
    c.fill_rounded_rect(44.0, 44.0, 14.0, 42.0, 3.0, w);
    c.fill_circle(70.0, 51.0, 7.5, w);
    c.fill_triangle(64.0, 86.0, 84.0, 44.0, 102.0, 44.0, w);
    c.fill_triangle(64.0, 86.0, 102.0, 44.0, 80.0, 86.0, w);
    finish_squircle(&mut c, 74)
}

pub fn tiktok_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(24, 26, 32), Rgba::rgb(8, 10, 14));
    // Signature cyan/magenta offset note glow
    for (ox, oy, col) in [
        (-3.0f32, -2.5f32, Rgba::rgb(37, 244, 238)),
        (3.0f32, 2.5f32, Rgba::rgb(254, 44, 85)),
        (0.0f32, 0.0f32, Rgba::rgb(255, 255, 255)),
    ] {
        c.fill_circle(54.0 + ox, 80.0 + oy, 16.0, col);
        c.fill_circle(54.0 + ox, 80.0 + oy, 7.5, Rgba::rgb(14, 16, 20));
        c.fill_rounded_rect(63.0 + ox, 32.0 + oy, 10.0, 48.0, 4.0, col);
        c.fill_rounded_rect(66.0 + ox, 32.0 + oy, 22.0, 11.0, 5.0, col);
    }
    finish_squircle(&mut c, 72)
}

pub fn clock_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(34, 38, 46), Rgba::rgb(14, 16, 22));
    c.fill_circle(64.0, 64.0, 42.0, Rgba::rgb(248, 250, 255));
    c.draw_line(64.0, 64.0, 64.0, 34.0, 4.5, Rgba::rgb(22, 26, 34));
    c.draw_line(64.0, 64.0, 88.0, 64.0, 4.0, Rgba::rgb(22, 26, 34));
    c.draw_line(64.0, 64.0, 46.0, 82.0, 2.5, Rgba::rgb(255, 149, 0));
    c.fill_circle(64.0, 64.0, 4.5, Rgba::rgb(255, 149, 0));
    finish_squircle(&mut c, 76)
}

pub fn localsend_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(62, 198, 194), Rgba::rgb(22, 138, 146));
    let w = Rgba::rgb(255, 255, 255);
    c.stroke_circle(64.0, 64.0, 34.0, 5.5, Rgba::new(255, 255, 255, 110));
    c.stroke_circle(64.0, 64.0, 21.0, 5.5, w);
    c.fill_circle(64.0, 64.0, 8.5, w);
    finish_squircle(&mut c, 94)
}

pub fn davinci_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(34, 38, 48), Rgba::rgb(14, 16, 22));
    c.fill_circle(64.0, 44.0, 21.0, Rgba::rgb(255, 76, 84));
    c.fill_circle(46.0, 74.0, 21.0, Rgba::rgb(48, 212, 128));
    c.fill_circle(82.0, 74.0, 21.0, Rgba::rgb(52, 156, 255));
    c.fill_circle(64.0, 64.0, 11.0, Rgba::rgb(22, 24, 32));
    finish_squircle(&mut c, 78)
}

pub fn crystaldisk_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(66, 178, 248), Rgba::rgb(24, 98, 198));
    let w = Rgba::rgb(252, 253, 255);
    c.fill_circle(64.0, 64.0, 38.0, w);
    c.fill_circle(64.0, 64.0, 13.0, Rgba::rgb(38, 132, 224));
    c.fill_rounded_rect(54.0, 54.0, 20.0, 20.0, 10.0, Rgba::rgb(240, 246, 255));
    c.fill_circle(64.0, 64.0, 6.0, Rgba::rgb(38, 132, 224));
    c.fill_triangle(64.0, 64.0, 86.0, 92.0, 96.0, 82.0, Rgba::rgb(48, 209, 88));
    finish_squircle(&mut c, 94)
}

pub fn riot_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(236, 48, 62), Rgba::rgb(172, 18, 34));
    let w = Rgba::rgb(255, 255, 255);
    c.fill_rounded_rect(34.0, 36.0, 60.0, 40.0, 12.0, w);
    c.fill_triangle(46.0, 74.0, 84.0, 74.0, 78.0, 96.0, w);
    for dx in [46.0, 58.0, 70.0] {
        c.fill_rounded_rect(dx, 36.0, 4.0, 26.0, 2.0, Rgba::rgb(212, 34, 48));
    }
    finish_squircle(&mut c, 92)
}

pub fn wiztree_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(44, 198, 134), Rgba::rgb(16, 124, 82));
    // Crisp treemap blocks matching WizTree's signature look
    c.fill_rounded_rect(22.0, 24.0, 48.0, 46.0, 6.0, Rgba::rgb(52, 152, 246));
    c.fill_rounded_rect(74.0, 24.0, 32.0, 28.0, 6.0, Rgba::rgb(255, 196, 46));
    c.fill_rounded_rect(74.0, 56.0, 32.0, 48.0, 6.0, Rgba::rgb(242, 86, 78));
    c.fill_rounded_rect(22.0, 74.0, 48.0, 30.0, 6.0, Rgba::rgb(168, 236, 98));
    finish_squircle(&mut c, 88)
}

pub fn obs_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(46, 50, 58), Rgba::rgb(20, 22, 28));
    let w = Rgba::rgb(242, 246, 252);
    c.stroke_circle(64.0, 64.0, 34.0, 3.0, Rgba::new(255, 255, 255, 42));
    c.fill_circle(64.0, 46.0, 14.0, w);
    c.fill_circle(48.0, 74.0, 14.0, w);
    c.fill_circle(80.0, 74.0, 14.0, w);
    c.fill_circle(64.0, 64.0, 9.0, Rgba::rgb(24, 26, 32));
    finish_squircle(&mut c, 74)
}

pub fn notepad_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(255, 248, 214), Rgba::rgb(244, 226, 152));
    // Clip yellow header strictly to the outer squircle mask so top corners stay silky-smooth.
    let top_h = P + 26.0;
    let hdr_top = Rgba::rgb(252, 210, 56);
    let hdr_bot = Rgba::rgb(244, 194, 34);
    for py in 0..((top_h + 1.5).ceil() as i32).min(N) {
        let fy = py as f32 + 0.5;
        let vt = ((fy - P) / 26.0).clamp(0.0, 1.0);
        let col = Rgba::lerp(hdr_top, hdr_bot, vt);
        let y_cov = (0.5 - (fy - top_h)).clamp(0.0, 1.0);
        let row = (py * N) as usize;
        for px in 0..N {
            let fx = px as f32 + 0.5;
            let sq_cov = (0.5 - sd_squircle(fx, fy, CTR, CTR, HALF, R)).clamp(0.0, 1.0);
            let cov = sq_cov * y_cov;
            if cov > 0.0 {
                c.pixels[row + px as usize] = blend_pixel(c.pixels[row + px as usize], col, cov);
            }
        }
    }
    for y in [50.0, 66.0, 82.0, 98.0] {
        c.fill_rounded_rect(26.0, y, 76.0, 3.0, 1.5, Rgba::new(120, 96, 32, 85));
    }
    finish_squircle(&mut c, 120)
}

/// Authentic macOS Activity Monitor / Task Manager obsidian squircle with crisp glowing ECG pulse.
pub fn task_manager_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(42, 48, 58), Rgba::rgb(16, 19, 25));
    // Crisp dark inner display frame matching macOS Activity Monitor
    c.fill_rounded_rect(12.0, 14.0, S - 24.0, S - 28.0, 18.0, Rgba::rgb(12, 16, 22));
    c.stroke_rounded_rect(12.0, 14.0, S - 24.0, S - 28.0, 18.0, 1.2, Rgba::new(255, 255, 255, 28));
    // Delicate diagnostic gridlines
    let grid = Rgba::new(84, 196, 152, 34);
    for y in [38.0, 56.0, 74.0, 92.0] {
        c.draw_line(18.0, y, S - 18.0, y, 1.0, grid);
    }
    for x in [34.0, 54.0, 74.0, 94.0] {
        c.draw_line(x, 22.0, x, S - 22.0, 1.0, grid);
    }
    // Glowing Activity Monitor green/cyan ECG waveform
    let pts: [(f32, f32); 8] = [
        (16.0, 68.0),
        (36.0, 68.0),
        (45.0, 50.0),
        (54.0, 88.0),
        (65.0, 28.0),
        (76.0, 82.0),
        (85.0, 68.0),
        (112.0, 68.0),
    ];
    let glow = Rgba::new(48, 228, 148, 72);
    let line = Rgba::rgb(72, 242, 156);
    for w in pts.windows(2) {
        c.draw_line(w[0].0, w[0].1, w[1].0, w[1].1, 8.0, glow);
    }
    for w in pts.windows(2) {
        c.draw_line(w[0].0, w[0].1, w[1].0, w[1].1, 4.0, line);
    }
    finish_squircle(&mut c, 74)
}

pub fn calculator_icon() -> Canvas {
    let mut c = base_squircle(Rgba::rgb(52, 56, 64), Rgba::rgb(26, 28, 34));
    c.fill_rounded_rect(24.0, 20.0, 80.0, 26.0, 8.0, Rgba::rgb(78, 84, 96));
    for row in 0..3 {
        for col in 0..3 {
            let x = 26.0 + col as f32 * 27.0;
            let y = 54.0 + row as f32 * 18.0;
            let color = if col == 2 {
                Rgba::rgb(255, 159, 10)
            } else {
                Rgba::rgb(112, 118, 128)
            };
            c.fill_rounded_rect(x, y, 22.0, 14.0, 5.0, color);
        }
    }
    finish_squircle(&mut c, 74)
}

pub fn resolve_icon_for_app(exe_name: &str, exe_full: &str, title: &str) -> Canvas {
    let exe = exe_name.to_lowercase();
    let t = title.to_lowercase();

    // Exact match by executable or UWP title
    if exe == "whatsapp.root.exe" || exe == "whatsapp.exe" || t == "whatsapp" {
        return whatsapp_icon();
    }
    if exe == "brave.exe" {
        return brave_icon(exe_full);
    }
    if exe == "antigravity ide.exe" || exe == "antigravity.exe" {
        return antigravity_icon(exe_full);
    }
    if exe == "windowsterminal.exe" || exe == "cmd.exe" || exe == "powershell.exe" || exe == "pwsh.exe" {
        return terminal_icon();
    }
    if exe == "figma.exe" {
        return figma_icon();
    }
    if exe == "discord.exe" {
        return discord_icon();
    }
    if exe == "winword.exe" {
        return word_icon();
    }
    if exe == "excel.exe" {
        return excel_icon();
    }
    if exe == "powerpnt.exe" {
        return powerpoint_icon();
    }
    if exe == "onenote.exe" {
        return onenote_icon();
    }
    if exe == "outlook.exe" || exe == "hxoutlook.exe" || t == "mail" {
        return outlook_icon();
    }
    if exe == "teams.exe" || exe == "ms-teams.exe" {
        return teams_icon();
    }
    if exe == "blender.exe" || exe == "blender-launcher.exe" {
        return blender_icon(exe_full);
    }
    if exe == "afterfx.exe" {
        return after_effects_icon();
    }
    if exe == "photoshop.exe" {
        return photoshop_icon();
    }
    if exe == "illustrator.exe" {
        return illustrator_icon();
    }
    if exe.contains("premiere") {
        return premiere_icon();
    }
    if exe.contains("media encoder") {
        return media_encoder_icon();
    }
    if exe == "spotify.exe" {
        return spotify_icon();
    }
    if exe.contains("applemusic") || t == "apple music" {
        return apple_music_icon();
    }
    if exe == "telegram.exe" {
        return telegram_icon();
    }
    if exe == "notion.exe" {
        return notion_icon();
    }
    if exe == "code.exe" {
        return vscode_icon();
    }
    if exe == "chrome.exe" {
        return chrome_icon();
    }
    if exe == "msedge.exe" {
        return edge_icon();
    }
    if exe == "capcut.exe" {
        return capcut_icon();
    }
    if exe == "vlc.exe" {
        return vlc_icon();
    }
    if exe == "steam.exe" || exe == "steamwebhelper.exe" {
        return steam_icon();
    }
    if exe == "obs64.exe" || exe == "obs32.exe" {
        return obs_icon();
    }
    if exe == "notepad.exe" || t.contains("sticky notes") {
        return notepad_icon();
    }
    if exe == "calculatorapp.exe" || exe == "calc.exe" || t == "calculator" {
        return calculator_icon();
    }
    if exe.contains("valorant") || t.contains("valorant") {
        return valorant_icon();
    }
    if exe.contains("tradingview") || t.contains("tradingview") {
        return tradingview_icon();
    }
    if exe.contains("tiktok") || t.contains("tiktok") {
        return tiktok_icon();
    }
    if exe == "systemsettings.exe" || t == "settings" {
        return windows_settings_icon();
    }
    if exe.contains("dolbyaccess") || t.contains("dolby access") {
        return dolby_access_icon();
    }
    if exe.contains("winstore") || t.contains("microsoft store") {
        return microsoft_store_icon();
    }
    if exe == "control.exe" || t.contains("control panel") {
        return control_panel_icon();
    }
    if exe == "taskmgr.exe" || t == "task manager" {
        return task_manager_icon();
    }

    // Universal fallback: extract high-DPI icon wrapped cleanly inside uniform macOS squircle plate
    if let Some(raw) = extract_shell_icon_canvas(exe_full, N) {
        return compose_dock_icon(&raw, DockIconStyle::Plate);
    }
    // Branded dark slate monogram fallback (never blank white broken window!)
    let mut c = base_squircle(Rgba::rgb(68, 76, 92), Rgba::rgb(36, 40, 50));
    let ch = title
        .chars()
        .find(|c| c.is_alphanumeric())
        .or_else(|| exe_name.chars().find(|c| c.is_alphanumeric()))
        .unwrap_or('A')
        .to_ascii_uppercase()
        .to_string();
    c.draw_text(&ch, 0, -2, N, N, 58, 3, 1, Rgba::rgb(245, 248, 255));
    finish_squircle(&mut c, 74)
}
