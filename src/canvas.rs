use crate::backdrop::BackdropBuffer;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
    SelectObject, SetBkColor, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DEFAULT_CHARSET, DEFAULT_PITCH,
    DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE,
    DT_VCENTER, FF_SWISS, FW_BOLD, FW_MEDIUM, FW_NORMAL, FW_SEMIBOLD, HBITMAP, HDC, HFONT,
    HGDIOBJ, OUT_TT_PRECIS,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

#[derive(Clone, Copy)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Self {
            r: (a.r as f32 * inv + b.r as f32 * t).round() as u8,
            g: (a.g as f32 * inv + b.g as f32 * t).round() as u8,
            b: (a.b as f32 * inv + b.b as f32 * t).round() as u8,
            a: (a.a as f32 * inv + b.a as f32 * t).round() as u8,
        }
    }
}

#[derive(Clone)]
pub struct Canvas {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>, // Premultiplied BGRA
}

#[inline]
fn premultiply(c: Rgba) -> u32 {
    let a = c.a as u32;
    let r = (c.r as u32 * a + 127) / 255;
    let g = (c.g as u32 * a + 127) / 255;
    let b = (c.b as u32 * a + 127) / 255;
    (a << 24) | (r << 16) | (g << 8) | b
}

#[inline]
pub fn blend_pixel(dst: u32, src: Rgba, coverage: f32) -> u32 {
    let sa = (src.a as f32 / 255.0) * coverage.clamp(0.0, 1.0);
    if sa <= 0.001 {
        return dst;
    }
    let inv_sa = 1.0 - sa;
    let da = ((dst >> 24) & 0xFF) as f32 / 255.0;
    let dr = ((dst >> 16) & 0xFF) as f32;
    let dg = ((dst >> 8) & 0xFF) as f32;
    let db = (dst & 0xFF) as f32;

    let out_a = sa + da * inv_sa;
    let out_r = src.r as f32 * sa + dr * inv_sa;
    let out_g = src.g as f32 * sa + dg * inv_sa;
    let out_b = src.b as f32 * sa + db * inv_sa;

    let a8 = (out_a * 255.0).round().clamp(0.0, 255.0) as u32;
    let r8 = out_r.round().clamp(0.0, 255.0) as u32;
    let g8 = out_g.round().clamp(0.0, 255.0) as u32;
    let b8 = out_b.round().clamp(0.0, 255.0) as u32;
    (a8 << 24) | (r8 << 16) | (g8 << 8) | b8
}

#[inline]
fn sd_rounded_rect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let r = r.min(hx).min(hy).max(0.0);
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let mx = qx.max(0.0);
    let my = qy.max(0.0);
    (mx * mx + my * my).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay).max(0.0001)).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        Self {
            width: w,
            height: h,
            pixels: vec![0; (w * h) as usize],
        }
    }

    pub fn clear(&mut self, color: Rgba) {
        self.pixels.fill(premultiply(color));
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Rgba) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            for px in x0..x1 {
                let idx = row + px as usize;
                self.pixels[idx] = blend_pixel(self.pixels[idx], color, 1.0);
            }
        }
    }

    pub fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) {
        let hx = w * 0.5;
        let hy = h * 0.5;
        let cx = x + hx;
        let cy = y + hy;

        let x0 = (x - 1.5).floor().max(0.0) as i32;
        let y0 = (y - 1.5).floor().max(0.0) as i32;
        let x1 = (x + w + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (y + h + 1.5).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let row = (py * self.width) as usize;
            for px in x0..x1 {
                let d = sd_rounded_rect(px as f32 + 0.5, py as f32 + 0.5, cx, cy, hx, hy, radius);
                let cov = 0.5 - d;
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], color, cov);
                }
            }
        }
    }

    pub fn fill_rounded_rect_grad(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        top_col: Rgba,
        bot_col: Rgba,
    ) {
        let hx = w * 0.5;
        let hy = h * 0.5;
        let cx = x + hx;
        let cy = y + hy;

        let x0 = (x - 1.5).floor().max(0.0) as i32;
        let y0 = (y - 1.5).floor().max(0.0) as i32;
        let x1 = (x + w + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (y + h + 1.5).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let t = ((py as f32 + 0.5 - y) / h.max(1.0)).clamp(0.0, 1.0);
            let col = Rgba::lerp(top_col, bot_col, t);
            for px in x0..x1 {
                let d = sd_rounded_rect(px as f32 + 0.5, py as f32 + 0.5, cx, cy, hx, hy, radius);
                let cov = 0.5 - d;
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], col, cov);
                }
            }
        }
    }

    pub fn stroke_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        thickness: f32,
        color: Rgba,
    ) {
        let hx = w * 0.5;
        let hy = h * 0.5;
        let cx = x + hx;
        let cy = y + hy;
        let half_t = thickness * 0.5;

        let x0 = (x - thickness - 1.5).floor().max(0.0) as i32;
        let y0 = (y - thickness - 1.5).floor().max(0.0) as i32;
        let x1 = (x + w + thickness + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (y + h + thickness + 1.5).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let row = (py * self.width) as usize;
            for px in x0..x1 {
                let d = sd_rounded_rect(px as f32 + 0.5, py as f32 + 0.5, cx, cy, hx, hy, radius);
                let cov = 0.5 - (d.abs() - half_t);
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], color, cov);
                }
            }
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, color: Rgba) {
        let x0 = (cx - r - 1.5).floor().max(0.0) as i32;
        let y0 = (cy - r - 1.5).floor().max(0.0) as i32;
        let x1 = (cx + r + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (cy + r + 1.5).ceil().min(self.height as f32) as i32;
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt() - r;
                let cov = 0.5 - d;
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], color, cov);
                }
            }
        }
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, color: Rgba) {
        let half_t = thickness * 0.5;
        let x0 = (cx - r - thickness - 1.5).floor().max(0.0) as i32;
        let y0 = (cy - r - thickness - 1.5).floor().max(0.0) as i32;
        let x1 = (cx + r + thickness + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (cy + r + thickness + 1.5).ceil().min(self.height as f32) as i32;
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt() - r;
                let cov = 0.5 - (d.abs() - half_t);
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], color, cov);
                }
            }
        }
    }

    pub fn draw_line(&mut self, ax: f32, ay: f32, bx: f32, by: f32, thickness: f32, color: Rgba) {
        let r = thickness * 0.5;
        let x0 = (ax.min(bx) - r - 1.5).floor().max(0.0) as i32;
        let y0 = (ay.min(by) - r - 1.5).floor().max(0.0) as i32;
        let x1 = (ax.max(bx) + r + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (ay.max(by) + r + 1.5).ceil().min(self.height as f32) as i32;
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            for px in x0..x1 {
                let d = sd_segment(px as f32 + 0.5, py as f32 + 0.5, ax, ay, bx, by) - r;
                let cov = 0.5 - d;
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], color, cov);
                }
            }
        }
    }

    pub fn fill_triangle(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: Rgba,
    ) {
        let min_x = (x0.min(x1).min(x2) - 1.5).floor().max(0.0) as i32;
        let min_y = (y0.min(y1).min(y2) - 1.5).floor().max(0.0) as i32;
        let max_x = (x0.max(x1).max(x2) + 1.5).ceil().min(self.width as f32) as i32;
        let max_y = (y0.max(y1).max(y2) + 1.5).ceil().min(self.height as f32) as i32;

        let e0x = x1 - x0;
        let e0y = y1 - y0;
        let e1x = x2 - x1;
        let e1y = y2 - y1;
        let e2x = x0 - x2;
        let e2y = y0 - y2;
        let s = (e0x * (y2 - y0) - e0y * (x2 - x0)).signum();

        for py in min_y..max_y {
            let row = (py * self.width) as usize;
            for px in min_x..max_x {
                let pxf = px as f32 + 0.5;
                let pyf = py as f32 + 0.5;

                let d0 = sd_segment(pxf, pyf, x0, y0, x1, y1);
                let d1 = sd_segment(pxf, pyf, x1, y1, x2, y2);
                let d2 = sd_segment(pxf, pyf, x2, y2, x0, y0);
                let min_d = d0.min(d1).min(d2);

                let c0 = s * (e0x * (pyf - y0) - e0y * (pxf - x0));
                let c1 = s * (e1x * (pyf - y1) - e1y * (pxf - x1));
                let c2 = s * (e2x * (pyf - y2) - e2y * (pxf - x2));
                let inside = c0 >= 0.0 && c1 >= 0.0 && c2 >= 0.0;
                let sd = if inside { -min_d } else { min_d };
                let cov = 0.5 - sd;
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], color, cov);
                }
            }
        }
    }

    /// Blit a pre-rendered Canvas sprite scaled smoothly with bilinear interpolation.
    pub fn blit_scaled(&mut self, src: &Canvas, dx: f32, dy: f32, dw: f32, dh: f32) {
        let x0 = dx.floor().max(0.0) as i32;
        let y0 = dy.floor().max(0.0) as i32;
        let x1 = (dx + dw).ceil().min(self.width as f32) as i32;
        let y1 = (dy + dh).ceil().min(self.height as f32) as i32;
        if dw <= 0.5 || dh <= 0.5 {
            return;
        }
        let sw = src.width as f32;
        let sh = src.height as f32;

        for py in y0..y1 {
            let v = (((py as f32 + 0.5 - dy) / dh) * sh - 0.5).clamp(0.0, sh - 1.001);
            let sy0 = v.floor() as i32;
            let sy1 = (sy0 + 1).min(src.height - 1);
            let fy = v - sy0 as f32;
            let dst_row = (py * self.width) as usize;

            for px in x0..x1 {
                let u = (((px as f32 + 0.5 - dx) / dw) * sw - 0.5).clamp(0.0, sw - 1.001);
                let sx0 = u.floor() as i32;
                let sx1 = (sx0 + 1).min(src.width - 1);
                let fx = u - sx0 as f32;

                let p00 = src.pixels[(sy0 * src.width + sx0) as usize];
                let p10 = src.pixels[(sy0 * src.width + sx1) as usize];
                let p01 = src.pixels[(sy1 * src.width + sx0) as usize];
                let p11 = src.pixels[(sy1 * src.width + sx1) as usize];

                let w00 = (1.0 - fx) * (1.0 - fy);
                let w10 = fx * (1.0 - fy);
                let w01 = (1.0 - fx) * fy;
                let w11 = fx * fy;

                let sample_chan = |shift: u32| -> f32 {
                    ((p00 >> shift) & 0xFF) as f32 * w00
                        + ((p10 >> shift) & 0xFF) as f32 * w10
                        + ((p01 >> shift) & 0xFF) as f32 * w01
                        + ((p11 >> shift) & 0xFF) as f32 * w11
                };

                let sa = sample_chan(24) / 255.0;
                if sa <= 0.002 {
                    continue;
                }
                let sr = sample_chan(16);
                let sg = sample_chan(8);
                let sb = sample_chan(0);

                let dst = self.pixels[dst_row + px as usize];
                let inv_sa = 1.0 - sa;
                let da = ((dst >> 24) & 0xFF) as f32 / 255.0;
                let dr = ((dst >> 16) & 0xFF) as f32;
                let dg = ((dst >> 8) & 0xFF) as f32;
                let db = (dst & 0xFF) as f32;

                let oa = ((sa + da * inv_sa) * 255.0).round().clamp(0.0, 255.0) as u32;
                let or = (sr + dr * inv_sa).round().clamp(0.0, 255.0) as u32;
                let og = (sg + dg * inv_sa).round().clamp(0.0, 255.0) as u32;
                let ob = (sb + db * inv_sa).round().clamp(0.0, 255.0) as u32;
                self.pixels[dst_row + px as usize] = (oa << 24) | (or << 16) | (og << 8) | ob;
            }
        }
    }

    /// Blit a pre-rendered Canvas sprite scaled smoothly with bilinear interpolation,
    /// clipped anti-aliased inside a rounded rectangle / macOS squircle.
    pub fn blit_scaled_rounded(
        &mut self,
        src: &Canvas,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        radius: f32,
    ) {
        let x0 = dx.floor().max(0.0) as i32;
        let y0 = dy.floor().max(0.0) as i32;
        let x1 = (dx + dw).ceil().min(self.width as f32) as i32;
        let y1 = (dy + dh).ceil().min(self.height as f32) as i32;
        if dw <= 0.5 || dh <= 0.5 {
            return;
        }
        let sw = src.width as f32;
        let sh = src.height as f32;
        let hx = dw * 0.5;
        let hy = dh * 0.5;
        let cx = dx + hx;
        let cy = dy + hy;

        for py in y0..y1 {
            let pyf = py as f32 + 0.5;
            let v = (((pyf - dy) / dh) * sh - 0.5).clamp(0.0, sh - 1.001);
            let sy0 = v.floor() as i32;
            let sy1 = (sy0 + 1).min(src.height - 1);
            let fy = v - sy0 as f32;
            let dst_row = (py * self.width) as usize;

            for px in x0..x1 {
                let pxf = px as f32 + 0.5;
                let mask = (0.5 - sd_rounded_rect(pxf, pyf, cx, cy, hx, hy, radius)).clamp(0.0, 1.0);
                if mask <= 0.002 {
                    continue;
                }
                let u = (((pxf - dx) / dw) * sw - 0.5).clamp(0.0, sw - 1.001);
                let sx0 = u.floor() as i32;
                let sx1 = (sx0 + 1).min(src.width - 1);
                let fx = u - sx0 as f32;

                let p00 = src.pixels[(sy0 * src.width + sx0) as usize];
                let p10 = src.pixels[(sy0 * src.width + sx1) as usize];
                let p01 = src.pixels[(sy1 * src.width + sx0) as usize];
                let p11 = src.pixels[(sy1 * src.width + sx1) as usize];

                let w00 = (1.0 - fx) * (1.0 - fy);
                let w10 = fx * (1.0 - fy);
                let w01 = (1.0 - fx) * fy;
                let w11 = fx * fy;

                let sample_chan = |shift: u32| -> f32 {
                    ((p00 >> shift) & 0xFF) as f32 * w00
                        + ((p10 >> shift) & 0xFF) as f32 * w10
                        + ((p01 >> shift) & 0xFF) as f32 * w01
                        + ((p11 >> shift) & 0xFF) as f32 * w11
                };

                let sa = (sample_chan(24) / 255.0) * mask;
                if sa <= 0.002 {
                    continue;
                }
                let sr = sample_chan(16) * mask;
                let sg = sample_chan(8) * mask;
                let sb = sample_chan(0) * mask;

                let dst = self.pixels[dst_row + px as usize];
                let inv_sa = 1.0 - sa;
                let da = ((dst >> 24) & 0xFF) as f32 / 255.0;
                let dr = ((dst >> 16) & 0xFF) as f32;
                let dg = ((dst >> 8) & 0xFF) as f32;
                let db = (dst & 0xFF) as f32;

                let oa = ((sa + da * inv_sa) * 255.0).round().clamp(0.0, 255.0) as u32;
                let or = (sr + dr * inv_sa).round().clamp(0.0, 255.0) as u32;
                let og = (sg + dg * inv_sa).round().clamp(0.0, 255.0) as u32;
                let ob = (sb + db * inv_sa).round().clamp(0.0, 255.0) as u32;
                self.pixels[dst_row + px as usize] = (oa << 24) | (or << 16) | (og << 8) | ob;
            }
        }
    }

    /// Full-width heavy-frosted glass rectangle (used for the 28px macOS Top Menu Bar).
    #[allow(dead_code)]
    pub fn fill_frosted_rect(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        win_x: i32,
        win_y: i32,
        backdrop: Option<&BackdropBuffer>,
        tint: Rgba,
    ) {
        let Some(bg) = backdrop else {
            self.fill_rect(x, y, w, h, tint);
            return;
        };
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        let ta = tint.a as f32 / 255.0;
        let inv = 1.0 - ta;
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let sy = win_y as f32 + py as f32 + 0.5;
            for px in x0..x1 {
                let sx = win_x as f32 + px as f32 + 0.5;
                let (br, bgc, bb) = bg.sample_rgb(sx, sy);
                let r = (br * inv + tint.r as f32 * ta).round().clamp(0.0, 255.0) as u32;
                let g = (bgc * inv + tint.g as f32 * ta).round().clamp(0.0, 255.0) as u32;
                let b = (bb * inv + tint.b as f32 * ta).round().clamp(0.0, 255.0) as u32;
                self.pixels[row + px as usize] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
            }
        }
    }

    /// Refined macOS heavy-frosted glassmorphism panel: smooth Gaussian-blurred backdrop,
    /// clean translucent frost tint, whisper top sheen, soft ambient drop shadow, and a subtle
    /// hairline border (zero warped distortion, zero thick neon white outline).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_liquid_glass_panel(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        win_x: i32,
        win_y: i32,
        backdrop: Option<&BackdropBuffer>,
        tint: Rgba,
        sheen: Rgba,
        border: Rgba,
        shadow: Rgba,
        dark_mode: bool,
    ) {
        let Some(bg) = backdrop else {
            self.draw_gpu_glass_panel_overlay(x, y, w, h, r, tint, sheen, border, shadow, dark_mode);
            return;
        };

        // Soft two-layer ambient drop shadow
        let wide_sh = Rgba::new(shadow.r, shadow.g, shadow.b, shadow.a / 2);
        self.fill_rounded_rect(x - 2.0, y + 6.0, w + 4.0, h, r + 2.0, wide_sh);
        self.fill_rounded_rect(x, y + 2.0, w, h, r, shadow);

        let hx = w * 0.5;
        let hy = h * 0.5;
        let cx = x + hx;
        let cy = y + hy;
        let scx = win_x as f32 + cx;
        let scy = win_y as f32 + cy;

        let tint_a = tint.a as f32 / 255.0;
        let sheen_a = sheen.a as f32 / 255.0;
        let eps = 0.75f32;
        let lens_band = 15.0f32.min(h.min(w) * 0.42).max(7.0);
        let zoom_inv = 1.0 / 1.028f32;

        let x0 = (x - 1.5).floor().max(0.0) as i32;
        let y0 = (y - 1.5).floor().max(0.0) as i32;
        let x1 = (x + w + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (y + h + 1.5).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let pyf = py as f32 + 0.5;
            let vt = ((pyf - y) / h.max(1.0)).clamp(0.0, 1.0);
            let top_sheen = if vt < 0.26 {
                let k = 1.0 - vt / 0.26;
                sheen_a * 0.65 * k * k
            } else {
                0.0
            };
            let bot_bounce = if vt > 0.80 {
                let k = (vt - 0.80) / 0.20;
                0.042 * k * k
            } else {
                0.0
            };

            for px in x0..x1 {
                let pxf = px as f32 + 0.5;
                let d = sd_rounded_rect(pxf, pyf, cx, cy, hx, hy, r);
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }

                let idx = row + px as usize;
                let sx = scx + (win_x as f32 + pxf - scx) * zoom_inv;
                let sy = scy + (win_y as f32 + pyf - scy) * zoom_inv;
                let edge = (-d).max(0.0);

                // Unified Yadokari Liquid Glass convex meniscus refraction + RGB dispersion
                // + whisper-soft inner depth (ZERO chalky white Fresnel halo!)
                let (mut gr, mut gg, mut gb, rim_caustic, inner_dip) = if edge < lens_band {
                    let gx = sd_rounded_rect(pxf + eps, pyf, cx, cy, hx, hy, r)
                        - sd_rounded_rect(pxf - eps, pyf, cx, cy, hx, hy, r);
                    let gy = sd_rounded_rect(pxf, pyf + eps, cx, cy, hx, hy, r)
                        - sd_rounded_rect(pxf, pyf - eps, cx, cy, hx, hy, r);
                    let glen = (gx * gx + gy * gy).sqrt().max(0.0001);
                    let nx = gx / glen;
                    let ny = gy / glen;
                    let norm_e = 1.0 - edge / lens_band;
                    let curve = norm_e.powf(2.35);
                    let refract = curve * 18.0;
                    let disp = curve * 1.35;

                    let (r_s, _, _) =
                        bg.sample_rgb(sx - nx * (refract + disp), sy - ny * (refract + disp));
                    let (_, g_s, _) = bg.sample_rgb(sx - nx * refract, sy - ny * refract);
                    let (_, _, b_s) =
                        bg.sample_rgb(sx - nx * (refract - disp), sy - ny * (refract - disp));

                    let top_left = (-nx * 0.55 - ny * 0.83).max(0.0);
                    let caustic = norm_e.powf(5.2) * (0.025 + 0.065 * top_left);
                    let dip = if edge > 1.2 && edge < 5.2 {
                        let k = 1.0 - ((edge - 2.9).abs() / 2.3).clamp(0.0, 1.0);
                        k * 0.075
                    } else {
                        0.0
                    };
                    (r_s, g_s, b_s, caustic, dip)
                } else {
                    let (r_s, g_s, b_s) = bg.sample_rgb(sx, sy);
                    (r_s, g_s, b_s, 0.0, 0.0)
                };

                gr = gr * (1.0 - tint_a) + tint.r as f32 * tint_a;
                gg = gg * (1.0 - tint_a) + tint.g as f32 * tint_a;
                gb = gb * (1.0 - tint_a) + tint.b as f32 * tint_a;

                if inner_dip > 0.0 {
                    gr *= 1.0 - inner_dip;
                    gg *= 1.0 - inner_dip;
                    gb *= 1.0 - inner_dip;
                }

                let tot_spec = (top_sheen * 0.65 + bot_bounce * 0.65 + rim_caustic).min(0.28);
                if tot_spec > 0.0 {
                    gr = gr * (1.0 - tot_spec) + 244.0 * tot_spec;
                    gg = gg * (1.0 - tot_spec) + 250.0 * tot_spec;
                    gb = gb * (1.0 - tot_spec) + 255.0 * tot_spec;
                }

                let glass_px = Rgba::new(
                    gr.round().clamp(0.0, 255.0) as u8,
                    gg.round().clamp(0.0, 255.0) as u8,
                    gb.round().clamp(0.0, 255.0) as u8,
                    255,
                );
                self.pixels[idx] = blend_pixel(self.pixels[idx], glass_px, cov);
            }
        }

        // Environment-coupled low-contrast optical rim: picks up local refracted color & luminance
        // so dark areas NEVER get a harsh white wireframe stroke ("mahal" Yadokari bevel!)
        if border.a > 0 {
            let rim_scale = (border.a as f32 / 52.0).clamp(0.45, 1.35);
            for py in y0..y1 {
                let row = (py * self.width) as usize;
                let pyf = py as f32 + 0.5;
                for px in x0..x1 {
                    let pxf = px as f32 + 0.5;
                    let d = sd_rounded_rect(pxf, pyf, cx, cy, hx, hy, r);
                    let cov = 0.5 - ((d + 0.38).abs() - 0.42);
                    if cov > 0.0 {
                        let gx = sd_rounded_rect(pxf + eps, pyf, cx, cy, hx, hy, r)
                            - sd_rounded_rect(pxf - eps, pyf, cx, cy, hx, hy, r);
                        let gy = sd_rounded_rect(pxf, pyf + eps, cx, cy, hx, hy, r)
                            - sd_rounded_rect(pxf, pyf - eps, cx, cy, hx, hy, r);
                        let glen = (gx * gx + gy * gy).sqrt().max(0.0001);
                        let nx = gx / glen;
                        let ny = gy / glen;

                        let sx = win_x as f32 + pxf - nx * 6.0;
                        let sy = win_y as f32 + pyf - ny * 6.0;
                        let (br, bgc, bb) = bg.sample_rgb(sx, sy);
                        let luma = (0.2126 * br + 0.7152 * bgc + 0.0722 * bb) / 255.0;

                        let top_left = ((-nx * 0.52 - ny * 0.85).max(0.0)).powf(1.55);
                        let bot_right = ((nx * 0.45 + ny * 0.89).max(0.0)).powf(2.1) * 0.38;
                        let catch = (top_left + bot_right).min(1.0);

                        let alpha = ((18.0 + (38.0 + 32.0 * luma) * catch) * rim_scale)
                            .round()
                            .clamp(0.0, 92.0) as u8;
                        let rr = (br * 0.38 + 244.0 * 0.62).round().clamp(0.0, 255.0) as u8;
                        let rg = (bgc * 0.38 + 250.0 * 0.62).round().clamp(0.0, 255.0) as u8;
                        let rb = (bb * 0.38 + 255.0 * 0.62).round().clamp(0.0, 255.0) as u8;
                        let idx = row + px as usize;
                        self.pixels[idx] = blend_pixel(self.pixels[idx], Rgba::new(rr, rg, rb, alpha), cov);
                    }
                }
            }
        }
    }

    /// Yadokari-style crystal-clear Liquid Glass slab renderer (Dock only):
    /// - Razor-clear interior (subtle `1.035x` optical zoom toward pill center)
    /// - Dramatic convex meniscus refraction + RGB dispersion strictly inside the curved outer rim
    /// - Physical glass-edge inner shadow + razor-crisp horizontal top/bottom & corner specular rim
    #[allow(clippy::too_many_arguments)]
    pub fn draw_yadokari_dock_glass(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        win_x: i32,
        win_y: i32,
        backdrop: Option<&BackdropBuffer>,
        dark_mode: bool,
        shadow: Rgba,
    ) {
        let Some(bg) = backdrop else {
            self.draw_yadokari_dock_gpu_overlay(x, y, w, h, r, dark_mode, shadow);
            return;
        };

        // Soft floating ambient drop shadow underneath the glass slab
        let wide_sh = Rgba::new(shadow.r, shadow.g, shadow.b, (shadow.a as f32 * 0.45) as u8);
        self.fill_rounded_rect(x - 1.0, y + 6.0, w + 2.0, h, r + 2.0, wide_sh);
        self.fill_rounded_rect(x, y + 3.0, w, h, r, shadow);

        let hx = w * 0.5;
        let hy = h * 0.5;
        let cx = x + hx;
        let cy = y + hy;
        let scx = win_x as f32 + cx;
        let scy = win_y as f32 + cy;

        // Subtle crystal veil (much clearer than frosted panels so bent wallpaper reads sharply!)
        let (tint_r, tint_g, tint_b, tint_a) = if dark_mode {
            (14.0f32, 20.0f32, 30.0f32, 0.11f32)
        } else {
            (232.0f32, 244.0f32, 255.0f32, 0.06f32)
        };

        let eps = 0.75f32;
        let lens_band = 16.0f32.min(h * 0.44).max(8.0);
        let zoom_inv = 1.0 / 1.035f32;

        let x0 = (x - 1.5).floor().max(0.0) as i32;
        let y0 = (y - 1.5).floor().max(0.0) as i32;
        let x1 = (x + w + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (y + h + 1.5).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let pyf = py as f32 + 0.5;
            let vt = ((pyf - y) / h.max(1.0)).clamp(0.0, 1.0);
            let top_glaze = if vt < 0.22 {
                let k = 1.0 - vt / 0.22;
                0.055 * k * k
            } else {
                0.0
            };
            let bot_bounce = if vt > 0.82 {
                let k = (vt - 0.82) / 0.18;
                0.032 * k * k
            } else {
                0.0
            };

            for px in x0..x1 {
                let pxf = px as f32 + 0.5;
                let d = sd_rounded_rect(pxf, pyf, cx, cy, hx, hy, r);
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }

                // Slight optical slab zoom toward center of Dock bar
                let sx_base = scx + (win_x as f32 + pxf - scx) * zoom_inv;
                let sy_base = scy + (win_y as f32 + pyf - scy) * zoom_inv;
                let edge = (-d).max(0.0);

                let (mut gr, mut gg, mut gb, rim_caustic, edge_shade) = if edge < lens_band {
                    let gx = sd_rounded_rect(pxf + eps, pyf, cx, cy, hx, hy, r)
                        - sd_rounded_rect(pxf - eps, pyf, cx, cy, hx, hy, r);
                    let gy = sd_rounded_rect(pxf, pyf + eps, cx, cy, hx, hy, r)
                        - sd_rounded_rect(pxf, pyf - eps, cx, cy, hx, hy, r);
                    let glen = (gx * gx + gy * gy).sqrt().max(0.0001);
                    let nx = gx / glen;
                    let ny = gy / glen;

                    let norm_e = 1.0 - edge / lens_band;
                    let curve = norm_e.powf(2.35);
                    let refract = curve * 21.0;
                    let disp = curve * 1.65;

                    let (r_s, _, _) = bg.sample_rgb(
                        sx_base - nx * (refract + disp),
                        sy_base - ny * (refract + disp),
                    );
                    let (_, g_s, _) =
                        bg.sample_rgb(sx_base - nx * refract, sy_base - ny * refract);
                    let (_, _, b_s) = bg.sample_rgb(
                        sx_base - nx * (refract - disp),
                        sy_base - ny * (refract - disp),
                    );

                    // Ultra-thin edge caustics (NO wide milky white fog!)
                    let top_left = (-nx * 0.50 - ny * 0.86).max(0.0);
                    let caustic = norm_e.powf(5.4) * (0.028 + 0.068 * top_left);
                    let shade = if edge > 1.2 && edge < 5.2 {
                        let k = 1.0 - ((edge - 2.9).abs() / 2.3).clamp(0.0, 1.0);
                        k * 0.09
                    } else {
                        0.0
                    };
                    (r_s, g_s, b_s, caustic, shade)
                } else {
                    let (r_s, g_s, b_s) = bg.sample_rgb(sx_base, sy_base);
                    (r_s, g_s, b_s, 0.0, 0.0)
                };

                gr = gr * (1.0 - tint_a) + tint_r * tint_a;
                gg = gg * (1.0 - tint_a) + tint_g * tint_a;
                gb = gb * (1.0 - tint_a) + tint_b * tint_a;

                if edge_shade > 0.0 {
                    gr *= 1.0 - edge_shade;
                    gg *= 1.0 - edge_shade;
                    gb *= 1.0 - edge_shade;
                }

                let spec = (top_glaze + bot_bounce + rim_caustic).min(0.26);
                if spec > 0.0 {
                    gr = gr * (1.0 - spec) + 244.0 * spec;
                    gg = gg * (1.0 - spec) + 250.0 * spec;
                    gb = gb * (1.0 - spec) + 255.0 * spec;
                }

                let idx = row + px as usize;
                let px_out = Rgba::new(
                    gr.round().clamp(0.0, 255.0) as u8,
                    gg.round().clamp(0.0, 255.0) as u8,
                    gb.round().clamp(0.0, 255.0) as u8,
                    255,
                );
                self.pixels[idx] = blend_pixel(self.pixels[idx], px_out, cov);
            }
        }

        // Environment-coupled low-contrast optical Dock rim (picks up wallpaper color & luma — ZERO harsh white outline!)
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let pyf = py as f32 + 0.5;
            for px in x0..x1 {
                let pxf = px as f32 + 0.5;
                let d = sd_rounded_rect(pxf, pyf, cx, cy, hx, hy, r);
                let cov = 0.5 - ((d + 0.38).abs() - 0.42);
                if cov > 0.0 {
                    let gx = sd_rounded_rect(pxf + eps, pyf, cx, cy, hx, hy, r)
                        - sd_rounded_rect(pxf - eps, pyf, cx, cy, hx, hy, r);
                    let gy = sd_rounded_rect(pxf, pyf + eps, cx, cy, hx, hy, r)
                        - sd_rounded_rect(pxf, pyf - eps, cx, cy, hx, hy, r);
                    let glen = (gx * gx + gy * gy).sqrt().max(0.0001);
                    let nx = gx / glen;
                    let ny = gy / glen;

                    let sx = win_x as f32 + pxf - nx * 7.0;
                    let sy = win_y as f32 + pyf - ny * 7.0;
                    let (br, bgc, bb) = bg.sample_rgb(sx, sy);
                    let luma = (0.2126 * br + 0.7152 * bgc + 0.0722 * bb) / 255.0;

                    let top_lit = ((-ny).max(0.0)).powf(1.4) * 0.85
                        + ((-nx * 0.60 - ny * 0.80).max(0.0)).powf(1.6) * 0.45;
                    let bot_lit = ((ny).max(0.0)).powf(1.8) * 0.42;
                    let catch = (top_lit + bot_lit).min(1.0);

                    let alpha = (14.0 + (34.0 + 36.0 * luma) * catch)
                        .round()
                        .clamp(0.0, 84.0) as u8;
                    let rr = (br * 0.40 + 244.0 * 0.60).round().clamp(0.0, 255.0) as u8;
                    let rg = (bgc * 0.40 + 250.0 * 0.60).round().clamp(0.0, 255.0) as u8;
                    let rb = (bb * 0.40 + 255.0 * 0.60).round().clamp(0.0, 255.0) as u8;
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], Rgba::new(rr, rg, rb, alpha), cov);
                }
            }
        }
    }

    /// Native macOS-style floating pill tooltip with seamless downward pointer notch,
    /// translucent dark-tinted frosted glass fill, 1px inner top specular highlight, and soft
    /// drop shadow (zero thick outline, zero double border).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_dock_tooltip(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        pointer_cx: f32,
        win_x: i32,
        win_y: i32,
        backdrop: Option<&BackdropBuffer>,
        dark_mode: bool,
    ) {
        let r = h * 0.5;
        let ptr_hw = 5.5f32;
        let ptr_h = 5.0f32;

        // Soft ambient drop shadow beneath pill + pointer notch
        let sh_wide = Rgba::new(6, 10, 18, 42);
        let sh_tight = Rgba::new(6, 10, 18, 64);
        self.fill_rounded_rect(x - 1.0, y + 3.8, w + 2.0, h, r + 1.0, sh_wide);
        self.fill_rounded_rect(x, y + 1.6, w, h, r, sh_tight);
        self.fill_triangle(
            pointer_cx - ptr_hw,
            y + h - 0.5 + 1.6,
            pointer_cx + ptr_hw,
            y + h - 0.5 + 1.6,
            pointer_cx,
            y + h + ptr_h + 1.2,
            sh_tight,
        );

        let tint = if dark_mode {
            Rgba::new(26, 32, 46, 186)
        } else {
            Rgba::new(244, 246, 252, 212)
        };
        let hx = w * 0.5;
        let hy = h * 0.5;
        let cx = x + hx;
        let cy = y + hy;
        let ta = tint.a as f32 / 255.0;

        let x0 = (x - 1.5).floor().max(0.0) as i32;
        let y0 = (y - 1.5).floor().max(0.0) as i32;
        let x1 = (x + w + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (y + h + ptr_h + 1.5).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let pyf = py as f32 + 0.5;
            let vt = ((pyf - y) / h.max(1.0)).clamp(0.0, 1.0);
            let top_hl = if dark_mode && vt < 0.35 {
                (1.0 - vt / 0.35) * 0.12
            } else {
                0.0
            };

            for px in x0..x1 {
                let pxf = px as f32 + 0.5;
                // Exact union SDF of pill + downward pointer triangle for a seamless, border-free silhouette!
                let d_pill = sd_rounded_rect(pxf, pyf, cx, cy, hx, hy, r);
                let d_tri = if pyf >= y + h - 2.0 && pyf <= y + h + ptr_h + 1.0 {
                    let t_y = ((pyf - (y + h - 1.0)) / (ptr_h + 1.0)).clamp(0.0, 1.0);
                    let half_span = ptr_hw * (1.0 - t_y);
                    let dx = (pxf - pointer_cx).abs() - half_span;
                    let dy = (pyf - (y + h + ptr_h)).max((y + h - 1.5) - pyf);
                    dx.max(dy)
                } else {
                    10.0
                };
                let cov = (0.5 - d_pill.min(d_tri)).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }

                let idx = row + px as usize;
                let col = if let Some(bg) = backdrop {
                    let (br, bgc, bb) = bg.sample_rgb(win_x as f32 + pxf, win_y as f32 + pyf);
                    let mut rr = br * (1.0 - ta) + tint.r as f32 * ta;
                    let mut gg = bgc * (1.0 - ta) + tint.g as f32 * ta;
                    let mut bb2 = bb * (1.0 - ta) + tint.b as f32 * ta;
                    if top_hl > 0.0 {
                        rr = rr * (1.0 - top_hl) + 255.0 * top_hl;
                        gg = gg * (1.0 - top_hl) + 240.0 * top_hl;
                        bb2 = bb2 * (1.0 - top_hl) + 216.0 * top_hl;
                    }
                    Rgba::new(
                        rr.round().clamp(0.0, 255.0) as u8,
                        gg.round().clamp(0.0, 255.0) as u8,
                        bb2.round().clamp(0.0, 255.0) as u8,
                        255,
                    )
                } else {
                    tint
                };
                self.pixels[idx] = blend_pixel(self.pixels[idx], col, cov);
            }
        }

        // Single delicate 1px inner top specular highlight (no double borders, no thick outline)
        let hl_col = if dark_mode {
            Rgba::new(255, 246, 232, 74)
        } else {
            Rgba::new(255, 255, 255, 160)
        };
        let ix0 = x + r * 0.65;
        let ix1 = x + w - r * 0.65;
        if ix1 > ix0 {
            self.draw_line(ix0, y + 1.0, ix1, y + 1.0, 0.9, hl_col);
        }
    }

    /// Circular heavy-frosted glassmorphism button matching `draw_liquid_glass_panel` 1:1.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_liquid_glass_circle(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        win_x: i32,
        win_y: i32,
        active: bool,
        hovered: bool,
        backdrop: Option<&BackdropBuffer>,
        tint: Rgba,
        border: Rgba,
        shadow: Rgba,
        dark_mode: bool,
    ) {
        if active {
            let wide_sh = Rgba::new(shadow.r, shadow.g, shadow.b, shadow.a / 2);
            self.fill_circle(cx, cy + 4.5, r + 1.0, wide_sh);
            self.fill_circle(cx, cy + 1.8, r, shadow);
            let fill = if hovered {
                Rgba::new(255, 255, 255, 252)
            } else {
                Rgba::new(248, 250, 254, 244)
            };
            self.fill_circle(cx, cy, r, fill);
            return;
        }
        let Some(bg) = backdrop else {
            self.draw_gpu_glass_circle_overlay(cx, cy, r, hovered, tint, border, shadow, dark_mode);
            return;
        };

        let wide_sh = Rgba::new(shadow.r, shadow.g, shadow.b, shadow.a / 2);
        self.fill_circle(cx, cy + 4.5, r + 1.0, wide_sh);
        self.fill_circle(cx, cy + 1.8, r, shadow);

        let tint_eff = if hovered {
            Rgba::new(
                tint.r.saturating_add(16),
                tint.g.saturating_add(16),
                tint.b.saturating_add(18),
                tint.a.saturating_add(16),
            )
        } else {
            tint
        };
        let tint_a = tint_eff.a as f32 / 255.0;

        let x0 = (cx - r - 1.5).floor().max(0.0) as i32;
        let y0 = (cy - r - 1.5).floor().max(0.0) as i32;
        let x1 = (cx + r + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (cy + r + 1.5).ceil().min(self.height as f32) as i32;

        let lens_band = (r * 0.45).clamp(8.0, 14.0);
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let pyf = py as f32 + 0.5;
            let dy = pyf - cy;
            let vt = ((pyf - (cy - r)) / (r * 2.0).max(1.0)).clamp(0.0, 1.0);
            let top_sheen = if vt < 0.34 {
                let k = 1.0 - vt / 0.34;
                0.09 * k * k
            } else {
                0.0
            };

            for px in x0..x1 {
                let pxf = px as f32 + 0.5;
                let dx = pxf - cx;
                let dist = (dx * dx + dy * dy).sqrt();
                let d = dist - r;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }

                let idx = row + px as usize;
                let sx = win_x as f32 + pxf;
                let sy = win_y as f32 + pyf;
                let edge = (-d).max(0.0);

                // True spherical Yadokari Liquid Glass meniscus refraction + whisper depth
                let (mut gr, mut gg, mut gb, rim_caustic, inner_dip) = if edge < lens_band && dist > 0.001 {
                    let nx = dx / dist;
                    let ny = dy / dist;
                    let norm_e = 1.0 - edge / lens_band;
                    let curve = norm_e.powf(2.35);
                    let refract = curve * 16.5;
                    let disp = curve * 1.3;
                    let (r_s, _, _) =
                        bg.sample_rgb(sx - nx * (refract + disp), sy - ny * (refract + disp));
                    let (_, g_s, _) = bg.sample_rgb(sx - nx * refract, sy - ny * refract);
                    let (_, _, b_s) =
                        bg.sample_rgb(sx - nx * (refract - disp), sy - ny * (refract - disp));
                    let top_left = (-nx * 0.55 - ny * 0.83).max(0.0);
                    let caustic = norm_e.powf(5.2) * (0.025 + 0.065 * top_left);
                    let dip = if edge > 1.2 && edge < 4.8 {
                        let k = 1.0 - ((edge - 2.7).abs() / 2.1).clamp(0.0, 1.0);
                        k * 0.075
                    } else {
                        0.0
                    };
                    (r_s, g_s, b_s, caustic, dip)
                } else {
                    let (r_s, g_s, b_s) = bg.sample_rgb(sx, sy);
                    (r_s, g_s, b_s, 0.0, 0.0)
                };

                gr = gr * (1.0 - tint_a) + tint_eff.r as f32 * tint_a;
                gg = gg * (1.0 - tint_a) + tint_eff.g as f32 * tint_a;
                gb = gb * (1.0 - tint_a) + tint_eff.b as f32 * tint_a;

                if inner_dip > 0.0 {
                    gr *= 1.0 - inner_dip;
                    gg *= 1.0 - inner_dip;
                    gb *= 1.0 - inner_dip;
                }

                let tot_spec = (top_sheen * 0.60 + rim_caustic).min(0.26);
                if tot_spec > 0.0 {
                    gr = gr * (1.0 - tot_spec) + 244.0 * tot_spec;
                    gg = gg * (1.0 - tot_spec) + 250.0 * tot_spec;
                    gb = gb * (1.0 - tot_spec) + 255.0 * tot_spec;
                }

                let glass_px = Rgba::new(
                    gr.round().clamp(0.0, 255.0) as u8,
                    gg.round().clamp(0.0, 255.0) as u8,
                    gb.round().clamp(0.0, 255.0) as u8,
                    255,
                );
                self.pixels[idx] = blend_pixel(self.pixels[idx], glass_px, cov);
            }
        }

        if border.a > 0 {
            let rim_scale = (border.a as f32 / 52.0).clamp(0.45, 1.35);
            for py in y0..y1 {
                let row = (py * self.width) as usize;
                let pyf = py as f32 + 0.5;
                let dy = pyf - cy;
                for px in x0..x1 {
                    let pxf = px as f32 + 0.5;
                    let dx = pxf - cx;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let d = dist - r;
                    let cov = 0.5 - ((d + 0.38).abs() - 0.42);
                    if cov > 0.0 && dist > 0.001 {
                        let nx = dx / dist;
                        let ny = dy / dist;
                        let sx = win_x as f32 + pxf - nx * 5.0;
                        let sy = win_y as f32 + pyf - ny * 5.0;
                        let (br, bgc, bb) = bg.sample_rgb(sx, sy);
                        let luma = (0.2126 * br + 0.7152 * bgc + 0.0722 * bb) / 255.0;
                        let top_left = ((-nx * 0.52 - ny * 0.85).max(0.0)).powf(1.55);
                        let bot_right = ((nx * 0.45 + ny * 0.89).max(0.0)).powf(2.1) * 0.38;
                        let catch = (top_left + bot_right).min(1.0);
                        let alpha = ((18.0 + (38.0 + 32.0 * luma) * catch) * rim_scale)
                            .round()
                            .clamp(0.0, 92.0) as u8;
                        let rr = (br * 0.38 + 244.0 * 0.62).round().clamp(0.0, 255.0) as u8;
                        let rg = (bgc * 0.38 + 250.0 * 0.62).round().clamp(0.0, 255.0) as u8;
                        let rb = (bb * 0.38 + 255.0 * 0.62).round().clamp(0.0, 255.0) as u8;
                        let idx = row + px as usize;
                        self.pixels[idx] =
                            blend_pixel(self.pixels[idx], Rgba::new(rr, rg, rb, alpha), cov);
                    }
                }
            }
        }
    }

    /// Transparent foreground optical glass finish rendered ON TOP OF live GPU `HostBackdropBrush`.
    /// Draws outside-only ambient shadow (never muddies glass interior!), translucent Liquid Glass
    /// veil, whisper top sheen + inner thickness depth, and luxury low-contrast directional bevel rim.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gpu_glass_panel_overlay(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Rgba,
        sheen: Rgba,
        border: Rgba,
        shadow: Rgba,
        dark_mode: bool,
    ) {
        let hx = w * 0.5;
        let hy = h * 0.5;
        let cx = x + hx;
        let cy = y + hy;
        let eps = 0.75f32;

        // Veil opacity calibrated so live GPU Backdrop (GaussianBlur + Saturation) shines vibrantly
        let veil_a = if dark_mode {
            (tint.a as f32 * 0.65).clamp(32.0, 76.0)
        } else {
            (tint.a as f32 * 0.85).clamp(76.0, 142.0)
        };
        let veil_col = Rgba::new(tint.r, tint.g, tint.b, veil_a.round() as u8);
        let sheen_max = (sheen.a as f32 * if dark_mode { 0.72 } else { 0.92 }).clamp(10.0, 38.0);
        // Only paint outside drop shadow when the Canvas has enough transparent margin around the
        // rounded panel; otherwise tight-fit popovers/menus would clip the shadow into square corners!
        let has_shadow_margin = x >= 8.0
            && y >= 4.0
            && (self.width as f32 - (x + w)) >= 8.0
            && (self.height as f32 - (y + h)) >= 11.0;
        let sh_base_a = if has_shadow_margin {
            (shadow.a as f32 / 255.0).clamp(0.0, 0.45)
        } else {
            0.0
        };
        let rim_scale = if border.a > 0 {
            (border.a as f32 / 52.0).clamp(0.45, 1.30)
        } else {
            0.0
        };

        let pad_x = if has_shadow_margin { 8.0 } else { 1.5 };
        let pad_top = if has_shadow_margin { 3.0 } else { 1.5 };
        let pad_bot = if has_shadow_margin { 11.0 } else { 1.5 };
        let x0 = (x - pad_x).floor().max(0.0) as i32;
        let y0 = (y - pad_top).floor().max(0.0) as i32;
        let x1 = (x + w + pad_x).ceil().min(self.width as f32) as i32;
        let y1 = (y + h + pad_bot).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let pyf = py as f32 + 0.5;
            let vt = ((pyf - y) / h.max(1.0)).clamp(0.0, 1.0);
            let top_sheen_a = if vt < 0.28 {
                let k = 1.0 - vt / 0.28;
                sheen_max * k * k
            } else {
                0.0
            };
            let bot_bounce_a = if vt > 0.80 {
                let k = (vt - 0.80) / 0.20;
                11.0 * k * k
            } else {
                0.0
            };

            for px in x0..x1 {
                let pxf = px as f32 + 0.5;
                let d = sd_rounded_rect(pxf, pyf, cx, cy, hx, hy, r);
                let idx = row + px as usize;

                // Outside-only ambient drop shadow (never darkens crystal glass interior!)
                if d > -0.5 && sh_base_a > 0.005 {
                    let out_mask = (d + 0.5).clamp(0.0, 1.0);
                    let d_tight = sd_rounded_rect(pxf, pyf - 2.0, cx, cy, hx, hy, r).max(0.0);
                    let d_wide = sd_rounded_rect(pxf, pyf - 4.5, cx, cy, hx + 1.0, hy, r + 1.0).max(0.0);
                    let s1 = (1.0 - (d_tight / 5.5).min(1.0)).powf(2.1) * sh_base_a;
                    let s2 = (1.0 - (d_wide / 9.5).min(1.0)).powf(2.3) * (sh_base_a * 0.45);
                    let sa = ((s1 + s2) * out_mask * 255.0).round().clamp(0.0, 110.0) as u8;
                    if sa > 0 {
                        self.pixels[idx] =
                            blend_pixel(self.pixels[idx], Rgba::new(shadow.r, shadow.g, shadow.b, sa), 1.0);
                    }
                }

                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }

                // 1. Translucent frosted veil
                let mut dst = blend_pixel(self.pixels[idx], veil_col, cov);

                // 2. Subtle inner optical thickness dip near edge (1.2..4.6px)
                let edge = (-d).max(0.0);
                if edge > 1.1 && edge < 4.6 {
                    let k = 1.0 - ((edge - 2.6).abs() / 1.9).clamp(0.0, 1.0);
                    let dip_a = (k * if dark_mode { 14.0 } else { 8.0 }).round() as u8;
                    if dip_a > 0 {
                        dst = blend_pixel(dst, Rgba::new(4, 8, 14, dip_a), cov);
                    }
                }

                // 3. Soft top optical sheen + bottom subtle bounce
                let spec_a = (top_sheen_a + bot_bounce_a).round().clamp(0.0, 46.0) as u8;
                if spec_a > 0 {
                    dst = blend_pixel(dst, Rgba::new(246, 251, 255, spec_a), cov);
                }

                // 4. Luxury low-contrast directional specular bevel rim
                if rim_scale > 0.0 {
                    let rim_cov = 0.5 - ((d + 0.40).abs() - 0.44);
                    if rim_cov > 0.0 {
                        let gx = sd_rounded_rect(pxf + eps, pyf, cx, cy, hx, hy, r)
                            - sd_rounded_rect(pxf - eps, pyf, cx, cy, hx, hy, r);
                        let gy = sd_rounded_rect(pxf, pyf + eps, cx, cy, hx, hy, r)
                            - sd_rounded_rect(pxf, pyf - eps, cx, cy, hx, hy, r);
                        let glen = (gx * gx + gy * gy).sqrt().max(0.0001);
                        let nx = gx / glen;
                        let ny = gy / glen;
                        let top_left = ((-nx * 0.52 - ny * 0.85).max(0.0)).powf(1.55);
                        let bot_right = ((nx * 0.45 + ny * 0.89).max(0.0)).powf(2.1) * 0.36;
                        let catch = (top_left + bot_right).min(1.0);
                        let alpha = ((14.0 + 54.0 * catch) * rim_scale)
                            .round()
                            .clamp(0.0, 76.0) as u8;
                        dst = blend_pixel(dst, Rgba::new(246, 251, 255, alpha), rim_cov);
                    }
                }

                self.pixels[idx] = dst;
            }
        }
    }

    /// Crystal-clear Yadokari Dock optical overlay rendered ON TOP OF live GPU `HostBackdropBrush`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_yadokari_dock_gpu_overlay(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        dark_mode: bool,
        shadow: Rgba,
    ) {
        let hx = w * 0.5;
        let hy = h * 0.5;
        let cx = x + hx;
        let cy = y + hy;
        let eps = 0.75f32;

        // Ultra-clear crystal veil so real-time blurred desktop & windows shine sharply through!
        let veil = if dark_mode {
            Rgba::new(14, 20, 30, 38)
        } else {
            Rgba::new(240, 246, 255, 44)
        };
        let sh_base_a = (shadow.a as f32 / 255.0).clamp(0.0, 0.40);

        let x0 = (x - 7.0).floor().max(0.0) as i32;
        let y0 = (y - 2.0).floor().max(0.0) as i32;
        let x1 = (x + w + 7.0).ceil().min(self.width as f32) as i32;
        let y1 = (y + h + 7.0).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let pyf = py as f32 + 0.5;
            let vt = ((pyf - y) / h.max(1.0)).clamp(0.0, 1.0);
            let top_glaze_a = if vt < 0.24 {
                let k = 1.0 - vt / 0.24;
                18.0 * k * k
            } else {
                0.0
            };
            let bot_bounce_a = if vt > 0.78 {
                let k = (vt - 0.78) / 0.22;
                10.0 * k * k
            } else {
                0.0
            };

            for px in x0..x1 {
                let pxf = px as f32 + 0.5;
                let d = sd_rounded_rect(pxf, pyf, cx, cy, hx, hy, r);
                let idx = row + px as usize;

                if d > -0.5 && sh_base_a > 0.005 {
                    let out_mask = (d + 0.5).clamp(0.0, 1.0);
                    let d_tight = sd_rounded_rect(pxf, pyf - 2.2, cx, cy, hx, hy, r).max(0.0);
                    let d_wide = sd_rounded_rect(pxf, pyf - 5.0, cx, cy, hx + 1.0, hy, r + 1.0).max(0.0);
                    let s1 = (1.0 - (d_tight / 5.5).min(1.0)).powf(2.1) * sh_base_a;
                    let s2 = (1.0 - (d_wide / 9.0).min(1.0)).powf(2.3) * (sh_base_a * 0.42);
                    let sa = ((s1 + s2) * out_mask * 255.0).round().clamp(0.0, 100.0) as u8;
                    if sa > 0 {
                        self.pixels[idx] =
                            blend_pixel(self.pixels[idx], Rgba::new(shadow.r, shadow.g, shadow.b, sa), 1.0);
                    }
                }

                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }

                let mut dst = blend_pixel(self.pixels[idx], veil, cov);

                // Subtle glass-slab meniscus inner depth
                let edge = (-d).max(0.0);
                if edge > 1.1 && edge < 5.0 {
                    let k = 1.0 - ((edge - 2.8).abs() / 2.1).clamp(0.0, 1.0);
                    let dip_a = (k * if dark_mode { 15.0 } else { 9.0 }).round() as u8;
                    if dip_a > 0 {
                        dst = blend_pixel(dst, Rgba::new(4, 8, 14, dip_a), cov);
                    }
                }

                let spec_a = (top_glaze_a + bot_bounce_a).round().clamp(0.0, 32.0) as u8;
                if spec_a > 0 {
                    dst = blend_pixel(dst, Rgba::new(246, 251, 255, spec_a), cov);
                }

                // Refined low-contrast directional optical Dock rim (ZERO chalky wireframe!)
                let rim_cov = 0.5 - ((d + 0.38).abs() - 0.42);
                if rim_cov > 0.0 {
                    let gx = sd_rounded_rect(pxf + eps, pyf, cx, cy, hx, hy, r)
                        - sd_rounded_rect(pxf - eps, pyf, cx, cy, hx, hy, r);
                    let gy = sd_rounded_rect(pxf, pyf + eps, cx, cy, hx, hy, r)
                        - sd_rounded_rect(pxf, pyf - eps, cx, cy, hx, hy, r);
                    let glen = (gx * gx + gy * gy).sqrt().max(0.0001);
                    let nx = gx / glen;
                    let ny = gy / glen;
                    let top_lit = ((-ny).max(0.0)).powf(1.4) * 0.85
                        + ((-nx * 0.60 - ny * 0.80).max(0.0)).powf(1.6) * 0.45;
                    let bot_lit = ((ny).max(0.0)).powf(1.8) * 0.40;
                    let catch = (top_lit + bot_lit).min(1.0);
                    let alpha = (13.0 + 52.0 * catch).round().clamp(0.0, 72.0) as u8;
                    dst = blend_pixel(dst, Rgba::new(246, 251, 255, alpha), rim_cov);
                }

                self.pixels[idx] = dst;
            }
        }
    }

    /// Circular GPU Liquid Glass overlay rendered ON TOP OF a circular clipped `HostBackdropBrush`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gpu_glass_circle_overlay(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        hovered: bool,
        tint: Rgba,
        border: Rgba,
        shadow: Rgba,
        dark_mode: bool,
    ) {
        let base_a = if dark_mode {
            (tint.a as f32 * 0.65).clamp(34.0, 76.0)
        } else {
            (tint.a as f32 * 0.85).clamp(76.0, 140.0)
        };
        let veil_col = if hovered {
            Rgba::new(
                tint.r.saturating_add(16),
                tint.g.saturating_add(16),
                tint.b.saturating_add(18),
                (base_a + 18.0).clamp(0.0, 180.0) as u8,
            )
        } else {
            Rgba::new(tint.r, tint.g, tint.b, base_a.round() as u8)
        };
        let sh_base_a = (shadow.a as f32 / 255.0).clamp(0.0, 0.42);
        let rim_scale = if border.a > 0 {
            (border.a as f32 / 52.0).clamp(0.45, 1.30)
        } else {
            0.0
        };

        let x0 = (cx - r - 7.0).floor().max(0.0) as i32;
        let y0 = (cy - r - 3.0).floor().max(0.0) as i32;
        let x1 = (cx + r + 7.0).ceil().min(self.width as f32) as i32;
        let y1 = (cy + r + 10.0).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let pyf = py as f32 + 0.5;
            let dy = pyf - cy;
            let vt = ((pyf - (cy - r)) / (r * 2.0).max(1.0)).clamp(0.0, 1.0);
            let top_sheen_a = if vt < 0.34 {
                let k = 1.0 - vt / 0.34;
                18.0 * k * k
            } else {
                0.0
            };

            for px in x0..x1 {
                let pxf = px as f32 + 0.5;
                let dx = pxf - cx;
                let dist = (dx * dx + dy * dy).sqrt();
                let d = dist - r;
                let idx = row + px as usize;

                if d > -0.5 && sh_base_a > 0.005 {
                    let out_mask = (d + 0.5).clamp(0.0, 1.0);
                    let d_tight = ((dx * dx + (dy - 1.8) * (dy - 1.8)).sqrt() - r).max(0.0);
                    let s1 = (1.0 - (d_tight / 5.5).min(1.0)).powf(2.1) * sh_base_a;
                    let sa = (s1 * out_mask * 255.0).round().clamp(0.0, 96.0) as u8;
                    if sa > 0 {
                        self.pixels[idx] =
                            blend_pixel(self.pixels[idx], Rgba::new(shadow.r, shadow.g, shadow.b, sa), 1.0);
                    }
                }

                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }

                let mut dst = blend_pixel(self.pixels[idx], veil_col, cov);
                let edge = (-d).max(0.0);
                if edge > 1.1 && edge < 4.5 {
                    let k = 1.0 - ((edge - 2.6).abs() / 1.8).clamp(0.0, 1.0);
                    let dip_a = (k * if dark_mode { 14.0 } else { 8.0 }).round() as u8;
                    if dip_a > 0 {
                        dst = blend_pixel(dst, Rgba::new(4, 8, 14, dip_a), cov);
                    }
                }
                let sa = top_sheen_a.round() as u8;
                if sa > 0 {
                    dst = blend_pixel(dst, Rgba::new(246, 251, 255, sa), cov);
                }

                if rim_scale > 0.0 && dist > 0.001 {
                    let rim_cov = 0.5 - ((d + 0.40).abs() - 0.44);
                    if rim_cov > 0.0 {
                        let nx = dx / dist;
                        let ny = dy / dist;
                        let top_left = ((-nx * 0.52 - ny * 0.85).max(0.0)).powf(1.55);
                        let bot_right = ((nx * 0.45 + ny * 0.89).max(0.0)).powf(2.1) * 0.36;
                        let catch = (top_left + bot_right).min(1.0);
                        let alpha = ((14.0 + 54.0 * catch) * rim_scale)
                            .round()
                            .clamp(0.0, 76.0) as u8;
                        dst = blend_pixel(dst, Rgba::new(246, 251, 255, alpha), rim_cov);
                    }
                }

                self.pixels[idx] = dst;
            }
        }
    }

    /// Floating macOS Tahoe / 27 Liquid Glass pill or card module.
    pub fn draw_liquid_glass_themed(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        body: Rgba,
        sheen: Rgba,
        border: Rgba,
        shadow: Rgba,
    ) {
        self.fill_rounded_rect(x, y + 2.5, w, h, r, shadow);
        self.fill_rounded_rect(x, y, w, h, r, body);
        self.fill_rounded_rect_grad(
            x + 1.0,
            y + 1.0,
            (w - 2.0).max(1.0),
            (h * 0.48).max(6.0),
            (r - 1.0).max(2.0),
            sheen,
            Rgba::new(255, 255, 255, 0),
        );
        self.stroke_rounded_rect(x, y, w, h, r, 1.15, border);
    }

    /// Floating circular Liquid Glass button (solid white when active, translucent frost when inactive).
    pub fn draw_glass_circle(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        active: bool,
        hovered: bool,
        body: Rgba,
        border: Rgba,
        shadow: Rgba,
    ) {
        self.fill_circle(cx, cy + 2.2, r, shadow);
        if active {
            let col = if hovered {
                Rgba::rgb(255, 255, 255)
            } else {
                Rgba::rgb(246, 248, 252)
            };
            self.fill_circle(cx, cy, r, col);
        } else {
            let b = if hovered {
                Rgba::new(body.r.saturating_add(16), body.g.saturating_add(16), body.b.saturating_add(18), body.a.saturating_add(24))
            } else {
                body
            };
            self.fill_circle(cx, cy, r, b);
            self.stroke_circle(cx, cy, r, 1.15, border);
        }
    }

    /// Frosted liquid glass slider (5px translucent track with hairline rim, warm-white fill,
    /// and crisp elevated circular thumb with soft shadow).
    pub fn draw_thin_slider(&mut self, x: f32, cy: f32, w: f32, value: f32, track_bg: Rgba) {
        let v = value.clamp(0.0, 1.0);
        let th = 5.0;
        let ty = cy - th * 0.5;
        self.fill_rounded_rect(x, ty, w, th, 2.5, track_bg);
        self.stroke_rounded_rect(x, ty, w, th, 2.5, 0.7, Rgba::new(255, 244, 228, 36));
        let fill_w = (w * v).max(5.0);
        self.fill_rounded_rect(x, ty, fill_w, th, 2.5, Rgba::new(255, 250, 242, 244));
        let kx = x + w * v;
        self.fill_circle(kx, cy + 1.6, 8.6, Rgba::new(8, 12, 22, 86));
        self.fill_circle(kx, cy, 8.2, Rgba::rgb(254, 252, 249));
        self.stroke_circle(kx, cy, 8.0, 0.7, Rgba::new(255, 242, 220, 140));
    }

    /// Unified morphing MacBook / NotchNook shape anchored to y = 0 with smooth concave top-edge ear fillets,
    /// rounded bottom corners, subtle bottom rim highlight, and soft drop shadow when expanded.
    pub fn draw_morphing_notch(&mut self, cx: f32, body_w: f32, body_h: f32, expand_t: f32) {
        let t = expand_t.clamp(0.0, 1.0);
        let ear = 8.0 + 7.0 * t; // smooth concave top ears
        let bot_r = 12.0 + 14.0 * t; // 12px collapsed -> 26px expanded rounded bottom
        let left = cx - body_w * 0.5;
        let right = cx + body_w * 0.5;

        // Soft ambient drop shadow beneath expanded notch
        if t > 0.03 {
            let sh_a = (115.0 * t).round().clamp(0.0, 130.0) as u8;
            self.fill_rounded_rect(
                left + 2.0,
                -bot_r,
                body_w - 4.0,
                body_h + bot_r + 5.0 * t,
                bot_r + 2.0,
                Rgba::new(0, 0, 0, sh_a),
            );
        }

        let x0 = (left - ear - 1.5).floor().max(0.0) as i32;
        let x1 = (right + ear + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (body_h + 1.5).ceil().min(self.height as f32) as i32;
        let black = Rgba::rgb(5, 6, 8);

        let solid_l = left + bot_r;
        let solid_r = right - bot_r;
        let solid_b = body_h - bot_r;
        for py in 0..y1 {
            let row = (py * self.width) as usize;
            let pyf = py as f32 + 0.5;
            let in_y_solid = pyf <= solid_b;
            for px in x0..x1 {
                let pxf = px as f32 + 0.5;
                // Fast-path skip SDF math for the solid interior (~80% of pixels!)
                if in_y_solid && pxf >= solid_l && pxf <= solid_r {
                    self.pixels[row + px as usize] = 0xFF05_0608;
                    continue;
                }
                let cov = if pxf >= left && pxf <= right {
                    // Extend top of SDF box above y=0 by bot_r so ONLY bottom corners are rounded!
                    let d = sd_rounded_rect(
                        pxf,
                        pyf,
                        cx,
                        (body_h - bot_r) * 0.5,
                        body_w * 0.5,
                        (body_h + bot_r) * 0.5,
                        bot_r,
                    );
                    (0.5 - d).clamp(0.0, 1.0)
                } else if pyf <= ear && pxf < left && pxf >= left - ear {
                    let dx = pxf - (left - ear);
                    let dy = pyf - ear;
                    let dist = (dx * dx + dy * dy).sqrt();
                    (dist - ear + 0.5).clamp(0.0, 1.0)
                } else if pyf <= ear && pxf > right && pxf <= right + ear {
                    let dx = pxf - (right + ear);
                    let dy = pyf - ear;
                    let dist = (dx * dx + dy * dy).sqrt();
                    (dist - ear + 0.5).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], black, cov);
                }
            }
        }

        // Soften expanded Notch bottom hairline so it feels expensive & integrated (no bright outline)
        if t > 0.08 {
            let rim_a = (36.0 * t).round() as u8;
            self.stroke_rounded_rect(
                left + 0.5,
                -bot_r,
                body_w - 1.0,
                body_h + bot_r - 0.5,
                bot_r,
                0.9,
                Rgba::new(225, 242, 255, rim_a),
            );
        }
    }

    pub fn draw_gear_icon(&mut self, cx: f32, cy: f32, r: f32, col: Rgba) {
        self.stroke_circle(cx, cy, r * 0.68, 1.35, col);
        for i in 0..8 {
            let a = (i as f32) * std::f32::consts::FRAC_PI_4;
            self.draw_line(
                cx + a.cos() * (r * 0.70),
                cy + a.sin() * (r * 0.70),
                cx + a.cos() * r,
                cy + a.sin() * r,
                1.35,
                col,
            );
        }
    }

    /// Yadokari / macOS 27 Top Bar circular Now Playing indicator (`(▶)` / `(⏸)`).
    pub fn draw_play_circle_icon(&mut self, cx: f32, cy: f32, r: f32, playing: bool, col: Rgba) {
        self.stroke_circle(cx, cy, r, 1.25, col);
        if playing {
            self.fill_rounded_rect(cx - 2.6, cy - 3.0, 1.8, 6.0, 0.7, col);
            self.fill_rounded_rect(cx + 0.8, cy - 3.0, 1.8, 6.0, 0.7, col);
        } else {
            self.fill_triangle(cx - 2.0, cy - 3.2, cx - 2.0, cy + 3.2, cx + 3.2, cy, col);
        }
    }

    /// Yadokari / macOS 27 Top Bar `«` / `»` tray overflow chevron pair.
    pub fn draw_chevron_pair(&mut self, cx: f32, cy: f32, point_left: bool, col: Rgba) {
        let dir = if point_left { 1.0f32 } else { -1.0f32 };
        for off in [-2.6f32, 2.2] {
            let x = cx + off;
            self.draw_line(x + 2.2 * dir, cy - 3.4, x - 1.4 * dir, cy, 1.3, col);
            self.draw_line(x - 1.4 * dir, cy, x + 2.2 * dir, cy + 3.4, 1.3, col);
        }
    }

    /// Crisp right-pointing chevron (`>`) for menu rows.
    pub fn draw_chevron_right(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.draw_line(cx - 2.2, cy - 3.8, cx + 2.0, cy, 1.3, col);
        self.draw_line(cx + 2.0, cy, cx - 2.2, cy + 3.8, 1.3, col);
    }

    /// Minimal padlock glyph for secured Wi-Fi networks.
    pub fn draw_lock_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_circle(cx, cy - 2.2, 2.5, 1.15, col);
        self.fill_rounded_rect(cx - 3.8, cy - 1.4, 7.6, 6.2, 1.4, col);
    }

    /// Crisp audio speaker/display/headphones glyphs for Sound popover output rows.
    pub fn draw_display_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_rounded_rect(cx - 6.0, cy - 4.6, 12.0, 7.6, 1.6, 1.2, col);
        self.draw_line(cx, cy + 3.0, cx, cy + 5.2, 1.2, col);
        self.draw_line(cx - 3.2, cy + 5.2, cx + 3.2, cy + 5.2, 1.2, col);
    }

    pub fn draw_headphones_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        let rad = 5.2f32;
        let x0 = (cx - rad - 1.5).floor().max(0.0) as i32;
        let x1 = (cx + rad + 1.5).ceil().min(self.width as f32) as i32;
        let y0 = (cy - rad - 1.5).floor().max(0.0) as i32;
        let y1 = (cy + 1.0).ceil().min(self.height as f32) as i32;
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let dy = py as f32 + 0.5 - (cy + 0.5);
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt() - rad;
                let cov = 0.5 - (d.abs() - 0.65);
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], col, cov);
                }
            }
        }
        self.fill_rounded_rect(cx - 6.2, cy - 0.5, 2.8, 5.4, 1.2, col);
        self.fill_rounded_rect(cx + 3.4, cy - 0.5, 2.8, 5.4, 1.2, col);
    }

    pub fn draw_speaker_box_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_rounded_rect(cx - 4.4, cy - 5.6, 8.8, 11.2, 1.8, 1.15, col);
        self.fill_circle(cx, cy - 2.3, 1.2, col);
        self.stroke_circle(cx, cy + 2.0, 2.1, 1.1, col);
    }

    pub fn draw_gamepad_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_rounded_rect(cx - 6.6, cy - 4.0, 13.2, 8.0, 3.6, 1.2, col);
        self.draw_line(cx - 4.2, cy, cx - 1.6, cy, 1.15, col);
        self.draw_line(cx - 2.9, cy - 1.3, cx - 2.9, cy + 1.3, 1.15, col);
        self.fill_circle(cx + 2.3, cy - 0.9, 0.85, col);
        self.fill_circle(cx + 3.7, cy + 0.8, 0.85, col);
    }

    /// Minimalist monochrome Top Bar background/tray app icons (matching macOS 27 reference).
    pub fn draw_tray_chat_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_circle(cx, cy - 0.4, 5.2, 1.2, col);
        self.fill_triangle(cx - 3.6, cy + 2.4, cx - 5.4, cy + 5.6, cx - 0.8, cy + 4.4, col);
        self.draw_line(cx - 2.4, cy - 1.4, cx + 2.4, cy - 1.4, 1.1, col);
        self.draw_line(cx - 2.4, cy + 1.0, cx + 1.2, cy + 1.0, 1.1, col);
    }

    pub fn draw_tray_cloud_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        // Bottom flat bar
        self.draw_line(cx - 4.4, cy + 3.6, cx + 4.4, cy + 3.6, 1.2, col);
        // Left lobe arc
        for i in 0..=8 {
            let a0 = std::f32::consts::FRAC_PI_2 + (i as f32) * (std::f32::consts::PI / 8.0);
            let a1 = std::f32::consts::FRAC_PI_2 + ((i + 1) as f32) * (std::f32::consts::PI / 8.0);
            self.draw_line(
                cx - 4.0 + a0.cos() * 2.4,
                cy + 1.2 + a0.sin() * 2.4,
                cx - 4.0 + a1.cos() * 2.4,
                cy + 1.2 + a1.sin() * 2.4,
                1.2,
                col,
            );
        }
        // Center top dome
        for i in 0..=10 {
            let a0 = std::f32::consts::PI + (i as f32) * (std::f32::consts::PI / 10.0);
            let a1 = std::f32::consts::PI + ((i + 1) as f32) * (std::f32::consts::PI / 10.0);
            self.draw_line(
                cx - 0.6 + a0.cos() * 3.4,
                cy - 0.4 + a0.sin() * 3.4,
                cx - 0.6 + a1.cos() * 3.4,
                cy - 0.4 + a1.sin() * 3.4,
                1.2,
                col,
            );
        }
        // Right lobe arc
        for i in 0..=8 {
            let a0 = -std::f32::consts::FRAC_PI_2 + (i as f32) * (std::f32::consts::PI / 8.0);
            let a1 = -std::f32::consts::FRAC_PI_2 + ((i + 1) as f32) * (std::f32::consts::PI / 8.0);
            self.draw_line(
                cx + 3.8 + a0.cos() * 2.2,
                cy + 1.4 + a0.sin() * 2.2,
                cx + 3.8 + a1.cos() * 2.2,
                cy + 1.4 + a1.sin() * 2.2,
                1.2,
                col,
            );
        }
    }

    pub fn draw_tray_plane_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.draw_line(cx - 5.5, cy - 4.2, cx + 5.8, cy, 1.2, col);
        self.draw_line(cx + 5.8, cy, cx - 5.5, cy + 4.2, 1.2, col);
        self.draw_line(cx - 5.5, cy - 4.2, cx - 2.2, cy, 1.1, col);
        self.draw_line(cx - 5.5, cy + 4.2, cx - 2.2, cy, 1.1, col);
        self.draw_line(cx - 2.2, cy, cx + 5.4, cy, 1.0, col);
    }

    pub fn draw_tray_music_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.draw_line(cx - 2.0, cy - 4.2, cx + 3.8, cy - 5.4, 1.25, col);
        self.draw_line(cx - 2.0, cy - 4.2, cx - 2.0, cy + 3.4, 1.2, col);
        self.draw_line(cx + 3.8, cy - 5.4, cx + 3.8, cy + 2.2, 1.2, col);
        self.fill_circle(cx - 3.6, cy + 3.6, 1.8, col);
        self.fill_circle(cx + 2.2, cy + 2.4, 1.8, col);
    }

    pub fn draw_tray_discord_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_rounded_rect(cx - 5.6, cy - 3.6, 11.2, 7.2, 3.0, 1.2, col);
        self.fill_circle(cx - 2.3, cy, 1.0, col);
        self.fill_circle(cx + 2.3, cy, 1.0, col);
    }

    pub fn draw_tray_dockbar_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_rounded_rect(cx - 5.8, cy - 2.4, 11.6, 5.4, 2.2, 1.15, col);
        self.fill_rounded_rect(cx - 3.6, cy - 0.8, 2.2, 2.2, 0.7, col);
        self.fill_rounded_rect(cx - 0.6, cy - 0.8, 2.2, 2.2, 0.7, col);
        self.fill_rounded_rect(cx + 2.4, cy - 0.8, 2.2, 2.2, 0.7, col);
    }

    pub fn draw_tray_nvidia_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_rounded_rect(cx - 5.4, cy - 3.4, 10.8, 6.8, 3.4, 1.15, col);
        self.fill_circle(cx + 0.6, cy, 1.6, col);
        self.draw_line(cx - 3.2, cy + 2.2, cx + 1.0, cy - 2.4, 1.0, col);
    }

    pub fn draw_tray_drop_glyph(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.fill_triangle(cx, cy - 5.2, cx - 3.8, cy + 1.4, cx + 3.8, cy + 1.4, col);
        self.fill_circle(cx, cy + 1.6, 3.8, col);
    }

    /// Crisp lightning bolt silhouette for charging battery icon.
    pub fn draw_lightning_bolt(&mut self, cx: f32, cy: f32, scale: f32, col: Rgba) {
        // Upper right-leaning shard
        self.fill_triangle(
            cx + 1.4 * scale,
            cy - 5.6 * scale,
            cx - 3.6 * scale,
            cy + 0.6 * scale,
            cx + 0.8 * scale,
            cy + 0.4 * scale,
            col,
        );
        // Lower left-leaning shard
        self.fill_triangle(
            cx - 1.4 * scale,
            cy + 5.6 * scale,
            cx + 3.6 * scale,
            cy - 0.6 * scale,
            cx - 0.8 * scale,
            cy - 0.4 * scale,
            col,
        );
    }

    /// Colored squircle icon badge for macOS System Settings sidebar rows.
    pub fn draw_rounded_icon_badge(&mut self, x: f32, y: f32, sz: f32, bg: Rgba) {
        let r = sz * 0.27;
        let top = Rgba::new(
            bg.r.saturating_add(24),
            bg.g.saturating_add(24),
            bg.b.saturating_add(24),
            bg.a,
        );
        self.fill_rounded_rect_grad(x, y, sz, sz, r, top, bg);
        self.stroke_rounded_rect(x, y, sz, sz, r, 0.8, Rgba::new(255, 255, 255, 70));
    }

    #[allow(dead_code)]
    pub fn draw_tray_box_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_rounded_rect(cx - 5.2, cy - 4.2, 10.4, 8.4, 2.0, 1.2, col);
        self.draw_line(cx - 4.5, cy + 0.5, cx - 2.0, cy + 0.5, 1.15, col);
        self.draw_line(cx + 2.0, cy + 0.5, cx + 4.5, cy + 0.5, 1.15, col);
    }

    /// Crisp anti-aliased minimalist cat head silhouette mark at (cx, cy).
    pub fn draw_cat_logo(&mut self, cx: f32, cy: f32, col: Rgba) {
        #[inline]
        fn sd_tri(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32) -> f32 {
            let e0x = bx - ax;
            let e0y = by - ay;
            let e1x = cx - bx;
            let e1y = cy - by;
            let e2x = ax - cx;
            let e2y = ay - cy;
            let v0x = px - ax;
            let v0y = py - ay;
            let v1x = px - bx;
            let v1y = py - by;
            let v2x = px - cx;
            let v2y = py - cy;
            let t0 = ((v0x * e0x + v0y * e0y) / (e0x * e0x + e0y * e0y)).clamp(0.0, 1.0);
            let t1 = ((v1x * e1x + v1y * e1y) / (e1x * e1x + e1y * e1y)).clamp(0.0, 1.0);
            let t2 = ((v2x * e2x + v2y * e2y) / (e2x * e2x + e2y * e2y)).clamp(0.0, 1.0);
            let pq0x = v0x - e0x * t0;
            let pq0y = v0y - e0y * t0;
            let pq1x = v1x - e1x * t1;
            let pq1y = v1y - e1y * t1;
            let pq2x = v2x - e2x * t2;
            let pq2y = v2y - e2y * t2;
            let s = (e0x * e2y - e0y * e2x).signum();
            let d0 = pq0x * pq0x + pq0y * pq0y;
            let d1 = pq1x * pq1x + pq1y * pq1y;
            let d2 = pq2x * pq2x + pq2y * pq2y;
            let c0 = s * (v0x * e0y - v0y * e0x);
            let c1 = s * (v1x * e1y - v1y * e1x);
            let c2 = s * (v2x * e2y - v2y * e2x);
            -(d0.min(d1).min(d2)).sqrt() * c0.min(c1).min(c2).signum()
        }

        let x0 = (cx - 9.0).floor().max(0.0) as i32;
        let x1 = (cx + 9.0).ceil().min(self.width as f32) as i32;
        let y0 = (cy - 9.0).floor().max(0.0) as i32;
        let y1 = (cy + 9.0).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let y = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let x = px as f32 + 0.5 - cx;
                // Slightly wider, soft rounded feline head
                let d_head = ((x / 5.75).powi(2) + ((y - 1.35) / 4.7).powi(2)).sqrt() - 1.0;
                let d_head_px = d_head * 5.0;
                // Crisp slightly-rounded left & right pointed cat ears
                let ear_l = sd_tri(x, y, -5.25, 0.2, -4.65, -6.15, -0.75, -1.9) - 0.55;
                let ear_r = sd_tri(x, y, 5.25, 0.2, 4.65, -6.15, 0.75, -1.9) - 0.55;
                let d = d_head_px.min(ear_l).min(ear_r);
                let cov = 0.5 - d;
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], col, cov);
                }
            }
        }
    }

    /// Crisp anti-aliased Apple silhouette mark at (cx, cy).
    #[allow(dead_code)]
    pub fn draw_apple_logo(&mut self, cx: f32, cy: f32, col: Rgba) {
        let x0 = (cx - 8.0).floor().max(0.0) as i32;
        let x1 = (cx + 8.0).ceil().min(self.width as f32) as i32;
        let y0 = (cy - 9.0).floor().max(0.0) as i32;
        let y1 = (cy + 8.0).ceil().min(self.height as f32) as i32;

        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let y = py as f32 + 0.5 - (cy + 1.2);
            for px in x0..x1 {
                let x = px as f32 + 0.5 - cx;
                // Left & right lobes tapering slightly toward bottom
                let taper = 1.0 - (y * 0.045).clamp(-0.2, 0.25);
                let dl = (((x + 2.05) / taper).powi(2) + (y / 1.12).powi(2)).sqrt() - 3.65;
                let dr = (((x - 2.05) / taper).powi(2) + (y / 1.12).powi(2)).sqrt() - 3.65;
                let body = dl.min(dr);
                // Subtract right bite
                let bite = ((x - 5.45).powi(2) + (y + 0.45).powi(2)).sqrt() - 2.25;
                let d_body = body.max(-bite);
                // Top leaf tilted 40 deg
                let lx = (x - 0.8) * 0.76 + (y + 5.7) * 0.65;
                let ly = -(x - 0.8) * 0.65 + (y + 5.7) * 0.76;
                let d_leaf = ((lx / 1.05).powi(2) + (ly / 2.15).powi(2)).sqrt() - 1.0;

                let d = d_body.min(d_leaf);
                let cov = 0.5 - d;
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], col, cov);
                }
            }
        }
    }

    pub fn draw_volume_icon(&mut self, x: f32, y: f32, col: Rgba, waves: bool) {
        self.fill_rounded_rect(x, y + 3.2, 3.8, 5.0, 0.9, col);
        self.fill_triangle(x + 2.5, y + 5.7, x + 6.5, y + 1.5, x + 6.5, y + 9.9, col);
        if waves {
            for rad in [3.4f32, 6.0f32] {
                let cx = x + 6.2;
                let cy = y + 5.7;
                let half_t = 0.65;
                let x0 = cx.floor().max(0.0) as i32;
                let x1 = (cx + rad + 1.5).ceil().min(self.width as f32) as i32;
                let y0 = (cy - rad - 1.0).floor().max(0.0) as i32;
                let y1 = (cy + rad + 1.0).ceil().min(self.height as f32) as i32;
                for py in y0..y1 {
                    let row = (py * self.width) as usize;
                    let dy = py as f32 + 0.5 - cy;
                    for px in x0..x1 {
                        let dx = px as f32 + 0.5 - cx;
                        if dx > dy.abs() * 0.68 {
                            let d = (dx * dx + dy * dy).sqrt() - rad;
                            let cov = 0.5 - (d.abs() - half_t);
                            if cov > 0.0 {
                                let idx = row + px as usize;
                                self.pixels[idx] = blend_pixel(self.pixels[idx], col, cov);
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn draw_battery_icon_themed(
        &mut self,
        x: f32,
        y: f32,
        pct: u8,
        charging: bool,
        fg: Rgba,
        green: Rgba,
        red: Rgba,
    ) {
        let bw = 20.0;
        let bh = 10.5;
        let border_col = if charging {
            Rgba::new(fg.r, fg.g, fg.b, 225)
        } else {
            fg
        };
        self.stroke_rounded_rect(x, y, bw, bh, 3.0, 1.1, border_col);
        self.fill_rounded_rect(x + bw + 0.9, y + 3.0, 1.7, 4.5, 0.8, border_col);
        let max_w = bw - 3.6;
        let fill_w = (max_w * (pct.min(100) as f32 / 100.0)).max(2.0);
        let fill_col = if charging {
            green
        } else if pct <= 20 {
            red
        } else {
            fg
        };
        self.fill_rounded_rect(x + 1.8, y + 1.8, fill_w, bh - 3.6, 1.6, fill_col);
        if charging {
            // Crisp macOS-style charging lightning bolt right across the battery cell
            let bx = x + bw * 0.5;
            let by = y + bh * 0.5;
            self.draw_lightning_bolt(bx, by, 1.08, Rgba::new(10, 18, 14, 215));
            self.draw_lightning_bolt(bx, by, 0.86, Rgba::rgb(255, 255, 255));
        }
    }

    pub fn draw_wifi_icon_themed(&mut self, cx: f32, by: f32, col: Rgba) {
        self.fill_circle(cx, by - 1.5, 1.35, col);
        for (rad, thick) in [(4.6f32, 1.35f32), (8.2f32, 1.35f32)] {
            let half_t = thick * 0.5;
            let x0 = (cx - rad - 1.5).floor().max(0.0) as i32;
            let x1 = (cx + rad + 1.5).ceil().min(self.width as f32) as i32;
            let y0 = (by - 1.5 - rad - 1.5).floor().max(0.0) as i32;
            let y1 = (by - 1.5).ceil().min(self.height as f32) as i32;
            for py in y0..y1 {
                let row = (py * self.width) as usize;
                let dy = py as f32 + 0.5 - (by - 1.5);
                for px in x0..x1 {
                    let dx = px as f32 + 0.5 - cx;
                    if dy < -dx.abs() * 0.72 {
                        let d = (dx * dx + dy * dy).sqrt() - rad;
                        let cov = 0.5 - (d.abs() - half_t);
                        if cov > 0.0 {
                            let idx = row + px as usize;
                            self.pixels[idx] = blend_pixel(self.pixels[idx], col, cov);
                        }
                    }
                }
            }
        }
    }

    pub fn draw_airdrop_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.fill_circle(cx, cy + 5.5, 1.5, col);
        for rad in [4.5f32, 7.8f32, 11.0f32] {
            let half_t = 0.75;
            let x0 = (cx - rad - 1.5).floor().max(0.0) as i32;
            let x1 = (cx + rad + 1.5).ceil().min(self.width as f32) as i32;
            let y0 = (cy - rad - 1.5).floor().max(0.0) as i32;
            let y1 = (cy + rad + 1.5).ceil().min(self.height as f32) as i32;
            for py in y0..y1 {
                let row = (py * self.width) as usize;
                let dy = py as f32 + 0.5 - (cy + 1.0);
                for px in x0..x1 {
                    let dx = px as f32 + 0.5 - cx;
                    // Open bottom 75-degree wedge
                    if !(dy > 0.0 && dx.abs() < dy * 0.75) {
                        let d = (dx * dx + dy * dy).sqrt() - rad;
                        let cov = 0.5 - (d.abs() - half_t);
                        if cov > 0.0 {
                            let idx = row + px as usize;
                            self.pixels[idx] = blend_pixel(self.pixels[idx], col, cov);
                        }
                    }
                }
            }
        }
    }

    pub fn draw_search_icon_themed(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_circle(cx - 1.2, cy - 1.2, 4.2, 1.3, col);
        self.draw_line(cx + 1.8, cy + 1.8, cx + 5.4, cy + 5.4, 1.4, col);
    }

    /// Minimalist SupremacyUI / macOS Power (`⏻`) vector glyph (zero bitmap blur!).
    pub fn draw_power_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        let rad = 5.4f32;
        let half_t = 0.72f32;
        let x0 = (cx - rad - 1.5).floor().max(0.0) as i32;
        let x1 = (cx + rad + 1.5).ceil().min(self.width as f32) as i32;
        let y0 = (cy - rad - 1.5).floor().max(0.0) as i32;
        let y1 = (cy + rad + 1.5).ceil().min(self.height as f32) as i32;
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let dy = py as f32 + 0.5 - (cy + 0.6);
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                // Leave clean 64-degree gap at top center for the vertical power stem
                if !(dy < 0.0 && dx.abs() < (-dy) * 0.64) {
                    let d = (dx * dx + dy * dy).sqrt() - rad;
                    let cov = 0.5 - (d.abs() - half_t);
                    if cov > 0.0 {
                        let idx = row + px as usize;
                        self.pixels[idx] = blend_pixel(self.pixels[idx], col, cov);
                    }
                }
            }
        }
        self.draw_line(cx, cy - 6.0, cx, cy - 0.6, 1.45, col);
    }

    /// Compact 2x2 rounded-square System Tray icon for Top Bar (opens Tray Grid Popover).
    pub fn draw_tray_grid_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        let s = 3.6f32;
        let g = 1.6f32;
        let x0 = cx - s - g * 0.5;
        let y0 = cy - s - g * 0.5;
        self.stroke_rounded_rect(x0, y0, s, s, 1.0, 1.0, col);
        self.stroke_rounded_rect(x0 + s + g, y0, s, s, 1.0, 1.0, col);
        self.stroke_rounded_rect(x0, y0 + s + g, s, s, 1.0, 1.0, col);
        self.stroke_rounded_rect(x0 + s + g, y0 + s + g, s, s, 1.0, 1.0, col);
    }

    pub fn draw_control_center_icon_themed(&mut self, x: f32, y: f32, col: Rgba, knob_cut: Rgba) {
        self.stroke_rounded_rect(x, y, 15.0, 6.0, 3.0, 1.1, col);
        self.fill_circle(x + 11.8, y + 3.0, 2.0, col);
        self.fill_rounded_rect(x, y + 7.5, 15.0, 6.0, 3.0, col);
        self.fill_circle(x + 3.2, y + 10.5, 2.0, knob_cut);
    }

    pub fn draw_sun_icon(&mut self, cx: f32, cy: f32, scale: f32, col: Rgba) {
        self.fill_circle(cx, cy, 2.8 * scale, col);
        for i in 0..8 {
            let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
            let r0 = 4.3 * scale;
            let r1 = 5.8 * scale;
            self.draw_line(
                cx + ang.cos() * r0,
                cy + ang.sin() * r0,
                cx + ang.cos() * r1,
                cy + ang.sin() * r1,
                1.15,
                col,
            );
        }
    }

    pub fn draw_moon_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        let x0 = (cx - 8.0).floor().max(0.0) as i32;
        let x1 = (cx + 8.0).ceil().min(self.width as f32) as i32;
        let y0 = (cy - 8.0).floor().max(0.0) as i32;
        let y1 = (cy + 8.0).ceil().min(self.height as f32) as i32;
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let d_outer = (dx * dx + dy * dy).sqrt() - 6.0;
                let d_cut = ((dx - 2.8).powi(2) + (dy + 2.2).powi(2)).sqrt() - 5.2;
                let d = d_outer.max(-d_cut);
                let cov = 0.5 - d;
                if cov > 0.0 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], col, cov);
                }
            }
        }
    }

    pub fn draw_bluetooth_icon_scaled(&mut self, cx: f32, cy: f32, scale: f32, col: Rgba) {
        let s = scale;
        let t = (1.35 * s).clamp(1.05, 1.45);
        self.draw_line(cx, cy - 7.0 * s, cx, cy + 7.0 * s, t, col);
        self.draw_line(cx, cy - 7.0 * s, cx + 4.4 * s, cy - 3.3 * s, t, col);
        self.draw_line(cx + 4.4 * s, cy - 3.3 * s, cx - 4.0 * s, cy + 3.5 * s, t, col);
        self.draw_line(cx, cy + 7.0 * s, cx + 4.4 * s, cy + 3.3 * s, t, col);
        self.draw_line(cx + 4.4 * s, cy + 3.3 * s, cx - 4.0 * s, cy - 3.5 * s, t, col);
    }

    #[allow(dead_code)]
    pub fn draw_bluetooth_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.draw_bluetooth_icon_scaled(cx, cy, 1.0, col);
    }

    pub fn draw_stage_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        // Left stage tiles + main window (exact macOS Stage Manager glyph)
        self.fill_rounded_rect(cx - 10.0, cy - 7.0, 3.5, 3.8, 1.0, col);
        self.fill_rounded_rect(cx - 10.0, cy - 1.9, 3.5, 3.8, 1.0, col);
        self.fill_rounded_rect(cx - 10.0, cy + 3.2, 3.5, 3.8, 1.0, col);
        self.stroke_rounded_rect(cx - 4.2, cy - 7.0, 14.2, 14.0, 2.5, 1.4, col);
    }

    pub fn draw_overlapping_windows_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_rounded_rect(cx - 8.5, cy - 7.5, 12.0, 10.0, 2.2, 1.3, col);
        self.fill_rounded_rect(cx - 3.0, cy - 2.0, 12.0, 10.0, 2.2, col);
    }

    pub fn draw_contrast_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_circle(cx, cy, 7.5, 1.4, col);
        // Right half filled semicircle
        let x0 = cx.floor().max(0.0) as i32;
        let x1 = (cx + 8.5).ceil().min(self.width as f32) as i32;
        let y0 = (cy - 8.5).floor().max(0.0) as i32;
        let y1 = (cy + 8.5).ceil().min(self.height as f32) as i32;
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                if dx >= 0.0 {
                    let d = (dx * dx + dy * dy).sqrt() - 7.2;
                    let cov = 0.5 - d;
                    if cov > 0.0 {
                        let idx = row + px as usize;
                        self.pixels[idx] = blend_pixel(self.pixels[idx], col, cov);
                    }
                }
            }
        }
    }

    pub fn draw_calc_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_rounded_rect(cx - 6.5, cy - 8.5, 13.0, 17.0, 2.6, 1.35, col);
        self.fill_rounded_rect(cx - 4.2, cy - 6.0, 8.4, 3.2, 1.0, col);
        for r in 0..2 {
            for c in 0..3 {
                self.fill_circle(
                    cx - 3.2 + c as f32 * 3.2,
                    cy + 0.6 + r as f32 * 3.8,
                    1.0,
                    col,
                );
            }
        }
    }

    pub fn draw_timer_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        self.stroke_circle(cx, cy + 1.0, 7.2, 1.4, col);
        self.draw_line(cx - 2.4, cy - 8.5, cx + 2.4, cy - 8.5, 1.4, col);
        self.draw_line(cx, cy + 1.0, cx - 3.2, cy - 2.4, 1.4, col);
    }

    pub fn draw_capture_icon(&mut self, cx: f32, cy: f32, col: Rgba) {
        let s = 7.5;
        let l = 3.6;
        // 4 viewfinder corners
        self.draw_line(cx - s, cy - s, cx - s + l, cy - s, 1.4, col);
        self.draw_line(cx - s, cy - s, cx - s, cy - s + l, 1.4, col);
        self.draw_line(cx + s, cy - s, cx + s - l, cy - s, 1.4, col);
        self.draw_line(cx + s, cy - s, cx + s, cy - s + l, 1.4, col);
        self.draw_line(cx - s, cy + s, cx - s + l, cy + s, 1.4, col);
        self.draw_line(cx - s, cy + s, cx - s, cy + s - l, 1.4, col);
        self.draw_line(cx + s, cy + s, cx + s - l, cy + s, 1.4, col);
        self.draw_line(cx + s, cy + s, cx + s, cy + s - l, 1.4, col);
        self.stroke_circle(cx, cy, 3.2, 1.25, col);
    }

    pub fn draw_text_shadow(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        size: i32,
        weight: u8,
        align: u8,
        color: Rgba,
    ) {
        self.draw_text(
            text,
            x,
            y + 1,
            w,
            h,
            size,
            weight,
            align,
            Rgba::new(0, 0, 0, 68),
        );
        self.draw_text(text, x, y, w, h, size, weight, align, color);
    }

    pub fn draw_text(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        size: i32,
        weight: u8, // 0=normal, 1=medium, 2=semibold, 3=bold
        align: u8,  // 0=left, 1=center, 2=right
        color: Rgba,
    ) {
        if w <= 0 || h <= 0 || text.is_empty() {
            return;
        }
        // 2x Supersampled Grayscale AA + Apple CoreText stem-darkening curve (`cov.powf(0.82)`)
        // using a cached thread-local GDI DIBSection for ultra-crisp macOS SF Pro / Inter glyphs!
        struct TextScratch {
            hdc: HDC,
            hbmp: HBITMAP,
            old_bmp: HGDIOBJ,
            bits: *mut u32,
            cap_w: i32,
            cap_h: i32,
            font_wide: Vec<u16>,
        }
        impl Drop for TextScratch {
            fn drop(&mut self) {
                unsafe {
                    if !self.hdc.0.is_null() {
                        if !self.hbmp.0.is_null() {
                            let _ = SelectObject(self.hdc, self.old_bmp);
                            let _ = DeleteObject(self.hbmp);
                        }
                        let _ = DeleteDC(self.hdc);
                    }
                }
            }
        }
        thread_local! {
            static TEXT_SCRATCH: std::cell::RefCell<Option<TextScratch>> = const { std::cell::RefCell::new(None) };
        }

        let sw2 = (w * 2).max(2);
        let sh2 = (h * 2).max(2);
        // Slightly fuller macOS point-to-pixel optical scale (+1px at 2x = +0.5px em lift)
        let em2 = (size * 2 + 1).max(12);

        TEXT_SCRATCH.with(|cell| unsafe {
            let mut slot = cell.borrow_mut();
            if slot.is_none() {
                let hdc = CreateCompatibleDC(None);
                if hdc.0.is_null() {
                    return;
                }
                let _ = SetBkColor(hdc, COLORREF(0x000000));
                let _ = SetTextColor(hdc, COLORREF(0xFFFFFF));
                let font_wide: Vec<u16> = OsStr::new(crate::theme::ui_font_family())
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                *slot = Some(TextScratch {
                    hdc,
                    hbmp: HBITMAP::default(),
                    old_bmp: HGDIOBJ::default(),
                    bits: std::ptr::null_mut(),
                    cap_w: 0,
                    cap_h: 0,
                    font_wide,
                });
            }
            let sc = slot.as_mut().unwrap();
            if sc.cap_w < sw2 || sc.cap_h < sh2 || sc.bits.is_null() {
                let nw = sw2.max(sc.cap_w).max(512);
                let nh = sh2.max(sc.cap_h).max(96);
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: nw,
                        biHeight: -nh,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut new_bits: *mut std::ffi::c_void = std::ptr::null_mut();
                let Ok(new_bmp) =
                    CreateDIBSection(sc.hdc, &bmi, DIB_RGB_COLORS, &mut new_bits, None, 0)
                else {
                    return;
                };
                if new_bmp.0.is_null() || new_bits.is_null() {
                    return;
                }
                let prev = SelectObject(sc.hdc, new_bmp);
                if !sc.hbmp.0.is_null() {
                    let _ = DeleteObject(sc.hbmp);
                } else {
                    sc.old_bmp = prev;
                }
                sc.hbmp = new_bmp;
                sc.bits = new_bits as *mut u32;
                sc.cap_w = nw;
                sc.cap_h = nh;
            }

            let stride = sc.cap_w as usize;
            let buf = std::slice::from_raw_parts_mut(sc.bits, stride * (sh2 as usize));
            for r_i in 0..(sh2 as usize) {
                let row_start = r_i * stride;
                buf[row_start..row_start + (sw2 as usize)].fill(0);
            }

            let fw = match weight {
                3 => FW_BOLD.0,
                2 => FW_SEMIBOLD.0,
                1 => FW_MEDIUM.0,
                _ => FW_NORMAL.0,
            };
            let hfont: HFONT = CreateFontW(
                -em2,
                0,
                0,
                0,
                fw as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_TT_PRECIS.0 as u32,
                0,
                ANTIALIASED_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                windows::core::PCWSTR(sc.font_wide.as_ptr()),
            );
            let old_font = SelectObject(sc.hdc, hfont);

            let mut wide: Vec<u16> = OsStr::new(text).encode_wide().collect();
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: sw2,
                bottom: sh2,
            };
            let aflag = match align {
                1 => DT_CENTER,
                2 => DT_RIGHT,
                _ => DT_LEFT,
            };
            let flags = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | aflag;
            let _ = DrawTextW(sc.hdc, &mut wide, &mut rc, flags);

            for row in 0..h {
                let dy = y + row;
                if dy < 0 || dy >= self.height {
                    continue;
                }
                let r0 = (row * 2) as usize * stride;
                let r1 = r0 + stride;
                let dst_row = (dy * self.width) as usize;
                for col in 0..w {
                    let dx = x + col;
                    if dx < 0 || dx >= self.width {
                        continue;
                    }
                    let c0 = (col * 2) as usize;
                    let ssum = (buf[r0 + c0] & 0xFF)
                        + (buf[r0 + c0 + 1] & 0xFF)
                        + (buf[r1 + c0] & 0xFF)
                        + (buf[r1 + c0 + 1] & 0xFF);
                    if ssum > 6 {
                        // Apple CoreText Retina stem-darkening curve: creamy, crisp macOS weight!
                        let raw_cov = (ssum as f32) * (1.0 / 1020.0);
                        let cov = raw_cov.powf(0.82);
                        let di = dst_row + dx as usize;
                        self.pixels[di] = blend_pixel(self.pixels[di], color, cov);
                    }
                }
            }

            let _ = SelectObject(sc.hdc, old_font);
            let _ = DeleteObject(hfont);
        });
    }

    pub fn present_alpha(&self, hwnd: HWND, win_x: i32, win_y: i32, master_alpha: u8) {
        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            if mem_dc.0.is_null() {
                return;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: self.width,
                    biHeight: -self.height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let hbmp = match CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) if !b.0.is_null() && !bits.is_null() => b,
                _ => {
                    let _ = DeleteDC(mem_dc);
                    return;
                }
            };
            std::ptr::copy_nonoverlapping(
                self.pixels.as_ptr(),
                bits as *mut u32,
                self.pixels.len(),
            );
            let old = SelectObject(mem_dc, hbmp);
            let pt_dst = POINT { x: win_x, y: win_y };
            let size = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: master_alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&pt_dst),
                Some(&size),
                mem_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = SelectObject(mem_dc, old);
            let _ = DeleteObject(hbmp);
            let _ = DeleteDC(mem_dc);
        }
    }

    pub fn present(&self, hwnd: HWND, win_x: i32, win_y: i32) {
        self.present_alpha(hwnd, win_x, win_y, 255);
    }
}
