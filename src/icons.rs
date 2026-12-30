use crate::canvas::{blend_pixel, Canvas, Rgba};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDIBits, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW, SHParseDisplayName,
    SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, DrawIconEx, PrivateExtractIconsW, DI_NORMAL, HICON,
};

/// Render any Win32 HICON cleanly onto a `size x size` Canvas using dual-pass black/white alpha extraction.
pub fn hicon_to_canvas(hicon: HICON, size: i32) -> Option<Canvas> {
    if hicon.0.is_null() || size <= 0 {
        return None;
    }
    unsafe {
        let hdc_b = CreateCompatibleDC(None);
        let hdc_w = CreateCompatibleDC(None);
        if hdc_b.0.is_null() || hdc_w.0.is_null() {
            if !hdc_b.0.is_null() {
                let _ = DeleteDC(hdc_b);
            }
            if !hdc_w.0.is_null() {
                let _ = DeleteDC(hdc_w);
            }
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits_b: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut bits_w: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbmp_b) = CreateDIBSection(hdc_b, &bmi, DIB_RGB_COLORS, &mut bits_b, None, 0) else {
            let _ = DeleteDC(hdc_b);
            let _ = DeleteDC(hdc_w);
            return None;
        };
        let Ok(hbmp_w) = CreateDIBSection(hdc_w, &bmi, DIB_RGB_COLORS, &mut bits_w, None, 0) else {
            let _ = DeleteObject(hbmp_b);
            let _ = DeleteDC(hdc_b);
            let _ = DeleteDC(hdc_w);
            return None;
        };

        let old_b = SelectObject(hdc_b, hbmp_b);
        let old_w = SelectObject(hdc_w, hbmp_w);

        let count = (size * size) as usize;
        std::slice::from_raw_parts_mut(bits_b as *mut u32, count).fill(0x0000_0000);
        std::slice::from_raw_parts_mut(bits_w as *mut u32, count).fill(0x00FF_FFFF);

        let _ = DrawIconEx(hdc_b, 0, 0, hicon, size, size, 0, None, DI_NORMAL);
        let _ = DrawIconEx(hdc_w, 0, 0, hicon, size, size, 0, None, DI_NORMAL);

        let sb = std::slice::from_raw_parts(bits_b as *const u32, count);
        let sw = std::slice::from_raw_parts(bits_w as *const u32, count);

        let mut canvas = Canvas::new(size, size);
        canvas.clear(Rgba::new(0, 0, 0, 0));

        let mut any_visible = false;
        for row in 0..size {
            let r_off = (row * size) as usize;
            for col in 0..size {
                let idx = r_off + col as usize;
                let pb = sb[idx];
                let pw = sw[idx];
                let rb = ((pb >> 16) & 0xFF) as i32;
                let gb = ((pb >> 8) & 0xFF) as i32;
                let bb = (pb & 0xFF) as i32;
                let rw = ((pw >> 16) & 0xFF) as i32;
                let gw = ((pw >> 8) & 0xFF) as i32;
                let bw = (pw & 0xFF) as i32;

                let diff = ((rw - rb) + (gw - gb) + (bw - bb)) / 3;
                let alpha = (255 - diff).clamp(0, 255) as u8;
                if alpha > 2 {
                    any_visible = true;
                    let af = alpha as f32 / 255.0;
                    let r = (rb as f32 / af).round().clamp(0.0, 255.0) as u8;
                    let g = (gb as f32 / af).round().clamp(0.0, 255.0) as u8;
                    let b = (bb as f32 / af).round().clamp(0.0, 255.0) as u8;
                    canvas.pixels[idx] = blend_pixel(0, Rgba::new(r, g, b, alpha), 1.0);
                }
            }
        }

        let _ = SelectObject(hdc_b, old_b);
        let _ = SelectObject(hdc_w, old_w);
        let _ = DeleteObject(hbmp_b);
        let _ = DeleteObject(hbmp_w);
        let _ = DeleteDC(hdc_b);
        let _ = DeleteDC(hdc_w);

        if any_visible {
            Some(canvas)
        } else {
            None
        }
    }
}

/// Extract genuine high-DPI (64x64) icon from an `.exe` or `.dll` resource index via `PrivateExtractIconsW`.
pub fn extract_pe_icon_canvas(file_path: &str, icon_index: i32, size: i32) -> Option<Canvas> {
    unsafe {
        let mut wide = [0u16; 260];
        let enc: Vec<u16> = OsStr::new(file_path).encode_wide().collect();
        if enc.is_empty() || enc.len() >= 259 {
            return None;
        }
        wide[..enc.len()].copy_from_slice(&enc);

        let mut hicon = HICON::default();
        let mut icon_id: u32 = 0;
        let extracted = PrivateExtractIconsW(
            &wide,
            icon_index,
            size,
            size,
            Some(std::slice::from_mut(&mut hicon)),
            Some(&mut icon_id),
            0,
        );
        if extracted > 0 && !hicon.0.is_null() {
            let c = hicon_to_canvas(hicon, size);
            let _ = DestroyIcon(hicon);
            if c.is_some() {
                return c;
            }
        }
    }
    None
}

/// Extract a genuine high-res shell icon via `IShellItemImageFactory` (supports `shell:AppsFolder\...`
/// UWP/Store apps like Windows Terminal & Calculator, plus large Win32 `.exe` icons).
pub fn extract_shell_image_factory(parsing_name: &str, size: i32) -> Option<Canvas> {
    if parsing_name.is_empty() || size <= 0 {
        return None;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wide: Vec<u16> = OsStr::new(parsing_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(
            PCWSTR(wide.as_ptr()),
            None::<&windows::Win32::System::Com::IBindCtx>,
        )
        .ok()?;
        let hbmp = factory
            .GetImage(
                SIZE { cx: size, cy: size },
                SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?;
        if hbmp.0.is_null() {
            return None;
        }
        let hdc = CreateCompatibleDC(None);
        if hdc.0.is_null() {
            let _ = DeleteObject(hbmp);
            return None;
        }
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut raw = vec![0u32; (size * size) as usize];
        let lines = GetDIBits(
            hdc,
            hbmp,
            0,
            size as u32,
            Some(raw.as_mut_ptr() as *mut std::ffi::c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(hdc);
        let _ = DeleteObject(hbmp);
        if lines == 0 {
            return None;
        }

        let mut any_alpha = false;
        let mut any_visible = false;
        for &p in &raw {
            if (p >> 24) & 0xFF > 0 {
                any_alpha = true;
                any_visible = true;
                break;
            }
            if (p & 0x00FF_FFFF) != 0 {
                any_visible = true;
            }
        }
        if !any_visible {
            return None;
        }

        let mut canvas = Canvas::new(size, size);
        for (i, &p) in raw.iter().enumerate() {
            let r = (p >> 16) & 0xFF;
            let g = (p >> 8) & 0xFF;
            let b = p & 0xFF;
            let a = if any_alpha {
                (p >> 24) & 0xFF
            } else if r | g | b != 0 {
                255
            } else {
                0
            };
            // Premultiply RGB by alpha (IShellItemImageFactory returns straight BGRA)
            let pr = (r * a + 127) / 255;
            let pg = (g * a + 127) / 255;
            let pb = (b * a + 127) / 255;
            canvas.pixels[i] = (a << 24) | (pr << 16) | (pg << 8) | pb;
        }
        Some(canvas)
    }
}

/// Extract genuine icon for any Windows file path or virtual `shell:...` namespace (e.g. `shell:Libraries`, `shell:RecycleBinFolder`).
pub fn extract_shell_icon_canvas(path_or_shell: &str, size: i32) -> Option<Canvas> {
    // 0. Try IShellItemImageFactory first for large/AppsFolder icons (crisp 128px+)
    if size >= 64 || path_or_shell.starts_with("shell:AppsFolder") {
        if let Some(c) = extract_shell_image_factory(path_or_shell, size) {
            return Some(c);
        }
    }

    // 1. Try high-DPI PE extraction for direct .exe/.dll files
    if (path_or_shell.ends_with(".exe") || path_or_shell.ends_with(".dll"))
        && std::path::Path::new(path_or_shell).exists()
    {
        if let Some(c) = extract_pe_icon_canvas(path_or_shell, 0, size) {
            return Some(c);
        }
    }

    unsafe {
        let wide: Vec<u16> = OsStr::new(path_or_shell)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // 2. Virtual shell namespace via PIDL (`shell:Libraries`, `shell:RecycleBinFolder`, `shell:AppsFolder`)
        let mut pidl: *mut windows::Win32::UI::Shell::Common::ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(
            PCWSTR(wide.as_ptr()),
            None::<&windows::Win32::System::Com::IBindCtx>,
            &mut pidl,
            0,
            None,
        )
        .is_ok()
            && !pidl.is_null()
        {
            let mut sfi = SHFILEINFOW::default();
            let res = SHGetFileInfoW(
                PCWSTR(pidl as *const u16),
                FILE_ATTRIBUTE_NORMAL,
                Some(&mut sfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON,
            );
            CoTaskMemFree(Some(pidl as *const std::ffi::c_void));
            if res != 0 && !sfi.hIcon.0.is_null() {
                let c = hicon_to_canvas(sfi.hIcon, size);
                let _ = DestroyIcon(sfi.hIcon);
                if c.is_some() {
                    return c;
                }
            }
        }

        // 3. Direct path SHGetFileInfoW fallback
        let mut sfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res != 0 && !sfi.hIcon.0.is_null() {
            let c = hicon_to_canvas(sfi.hIcon, size);
            let _ = DestroyIcon(sfi.hIcon);
            return c;
        }
    }
    None
}

/// Genuine Windows Recycle Bin icon (high-res `imageres.dll` -55 first, `shell:RecycleBinFolder` fallback).
pub fn extract_recycle_bin_icon(size: i32) -> Canvas {
    if let Some(c) = extract_pe_icon_canvas(r"C:\Windows\System32\imageres.dll", -55, size) {
        return c;
    }
    if let Some(c) = extract_shell_icon_canvas("shell:RecycleBinFolder", size) {
        return c;
    }
    fallback_neutral_badge("R", size)
}

/// Genuine Windows 11 Settings gear icon (loads unplated 256px PNG first, never Win7 `control.exe`).
pub fn extract_settings_icon(size: i32) -> Canvas {
    let win11_png = r"C:\Windows\ImmersiveControlPanel\images\logo.targetsize-256_altform-unplated.png";
    if let Ok(bytes) = std::fs::read(win11_png) {
        if let Some(c) = decode_image_bytes_to_canvas(&bytes, size as u32, size as u32) {
            return c;
        }
    }
    if let Some(c) = extract_shell_image_factory(
        r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
        size,
    ) {
        return c;
    }
    if let Some(c) = extract_pe_icon_canvas(r"C:\Windows\System32\control.exe", 0, size) {
        return c;
    }
    fallback_neutral_badge("S", size)
}

/// Genuine Windows Terminal AppX icon via `shell:AppsFolder`, avoiding the 0-byte `wt.exe` reparse stub.
#[allow(dead_code)]
pub fn extract_terminal_icon(size: i32) -> Option<Canvas> {
    if let Some(c) = extract_shell_image_factory(
        r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
        size,
    ) {
        return Some(c);
    }
    extract_pe_icon_canvas(
        r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
        0,
        size,
    )
}

// ---------------------------------------------------------------------------------------------
// Dock icon normalisation (macOS-style consistency without replacing the app's own artwork)
// ---------------------------------------------------------------------------------------------

/// Work resolution for composing dock icons; the result is box-downsampled 2x for clean edges.
pub const DOCK_ICON_WORK: i32 = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DockIconStyle {
    /// Real icon centred on a uniform light squircle plate (what macOS does for non-conforming icons).
    Plate,
    /// Real icon trimmed and scaled to the full slot (Trash keeps its free-standing silhouette).
    Bare,
}

#[inline]
fn sd_squircle(px: f32, py: f32, cx: f32, cy: f32, h: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (h - r);
    let qy = (py - cy).abs() - (h - r);
    let mx = qx.max(0.0);
    let my = qy.max(0.0);
    (mx * mx + my * my).sqrt() + qx.max(qy).min(0.0) - r
}

/// Crop away fully transparent margins so every icon is scaled by its visible artwork.
pub fn trim_alpha(src: &Canvas) -> Canvas {
    let (w, h) = (src.width, src.height);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, -1, -1);
    for y in 0..h {
        let row = (y * w) as usize;
        for x in 0..w {
            if (src.pixels[row + x as usize] >> 24) & 0xFF > 10 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x1 < x0 || y1 < y0 {
        return src.clone();
    }
    let nw = x1 - x0 + 1;
    let nh = y1 - y0 + 1;
    let mut out = Canvas::new(nw, nh);
    for y in 0..nh {
        let s = ((y + y0) * w + x0) as usize;
        let d = (y * nw) as usize;
        out.pixels[d..d + nw as usize].copy_from_slice(&src.pixels[s..s + nw as usize]);
    }
    out
}

/// 2x2 box filter on premultiplied pixels (anti-aliased downscale by half).
pub fn downsample_half(src: &Canvas) -> Canvas {
    let nw = (src.width / 2).max(1);
    let nh = (src.height / 2).max(1);
    let mut out = Canvas::new(nw, nh);
    for y in 0..nh {
        for x in 0..nw {
            let mut acc = [0u32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let sx = (x * 2 + dx).min(src.width - 1);
                let sy = (y * 2 + dy).min(src.height - 1);
                let p = src.pixels[(sy * src.width + sx) as usize];
                acc[0] += (p >> 24) & 0xFF;
                acc[1] += (p >> 16) & 0xFF;
                acc[2] += (p >> 8) & 0xFF;
                acc[3] += p & 0xFF;
            }
            let a = (acc[0] + 2) / 4;
            let r = (acc[1] + 2) / 4;
            let g = (acc[2] + 2) / 4;
            let b = (acc[3] + 2) / 4;
            out.pixels[(y * nw + x) as usize] = (a << 24) | (r << 16) | (g << 8) | b;
        }
    }
    out
}

fn draw_icon_plate(c: &mut Canvas) {
    let s = c.width as f32;
    let p = 2.0;
    let sz = s - p * 2.0;
    let r = sz * 0.225;
    c.fill_rounded_rect_grad(
        p,
        p,
        sz,
        sz,
        r,
        Rgba::new(250, 252, 255, 238),
        Rgba::new(222, 228, 238, 232),
    );
    // Top pearlescent sheen for Liquid Glass plate unity
    c.fill_rounded_rect_grad(
        p + 2.0,
        p + 2.0,
        sz - 4.0,
        sz * 0.44,
        r - 2.0,
        Rgba::new(255, 255, 255, 110),
        Rgba::new(255, 255, 255, 0),
    );
    c.stroke_rounded_rect(
        p + 1.5,
        p + 1.5,
        sz - 3.0,
        sz - 3.0,
        r - 1.5,
        1.0,
        Rgba::new(255, 255, 255, 190),
    );
    c.stroke_rounded_rect(
        p + 0.5,
        p + 0.5,
        sz - 1.0,
        sz - 1.0,
        r,
        1.0,
        Rgba::new(0, 0, 0, 28),
    );
}

/// Turn any extracted Windows icon into a uniform 64px macOS-style dock sprite:
/// - Full-bleed square icons (like Antigravity/Terminal/Spotify) clip directly into the squircle (no box-in-box!).
/// - Free-form silhouettes (like Brave/Notepad/Task Manager) sit centered on a uniform pearlescent glass squircle plate.
/// - Trash (`Bare`) keeps its clean free-standing silhouette.
pub fn compose_dock_icon(raw: &Canvas, style: DockIconStyle) -> Canvas {
    let n = DOCK_ICON_WORK;
    let s = n as f32;
    let mut big = Canvas::new(n, n);
    big.clear(Rgba::new(0, 0, 0, 0));
    let art = trim_alpha(raw);

    if style == DockIconStyle::Plate {
        let total = (art.width * art.height).max(1) as f32;
        let opaque = art
            .pixels
            .iter()
            .filter(|&&p| ((p >> 24) & 0xFF) > 200)
            .count() as f32;
        let fill_ratio = opaque / total;
        let aspect = art.width as f32 / art.height.max(1) as f32;

        if fill_ratio >= 0.72 && (0.85..=1.18).contains(&aspect) {
            let p = 2.0;
            let sz = s - p * 2.0;
            let r = sz * 0.225;
            let src = if art.width as f32 > sz * 2.0 && art.height as f32 > sz * 2.0 {
                downsample_half(&art)
            } else {
                art
            };
            big.blit_scaled_rounded(&src, p, p, sz, sz, r);
            // Subtle macOS 27 inner top specular sheen + crisp perimeter rim
            big.fill_rounded_rect_grad(
                p + 1.5,
                p + 1.5,
                sz - 3.0,
                sz * 0.36,
                r - 1.5,
                Rgba::new(255, 255, 255, 62),
                Rgba::new(255, 255, 255, 0),
            );
            big.stroke_rounded_rect(
                p + 1.0,
                p + 1.0,
                sz - 2.0,
                sz - 2.0,
                r - 1.0,
                1.2,
                Rgba::new(255, 255, 255, 85),
            );
            big.stroke_rounded_rect(
                p + 0.5,
                p + 0.5,
                sz - 1.0,
                sz - 1.0,
                r,
                1.0,
                Rgba::new(0, 0, 0, 32),
            );
            return downsample_half(&big);
        }
    }

    let box_frac = match style {
        DockIconStyle::Plate => {
            draw_icon_plate(&mut big);
            0.68
        }
        DockIconStyle::Bare => 0.92,
    };
    let bw = s * box_frac;
    let scale = bw / (art.width.max(art.height).max(1) as f32);
    let dw = art.width as f32 * scale;
    let dh = art.height as f32 * scale;
    // Pre-halve very large sources so the bilinear blit never skips texels.
    let src = if art.width as f32 > dw * 2.0 && art.height as f32 > dh * 2.0 {
        downsample_half(&art)
    } else {
        art
    };
    big.blit_scaled(&src, (s - dw) * 0.5, (s - dh) * 0.5, dw, dh);
    downsample_half(&big)
}

fn finder_divider(v: f32) -> f32 {
    // Profile line between the two faces (normalised x as a function of normalised y).
    const PTS: [(f32, f32); 7] = [
        (0.00, 0.56),
        (0.36, 0.52),
        (0.45, 0.47),
        (0.53, 0.40),
        (0.58, 0.48),
        (0.63, 0.52),
        (1.00, 0.58),
    ];
    let v = v.clamp(0.0, 1.0);
    for w in PTS.windows(2) {
        let (y0, x0) = w[0];
        let (y1, x1) = w[1];
        if v <= y1 {
            let t = (v - y0) / (y1 - y0).max(1e-4);
            return x0 + (x1 - x0) * t;
        }
    }
    PTS[PTS.len() - 1].1
}

/// Finder-style face drawn in code for the Libraries slot (the only icon allowed a macOS face).
pub fn finder_dock_icon() -> Canvas {
    let n = DOCK_ICON_WORK;
    let s = n as f32;
    let mut c = Canvas::new(n, n);
    c.clear(Rgba::new(0, 0, 0, 0));
    let p = 2.0;
    let sz = s - p * 2.0;
    let r = sz * 0.225;
    let half = sz * 0.5;
    let ctr = s * 0.5;

    let left_top = Rgba::rgb(60, 178, 255);
    let left_bot = Rgba::rgb(12, 108, 232);
    let right_top = Rgba::rgb(245, 249, 255);
    let right_bot = Rgba::rgb(210, 230, 255);

    for py in 0..n {
        let fy = py as f32 + 0.5;
        let v = ((fy - p) / sz).clamp(0.0, 1.0);
        let xd = p + finder_divider(v) * sz;
        let lc = Rgba::lerp(left_top, left_bot, v);
        let rc = Rgba::lerp(right_top, right_bot, v);
        let row = (py * n) as usize;
        for px in 0..n {
            let fx = px as f32 + 0.5;
            let cov = (0.5 - sd_squircle(fx, fy, ctr, ctr, half, r)).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let lw = (xd - fx + 0.5).clamp(0.0, 1.0);
            let mut col = Rgba::lerp(rc, lc, lw);
            // Subtle 2.5px soft depth shadow cast by the blue left face onto the porcelain right face
            let dx_right = fx - xd;
            if dx_right > 0.0 && dx_right < 3.0 {
                let sh = ((1.0 - dx_right / 3.0) * 0.16).clamp(0.0, 0.16);
                col = Rgba::lerp(col, Rgba::rgb(16, 48, 96), sh);
            }
            c.pixels[row + px as usize] = blend_pixel(c.pixels[row + px as usize], col, cov);
        }
    }

    // Subtle glossy top-third macOS 27 sheen
    c.fill_rounded_rect_grad(
        p + 2.0,
        p + 2.0,
        sz - 4.0,
        sz * 0.34,
        r - 2.0,
        Rgba::new(255, 255, 255, 68),
        Rgba::new(255, 255, 255, 0),
    );

    let ink = Rgba::rgb(22, 34, 54);
    c.fill_rounded_rect(s * 0.30, s * 0.25, s * 0.068, s * 0.175, s * 0.034, ink);
    c.fill_rounded_rect(s * 0.632, s * 0.25, s * 0.068, s * 0.175, s * 0.034, ink);

    let mut prev: Option<(f32, f32)> = None;
    for i in 0..=20 {
        let t = i as f32 / 20.0;
        let it = 1.0 - t;
        let x = it * it * 0.23 + 2.0 * it * t * 0.5 + t * t * 0.77;
        let y = it * it * 0.63 + 2.0 * it * t * 0.80 + t * t * 0.63;
        let pt = (x * s, y * s);
        if let Some((ax, ay)) = prev {
            c.draw_line(ax, ay, pt.0, pt.1, s * 0.038, ink);
        }
        prev = Some(pt);
    }

    c.stroke_rounded_rect(p + 1.5, p + 1.5, sz - 3.0, sz - 3.0, r - 1.5, 1.0, Rgba::new(255, 255, 255, 115));
    c.stroke_rounded_rect(p + 0.5, p + 0.5, sz - 1.0, sz - 1.0, r, 1.0, Rgba::new(0, 0, 0, 32));
    downsample_half(&c)
}

pub fn fallback_neutral_badge(initial: &str, size: i32) -> Canvas {
    let mut c = Canvas::new(size, size);
    c.clear(Rgba::new(0, 0, 0, 0));
    let pad = 4.0;
    let s = size as f32 - pad * 2.0;
    c.fill_rounded_rect(pad, pad, s, s, 12.0, Rgba::new(62, 66, 76, 235));
    c.stroke_rounded_rect(pad, pad, s, s, 12.0, 1.0, Rgba::new(255, 255, 255, 70));
    c.draw_text(initial, 0, 0, size, size, size / 2 - 2, 3, 1, Rgba::rgb(245, 245, 248));
    c
}

/// Decode raw PNG/JPEG/WebP image bytes (e.g. from WinRT SMTC Album Art stream) into a premultiplied BGRA Canvas via WIC.
pub fn decode_image_bytes_to_canvas(bytes: &[u8], out_w: u32, out_h: u32) -> Option<Canvas> {
    if bytes.is_empty() || out_w == 0 || out_h == 0 {
        return None;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, out_w, out_h, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let mut canvas = Canvas::new(out_w as i32, out_h as i32);
        let stride = out_w * 4;
        let buf_bytes = std::slice::from_raw_parts_mut(
            canvas.pixels.as_mut_ptr() as *mut u8,
            (out_w * out_h * 4) as usize,
        );
        converter.CopyPixels(std::ptr::null(), stride, buf_bytes).ok()?;
        Some(canvas)
    }
}
