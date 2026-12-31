use crate::canvas::{Canvas, Rgba};
use crate::lan_share::LanShareStatus;
use crate::state::Config;
use crate::theme::{tabular_pct, tabular_time, TOKENS};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::SystemInformation::GetLocalTime;

pub const NOTCH_COLLAPSED_W: f32 = 180.0;
pub const NOTCH_COLLAPSED_H: f32 = 28.0;
pub const NOTCH_EXPANDED_W: f32 = 576.0;
pub const NOTCH_EXPANDED_H: f32 = 162.0;

pub const NOTCH_WIN_PAD_X: i32 = 22;
pub const NOTCH_WIN_PAD_B: i32 = 12;
/// Fixed Notch surface dimensions anchored strictly to screen center so morphing
/// NEVER resizes or shifts `win_x` sideways (0px horizontal jitter, zero flicker!).
pub const NOTCH_FIXED_WIN_W: i32 = (NOTCH_EXPANDED_W as i32) + NOTCH_WIN_PAD_X * 2;
pub const NOTCH_FIXED_WIN_H: i32 = (NOTCH_EXPANDED_H as i32) + NOTCH_WIN_PAD_B;

const CF_UNICODETEXT_ID: u32 = 13;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NotchTab {
    Media,
    Notifs,
    Drop,
    Utils,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NotchHit {
    None,
    CollapsedBody,
    TabMedia,
    TabNotifs,
    TabDrop,
    TabUtils,
    SettingsGear,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaArt,
    CalendarArea,
    NotifDismiss0,
    NotifDismiss1,
    NotifClearAll,
    NotifOpenCenter,
    NotifPrivacySettings,
    DropCopyUrl,
    DropOpenFolder,
    DropNearbyShare,
    UtilTimerToggle,
    UtilStopwatchToggle,
    UtilStopwatchReset,
    UtilClipboardHistory,
}

#[derive(Clone)]
pub struct WinNotifItem {
    pub id: u32,
    pub app: String,
    pub text: String,
    pub count: u32,
    pub from_os: bool,
}

#[derive(Clone)]
pub struct NotifFeed {
    pub access_note: Option<String>,
    pub items: Vec<WinNotifItem>,
}

impl Default for NotifFeed {
    fn default() -> Self {
        Self {
            access_note: None,
            items: Vec::new(),
        }
    }
}

/// Query official WinRT `UserNotificationListener` toast history; reports honest OS restriction if denied.
pub fn query_windows_notifications(local_events: &[String]) -> NotifFeed {
    let mut feed = NotifFeed::default();

    let os_result: Option<(Option<String>, Vec<WinNotifItem>)> = (|| {
        let listener = UserNotificationListener::Current().ok()?;
        let status = listener.GetAccessStatus().ok()?;
        if status != UserNotificationListenerAccessStatus::Allowed {
            let note = "OS Toast History requires Notification Access (Privacy Settings) or Win+N.".to_string();
            return Some((Some(note), Vec::new()));
        }
        let vec = listener
            .GetNotificationsAsync(NotificationKinds::Toast)
            .ok()?
            .get()
            .ok()?;
        let mut out = Vec::new();
        let count = vec.Size().unwrap_or(0).min(4);
        for idx in 0..count {
            if let Ok(un) = vec.GetAt(idx) {
                let id = un.Id().unwrap_or(0);
                let app = un
                    .AppInfo()
                    .ok()
                    .and_then(|ai| ai.DisplayInfo().ok())
                    .and_then(|di| di.DisplayName().ok())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "Windows".to_string());
                let mut summary = String::new();
                if let Ok(notif) = un.Notification() {
                    if let Ok(vis) = notif.Visual() {
                        if let Ok(binding) =
                            vis.GetBinding(&KnownNotificationBindings::ToastGeneric().unwrap_or_default())
                        {
                            if let Ok(els) = binding.GetTextElements() {
                                let n_el = els.Size().unwrap_or(0).min(2);
                                for j in 0..n_el {
                                    if let Ok(el) = els.GetAt(j) {
                                        if let Ok(t) = el.Text() {
                                            let ts: String = t
                                                .to_string()
                                                .chars()
                                                .filter(|&ch| {
                                                    ch.is_ascii()
                                                        || ('\u{00C0}'..='\u{024F}').contains(&ch)
                                                        || matches!(
                                                            ch,
                                                            '·' | '—' | '–' | '•' | '…' | '’' | '‘' | '“' | '”'
                                                        )
                                                })
                                                .collect::<String>()
                                                .split_whitespace()
                                                .collect::<Vec<_>>()
                                                .join(" ");
                                            if !ts.is_empty() {
                                                if !summary.is_empty() {
                                                    summary.push_str(" · ");
                                                }
                                                summary.push_str(&ts);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if !summary.is_empty() {
                    if let Some(dup) = out.iter_mut().find(|x: &&mut WinNotifItem| {
                        x.app.eq_ignore_ascii_case(&app) && x.text.eq_ignore_ascii_case(&summary)
                    }) {
                        dup.count += 1;
                    } else {
                        out.push(WinNotifItem {
                            id,
                            app,
                            text: summary,
                            count: 1,
                            from_os: true,
                        });
                    }
                }
            }
        }
        Some((None, out))
    })();

    if let Some((note, mut items)) = os_result {
        feed.access_note = note;
        for ev in local_events.iter().rev().take(3) {
            items.push(WinNotifItem {
                id: 0,
                app: "MacyShell".to_string(),
                text: ev.clone(),
                count: 1,
                from_os: false,
            });
        }
        feed.items = items;
    } else {
        feed.access_note =
            Some("Unpackaged Win32 mode: click Action Center (Win+N) for system toasts.".to_string());
        for ev in local_events.iter().rev().take(3) {
            feed.items.push(WinNotifItem {
                id: 0,
                app: "MacyShell".to_string(),
                text: ev.clone(),
                count: 1,
                from_os: false,
            });
        }
    }
    feed
}

pub fn dismiss_os_notification(id: u32) {
    if id == 0 {
        return;
    }
    if let Ok(listener) = UserNotificationListener::Current() {
        let _ = listener.RemoveNotification(id);
    }
}

/// Dismiss all active Windows OS toast notifications via official WinRT UserNotificationListener.
pub fn dismiss_all_os_notifications() {
    if let Ok(listener) = UserNotificationListener::Current() {
        if let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) {
            if let Ok(vec) = op.get() {
                let n = vec.Size().unwrap_or(0);
                for i in 0..n {
                    if let Ok(un) = vec.GetAt(i) {
                        if let Ok(id) = un.Id() {
                            let _ = listener.RemoveNotification(id);
                        }
                    }
                }
            }
        }
    }
}

/// Read live plain-text preview from Windows Clipboard safely.
pub fn peek_clipboard_text() -> String {
    unsafe {
        if OpenClipboard(None).is_err() {
            return "Clipboard busy".to_string();
        }
        let mut preview = "Clipboard empty (or non-text item)".to_string();
        if let Ok(hdata) = GetClipboardData(CF_UNICODETEXT_ID) {
            if !hdata.0.is_null() {
                let hglob = HGLOBAL(hdata.0);
                let ptr = GlobalLock(hglob) as *const u16;
                if !ptr.is_null() {
                    let mut len = 0usize;
                    while len < 160 && *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let raw = OsString::from_wide(std::slice::from_raw_parts(ptr, len))
                        .to_string_lossy()
                        .into_owned();
                    let one_line: String = raw
                        .lines()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !one_line.is_empty() {
                        preview = one_line.chars().take(54).collect();
                    }
                    let _ = GlobalUnlock(hglob);
                }
            }
        }
        let _ = CloseClipboard();
        preview
    }
}

pub fn copy_text_to_clipboard(text: &str) {
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let wide: Vec<u16> = OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let byte_len = wide.len() * 2;
        if let Ok(hglob) = GlobalAlloc(GMEM_MOVEABLE, byte_len) {
            let dst = GlobalLock(hglob) as *mut u16;
            if !dst.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                let _ = GlobalUnlock(hglob);
                let _ = SetClipboardData(CF_UNICODETEXT_ID, HANDLE(hglob.0));
            }
        }
        let _ = CloseClipboard();
    }
}

#[derive(Clone, Copy)]
pub struct Spring {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub const fn new(initial: f32, omega: f32, zeta: f32) -> Self {
        Self {
            pos: initial,
            vel: 0.0,
            target: initial,
            omega,
            zeta,
        }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.001, 0.032);
        let h = dt * 0.5;
        for _ in 0..2 {
            let force = -self.omega * self.omega * (self.pos - self.target)
                - 2.0 * self.zeta * self.omega * self.vel;
            self.vel += force * h;
            self.pos += self.vel * h;
        }
        if (self.pos - self.target).abs() < 0.0015 && self.vel.abs() < 0.008 {
            self.pos = self.target;
            self.vel = 0.0;
            false
        } else {
            true
        }
    }
}

struct DayCell {
    wday_letter: &'static str,
    day_num: u32,
    offset: i32,
}

fn days_in_month(year: u16, month: u16) -> i32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let y = year as i32;
            if (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn current_week_strip() -> (&'static str, Vec<DayCell>) {
    let st = unsafe { GetLocalTime() };
    let month_name = match st.wMonth {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    };
    let dim = days_in_month(st.wYear, st.wMonth);
    let prev_m = if st.wMonth == 1 { 12 } else { st.wMonth - 1 };
    let prev_y = if st.wMonth == 1 { st.wYear - 1 } else { st.wYear };
    let prev_dim = days_in_month(prev_y, prev_m);

    let mut cells = Vec::with_capacity(7);
    for off in -3i32..=3i32 {
        let raw_d = st.wDay as i32 + off;
        let day_num = if raw_d < 1 {
            (prev_dim + raw_d) as u32
        } else if raw_d > dim {
            (raw_d - dim) as u32
        } else {
            raw_d as u32
        };
        let dow = ((st.wDayOfWeek as i32 + off).rem_euclid(7)) as u16;
        let wday_letter = match dow {
            0 => "SUN",
            1 => "MON",
            2 => "TUE",
            3 => "WED",
            4 => "THU",
            5 => "FRI",
            _ => "SAT",
        };
        cells.push(DayCell {
            wday_letter,
            day_num,
            offset: off,
        });
    }
    (month_name, cells)
}

/// Apple Dynamic Island-style phase-shifted liquid morph curves:
/// Width expands slightly faster (spreading horizontally out of the Notch),
/// while Height pours smoothly downward with subtle spring elasticity!
pub fn notch_body_dims(t: f32) -> (f32, f32) {
    let tc = t.clamp(0.0, 1.10);
    let t01 = t.clamp(0.0, 1.0);
    let w_ease = if tc <= 1.0 {
        1.0 - (1.0 - t01).powf(2.4)
    } else {
        1.0 + (tc - 1.0) * 0.65
    };
    let h_ease = if tc <= 1.0 {
        t01 * t01 * (3.0 - 2.0 * t01)
    } else {
        tc
    };
    let w = NOTCH_COLLAPSED_W + (NOTCH_EXPANDED_W - NOTCH_COLLAPSED_W) * w_ease;
    let h = NOTCH_COLLAPSED_H + (NOTCH_EXPANDED_H - NOTCH_COLLAPSED_H) * h_ease;
    (w.max(120.0), h.max(24.0))
}

pub struct NotchRenderCtx<'a> {
    pub t: f32,
    pub tab: NotchTab,
    pub hovered: NotchHit,
    pub media_title: &'a str,
    pub media_artist: &'a str,
    pub media_playing: bool,
    pub media_progress: f32,
    pub media_pos_label: &'a str,
    pub media_dur_label: &'a str,
    pub album_art: Option<&'a Canvas>,
    pub notifs: &'a NotifFeed,
    pub lan: &'a LanShareStatus,
    pub qr_sprite: &'a Canvas,
    pub timer_label: Option<&'a str>,
    pub stopwatch_secs: u64,
    pub stopwatch_running: bool,
    pub clipboard_peek: &'a str,
    pub mic_active: bool,
    pub cam_active: bool,
    pub rec_active: bool,
    pub notif_alert: Option<&'a str>,
    pub battery_pct: u8,
    pub ram_pct: u32,
    pub eq_phase: f32,
    pub media_fade: f32,
    pub cfg: &'a Config,
}

pub fn render_notch_window(
    hwnd: HWND,
    screen_w: i32,
    ctx: &NotchRenderCtx,
    c: &mut Canvas,
) {
    let (body_w, body_h) = notch_body_dims(ctx.t);
    let win_w = NOTCH_FIXED_WIN_W;
    let win_x = (screen_w - win_w) / 2;

    c.clear(Rgba::new(0, 0, 0, 0));

    let cx = win_w as f32 * 0.5;
    let left_edge = cx - body_w * 0.5;
    let right_edge = cx + body_w * 0.5;
    c.draw_morphing_notch(cx, body_w, body_h, ctx.t.clamp(0.0, 1.0));

    // Smooth crossfade opacity for collapsed indicators (ZERO dead gap / hard pop!)
    let col_fade = (1.0 - (ctx.t / 0.30)).clamp(0.0, 1.0);
    if col_fade > 0.02 {
        let mid_y = 14.0f32;
        let ca = (col_fade * 255.0).round() as u8;
        if ctx.rec_active {
            let pulse = ((ctx.eq_phase * 1.4).sin() * 0.5 + 0.5).clamp(0.35, 1.0);
            c.fill_circle(left_edge + 16.0, mid_y, 3.8, Rgba::new(255, 69, 58, (pulse * col_fade * 255.0) as u8));
            c.draw_text("REC", left_edge as i32 + 23, 5, 34, 18, 9, 3, 0, Rgba::new(255, 108, 98, ca));
        } else if let Some(tl) = ctx.timer_label {
            c.fill_circle(left_edge + 16.0, mid_y, 3.2, Rgba::new(255, 159, 10, ca));
            c.draw_text(tl, right_edge as i32 - 58, 5, 48, 18, 10, 2, 2, Rgba::new(255, 179, 64, ca));
        } else if ctx.stopwatch_running {
            let sw_s = tabular_time(ctx.stopwatch_secs / 60, ctx.stopwatch_secs % 60);
            c.fill_circle(left_edge + 16.0, mid_y, 3.2, Rgba::new(10, 132, 255, ca));
            c.draw_text(&sw_s, right_edge as i32 - 58, 5, 48, 18, 10, 2, 2, Rgba::new(102, 184, 255, ca));
        } else if ctx.lan.active_transfer.is_some() {
            c.fill_circle(left_edge + 15.0, mid_y, 3.4, Rgba::new(10, 132, 255, ca));
            let pw = (32.0 * ctx.lan.progress.clamp(0.15, 1.0)).max(6.0);
            c.fill_rounded_rect(right_edge - 44.0, 12.2, 32.0, 3.6, 1.8, Rgba::new(255, 255, 255, (40.0 * col_fade) as u8));
            c.fill_rounded_rect(right_edge - 44.0, 12.2, pw, 3.6, 1.8, Rgba::new(10, 132, 255, ca));
        } else if let Some(alert) = ctx.notif_alert {
            c.fill_circle(left_edge + 15.0, mid_y, 3.3, Rgba::new(48, 209, 88, ca));
            let short: String = alert.chars().take(16).collect();
            c.draw_text(&short, left_edge as i32 + 23, 5, (body_w as i32 - 36).max(60), 18, 10, 2, 0, Rgba::new(248, 250, 255, ca));
        } else if ctx.media_fade > 0.02 {
            let mf = (ctx.media_fade * col_fade).clamp(0.0, 1.0);
            let mfa = (mf * 255.0).round() as u8;
            if let Some(art) = ctx.album_art {
                if mf > 0.35 {
                    c.blit_scaled_rounded(art, left_edge + 12.0, 6.0, 16.0, 16.0, 4.0);
                }
                c.stroke_rounded_rect(
                    left_edge + 12.0,
                    6.0,
                    16.0,
                    16.0,
                    4.0,
                    0.7,
                    Rgba::new(255, 255, 255, (64.0 * mf) as u8),
                );
            }
            let eq_x = right_edge - 30.0;
            // Silky 4-bar Apple Music harmonic equalizer (30 FPS smooth wave!)
            for b in 0..4 {
                let bf = b as f32;
                let s1 = (ctx.eq_phase * (1.05 + bf * 0.14) + bf * 1.35).sin() * 0.5 + 0.5;
                let s2 = (ctx.eq_phase * (1.72 - bf * 0.11) + bf * 2.4).cos() * 0.5 + 0.5;
                let h = 3.5 + (s1 * 0.62 + s2 * 0.38) * 10.5 * (0.72 + 0.28 * (bf - 1.5).abs());
                let bx = eq_x + bf * 4.2;
                let by = 14.0 - h * 0.5;
                let col = match b {
                    0 => Rgba::new(92, 178, 255, mfa),
                    1 => Rgba::new(152, 214, 255, mfa),
                    2 => Rgba::new(112, 194, 255, mfa),
                    _ => Rgba::new(72, 156, 255, mfa),
                };
                c.fill_rounded_rect(bx, by, 2.4, h, 1.2, col);
            }
        }

        // Always show live Mic (amber) / Cam (green) privacy dots on the collapsed Notch when active
        if ctx.cam_active {
            c.fill_circle(cx + if ctx.rec_active { 12.0 } else { 4.0 }, 13.5, 2.9, Rgba::new(48, 209, 88, ca));
        }
        if ctx.mic_active {
            let off = if ctx.cam_active { 13.0 } else { 4.0 } + if ctx.rec_active { 8.0 } else { 0.0 };
            c.fill_circle(cx + off, 13.5, 2.9, Rgba::new(255, 159, 10, ca));
        }
    }

    // Smooth overlapping crossfade into expanded Notch contents (NO dead blank snap gap!)
    if ctx.t > 0.16 {
        let content_t = ((ctx.t - 0.16) / 0.62).clamp(0.0, 1.0);
        let alpha = (content_t * 255.0).round() as u8;
        let left = (cx - body_w * 0.5).round() as i32;
        let right = (cx + body_w * 0.5).round() as i32;

        let white = Rgba::new(250, 250, 252, alpha);
        let muted = Rgba::new(156, 160, 174, alpha);
        let dim = Rgba::new(104, 108, 120, alpha);
        let blue = Rgba::new(10, 132, 255, alpha);
        let card_hov = Rgba::new(255, 255, 255, (34.0 * content_t) as u8);
        let card_rim = Rgba::new(255, 255, 255, (30.0 * content_t) as u8);

        // --- Header Tabs: [Media] [Notifs] [Drop] [Utils] ... [Lens] ... [Gear] ---
        let tabs = [
            (NotchTab::Media, NotchHit::TabMedia, "Media", left + 14, 54),
            (NotchTab::Notifs, NotchHit::TabNotifs, "Notifs", left + 72, 54),
            (NotchTab::Drop, NotchHit::TabDrop, "Drop", left + 130, 50),
            (NotchTab::Utils, NotchHit::TabUtils, "Utils", left + 184, 50),
        ];
        for (tk, thit, label, tx, tw) in tabs {
            let active = ctx.tab == tk;
            let bg = if active {
                Rgba::new(255, 255, 255, (32.0 * content_t) as u8)
            } else if ctx.hovered == thit {
                Rgba::new(255, 255, 255, (16.0 * content_t) as u8)
            } else {
                Rgba::new(0, 0, 0, 0)
            };
            if bg.a > 0 {
                c.fill_rounded_rect(tx as f32, 7.0, tw as f32, 22.0, 11.0, bg);
            }
            c.draw_text(
                label,
                tx,
                7,
                tw,
                22,
                11,
                if active { 3 } else { 1 },
                1,
                if active { white } else { muted },
            );
            if tk == NotchTab::Notifs && !ctx.notifs.items.is_empty() {
                c.fill_circle((tx + tw - 7) as f32, 13.0, 2.5, blue);
            }
        }

        // Right status readout + Settings Gear
        let status_mini = tabular_pct(ctx.battery_pct as u32);
        c.draw_text(&status_mini, right - 74, 7, 38, 22, 10, 2, 2, muted);
        let gear_cx = (right - 22) as f32;
        if ctx.hovered == NotchHit::SettingsGear {
            c.fill_circle(gear_cx, 18.0, 11.0, card_hov);
        }
        c.draw_gear_icon(
            gear_cx,
            18.0,
            6.2,
            if ctx.hovered == NotchHit::SettingsGear { white } else { muted },
        );

        // --- Body Content (y = 38..148) ---
        match ctx.tab {
            NotchTab::Media => {
                let art_x = (left + 18) as f32;
                let art_y = 44.0;
                if let Some(art) = ctx.album_art {
                    // Genuine decoded SMTC Album Art thumbnail clipped with clean rounded border!
                    c.blit_scaled_rounded(art, art_x, art_y, 76.0, 76.0, 12.0);
                    c.stroke_rounded_rect(art_x, art_y, 76.0, 76.0, 12.0, 1.2, card_rim);
                } else {
                    c.fill_rounded_rect_grad(
                        art_x,
                        art_y,
                        76.0,
                        76.0,
                        14.0,
                        Rgba::new(52, 56, 68, alpha),
                        Rgba::new(26, 28, 34, alpha),
                    );
                    c.stroke_rounded_rect(art_x, art_y, 76.0, 76.0, 14.0, 1.0, card_rim);
                    // Clean musical eighth-note silhouette (no fake branded badge)
                    c.fill_circle(art_x + 30.0, art_y + 47.0, 4.5, muted);
                    c.fill_circle(art_x + 46.0, art_y + 44.0, 4.5, muted);
                    c.draw_line(art_x + 33.5, art_y + 47.0, art_x + 33.5, art_y + 26.0, 2.0, muted);
                    c.draw_line(art_x + 49.5, art_y + 44.0, art_x + 49.5, art_y + 23.0, 2.0, muted);
                    c.draw_line(art_x + 33.5, art_y + 26.0, art_x + 49.5, art_y + 23.0, 3.0, muted);
                }

                let tx = left + 106;
                let tw = 194;
                let title_disp = if ctx.media_title.is_empty() {
                    "Not Playing"
                } else {
                    ctx.media_title
                };
                let artist_disp = if ctx.media_artist.is_empty() {
                    "Play audio in any app"
                } else {
                    ctx.media_artist
                };
                c.draw_text(title_disp, tx, 42, tw, 18, 13, 3, 0, white);
                c.draw_text(artist_disp, tx, 60, tw, 15, 11, 0, 0, muted);

                // Live SMTC Timeline Progress Bar + tabular timestamps
                let bar_y = 83.0;
                let bar_w = 132.0;
                c.fill_rounded_rect(tx as f32, bar_y, bar_w, 3.6, 1.8, Rgba::new(255, 255, 255, (38.0 * content_t) as u8));
                let fill_w = (bar_w * ctx.media_progress.clamp(0.0, 1.0)).max(2.0);
                c.fill_rounded_rect(tx as f32, bar_y, fill_w, 3.6, 1.8, blue);
                let time_lbl = format!("{}/{}", ctx.media_pos_label, ctx.media_dur_label);
                c.draw_text(&time_lbl, tx + 136, 77, 68, 14, 9, 1, 2, muted);

                // Transport buttons
                let cy_m = 109.0;
                let px0 = (tx + 8) as f32;
                let p_col = if ctx.hovered == NotchHit::MediaPrev { white } else { muted };
                c.fill_triangle(px0, cy_m, px0 + 6.5, cy_m - 4.5, px0 + 6.5, cy_m + 4.5, p_col);
                c.fill_triangle(px0 + 6.5, cy_m, px0 + 13.0, cy_m - 4.5, px0 + 13.0, cy_m + 4.5, p_col);

                let play_x = (tx + 44) as f32;
                if ctx.hovered == NotchHit::MediaPlayPause {
                    c.fill_circle(play_x + 4.8, cy_m, 12.0, card_hov);
                }
                if ctx.media_playing {
                    c.fill_rounded_rect(play_x, cy_m - 6.0, 3.4, 12.0, 1.2, white);
                    c.fill_rounded_rect(play_x + 6.0, cy_m - 6.0, 3.4, 12.0, 1.2, white);
                } else {
                    c.fill_triangle(play_x, cy_m - 6.5, play_x, cy_m + 6.5, play_x + 11.0, cy_m, white);
                }

                let nx0 = (tx + 80) as f32;
                let n_col = if ctx.hovered == NotchHit::MediaNext { white } else { muted };
                c.fill_triangle(nx0 + 6.5, cy_m, nx0, cy_m - 4.5, nx0, cy_m + 4.5, n_col);
                c.fill_triangle(nx0 + 13.0, cy_m, nx0 + 6.5, cy_m - 4.5, nx0 + 6.5, cy_m + 4.5, n_col);

                // Vertical divider + 7-Day Week Calendar
                c.fill_rect(left + 314, 44, 1, 78, Rgba::new(255, 255, 255, (22.0 * content_t) as u8));
                let (month_str, week) = current_week_strip();
                let cal_x = left + 328;
                c.draw_text(month_str, cal_x, 44, 44, 22, 16, 3, 0, white);
                let strip_x = cal_x + 48;
                let cell_w = 25;
                for (i, cell) in week.iter().enumerate() {
                    let dx = strip_x + i as i32 * cell_w;
                    let is_today = cell.offset == 0;
                    let hdr = if is_today {
                        cell.wday_letter
                    } else {
                        &cell.wday_letter[..1]
                    };
                    c.draw_text(
                        hdr,
                        dx - 2,
                        44,
                        cell_w + 4,
                        13,
                        8,
                        if is_today { 3 } else { 1 },
                        1,
                        if is_today { white } else if cell.offset < 0 { dim } else { muted },
                    );
                    let num_str = format!("{:02}", cell.day_num);
                    c.draw_text(
                        &num_str,
                        dx - 2,
                        58,
                        cell_w + 4,
                        18,
                        12,
                        if is_today { 3 } else { 2 },
                        1,
                        if is_today { blue } else if cell.offset < 0 { dim } else { white },
                    );
                }
                let cal_footer = if let Some(tl) = ctx.timer_label {
                    format!("Timer  •  {} remaining", tl)
                } else {
                    "Click to open Windows Calendar".to_string()
                };
                c.draw_text(
                    &cal_footer,
                    cal_x,
                    96,
                    224,
                    18,
                    10,
                    1,
                    0,
                    if ctx.timer_label.is_some() { blue } else { muted },
                );
            }
            NotchTab::Notifs => {
                let nx = left + 18;
                let nw = (right - left) - 36;
                let surface = Rgba::new(255, 255, 255, (15.0 * content_t) as u8);
                let surface_hi = Rgba::new(255, 255, 255, (28.0 * content_t) as u8);
                let top_hl = Rgba::new(255, 255, 255, (34.0 * content_t) as u8);

                c.draw_text("Notifications", nx + 2, 38, 160, 22, 12, 3, 0, white);
                if !ctx.notifs.items.is_empty() {
                    let clr_bg = if ctx.hovered == NotchHit::NotifClearAll {
                        Rgba::new(255, 69, 58, (195.0 * content_t) as u8)
                    } else {
                        surface
                    };
                    c.fill_rounded_rect((right - 170) as f32, 39.0, 68.0, 21.0, 10.5, clr_bg);
                    c.draw_text("Clear All", right - 170, 39, 68, 21, 10, 2, 1, white);
                } else if ctx.notifs.access_note.is_some() {
                    let p_bg = if ctx.hovered == NotchHit::NotifPrivacySettings { surface_hi } else { surface };
                    c.fill_rounded_rect((right - 170) as f32, 39.0, 68.0, 21.0, 10.5, p_bg);
                    c.draw_text("Access", right - 170, 39, 68, 21, 10, 2, 1, muted);
                }
                let ac_bg = if ctx.hovered == NotchHit::NotifOpenCenter { blue } else { surface };
                c.fill_rounded_rect((right - 96) as f32, 39.0, 78.0, 21.0, 10.5, ac_bg);
                c.draw_text("Open All", right - 96, 39, 78, 21, 10, 2, 1, white);

                if ctx.notifs.items.is_empty() {
                    c.fill_rounded_rect(nx as f32, 68.0, nw as f32, 72.0, 16.0, surface);
                    c.draw_line((nx + 16) as f32, 68.5, (nx + nw - 16) as f32, 68.5, 0.8, top_hl);
                    c.draw_text("No Notifications", nx, 86, nw, 20, 12, 2, 1, white);
                    c.draw_text("You're all caught up.", nx, 106, nw, 16, 10, 0, 1, muted);
                } else {
                    for (idx, item) in ctx.notifs.items.iter().take(2).enumerate() {
                        let single = ctx.notifs.items.len() == 1;
                        let ry = 67 + idx as i32 * 41;
                        let rh = if single { 68 } else { 37 };
                        c.fill_rounded_rect(nx as f32, ry as f32, nw as f32, rh as f32, 13.0, surface);
                        c.draw_line((nx + 13) as f32, ry as f32 + 0.6, (nx + nw - 13) as f32, ry as f32 + 0.6, 0.8, top_hl);

                        // Apple-style colored app initial squircle badge
                        let alow = item.app.to_ascii_lowercase();
                        let bcol = if alow.contains("nvidia") {
                            Rgba::new(118, 185, 0, alpha)
                        } else if alow.contains("whatsapp") {
                            Rgba::new(37, 211, 102, alpha)
                        } else if alow.contains("discord") {
                            Rgba::new(88, 101, 242, alpha)
                        } else if alow.contains("macy") {
                            blue
                        } else {
                            Rgba::new(94, 92, 230, alpha)
                        };
                        let bs = if single { 32.0 } else { 25.0 };
                        let by = ry as f32 + (rh as f32 - bs) * 0.5;
                        c.fill_rounded_rect((nx + 10) as f32, by, bs, bs, bs * 0.28, bcol);
                        let init = item
                            .app
                            .chars()
                            .find(|ch| ch.is_alphanumeric())
                            .unwrap_or('N')
                            .to_ascii_uppercase()
                            .to_string();
                        c.draw_text(&init, nx + 10, by.round() as i32, bs as i32, bs as i32, if single { 14 } else { 11 }, 3, 1, white);

                        let tx = nx + if single { 52 } else { 44 };
                        if single {
                            let hdr = if item.count > 1 {
                                format!("{}   ·   {} alerts", item.app, item.count)
                            } else {
                                item.app.clone()
                            };
                            c.draw_text(&hdr, tx, ry + 13, nw - 108, 16, 11, 3, 0, white);
                            c.draw_text(&item.text, tx, ry + 32, nw - 108, 20, 12, 0, 0, muted);
                        } else {
                            let hdr = if item.count > 1 {
                                format!("{} ({})", item.app, item.count)
                            } else {
                                item.app.clone()
                            };
                            c.draw_text(&hdr, tx, ry + 4, nw - 94, 14, 9, 3, 0, muted);
                            c.draw_text(&item.text, tx, ry + 17, nw - 94, 16, 11, 1, 0, white);
                        }
                        if item.from_os {
                            let d_hit = if idx == 0 {
                                NotchHit::NotifDismiss0
                            } else {
                                NotchHit::NotifDismiss1
                            };
                            let d_bg = if ctx.hovered == d_hit {
                                surface_hi
                            } else {
                                Rgba::new(255, 255, 255, (14.0 * content_t) as u8)
                            };
                            let dy_c = ry as f32 + rh as f32 * 0.5;
                            c.fill_circle((right - 34) as f32, dy_c, 10.0, d_bg);
                            c.draw_text("×", right - 44, (dy_c - 10.0).round() as i32, 20, 20, 12, 1, 1, muted);
                        }
                    }
                }
            }
            NotchTab::Drop => {
                let surface = Rgba::new(255, 255, 255, (15.0 * content_t) as u8);
                let top_hl = Rgba::new(255, 255, 255, (32.0 * content_t) as u8);
                // Clean rounded white QR badge (iPhone / Android universal LAN share)
                let qx = (left + 18) as f32;
                let qy = 43.0;
                c.fill_rounded_rect(qx, qy, 94.0, 94.0, 14.0, Rgba::new(255, 255, 255, alpha));
                c.blit_scaled_rounded(ctx.qr_sprite, qx + 4.0, qy + 4.0, 86.0, 86.0, 10.0);

                let ix = left + 126;
                let iw = (right - ix) - 18;
                let headline = if let Some(ref act) = ctx.lan.active_transfer {
                    act.clone()
                } else if let Some(first) = ctx.lan.shared_files.first() {
                    format!("Sharing {}", first.name)
                } else if let Some(ref rec) = ctx.lan.last_received {
                    format!("Received {}", rec)
                } else {
                    "Quick Drop".to_string()
                };
                c.draw_text(&headline, ix, 43, iw, 20, 14, 3, 0, white);
                c.draw_text("Scan with iPhone or Android on same Wi-Fi", ix, 64, iw, 16, 10, 0, 0, muted);

                // Subtle URL pill
                c.fill_rounded_rect(ix as f32, 84.0, iw as f32, 22.0, 8.0, surface);
                c.draw_text(&ctx.lan.server_url, ix + 10, 84, iw - 20, 22, 10, 1, 0, blue);

                // Thin live transfer progress line
                let p_val = if ctx.lan.active_transfer.is_some() {
                    ctx.lan.progress
                } else if !ctx.lan.shared_files.is_empty() || ctx.lan.last_received.is_some() {
                    1.0
                } else {
                    0.0
                };
                if p_val > 0.0 {
                    c.fill_rounded_rect(ix as f32, 109.0, iw as f32, 3.0, 1.5, surface);
                    c.fill_rounded_rect(ix as f32, 109.0, (iw as f32 * p_val).max(4.0), 3.0, 1.5, blue);
                }

                // 3 clean borderless Apple pill buttons
                let btns = [
                    (NotchHit::DropCopyUrl, ix, 118, "Copy Link"),
                    (NotchHit::DropOpenFolder, ix + 126, 136, "MacyDrop"),
                    (NotchHit::DropNearbyShare, ix + 270, 138, "Nearby"),
                ];
                for (hit, bx, bw, lbl) in btns {
                    let bg = if ctx.hovered == hit { blue } else { surface };
                    c.fill_rounded_rect(bx as f32, 114.0, bw as f32, 25.0, 12.5, bg);
                    c.draw_line((bx + 10) as f32, 114.5, (bx + bw - 10) as f32, 114.5, 0.7, top_hl);
                    c.draw_text(lbl, bx, 114, bw, 25, 11, 2, 1, white);
                }
            }
            NotchTab::Utils => {
                let surface = Rgba::new(255, 255, 255, (15.0 * content_t) as u8);
                let surface_hi = Rgba::new(255, 255, 255, (28.0 * content_t) as u8);
                let top_hl = Rgba::new(255, 255, 255, (32.0 * content_t) as u8);
                let orange = Rgba::new(255, 159, 10, alpha);
                let green = Rgba::new(48, 209, 88, alpha);
                let pad_in = TOKENS.pad_inner;
                let ux = left + 18;

                // 1. Apple-style Timer Widget
                c.fill_rounded_rect(ux as f32, 43.0, 162.0, 96.0, 16.0, surface);
                c.draw_line((ux + 14) as f32, 43.6, (ux + 148) as f32, 43.6, 0.8, top_hl);
                c.fill_circle((ux + 16) as f32, 57.5, 3.0, orange);
                c.draw_text("Timer", ux + 24, 49, 120, 17, 10, 2, 0, muted);
                let tm_disp = ctx.timer_label.unwrap_or("05:00");
                c.draw_text(tm_disp, ux + pad_in, 67, 138, 28, 22, 3, 0, if ctx.timer_label.is_some() { orange } else { white });
                let t_bg = if ctx.timer_label.is_some() || ctx.hovered == NotchHit::UtilTimerToggle {
                    orange
                } else {
                    surface_hi
                };
                c.fill_rounded_rect((ux + pad_in) as f32, 103.0, 138.0, 26.0, 13.0, t_bg);
                c.draw_text(
                    if ctx.timer_label.is_some() { "Stop" } else { "Start 5m" },
                    ux + pad_in,
                    103,
                    138,
                    26,
                    11,
                    2,
                    1,
                    white,
                );

                // 2. Apple-style Stopwatch Widget
                let sx = ux + 162 + TOKENS.gap;
                c.fill_rounded_rect(sx as f32, 43.0, 166.0, 96.0, 16.0, surface);
                c.draw_line((sx + 14) as f32, 43.6, (sx + 152) as f32, 43.6, 0.8, top_hl);
                c.fill_circle((sx + 16) as f32, 57.5, 3.0, blue);
                c.draw_text("Stopwatch", sx + 24, 49, 120, 17, 10, 2, 0, muted);
                let sw_str = tabular_time(ctx.stopwatch_secs / 60, ctx.stopwatch_secs % 60);
                c.draw_text(&sw_str, sx + pad_in, 67, 142, 28, 22, 3, 0, if ctx.stopwatch_running { blue } else { white });
                let sw_bg = if ctx.stopwatch_running || ctx.hovered == NotchHit::UtilStopwatchToggle {
                    blue
                } else {
                    surface_hi
                };
                c.fill_rounded_rect((sx + pad_in) as f32, 103.0, 88.0, 26.0, 13.0, sw_bg);
                c.draw_text(
                    if ctx.stopwatch_running { "Pause" } else { "Start" },
                    sx + pad_in,
                    103,
                    88,
                    26,
                    11,
                    2,
                    1,
                    white,
                );
                let rs_bg = if ctx.hovered == NotchHit::UtilStopwatchReset { surface_hi } else { Rgba::new(255, 255, 255, (12.0 * content_t) as u8) };
                c.fill_rounded_rect((sx + 106) as f32, 103.0, 48.0, 26.0, 13.0, rs_bg);
                c.draw_text("Reset", sx + 106, 103, 48, 26, 10, 1, 1, muted);

                // 3. Clipboard & Live Sensor Status Widgets
                let cx_card = sx + 166 + TOKENS.gap;
                let cw_card = (right - cx_card) - 18;
                let cb_bg = if ctx.hovered == NotchHit::UtilClipboardHistory { surface_hi } else { surface };
                c.fill_rounded_rect(cx_card as f32, 43.0, cw_card as f32, 56.0, 15.0, cb_bg);
                c.draw_line((cx_card + 13) as f32, 43.6, (cx_card + cw_card - 13) as f32, 43.6, 0.8, top_hl);
                c.draw_text("Clipboard", cx_card + 12, 49, cw_card - 60, 14, 10, 2, 0, blue);
                c.draw_text("Win+V", cx_card + cw_card - 48, 49, 38, 14, 9, 1, 2, muted);
                c.draw_text(ctx.clipboard_peek, cx_card + 12, 68, cw_card - 24, 22, 11, 1, 0, white);

                c.fill_rounded_rect(cx_card as f32, 105.0, cw_card as f32, 34.0, 13.0, surface);
                c.fill_circle((cx_card + 16) as f32, 122.0, 3.0, if ctx.mic_active { orange } else { green });
                c.draw_text("Mic", cx_card + 24, 105, 32, 34, 10, 2, 0, if ctx.mic_active { white } else { muted });
                c.fill_circle((cx_card + 62) as f32, 122.0, 3.0, if ctx.cam_active { green } else { dim });
                c.draw_text("Cam", cx_card + 70, 105, 34, 34, 10, 2, 0, if ctx.cam_active { white } else { muted });
                let ram_lbl = format!("RAM {}", tabular_pct(ctx.ram_pct).trim());
                c.draw_text(&ram_lbl, cx_card + cw_card - 76, 105, 66, 34, 10, 2, 2, muted);
            }
        }
    }

    let _ = ctx.cfg;
    c.present(hwnd, win_x, 0);
}

pub fn hit_test_notch_window(lx: i32, ly: i32, t: f32, tab: NotchTab) -> NotchHit {
    let (body_w, body_h) = notch_body_dims(t);
    let win_w = NOTCH_FIXED_WIN_W;
    let cx = win_w as f32 * 0.5;
    let left = (cx - body_w * 0.5).round() as i32;
    let right = (cx + body_w * 0.5).round() as i32;

    if lx < left || lx > right || ly < 0 || ly > body_h.ceil() as i32 {
        return NotchHit::None;
    }
    if t < 0.55 {
        return NotchHit::CollapsedBody;
    }

    // Header tabs & gear
    if ly >= 4 && ly <= 32 {
        if lx >= left + 12 && lx < left + 70 {
            return NotchHit::TabMedia;
        }
        if lx >= left + 70 && lx < left + 128 {
            return NotchHit::TabNotifs;
        }
        if lx >= left + 128 && lx < left + 182 {
            return NotchHit::TabDrop;
        }
        if lx >= left + 182 && lx <= left + 238 {
            return NotchHit::TabUtils;
        }
        if lx >= right - 38 && lx <= right - 6 {
            return NotchHit::SettingsGear;
        }
    }

    match tab {
        NotchTab::Media => {
            if lx >= left + 18 && lx <= left + 96 && ly >= 42 && ly <= 122 {
                return NotchHit::MediaArt;
            }
            let tx = left + 106;
            if ly >= 94 && ly <= 126 {
                if lx >= tx && lx < tx + 34 {
                    return NotchHit::MediaPrev;
                }
                if lx >= tx + 34 && lx < tx + 72 {
                    return NotchHit::MediaPlayPause;
                }
                if lx >= tx + 72 && lx <= tx + 110 {
                    return NotchHit::MediaNext;
                }
            }
            if lx >= left + 322 && lx <= right - 14 && ly >= 42 && ly <= 126 {
                return NotchHit::CalendarArea;
            }
        }
        NotchTab::Notifs => {
            if ly >= 35 && ly <= 59 {
                if lx >= right - 172 && lx <= right - 98 {
                    return NotchHit::NotifClearAll;
                }
                if lx >= right - 96 && lx <= right - 14 {
                    return NotchHit::NotifOpenCenter;
                }
            }
            if lx >= right - 56 && lx <= right - 22 {
                if ly >= 64 && ly <= 98 {
                    return NotchHit::NotifDismiss0;
                }
                if ly >= 105 && ly <= 140 {
                    return NotchHit::NotifDismiss1;
                }
            }
        }
        NotchTab::Drop => {
            let ix = left + 124;
            if ly >= 96 && ly <= 132 {
                if lx >= ix && lx <= ix + 118 {
                    return NotchHit::DropCopyUrl;
                }
                if lx >= ix + 126 && lx <= ix + 262 {
                    return NotchHit::DropOpenFolder;
                }
                if lx >= ix + 270 && lx <= ix + 408 {
                    return NotchHit::DropNearbyShare;
                }
            }
        }
        NotchTab::Utils => {
            let ux = left + 18;
            if lx >= ux + 10 && lx <= ux + 152 && ly >= 98 && ly <= 128 {
                return NotchHit::UtilTimerToggle;
            }
            let sx = ux + 172;
            if ly >= 98 && ly <= 128 {
                if lx >= sx + 10 && lx <= sx + 98 {
                    return NotchHit::UtilStopwatchToggle;
                }
                if lx >= sx + 102 && lx <= sx + 156 {
                    return NotchHit::UtilStopwatchReset;
                }
            }
            let cx_card = sx + 176;
            if lx >= cx_card && lx <= right - 18 && ly >= 44 && ly <= 96 {
                return NotchHit::UtilClipboardHistory;
            }
        }
    }

    NotchHit::CollapsedBody
}
