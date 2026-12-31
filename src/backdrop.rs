use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

static NEXT_BACKDROP_VER: AtomicU64 = AtomicU64::new(1);

#[inline]
fn next_backdrop_version() -> u64 {
    NEXT_BACKDROP_VER.fetch_add(1, Ordering::Relaxed)
}

/// Lightweight metadata signature of the active wallpaper file so in-place overwrites
/// (e.g. `TranscodedWallpaper`, Slideshow, Photos, Spotlight) are always detected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WallpaperFingerprint {
    pub path: String,
    pub len: u64,
    pub mtime_ns: u128,
}

/// Resolve the active wallpaper file path, falling back to Windows' `TranscodedWallpaper`.
pub fn resolve_wallpaper_path() -> String {
    let mut path = get_wallpaper_path();
    if path.is_empty() || !std::path::Path::new(&path).exists() {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let transcoded = format!(r"{}\Microsoft\Windows\Themes\TranscodedWallpaper", appdata);
            if std::path::Path::new(&transcoded).exists() {
                path = transcoded;
            }
        }
    }
    path
}

/// Cheap `stat()`-only check (~0.02ms) to detect wallpaper changes without reading pixels.
pub fn wallpaper_fingerprint() -> WallpaperFingerprint {
    let path = resolve_wallpaper_path();
    if path.is_empty() {
        return WallpaperFingerprint::default();
    }
    if let Ok(meta) = std::fs::metadata(&path) {
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        WallpaperFingerprint {
            path,
            len: meta.len(),
            mtime_ns,
        }
    } else {
        WallpaperFingerprint {
            path,
            len: 0,
            mtime_ns: 0,
        }
    }
}

/// Decoded half-resolution wallpaper cached in RAM so Liquid Glass slider drags
/// re-blur in ~2ms without touching disk or WIC again.
#[derive(Clone)]
pub struct RawWallpaper {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
    pub fp: WallpaperFingerprint,
}

/// Blurred, vibrancy-saturated backdrop snapshot stored at reduced resolution (typically 1/2 screen)
/// so optical Liquid Glass refraction and specular frost run fast in pure Rust.
#[derive(Clone)]
pub struct BackdropBuffer {
    pub width: i32,
    pub height: i32,
    pub origin_x: i32,
    pub origin_y: i32,
    pub scale: f32,
    pub version: u64,
    /// Opaque 0xFF_RR_GG_BB pixels in screen-aligned order.
    pub pixels: Vec<u32>,
}

/// Map macOS 27 Liquid Glass slider (`0.0` Clear .. `0.5` Regular .. `1.0` Tinted)
/// to half-resolution 3-pass box-blur radius matching Apple's Figma spec (2..16).
pub fn glass_blur_radius(glass_tint: f32, large_surface: bool) -> i32 {
    let t = glass_tint.clamp(0.0, 1.0);
    if large_surface {
        (3.0 + t * 8.0).round() as i32 // 3 (Clear) .. 7 (Regular) .. 11 (Tinted)
    } else {
        (2.0 + t * 5.0).round() as i32 // 2 (Clear) .. 4 (Regular) .. 7 (Tinted)
    }
}

impl BackdropBuffer {
    /// Load and blur the active Windows desktop wallpaper (matching Windows "Fill" center-crop)
    /// for the Dock capsule, or return `None` if unavailable.
    pub fn capture_wallpaper(screen_w: i32, screen_h: i32) -> Option<(BackdropBuffer, String)> {
        Self::capture_wallpaper_tinted(screen_w, screen_h, 0.18)
    }

    /// Decode the active wallpaper once at half-screen resolution (safe to call off-thread).
    pub fn decode_wallpaper_raw(screen_w: i32, screen_h: i32) -> Option<RawWallpaper> {
        let fp = wallpaper_fingerprint();
        if fp.path.is_empty() {
            return None;
        }
        let bytes = std::fs::read(&fp.path).ok()?;
        let tw = (screen_w / 2).max(1);
        let th = (screen_h / 2).max(1);
        let pixels = decode_cover_crop_rgb(&bytes, tw as u32, th as u32)?;
        Some(RawWallpaper {
            width: tw,
            height: th,
            pixels,
            fp,
        })
    }

    /// Build a blurred + vibrancy-boosted backdrop straight from a cached `RawWallpaper` (~2ms).
    pub fn from_raw_tinted(raw: &RawWallpaper, glass_tint: f32) -> BackdropBuffer {
        let mut pixels = raw.pixels.clone();
        let r = glass_blur_radius(glass_tint, false);
        let vib = 1.44 - glass_tint.clamp(0.0, 1.0) * 0.24;
        blur_3_pass(&mut pixels, raw.width, raw.height, r);
        boost_vibrancy(&mut pixels, vib);
        BackdropBuffer {
            width: raw.width,
            height: raw.height,
            origin_x: 0,
            origin_y: 0,
            scale: 2.0,
            version: next_backdrop_version(),
            pixels,
        }
    }

    /// Razor-clear optical crystal backdrop for the Yadokari-style Liquid Glass Dock slab:
    /// silky 1px optical polish at default tint so wallpaper lines stay crisp, smooth, and
    /// visibly bend through the curved outer meniscus lens without raw pixel grain.
    pub fn from_raw_dock_crystal(raw: &RawWallpaper, glass_tint: f32) -> BackdropBuffer {
        let mut pixels = raw.pixels.clone();
        let t = glass_tint.clamp(0.0, 1.0);
        let r = if t <= 0.35 {
            1
        } else {
            (1.0 + ((t - 0.35) / 0.65) * 3.0).round() as i32
        };
        let mut temp = vec![0xFF00_0000u32; pixels.len()];
        box_blur_h(&pixels, &mut temp, raw.width, raw.height, r);
        box_blur_v(&temp, &mut pixels, raw.width, raw.height, r);
        boost_vibrancy(&mut pixels, 1.22 - t * 0.12);
        BackdropBuffer {
            width: raw.width,
            height: raw.height,
            origin_x: 0,
            origin_y: 0,
            scale: 2.0,
            version: next_backdrop_version(),
            pixels,
        }
    }

    pub fn capture_wallpaper_tinted(
        screen_w: i32,
        screen_h: i32,
        glass_tint: f32,
    ) -> Option<(BackdropBuffer, String)> {
        let raw = Self::decode_wallpaper_raw(screen_w, screen_h)?;
        let path = raw.fp.path.clone();
        Some((Self::from_raw_tinted(&raw, glass_tint), path))
    }

    /// Capture the live screen region behind Control Center with macOS 27 Liquid Glass blur.
    pub fn capture_screen_region(x: i32, y: i32, w: i32, h: i32) -> Option<BackdropBuffer> {
        Self::capture_screen_region_blur(x, y, w, h, 3, 1.40)
    }

    pub fn capture_screen_region_tinted(
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        glass_tint: f32,
    ) -> Option<BackdropBuffer> {
        // Yadokari Control Center satin liquid crystal: dissolves sharp background text letters
        // while keeping luminous colors, gradients, and curved edge meniscus refraction vivid!
        let t = glass_tint.clamp(0.0, 1.0);
        let r = (2.0 + t * 3.0).round() as i32;
        let vib = 1.26 - t * 0.14;
        Self::capture_screen_region_blur(x, y, w, h, r, vib)
    }

    pub fn capture_screen_region_popover_tinted(
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        glass_tint: f32,
    ) -> Option<BackdropBuffer> {
        // Yadokari Popover & Dropdown Menu velvet satin glass (exact `Wi-Fi` & `Menus` reference!)
        let t = glass_tint.clamp(0.0, 1.0);
        let r = (3.0 + t * 4.0).round() as i32;
        let vib = 1.24 - t * 0.14;
        Self::capture_screen_region_blur(x, y, w, h, r, vib)
    }

    /// Ultra-light single-pass box blur capture (keeps wallpaper/window curves sharply
    /// recognizable through crystal Liquid Glass panels without flat muddy smearing).
    pub fn capture_screen_region_single_pass(
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        vibrancy: f32,
    ) -> Option<BackdropBuffer> {
        let sw = crate::appbar::screen_width();
        let sh = crate::appbar::screen_height();
        let pad = 40;
        let cap_x = (x - pad).clamp(0, sw.saturating_sub(1));
        let cap_y = (y - pad).clamp(0, sh.saturating_sub(1));
        let cap_r = (x + w + pad).clamp(cap_x + 1, sw);
        let cap_b = (y + h + pad).clamp(cap_y + 1, sh);
        let cap_w = (cap_r - cap_x).max(2);
        let cap_h = (cap_b - cap_y).max(2);

        unsafe {
            let hdc_screen = GetDC(None);
            if hdc_screen.0.is_null() {
                return None;
            }
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            if hdc_mem.0.is_null() {
                let _ = ReleaseDC(None, hdc_screen);
                return None;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: cap_w,
                    biHeight: -cap_h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let hbmp = match CreateDIBSection(hdc_screen, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(_) => {
                    let _ = DeleteDC(hdc_mem);
                    let _ = ReleaseDC(None, hdc_screen);
                    return None;
                }
            };
            let old = SelectObject(hdc_mem, hbmp);
            let ok = BitBlt(hdc_mem, 0, 0, cap_w, cap_h, hdc_screen, cap_x, cap_y, SRCCOPY).is_ok();
            let result = if ok && !bits.is_null() {
                let full = std::slice::from_raw_parts(bits as *const u32, (cap_w * cap_h) as usize);
                let dw = (cap_w / 2).max(1);
                let dh = (cap_h / 2).max(1);
                let mut down = vec![0xFF00_0000u32; (dw * dh) as usize];
                for py in 0..dh {
                    let sy0 = (py * 2) as usize;
                    let sy1 = (sy0 + 1).min(cap_h as usize - 1);
                    let drow = (py * dw) as usize;
                    for px in 0..dw {
                        let sx0 = (px * 2) as usize;
                        let sx1 = (sx0 + 1).min(cap_w as usize - 1);
                        let p00 = full[sy0 * cap_w as usize + sx0];
                        let p10 = full[sy0 * cap_w as usize + sx1];
                        let p01 = full[sy1 * cap_w as usize + sx0];
                        let p11 = full[sy1 * cap_w as usize + sx1];
                        let r = (((p00 >> 16) & 0xFF)
                            + ((p10 >> 16) & 0xFF)
                            + ((p01 >> 16) & 0xFF)
                            + ((p11 >> 16) & 0xFF)
                            + 2)
                            / 4;
                        let g = (((p00 >> 8) & 0xFF)
                            + ((p10 >> 8) & 0xFF)
                            + ((p01 >> 8) & 0xFF)
                            + ((p11 >> 8) & 0xFF)
                            + 2)
                            / 4;
                        let b = ((p00 & 0xFF) + (p10 & 0xFF) + (p01 & 0xFF) + (p11 & 0xFF) + 2) / 4;
                        down[drow + px as usize] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
                    }
                }
                if radius > 0 {
                    let mut temp = vec![0xFF00_0000u32; down.len()];
                    box_blur_h(&down, &mut temp, dw, dh, radius);
                    box_blur_v(&temp, &mut down, dw, dh, radius);
                }
                boost_vibrancy(&mut down, vibrancy);
                Some(BackdropBuffer {
                    width: dw,
                    height: dh,
                    origin_x: cap_x,
                    origin_y: cap_y,
                    scale: 2.0,
                    version: next_backdrop_version(),
                    pixels: down,
                })
            } else {
                None
            };
            let _ = SelectObject(hdc_mem, old);
            let _ = DeleteObject(hbmp);
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(None, hdc_screen);
            result
        }
    }

    /// Capture the live screen region behind Settings & Dropdown Menus.
    pub fn capture_screen_region_frosted(x: i32, y: i32, w: i32, h: i32) -> Option<BackdropBuffer> {
        Self::capture_screen_region_blur(x, y, w, h, 6, 1.32)
    }

    pub fn capture_screen_region_frosted_tinted(
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        glass_tint: f32,
    ) -> Option<BackdropBuffer> {
        let r = glass_blur_radius(glass_tint, true);
        let vib = 1.38 - glass_tint.clamp(0.0, 1.0) * 0.20;
        Self::capture_screen_region_blur(x, y, w, h, r, vib)
    }

    /// Capture the live screen region behind a floating popover (while that popover is hidden),
    /// downsample 2x, blur with 3-pass box blur, and apply Apple-style vibrancy saturation boost.
    pub fn capture_screen_region_blur(
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        vibrancy: f32,
    ) -> Option<BackdropBuffer> {
        let sw = crate::appbar::screen_width();
        let sh = crate::appbar::screen_height();
        let pad = 40;
        let cap_x = (x - pad).clamp(0, sw.saturating_sub(1));
        let cap_y = (y - pad).clamp(0, sh.saturating_sub(1));
        let cap_r = (x + w + pad).clamp(cap_x + 1, sw);
        let cap_b = (y + h + pad).clamp(cap_y + 1, sh);
        let cap_w = (cap_r - cap_x).max(2);
        let cap_h = (cap_b - cap_y).max(2);

        unsafe {
            let hdc_screen = GetDC(None);
            if hdc_screen.0.is_null() {
                return None;
            }
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            if hdc_mem.0.is_null() {
                let _ = ReleaseDC(None, hdc_screen);
                return None;
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: cap_w,
                    biHeight: -cap_h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let Ok(hbmp) = CreateDIBSection(hdc_mem, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(hdc_mem);
                let _ = ReleaseDC(None, hdc_screen);
                return None;
            };
            let old = SelectObject(hdc_mem, hbmp);
            let blt_ok = BitBlt(
                hdc_mem,
                0,
                0,
                cap_w,
                cap_h,
                hdc_screen,
                cap_x,
                cap_y,
                SRCCOPY,
            )
            .is_ok();

            let result = if blt_ok && !bits.is_null() {
                let full = std::slice::from_raw_parts(bits as *const u32, (cap_w * cap_h) as usize);
                let dw = (cap_w / 2).max(1);
                let dh = (cap_h / 2).max(1);
                let mut down = vec![0xFF00_0000u32; (dw * dh) as usize];
                for py in 0..dh {
                    let sy0 = (py * 2).min(cap_h - 1) as usize;
                    let sy1 = (py * 2 + 1).min(cap_h - 1) as usize;
                    let drow = (py * dw) as usize;
                    for px in 0..dw {
                        let sx0 = (px * 2).min(cap_w - 1) as usize;
                        let sx1 = (px * 2 + 1).min(cap_w - 1) as usize;
                        let p00 = full[sy0 * cap_w as usize + sx0];
                        let p10 = full[sy0 * cap_w as usize + sx1];
                        let p01 = full[sy1 * cap_w as usize + sx0];
                        let p11 = full[sy1 * cap_w as usize + sx1];
                        let r = (((p00 >> 16) & 0xFF)
                            + ((p10 >> 16) & 0xFF)
                            + ((p01 >> 16) & 0xFF)
                            + ((p11 >> 16) & 0xFF)
                            + 2)
                            / 4;
                        let g = (((p00 >> 8) & 0xFF)
                            + ((p10 >> 8) & 0xFF)
                            + ((p01 >> 8) & 0xFF)
                            + ((p11 >> 8) & 0xFF)
                            + 2)
                            / 4;
                        let b = ((p00 & 0xFF) + (p10 & 0xFF) + (p01 & 0xFF) + (p11 & 0xFF) + 2) / 4;
                        down[drow + px as usize] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
                    }
                }

                blur_3_pass(&mut down, dw, dh, radius);
                boost_vibrancy(&mut down, vibrancy);

                Some(BackdropBuffer {
                    width: dw,
                    height: dh,
                    origin_x: cap_x,
                    origin_y: cap_y,
                    scale: 2.0,
                    version: next_backdrop_version(),
                    pixels: down,
                })
            } else {
                None
            };

            let _ = SelectObject(hdc_mem, old);
            let _ = DeleteObject(hbmp);
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(None, hdc_screen);
            result
        }
    }

    /// Bilinear sample of blurred backdrop RGB (0..255) at global screen coordinates.
    #[inline]
    pub fn sample_rgb(&self, screen_x: f32, screen_y: f32) -> (f32, f32, f32) {
        let max_x = (self.width - 1).max(0) as f32;
        let max_y = (self.height - 1).max(0) as f32;
        let u = ((screen_x - self.origin_x as f32) / self.scale - 0.5).clamp(0.0, max_x);
        let v = ((screen_y - self.origin_y as f32) / self.scale - 0.5).clamp(0.0, max_y);
        let x0 = u.floor() as i32;
        let y0 = v.floor() as i32;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let fx = u - x0 as f32;
        let fy = v - y0 as f32;

        let p00 = self.pixels[(y0 * self.width + x0) as usize];
        let p10 = self.pixels[(y0 * self.width + x1) as usize];
        let p01 = self.pixels[(y1 * self.width + x0) as usize];
        let p11 = self.pixels[(y1 * self.width + x1) as usize];

        let w00 = (1.0 - fx) * (1.0 - fy);
        let w10 = fx * (1.0 - fy);
        let w01 = (1.0 - fx) * fy;
        let w11 = fx * fy;

        let r = ((p00 >> 16) & 0xFF) as f32 * w00
            + ((p10 >> 16) & 0xFF) as f32 * w10
            + ((p01 >> 16) & 0xFF) as f32 * w01
            + ((p11 >> 16) & 0xFF) as f32 * w11;
        let g = ((p00 >> 8) & 0xFF) as f32 * w00
            + ((p10 >> 8) & 0xFF) as f32 * w10
            + ((p01 >> 8) & 0xFF) as f32 * w01
            + ((p11 >> 8) & 0xFF) as f32 * w11;
        let b = (p00 & 0xFF) as f32 * w00
            + (p10 & 0xFF) as f32 * w10
            + (p01 & 0xFF) as f32 * w01
            + (p11 & 0xFF) as f32 * w11;
        (r, g, b)
    }

    /// Perceptual average luminance (0.0..1.0) over a global screen rectangle (5x5 grid).
    #[allow(dead_code)]
    pub fn average_luma(&self, screen_x: f32, screen_y: f32, w: f32, h: f32) -> f32 {
        let mut sum = 0.0f32;
        let mut count = 0.0f32;
        for gy in 0..5 {
            let py = screen_y + (gy as f32 + 0.5) * (h / 5.0);
            for gx in 0..5 {
                let px = screen_x + (gx as f32 + 0.5) * (w / 5.0);
                let (r, g, b) = self.sample_rgb(px, py);
                sum += (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
                count += 1.0;
            }
        }
        if count > 0.0 {
            sum / count
        } else {
            0.3
        }
    }
}

pub fn get_wallpaper_path() -> String {
    let mut buf = [0u16; 260];
    unsafe {
        if SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
            return s;
        }
    }
    String::new()
}

fn decode_cover_crop_rgb(bytes: &[u8], target_w: u32, target_h: u32) -> Option<Vec<u32>> {
    if bytes.is_empty() || target_w == 0 || target_h == 0 {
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
        let mut src_w: u32 = 0;
        let mut src_h: u32 = 0;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0 || src_h == 0 {
            return None;
        }

        // Cover-fit aspect ratio: scale uniformly so both dimensions >= target, then center-crop
        let scale = (target_w as f32 / src_w as f32).max(target_h as f32 / src_h as f32);
        let sw = ((src_w as f32 * scale).round() as u32).max(target_w);
        let sh = ((src_h as f32 * scale).round() as u32).max(target_h);

        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, sw, sh, WICBitmapInterpolationModeFant)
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

        let mut scaled = vec![0u32; (sw * sh) as usize];
        let buf_bytes = std::slice::from_raw_parts_mut(
            scaled.as_mut_ptr() as *mut u8,
            (sw * sh * 4) as usize,
        );
        converter.CopyPixels(std::ptr::null(), sw * 4, buf_bytes).ok()?;

        let ox = ((sw - target_w) / 2) as usize;
        let oy = ((sh - target_h) / 2) as usize;
        let mut out = vec![0xFF00_0000u32; (target_w * target_h) as usize];
        for y in 0..target_h as usize {
            let srow = (y + oy) * sw as usize + ox;
            let drow = y * target_w as usize;
            for x in 0..target_w as usize {
                out[drow + x] = scaled[srow + x] | 0xFF00_0000;
            }
        }
        Some(out)
    }
}

/// Fast 3-pass separable horizontal + vertical sliding-window box blur (approximates Gaussian).
fn blur_3_pass(pixels: &mut [u32], w: i32, h: i32, radius: i32) {
    if w <= 1 || h <= 1 || radius <= 0 {
        return;
    }
    let mut temp = vec![0xFF00_0000u32; pixels.len()];
    for _ in 0..3 {
        box_blur_h(pixels, &mut temp, w, h, radius);
        box_blur_v(&temp, pixels, w, h, radius);
    }
}

fn box_blur_h(src: &[u32], dst: &mut [u32], w: i32, h: i32, r: i32) {
    let win = (r * 2 + 1) as u32;
    let wm1 = w - 1;
    for y in 0..h {
        let row = (y * w) as usize;
        let mut sr: u32 = 0;
        let mut sg: u32 = 0;
        let mut sb: u32 = 0;
        for dx in -r..=r {
            let p = src[row + dx.clamp(0, wm1) as usize];
            sr += (p >> 16) & 0xFF;
            sg += (p >> 8) & 0xFF;
            sb += p & 0xFF;
        }
        for x in 0..w {
            let rr = (sr + win / 2) / win;
            let gg = (sg + win / 2) / win;
            let bb = (sb + win / 2) / win;
            dst[row + x as usize] = 0xFF00_0000 | (rr << 16) | (gg << 8) | bb;

            let p_out = src[row + (x - r).clamp(0, wm1) as usize];
            let p_in = src[row + (x + r + 1).clamp(0, wm1) as usize];
            sr = sr + ((p_in >> 16) & 0xFF) - ((p_out >> 16) & 0xFF);
            sg = sg + ((p_in >> 8) & 0xFF) - ((p_out >> 8) & 0xFF);
            sb = sb + (p_in & 0xFF) - (p_out & 0xFF);
        }
    }
}

fn box_blur_v(src: &[u32], dst: &mut [u32], w: i32, h: i32, r: i32) {
    let win = (r * 2 + 1) as u32;
    let hm1 = h - 1;
    let wu = w as usize;
    for x in 0..w {
        let xu = x as usize;
        let mut sr: u32 = 0;
        let mut sg: u32 = 0;
        let mut sb: u32 = 0;
        for dy in -r..=r {
            let p = src[dy.clamp(0, hm1) as usize * wu + xu];
            sr += (p >> 16) & 0xFF;
            sg += (p >> 8) & 0xFF;
            sb += p & 0xFF;
        }
        for y in 0..h {
            let rr = (sr + win / 2) / win;
            let gg = (sg + win / 2) / win;
            let bb = (sb + win / 2) / win;
            dst[y as usize * wu + xu] = 0xFF00_0000 | (rr << 16) | (gg << 8) | bb;

            let p_out = src[(y - r).clamp(0, hm1) as usize * wu + xu];
            let p_in = src[(y + r + 1).clamp(0, hm1) as usize * wu + xu];
            sr = sr + ((p_in >> 16) & 0xFF) - ((p_out >> 16) & 0xFF);
            sg = sg + ((p_in >> 8) & 0xFF) - ((p_out >> 8) & 0xFF);
            sb = sb + (p_in & 0xFF) - (p_out & 0xFF);
        }
    }
}

fn boost_vibrancy(pixels: &mut [u32], factor: f32) {
    for p in pixels.iter_mut() {
        let r = ((*p >> 16) & 0xFF) as f32;
        let g = ((*p >> 8) & 0xFF) as f32;
        let b = (*p & 0xFF) as f32;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let nr = (y + (r - y) * factor).round().clamp(0.0, 255.0) as u32;
        let ng = (y + (g - y) * factor).round().clamp(0.0, 255.0) as u32;
        let nb = (y + (b - y) * factor).round().clamp(0.0, 255.0) as u32;
        *p = 0xFF00_0000 | (nr << 16) | (ng << 8) | nb;
    }
}
