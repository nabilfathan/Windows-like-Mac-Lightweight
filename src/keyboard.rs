use crate::appbar::{screen_height, screen_width};
use crate::backdrop::BackdropBuffer;
use crate::canvas::{Canvas, Rgba};
use crate::state::Config;
use crate::theme::Theme;
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_BACK, VK_LWIN, VK_RETURN, VK_SPACE, VK_TAB,
};

pub const KB_W: i32 = 720;
pub const KB_H: i32 = 248;

#[derive(Clone, Copy)]
struct KeyDef {
    label: &'static str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    kind: KeyKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    Char(char),
    Backspace,
    Tab,
    Shift,
    Enter,
    Space,
    Globe,
    Close,
}

pub struct VirtualKeyboardState {
    pub visible: bool,
    pub shift: bool,
    pub hovered: i32,
    pub pressed: i32,
    pub pressed_until: Option<Instant>,
    pub last_closed: Instant,
    pub backdrop: Option<BackdropBuffer>,
    pub cached: Option<(Canvas, i32, i32)>,
    keys: Vec<KeyDef>,
}

impl VirtualKeyboardState {
    pub fn new() -> Self {
        Self {
            visible: false,
            shift: false,
            hovered: -1,
            pressed: -1,
            pressed_until: None,
            last_closed: Instant::now() - std::time::Duration::from_secs(5),
            backdrop: None,
            cached: None,
            keys: build_layout(),
        }
    }

    pub fn bounds(&self) -> (i32, i32, i32, i32) {
        let sw = screen_width();
        let sh = screen_height();
        let x = (sw - KB_W) / 2;
        let y = sh - KB_H - 92;
        (x.clamp(8, sw - KB_W - 8), y.clamp(40, sh - KB_H - 64), KB_W, KB_H)
    }

    pub fn hit_test(&self, lx: i32, ly: i32) -> i32 {
        let fx = lx as f32;
        let fy = ly as f32;
        for (i, k) in self.keys.iter().enumerate() {
            if fx >= k.x && fx <= k.x + k.w && fy >= k.y && fy <= k.y + k.h {
                return i as i32;
            }
        }
        -1
    }

    pub fn press_key(&mut self, idx: i32, target_fg: HWND) -> Option<bool> {
        let k = *self.keys.get(idx as usize)?;
        self.pressed = idx;
        self.pressed_until = Some(Instant::now() + std::time::Duration::from_millis(120));
        self.cached = None;
        match k.kind {
            KeyKind::Close => return Some(true),
            KeyKind::Shift => {
                self.shift = !self.shift;
            }
            KeyKind::Globe => unsafe {
                keybd_event(VK_LWIN.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
                keybd_event(VK_SPACE.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
                keybd_event(VK_SPACE.0 as u8, 0, KEYEVENTF_KEYUP, 0);
                keybd_event(VK_LWIN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
            },
            KeyKind::Backspace => send_vk(target_fg, VK_BACK.0 as u8),
            KeyKind::Tab => send_vk(target_fg, VK_TAB.0 as u8),
            KeyKind::Enter => send_vk(target_fg, VK_RETURN.0 as u8),
            KeyKind::Space => send_vk(target_fg, VK_SPACE.0 as u8),
            KeyKind::Char(ch) => {
                let out = if self.shift {
                    ch.to_ascii_uppercase()
                } else {
                    ch
                };
                send_unicode_char(out);
                if self.shift {
                    self.shift = false;
                }
            }
        }
        Some(false)
    }

    pub fn clear_press_if_expired(&mut self) -> bool {
        if let Some(until) = self.pressed_until {
            if Instant::now() >= until {
                self.pressed = -1;
                self.pressed_until = None;
                self.cached = None;
                return true;
            }
        }
        false
    }

    pub fn render_canvas(&self, cfg: &Config, input_lang: &str) -> (Canvas, i32, i32) {
        let (wx, wy, w, h) = self.bounds();
        let theme = Theme::from_dark(cfg.dark_mode);
        let mut c = Canvas::new(w, h);
        c.clear(Rgba::new(0, 0, 0, 0));

        c.draw_liquid_glass_panel(
            2.0,
            2.0,
            (w - 4) as f32,
            (h - 4) as f32,
            22.0,
            wx,
            wy,
            self.backdrop.as_ref(),
            theme.glass_body,
            theme.glass_sheen,
            theme.glass_border,
            theme.glass_shadow,
            cfg.dark_mode,
        );

        // Header bar: active Input Language badge + hint
        c.fill_rounded_rect(18.0, 10.0, 46.0, 22.0, 7.0, Rgba::new(10, 132, 255, 86));
        c.draw_text(input_lang, 18, 10, 46, 22, 10, 3, 1, Rgba::rgb(255, 255, 255));
        c.draw_text(
            "Virtual Keyboard  ·  tap globe to switch layout",
            74,
            10,
            340,
            22,
            11,
            1,
            0,
            theme.text_secondary,
        );

        for (i, k) in self.keys.iter().enumerate() {
            let is_hov = self.hovered == i as i32;
            let is_prs = self.pressed == i as i32;
            let is_shift_on = matches!(k.kind, KeyKind::Shift) && self.shift;
            let inset = if is_prs { 1.8 } else { 0.0 };
            let kx = k.x + inset;
            let ky = k.y + inset;
            let kw = k.w - inset * 2.0;
            let kh = k.h - inset * 2.0;

            let fill = if is_prs || is_shift_on {
                theme.accent
            } else if matches!(k.kind, KeyKind::Close) && is_hov {
                theme.danger
            } else if is_hov {
                Rgba::new(255, 255, 255, if cfg.dark_mode { 52 } else { 155 })
            } else {
                Rgba::new(255, 255, 255, if cfg.dark_mode { 26 } else { 96 })
            };
            let rim = Rgba::new(255, 255, 255, if is_prs { 96 } else { 32 });
            c.fill_rounded_rect(kx, ky, kw, kh, 9.0, fill);
            c.stroke_rounded_rect(kx, ky, kw, kh, 9.0, 0.8, rim);

            let display = match k.kind {
                KeyKind::Char(ch) if self.shift => ch.to_ascii_uppercase().to_string(),
                _ => k.label.to_string(),
            };
            let fg = if is_prs || is_shift_on || !cfg.dark_mode {
                Rgba::rgb(255, 255, 255)
            } else {
                theme.text_primary
            };
            let fs = if matches!(k.kind, KeyKind::Char(_)) { 13 } else { 11 };
            c.draw_text(&display, kx.round() as i32, ky.round() as i32, kw.round() as i32, kh.round() as i32, fs, 2, 1, fg);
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
            22.0,
        )]
    }

    pub fn present_frame(&self, hwnd: HWND, cfg: &Config, input_lang: &str, t: f32) {
        let tc = t.clamp(0.0, 1.0);
        let alpha = (tc * 255.0).round() as u8;
        let slide = ((1.0 - tc) * 18.0).round() as i32;
        if let Some((ref c, wx, wy)) = self.cached {
            c.present_alpha(hwnd, wx, wy + slide, alpha);
        } else {
            let (c, wx, wy) = self.render_canvas(cfg, input_lang);
            c.present_alpha(hwnd, wx, wy + slide, alpha);
        }
    }
}

fn build_layout() -> Vec<KeyDef> {
    let mut keys = Vec::new();
    // Close pill in header
    keys.push(KeyDef {
        label: "×",
        x: (KB_W - 44) as f32,
        y: 9.0,
        w: 28.0,
        h: 24.0,
        kind: KeyKind::Close,
    });

    let pad = 16.0f32;
    let gap = 6.0f32;
    let kh = 36.0f32;
    let usable = KB_W as f32 - pad * 2.0;

    // Row 0: numbers + Backspace
    let r0_y = 42.0;
    let r0_chars: [char; 10] = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0'];
    let kw0 = (usable - gap * 10.0 - 74.0) / 10.0;
    let mut x = pad;
    for ch in r0_chars {
        let lbl = match ch {
            '1' => "1", '2' => "2", '3' => "3", '4' => "4", '5' => "5",
            '6' => "6", '7' => "7", '8' => "8", '9' => "9", _ => "0",
        };
        keys.push(KeyDef { label: lbl, x, y: r0_y, w: kw0, h: kh, kind: KeyKind::Char(ch) });
        x += kw0 + gap;
    }
    keys.push(KeyDef { label: "⌫", x, y: r0_y, w: (KB_W as f32 - pad) - x, h: kh, kind: KeyKind::Backspace });

    // Row 1: Tab + QWERTY
    let r1_y = r0_y + kh + gap;
    let r1: [(&str, char); 10] = [
        ("q", 'q'), ("w", 'w'), ("e", 'e'), ("r", 'r'), ("t", 't'),
        ("y", 'y'), ("u", 'u'), ("i", 'i'), ("o", 'o'), ("p", 'p'),
    ];
    x = pad;
    keys.push(KeyDef { label: "Tab", x, y: r1_y, w: 58.0, h: kh, kind: KeyKind::Tab });
    x += 58.0 + gap;
    let kw1 = (usable - 58.0 - gap * 10.0) / 10.0;
    for (lbl, ch) in r1 {
        keys.push(KeyDef { label: lbl, x, y: r1_y, w: kw1, h: kh, kind: KeyKind::Char(ch) });
        x += kw1 + gap;
    }

    // Row 2: ASDF + Enter
    let r2_y = r1_y + kh + gap;
    let r2: [(&str, char); 9] = [
        ("a", 'a'), ("s", 's'), ("d", 'd'), ("f", 'f'), ("g", 'g'),
        ("h", 'h'), ("j", 'j'), ("k", 'k'), ("l", 'l'),
    ];
    x = pad + 20.0;
    let kw2 = (usable - 20.0 - 88.0 - gap * 9.0) / 9.0;
    for (lbl, ch) in r2 {
        keys.push(KeyDef { label: lbl, x, y: r2_y, w: kw2, h: kh, kind: KeyKind::Char(ch) });
        x += kw2 + gap;
    }
    keys.push(KeyDef { label: "Return", x, y: r2_y, w: (KB_W as f32 - pad) - x, h: kh, kind: KeyKind::Enter });

    // Row 3: Shift + ZXCV + , .
    let r3_y = r2_y + kh + gap;
    let r3: [(&str, char); 9] = [
        ("z", 'z'), ("x", 'x'), ("c", 'c'), ("v", 'v'), ("b", 'b'),
        ("n", 'n'), ("m", 'm'), (",", ','), (".", '.'),
    ];
    x = pad;
    keys.push(KeyDef { label: "⇧ Shift", x, y: r3_y, w: 86.0, h: kh, kind: KeyKind::Shift });
    x += 86.0 + gap;
    let kw3 = (usable - 86.0 - gap * 9.0) / 9.0;
    for (lbl, ch) in r3 {
        keys.push(KeyDef { label: lbl, x, y: r3_y, w: kw3, h: kh, kind: KeyKind::Char(ch) });
        x += kw3 + gap;
    }

    // Row 4: Globe + Space + ? /
    let r4_y = r3_y + kh + gap;
    x = pad;
    keys.push(KeyDef { label: "🌐", x, y: r4_y, w: 58.0, h: kh, kind: KeyKind::Globe });
    x += 58.0 + gap;
    let space_w = usable - 58.0 - 118.0 - gap * 3.0;
    keys.push(KeyDef { label: "Space", x, y: r4_y, w: space_w, h: kh, kind: KeyKind::Space });
    x += space_w + gap;
    keys.push(KeyDef { label: "/", x, y: r4_y, w: 56.0, h: kh, kind: KeyKind::Char('/') });
    x += 56.0 + gap;
    keys.push(KeyDef { label: "-", x, y: r4_y, w: (KB_W as f32 - pad) - x, h: kh, kind: KeyKind::Char('-') });

    keys
}

fn send_vk(_target: HWND, vk: u8) {
    unsafe {
        keybd_event(vk, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
    }
}

fn send_unicode_char(ch: char) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_UNICODE,
    };
    let code = ch as u16;
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: Default::default(),
                    wScan: code,
                    dwFlags: KEYEVENTF_UNICODE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: Default::default(),
                    wScan: code,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}
