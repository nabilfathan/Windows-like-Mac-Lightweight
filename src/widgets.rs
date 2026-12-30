use crate::appbar::{screen_height, screen_width};
use crate::backdrop::BackdropBuffer;
use crate::canvas::{Canvas, Rgba};
use crate::state::Config;
use crate::theme::Theme;
use crate::topbar::read_sys_stats;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::{Arc, Mutex};
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::SystemInformation::GetLocalTime;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const WEATHER_W: i32 = 296;
pub const WEATHER_H: i32 = 224;
pub const CLOCK_W: i32 = 176;
pub const CLOCK_H: i32 = 176;
pub const CAL_W: i32 = 176;
pub const CAL_H: i32 = 176;
pub const SYSTEM_W: i32 = 176;
pub const SYSTEM_H: i32 = 176;

#[derive(Clone)]
pub struct HourForecast {
    pub hour: String,
    pub temp_c: String,
    pub is_rain: bool,
    pub is_cloud: bool,
}

#[derive(Clone)]
pub struct DayForecast {
    pub day: String,
    pub low_c: i32,
    pub high_c: i32,
    pub is_rain: bool,
    pub is_cloud: bool,
}

#[derive(Clone)]
pub struct WeatherData {
    pub city: String,
    pub temp_c: String,
    pub desc: String,
    pub high_c: String,
    pub low_c: String,
    pub is_rain: bool,
    pub is_cloud: bool,
    pub hours: Vec<HourForecast>,
    pub days: Vec<DayForecast>,
}

impl Default for WeatherData {
    fn default() -> Self {
        Self {
            city: "Local".to_string(),
            temp_c: "--°".to_string(),
            desc: "Updating...".to_string(),
            high_c: "--°".to_string(),
            low_c: "--°".to_string(),
            is_rain: false,
            is_cloud: true,
            hours: vec![
                HourForecast { hour: "Now".into(), temp_c: "--°".into(), is_rain: false, is_cloud: true },
                HourForecast { hour: "+3h".into(), temp_c: "--°".into(), is_rain: false, is_cloud: true },
                HourForecast { hour: "+6h".into(), temp_c: "--°".into(), is_rain: false, is_cloud: true },
                HourForecast { hour: "+9h".into(), temp_c: "--°".into(), is_rain: false, is_cloud: true },
                HourForecast { hour: "+12h".into(), temp_c: "--°".into(), is_rain: false, is_cloud: true },
            ],
            days: vec![
                DayForecast { day: "Today".into(), low_c: 24, high_c: 30, is_rain: false, is_cloud: true },
                DayForecast { day: "Tom".into(), low_c: 24, high_c: 31, is_rain: true, is_cloud: true },
                DayForecast { day: "Next".into(), low_c: 23, high_c: 30, is_rain: false, is_cloud: false },
            ],
        }
    }
}

#[derive(Clone)]
pub struct WidgetsState {
    pub weather: Arc<Mutex<WeatherData>>,
    pub dragging_kind: Option<WidgetKind>,
    pub drag_off_x: i32,
    pub drag_off_y: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WidgetKind {
    Weather,
    Clock,
    Calendar,
    System,
}

impl WidgetsState {
    pub fn new() -> Self {
        let s = Self {
            weather: Arc::new(Mutex::new(WeatherData::default())),
            dragging_kind: None,
            drag_off_x: 0,
            drag_off_y: 0,
        };
        s.refresh_weather_async();
        s
    }

    pub fn refresh_weather_async(&self) {
        let w = Arc::clone(&self.weather);
        std::thread::spawn(move || {
            if let Some(fetched) = fetch_wttr_weather() {
                if let Ok(mut g) = w.lock() {
                    *g = fetched;
                }
            }
        });
    }
}

fn fetch_wttr_weather() -> Option<WeatherData> {
    let ps = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
try {
  $j = Invoke-RestMethod -Uri 'https://wttr.in/?format=j1' -TimeoutSec 6 -ErrorAction Stop
  $cur = $j.current_condition[0]
  $area = $j.nearest_area[0].areaName[0].value
  $day0 = $j.weather[0]
  $out = @{
    city = $area
    temp = $cur.temp_C
    desc = $cur.weatherDesc[0].value
    high = $day0.maxtempC
    low  = $day0.mintempC
    hrs  = @($day0.hourly | Select-Object -First 5 | ForEach-Object {
      @{ t = $_.time; c = $_.tempC; d = $_.weatherDesc[0].value }
    })
    days = @($j.weather | Select-Object -First 3 | ForEach-Object {
      @{ dt = $_.date; lo = $_.mintempC; hi = $_.maxtempC; d = $_.hourly[4].weatherDesc[0].value }
    })
  }
  $out | ConvertTo-Json -Compress -Depth 4
} catch {}
"#;
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let txt = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if txt.is_empty() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(&txt).ok()?;
    let city = val.get("city")?.as_str().unwrap_or("Local").to_string();
    let temp = val.get("temp")?.as_str().unwrap_or("--").to_string();
    let desc = val.get("desc")?.as_str().unwrap_or("Clear").to_string();
    let high = val.get("high")?.as_str().unwrap_or("--").to_string();
    let low = val.get("low")?.as_str().unwrap_or("--").to_string();
    let dl = desc.to_lowercase();
    let is_rain = dl.contains("rain") || dl.contains("shower") || dl.contains("drizzle") || dl.contains("storm");
    let is_cloud = dl.contains("cloud") || dl.contains("overcast") || dl.contains("mist") || dl.contains("fog");

    let mut hours = Vec::new();
    if let Some(arr) = val.get("hrs").and_then(|x| x.as_array()) {
        for (i, h) in arr.iter().take(5).enumerate() {
            let t_raw = h.get("t").and_then(|x| x.as_str()).unwrap_or("0");
            let t_num: i32 = t_raw.parse::<i32>().unwrap_or(0) / 100;
            let h_lbl = if i == 0 {
                "Now".to_string()
            } else {
                format!("{:02}", t_num)
            };
            let tc = h.get("c").and_then(|x| x.as_str()).unwrap_or("--");
            let hd = h.get("d").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
            hours.push(HourForecast {
                hour: h_lbl,
                temp_c: format!("{}°", tc),
                is_rain: hd.contains("rain") || hd.contains("shower") || hd.contains("storm"),
                is_cloud: hd.contains("cloud") || hd.contains("overcast") || hd.contains("mist"),
            });
        }
    }
    while hours.len() < 5 {
        hours.push(HourForecast {
            hour: "--".into(),
            temp_c: format!("{}°", temp),
            is_rain,
            is_cloud,
        });
    }

    let mut days = Vec::new();
    if let Some(arr) = val.get("days").and_then(|x| x.as_array()) {
        let labels = ["Today", "Tom", "Day 3"];
        for (i, d) in arr.iter().take(3).enumerate() {
            let lo = d.get("lo").and_then(|x| x.as_str()).and_then(|s| s.parse::<i32>().ok()).unwrap_or(24);
            let hi = d.get("hi").and_then(|x| x.as_str()).and_then(|s| s.parse::<i32>().ok()).unwrap_or(30);
            let dd = d.get("d").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
            days.push(DayForecast {
                day: labels.get(i).copied().unwrap_or("Day").to_string(),
                low_c: lo,
                high_c: hi,
                is_rain: dd.contains("rain") || dd.contains("shower") || dd.contains("storm"),
                is_cloud: dd.contains("cloud") || dd.contains("overcast") || dd.contains("mist"),
            });
        }
    }
    if days.is_empty() {
        let lo = low.parse::<i32>().unwrap_or(24);
        let hi = high.parse::<i32>().unwrap_or(30);
        days.push(DayForecast { day: "Today".into(), low_c: lo, high_c: hi, is_rain, is_cloud });
    }

    Some(WeatherData {
        city,
        temp_c: format!("{}°", temp),
        desc,
        high_c: format!("H:{}°", high),
        low_c: format!("L:{}°", low),
        is_rain,
        is_cloud,
        hours,
        days,
    })
}

pub fn default_widget_pos(kind: WidgetKind) -> (i32, i32) {
    let sw = screen_width();
    // Balanced macOS-showcase grid neatly anchored along the right desktop margin:
    // Row 1: Weather (296 wide)
    // Row 2: Clock (176) + Calendar (176) stacked cleanly side-by-side or right-aligned
    let right_margin = 24;
    match kind {
        WidgetKind::Weather => (sw - WEATHER_W - right_margin, 46),
        WidgetKind::Clock => (sw - CLOCK_W - right_margin, 46 + WEATHER_H + 14),
        WidgetKind::Calendar => (sw - CLOCK_W - CAL_W - right_margin - 14, 46 + WEATHER_H + 14),
        WidgetKind::System => (sw - SYSTEM_W - right_margin, 46 + WEATHER_H + 14 + CLOCK_H + 14),
    }
}

pub fn widget_pos(kind: WidgetKind, cfg: &Config) -> (i32, i32) {
    let sw = screen_width();
    let sh = screen_height();
    let (dx, dy) = default_widget_pos(kind);
    let (x, y, w, h) = match kind {
        WidgetKind::Weather => (
            if cfg.widget_weather_x >= 0 { cfg.widget_weather_x } else { dx },
            if cfg.widget_weather_y >= 0 { cfg.widget_weather_y } else { dy },
            WEATHER_W,
            WEATHER_H,
        ),
        WidgetKind::Clock => (
            if cfg.widget_clock_x >= 0 { cfg.widget_clock_x } else { dx },
            if cfg.widget_clock_y >= 0 { cfg.widget_clock_y } else { dy },
            CLOCK_W,
            CLOCK_H,
        ),
        WidgetKind::Calendar => (
            if cfg.widget_calendar_x >= 0 { cfg.widget_calendar_x } else { dx },
            if cfg.widget_calendar_y >= 0 { cfg.widget_calendar_y } else { dy },
            CAL_W,
            CAL_H,
        ),
        WidgetKind::System => (
            if cfg.widget_system_x >= 0 { cfg.widget_system_x } else { dx },
            if cfg.widget_system_y >= 0 { cfg.widget_system_y } else { dy },
            SYSTEM_W,
            SYSTEM_H,
        ),
    };
    (x.clamp(8, (sw - w - 8).max(8)), y.clamp(34, (sh - h - 76).max(34)))
}

fn widget_body_tint(dark_mode: bool) -> Rgba {
    if dark_mode {
        // Midnight smoked obsidian glass matching the user's macOS showcase screenshot
        Rgba::new(11, 15, 26, 134)
    } else {
        Rgba::new(236, 242, 252, 64)
    }
}

fn draw_weather_glyph(c: &mut Canvas, cx: f32, cy: f32, s: f32, is_rain: bool, is_cloud: bool) {
    if !is_cloud && !is_rain {
        let sun = Rgba::rgb(255, 214, 72);
        c.fill_circle(cx, cy, 6.8 * s, sun);
        for k in 0..8 {
            let ang = k as f32 * std::f32::consts::FRAC_PI_4;
            c.draw_line(
                cx + ang.cos() * 9.5 * s,
                cy + ang.sin() * 9.5 * s,
                cx + ang.cos() * 12.0 * s,
                cy + ang.sin() * 12.0 * s,
                1.6 * s,
                sun,
            );
        }
        return;
    }
    if !is_rain {
        c.fill_circle(cx - 3.8 * s, cy - 3.6 * s, 4.6 * s, Rgba::rgb(255, 214, 78));
    }
    let cloud = Rgba::new(244, 248, 255, 238);
    c.fill_circle(cx - 4.4 * s, cy + 1.4 * s, 4.8 * s, cloud);
    c.fill_circle(cx + 0.6 * s, cy - 1.5 * s, 5.8 * s, cloud);
    c.fill_circle(cx + 5.2 * s, cy + 1.7 * s, 4.2 * s, cloud);
    c.fill_rounded_rect(cx - 6.4 * s, cy + 1.1 * s, 13.0 * s, 4.8 * s, 2.3 * s, cloud);
    if is_rain {
        let drop = Rgba::rgb(112, 198, 255);
        for dx in [-4.0f32, 0.5, 4.8] {
            c.draw_line(cx + dx * s, cy + 7.8 * s, cx + (dx - 1.2) * s, cy + 11.4 * s, 1.4 * s, drop);
        }
    }
}

pub fn render_weather_widget(
    hwnd: HWND,
    cfg: &Config,
    weather: &WeatherData,
    wallpaper_bg: Option<&BackdropBuffer>,
) {
    let (wx, wy) = widget_pos(WidgetKind::Weather, cfg);
    let theme = Theme::from_dark(cfg.dark_mode);
    let mut c = Canvas::new(WEATHER_W, WEATHER_H);
    c.clear(Rgba::new(0, 0, 0, 0));

    c.draw_liquid_glass_panel(
        2.0,
        2.0,
        (WEATHER_W - 4) as f32,
        (WEATHER_H - 4) as f32,
        22.0,
        wx,
        wy,
        wallpaper_bg,
        widget_body_tint(cfg.dark_mode),
        theme.glass_sheen,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );

    let fg = Rgba::rgb(252, 252, 255);
    let fg_sub = Rgba::new(204, 214, 232, 210);

    // Top row: city + big light temperature | condition glyph + desc + H/L
    c.draw_text_shadow(&weather.city, 18, 12, 165, 20, 13, 2, 0, fg);
    c.draw_text_shadow(&weather.temp_c, 16, 28, 132, 52, 36, 1, 0, fg);

    draw_weather_glyph(&mut c, WEATHER_W as f32 - 38.0, 34.0, 1.22, weather.is_rain, weather.is_cloud);
    c.draw_text_shadow(&weather.desc, 146, 52, WEATHER_W - 164, 16, 11, 1, 2, fg);
    c.draw_text(
        &format!("{}  {}", weather.high_c, weather.low_c),
        140,
        68,
        WEATHER_W - 158,
        14,
        10,
        0,
        2,
        fg_sub,
    );

    c.fill_rect(18, 88, WEATHER_W - 36, 1, Rgba::new(255, 255, 255, 22));

    // Middle 5-column hourly forecast row
    let col_w = (WEATHER_W - 28) / 5;
    for (i, hf) in weather.hours.iter().take(5).enumerate() {
        let cx = 14 + i as i32 * col_w;
        c.draw_text(&hf.hour, cx, 94, col_w, 15, 10, 1, 1, fg_sub);
        draw_weather_glyph(&mut c, cx as f32 + col_w as f32 * 0.5, 118.0, 0.72, hf.is_rain, hf.is_cloud);
        c.draw_text(&hf.temp_c, cx, 130, col_w, 16, 11, 2, 1, fg);
    }

    c.fill_rect(18, 150, WEATHER_W - 36, 1, Rgba::new(255, 255, 255, 22));

    // Bottom 3-day range bars (authentic macOS Weather widget style!)
    let mut g_lo = 999i32;
    let mut g_hi = -999i32;
    for d in &weather.days {
        g_lo = g_lo.min(d.low_c);
        g_hi = g_hi.max(d.high_c);
    }
    let span = (g_hi - g_lo).max(1) as f32;
    for (i, d) in weather.days.iter().take(3).enumerate() {
        let ry = 158 + i as i32 * 20;
        c.draw_text(&d.day, 18, ry, 44, 18, 10, 1, 0, fg);
        draw_weather_glyph(&mut c, 74.0, ry as f32 + 9.0, 0.56, d.is_rain, d.is_cloud);
        c.draw_text(&format!("{}°", d.low_c), 92, ry, 28, 18, 10, 0, 2, fg_sub);

        let bar_x = 126.0f32;
        let bar_w = 114.0f32;
        let by = ry as f32 + 7.5;
        c.fill_rounded_rect(bar_x, by, bar_w, 3.6, 1.8, Rgba::new(255, 255, 255, 30));
        let f0 = ((d.low_c - g_lo) as f32 / span).clamp(0.0, 1.0);
        let f1 = ((d.high_c - g_lo) as f32 / span).clamp(f0 + 0.14, 1.0);
        c.fill_rounded_rect_grad(
            bar_x + bar_w * f0,
            by,
            bar_w * (f1 - f0),
            3.6,
            1.8,
            Rgba::rgb(96, 198, 255),
            Rgba::rgb(255, 204, 72),
        );
        c.draw_text(&format!("{}°", d.high_c), 246, ry, 32, 18, 10, 1, 0, fg);
    }

    c.present(hwnd, wx, wy);
}

pub fn render_clock_widget(
    hwnd: HWND,
    cfg: &Config,
    wallpaper_bg: Option<&BackdropBuffer>,
) {
    let (wx, wy) = widget_pos(WidgetKind::Clock, cfg);
    let theme = Theme::from_dark(cfg.dark_mode);
    let mut c = Canvas::new(CLOCK_W, CLOCK_H);
    c.clear(Rgba::new(0, 0, 0, 0));

    c.draw_liquid_glass_panel(
        2.0,
        2.0,
        (CLOCK_W - 4) as f32,
        (CLOCK_H - 4) as f32,
        24.0,
        wx,
        wy,
        wallpaper_bg,
        widget_body_tint(cfg.dark_mode),
        theme.glass_sheen,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );

    let st = unsafe { GetLocalTime() };
    let cx = CLOCK_W as f32 * 0.5;
    let cy = CLOCK_H as f32 * 0.5;
    let r = 64.0f32;

    // Minimalist macOS analog dial (subtle ticks + crisp hands + signature orange second hand!)
    c.stroke_circle(cx, cy, r, 1.2, Rgba::new(255, 255, 255, 28));
    for k in 0..12 {
        let ang = k as f32 * (std::f32::consts::TAU / 12.0) - std::f32::consts::FRAC_PI_2;
        let is_card = k % 3 == 0;
        let r0 = if is_card { r - 10.0 } else { r - 6.0 };
        let col = if is_card {
            Rgba::new(255, 255, 255, 210)
        } else {
            Rgba::new(255, 255, 255, 96)
        };
        c.draw_line(
            cx + ang.cos() * r0,
            cy + ang.sin() * r0,
            cx + ang.cos() * (r - 2.0),
            cy + ang.sin() * (r - 2.0),
            if is_card { 2.0 } else { 1.1 },
            col,
        );
    }

    // Subtle digital time label on bottom half of dial
    let day_names = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
    let dow = day_names.get(st.wDayOfWeek as usize).copied().unwrap_or("DAY");
    c.draw_text(
        &format!("{} {}", dow, st.wDay),
        0,
        (cy + 20.0) as i32,
        CLOCK_W,
        16,
        9,
        2,
        1,
        Rgba::new(204, 216, 236, 185),
    );
    c.draw_text(
        &format!("{:02}:{:02}", st.wHour, st.wMinute),
        0,
        (cy - 34.0) as i32,
        CLOCK_W,
        18,
        11,
        2,
        1,
        Rgba::new(236, 242, 252, 200),
    );

    let hr_ang = (((st.wHour % 12) as f32 + st.wMinute as f32 / 60.0) / 12.0)
        * std::f32::consts::TAU
        - std::f32::consts::FRAC_PI_2;
    let mn_ang = ((st.wMinute as f32 + st.wSecond as f32 / 60.0) / 60.0)
        * std::f32::consts::TAU
        - std::f32::consts::FRAC_PI_2;
    let sc_ang = (st.wSecond as f32 / 60.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;

    c.draw_line(cx, cy, cx + hr_ang.cos() * 34.0, cy + hr_ang.sin() * 34.0, 3.6, Rgba::rgb(252, 252, 255));
    c.draw_line(cx, cy, cx + mn_ang.cos() * 50.0, cy + mn_ang.sin() * 50.0, 2.4, Rgba::rgb(252, 252, 255));
    c.draw_line(
        cx - sc_ang.cos() * 10.0,
        cy - sc_ang.sin() * 10.0,
        cx + sc_ang.cos() * 54.0,
        cy + sc_ang.sin() * 54.0,
        1.4,
        Rgba::rgb(255, 149, 0),
    );
    c.fill_circle(cx, cy, 3.8, Rgba::rgb(255, 255, 255));
    c.fill_circle(cx, cy, 2.0, Rgba::rgb(255, 149, 0));

    c.present(hwnd, wx, wy);
}

fn days_in_month(year: u16, month: u16) -> u16 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Sakamoto's algorithm: weekday of day 1 (`0 = Sun .. 6 = Sat`).
fn first_weekday(year: i32, month: i32) -> i32 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    (y + y / 4 - y / 100 + y / 400 + t[(month - 1).clamp(0, 11) as usize] + 1) % 7
}

pub fn render_calendar_widget(
    hwnd: HWND,
    cfg: &Config,
    wallpaper_bg: Option<&BackdropBuffer>,
) {
    let (wx, wy) = widget_pos(WidgetKind::Calendar, cfg);
    let theme = Theme::from_dark(cfg.dark_mode);
    let mut c = Canvas::new(CAL_W, CAL_H);
    c.clear(Rgba::new(0, 0, 0, 0));

    c.draw_liquid_glass_panel(
        2.0,
        2.0,
        (CAL_W - 4) as f32,
        (CAL_H - 4) as f32,
        24.0,
        wx,
        wy,
        wallpaper_bg,
        widget_body_tint(cfg.dark_mode),
        theme.glass_sheen,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );

    let st = unsafe { GetLocalTime() };
    let mon_names = [
        "JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE", "JULY", "AUGUST", "SEPTEMBER",
        "OCTOBER", "NOVEMBER", "DECEMBER",
    ];
    let mon = mon_names.get(st.wMonth.saturating_sub(1) as usize).copied().unwrap_or("MONTH");
    c.draw_text(mon, 16, 14, CAL_W - 32, 18, 10, 3, 0, Rgba::rgb(255, 86, 76));

    // Weekday header M T W T F S S (matching macOS Calendar widget!)
    let wdays = ["M", "T", "W", "T", "F", "S", "S"];
    let grid_x = 12;
    let cell_w = (CAL_W - 24) / 7;
    for (i, wd) in wdays.iter().enumerate() {
        let col = if i >= 5 {
            Rgba::new(172, 182, 200, 180)
        } else {
            Rgba::new(224, 232, 246, 210)
        };
        c.draw_text(wd, grid_x + i as i32 * cell_w, 34, cell_w, 16, 9, 2, 1, col);
    }

    let dim = days_in_month(st.wYear, st.wMonth) as i32;
    let sun0 = first_weekday(st.wYear as i32, st.wMonth as i32);
    let mon0 = (sun0 + 6) % 7; // shift to Monday = 0
    let row_h = 20;
    for day in 1..=dim {
        let slot = mon0 + (day - 1);
        let col_i = slot % 7;
        let row_i = slot / 7;
        let cx = grid_x + col_i * cell_w;
        let cy = 52 + row_i * row_h;
        if day == st.wDay as i32 {
            c.fill_circle(
                cx as f32 + cell_w as f32 * 0.5,
                cy as f32 + row_h as f32 * 0.5,
                9.2,
                Rgba::rgb(252, 252, 255),
            );
            c.draw_text(
                &day.to_string(),
                cx,
                cy,
                cell_w,
                row_h,
                9,
                3,
                1,
                Rgba::rgb(16, 20, 32),
            );
        } else {
            let fg = if col_i >= 5 {
                Rgba::new(164, 174, 194, 175)
            } else {
                Rgba::new(244, 248, 255, 224)
            };
            c.draw_text(&day.to_string(), cx, cy, cell_w, row_h, 9, 1, 1, fg);
        }
    }

    c.present(hwnd, wx, wy);
}

fn read_cpu_pct() -> u32 {
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;
    static PREV_IDLE: AtomicU64 = AtomicU64::new(0);
    static PREV_TOT: AtomicU64 = AtomicU64::new(0);
    let to_u64 = |ft: FILETIME| ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    unsafe {
        let mut idle = FILETIME::default();
        let mut kern = FILETIME::default();
        let mut user = FILETIME::default();
        if GetSystemTimes(Some(&mut idle), Some(&mut kern), Some(&mut user)).is_err() {
            return 0;
        }
        let i = to_u64(idle);
        let t = to_u64(kern) + to_u64(user);
        let pi = PREV_IDLE.swap(i, Ordering::Relaxed);
        let pt = PREV_TOT.swap(t, Ordering::Relaxed);
        let dt = t.saturating_sub(pt);
        let di = i.saturating_sub(pi);
        if dt == 0 || pt == 0 {
            return 8;
        }
        (((dt.saturating_sub(di)) as f64 / dt as f64) * 100.0).round().clamp(0.0, 100.0) as u32
    }
}

fn read_disk_used_pct() -> u32 {
    unsafe {
        let mut free_caller = 0u64;
        let mut total = 0u64;
        let mut free_total = 0u64;
        if GetDiskFreeSpaceExW(
            w!("C:\\"),
            Some(&mut free_caller),
            Some(&mut total),
            Some(&mut free_total),
        )
        .is_ok()
            && total > 0
        {
            let used = total.saturating_sub(free_total);
            return ((used as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u32;
        }
        50
    }
}

fn draw_ring_meter(c: &mut Canvas, cx: f32, cy: f32, r: f32, frac: f32, col: Rgba, lbl: &str, val: &str) {
    c.stroke_circle(cx, cy, r, 4.0, Rgba::new(255, 255, 255, 26));
    let segs = (frac.clamp(0.0, 1.0) * 44.0).round() as i32;
    let mut px = cx;
    let mut py = cy - r;
    for s in 1..=segs {
        let ang = (s as f32 / 44.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let nx = cx + ang.cos() * r;
        let ny = cy + ang.sin() * r;
        c.draw_line(px, py, nx, ny, 4.0, col);
        px = nx;
        py = ny;
    }
    c.draw_text(val, (cx - 24.0) as i32, (cy - 9.0) as i32, 48, 18, 10, 3, 1, Rgba::rgb(252, 252, 255));
    c.draw_text(lbl, (cx - 32.0) as i32, (cy + r + 3.0) as i32, 64, 14, 9, 1, 1, Rgba::new(204, 214, 232, 200));
}

/// Sleek 2x2 macOS Batteries / System Rings widget matching the showcase screenshot!
pub fn render_system_widget(
    hwnd: HWND,
    cfg: &Config,
    wallpaper_bg: Option<&BackdropBuffer>,
) {
    let (wx, wy) = widget_pos(WidgetKind::System, cfg);
    let theme = Theme::from_dark(cfg.dark_mode);
    let stats = read_sys_stats();
    let mut c = Canvas::new(SYSTEM_W, SYSTEM_H);
    c.clear(Rgba::new(0, 0, 0, 0));

    c.draw_liquid_glass_panel(
        2.0,
        2.0,
        (SYSTEM_W - 4) as f32,
        (SYSTEM_H - 4) as f32,
        24.0,
        wx,
        wy,
        wallpaper_bg,
        widget_body_tint(cfg.dark_mode),
        theme.glass_sheen,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );

    let bat_pct = stats.battery_pct.clamp(0, 100);
    let ram_pct = stats.ram_pct.clamp(0, 100);
    let cpu_pct = read_cpu_pct();
    let dsk_pct = read_disk_used_pct();
    let bat_col = if bat_pct <= 20 && !stats.charging {
        Rgba::rgb(255, 69, 58)
    } else {
        Rgba::rgb(48, 209, 88)
    };

    draw_ring_meter(
        &mut c,
        48.0,
        44.0,
        23.0,
        bat_pct as f32 / 100.0,
        bat_col,
        if stats.charging { "Bat ⚡" } else { "Battery" },
        &format!("{}%", bat_pct),
    );
    draw_ring_meter(
        &mut c,
        128.0,
        44.0,
        23.0,
        ram_pct as f32 / 100.0,
        Rgba::rgb(10, 132, 255),
        "RAM",
        &format!("{}%", ram_pct),
    );
    draw_ring_meter(
        &mut c,
        48.0,
        124.0,
        23.0,
        cpu_pct as f32 / 100.0,
        Rgba::rgb(191, 90, 242),
        "CPU",
        &format!("{}%", cpu_pct),
    );
    draw_ring_meter(
        &mut c,
        128.0,
        124.0,
        23.0,
        dsk_pct as f32 / 100.0,
        Rgba::rgb(255, 174, 72),
        "SSD",
        &format!("{}%", dsk_pct),
    );

    c.present(hwnd, wx, wy);
}
