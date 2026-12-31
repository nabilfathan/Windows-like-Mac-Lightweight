use crate::backdrop::BackdropBuffer;
use crate::canvas::{Canvas, Rgba};
use crate::gpu_glass::GlassCardRect;
use crate::icons::decode_image_bytes_to_canvas;
use crate::state::{read_nearby_share_enabled, write_nearby_share_enabled, Config};
use crate::theme::{tabular_time, Theme, TOKENS};
use crate::topbar::{media_play_pause, send_media_key};
use crate::tray::shell_open;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_MEDIA_NEXT_TRACK, VK_MEDIA_PREV_TRACK};

pub const CC_W: i32 = 344;
pub const CC_H: i32 = 528;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CcHit {
    None,
    Wifi,
    Bluetooth,
    AirDrop,
    MediaCard,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    FocusDnd,
    StageTraffic,
    OverlapDockHide,
    BrightnessSlider,
    VolumeSlider,
    VolumeMuteBtn,
    CircleTheme,
    CircleCalc,
    CircleTimer,
    CircleCapture,
    EditControls,
}

#[derive(Clone)]
pub struct LiveSysInfo {
    pub wifi_ssid: String,
    pub wifi_connected: bool,
    pub bluetooth_on: bool,
    pub airdrop_on: bool,
    pub brightness: f32,
    pub volume: f32,
    pub muted: bool,
    pub media_title: String,
    pub media_artist: String,
    pub media_playing: bool,
    pub media_progress: f32,
    pub media_pos_label: String,
    pub media_dur_label: String,
    pub media_art: Option<Canvas>,
    pub media_art_key: String,
}

impl Default for LiveSysInfo {
    fn default() -> Self {
        Self {
            wifi_ssid: "Wi-Fi".to_string(),
            wifi_connected: true,
            bluetooth_on: true,
            airdrop_on: read_nearby_share_enabled(),
            brightness: 0.75,
            volume: 0.65,
            muted: false,
            media_title: "Not Playing".to_string(),
            media_artist: "Music".to_string(),
            media_playing: false,
            media_progress: 0.0,
            media_pos_label: "00:00".to_string(),
            media_dur_label: "00:00".to_string(),
            media_art: None,
            media_art_key: String::new(),
        }
    }
}

pub struct ControlCenterState {
    pub visible: bool,
    pub open_t: f32,
    pub hovered: CcHit,
    pub dragging_brightness: bool,
    pub dragging_volume: bool,
    pub dnd_active: bool,
    pub timer_end: Option<Instant>,
    pub live: Arc<Mutex<LiveSysInfo>>,
    media_busy: Arc<std::sync::atomic::AtomicBool>,
    brightness_tx: Sender<u32>,
}

impl ControlCenterState {
    pub fn new() -> Self {
        let live = Arc::new(Mutex::new(LiveSysInfo::default()));
        let (tx, rx) = mpsc::channel::<u32>();

        std::thread::spawn(move || {
            while let Ok(mut pct) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    pct = newer;
                }
                let script = format!(
                    "try {{ (Get-WmiObject -Namespace root/WMI -Class WmiMonitorBrightnessMethods -ErrorAction Stop).WmiSetBrightness(1,{}) }} catch {{}}",
                    pct
                );
                let _ = Command::new("powershell.exe")
                    .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
                    .creation_flags(CREATE_NO_WINDOW)
                    .status();
            }
        });

        let s = Self {
            visible: false,
            open_t: 0.0,
            hovered: CcHit::None,
            dragging_brightness: false,
            dragging_volume: false,
            dnd_active: false,
            timer_end: None,
            live,
            media_busy: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            brightness_tx: tx,
        };
        s.refresh_volume_sync();
        s.refresh_async();
        s
    }

    pub fn refresh_volume_sync(&self) {
        if let Some((vol, muted)) = wasapi_get_volume() {
            if let Ok(mut g) = self.live.lock() {
                g.volume = vol;
                g.muted = muted;
            }
        }
    }

    pub fn refresh_async(&self) {
        let live = Arc::clone(&self.live);
        std::thread::spawn(move || {
            let (ssid, wifi_netsh) = query_wifi_ssid();
            let (wifi_radio, bt_radio) = query_radios_state();
            let brightness = query_wmi_brightness();
            let prev_key = live
                .lock()
                .map(|g| g.media_art_key.clone())
                .unwrap_or_default();
            let media = query_smtc_media(&prev_key);
            let nearby = read_nearby_share_enabled();
            if let Ok(mut g) = live.lock() {
                let w_on = wifi_radio.unwrap_or(wifi_netsh);
                g.wifi_connected = w_on;
                g.wifi_ssid = if w_on {
                    if wifi_netsh { ssid } else { "On".to_string() }
                } else {
                    "Off".to_string()
                };
                if let Some(bt) = bt_radio {
                    g.bluetooth_on = bt;
                }
                g.airdrop_on = nearby;
                if let Some(b) = brightness {
                    g.brightness = b;
                }
                apply_smtc_snapshot(&mut g, media);
            }
        });
    }

    pub fn refresh_media_async(&self) {
        use std::sync::atomic::Ordering;
        if self
            .media_busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let live = Arc::clone(&self.live);
        let busy = Arc::clone(&self.media_busy);
        std::thread::spawn(move || {
            let prev_key = live
                .lock()
                .map(|g| g.media_art_key.clone())
                .unwrap_or_default();
            let media = query_smtc_media(&prev_key);
            if let Ok(mut g) = live.lock() {
                apply_smtc_snapshot(&mut g, media);
            }
            busy.store(false, Ordering::SeqCst);
        });
    }

    pub fn media_signature(&self) -> String {
        self.live
            .lock()
            .map(|g| format!("{}|{}|{}|{}", g.media_playing as u8, g.media_title, g.media_artist, g.media_pos_label))
            .unwrap_or_default()
    }

    pub fn live_sig(&self) -> String {
        self.live
            .lock()
            .map(|g| {
                format!(
                    "{}|{}|{}|{}|{:.2}|{:.2}|{}|{}",
                    g.wifi_connected as u8,
                    g.wifi_ssid,
                    g.bluetooth_on as u8,
                    g.airdrop_on as u8,
                    g.brightness,
                    g.volume,
                    g.muted as u8,
                    self.dnd_active as u8
                )
            })
            .unwrap_or_default()
    }

    pub fn toggle_wifi_radio(&self) {
        let target_on = if let Ok(mut g) = self.live.lock() {
            g.wifi_connected = !g.wifi_connected;
            g.wifi_ssid = if g.wifi_connected {
                "Turning On...".to_string()
            } else {
                "Off".to_string()
            };
            g.wifi_connected
        } else {
            return;
        };
        let live = Arc::clone(&self.live);
        std::thread::spawn(move || {
            if !set_radio_state(RadioKind::WiFi, target_on) {
                shell_open("ms-settings:network-wifi", None);
            }
            std::thread::sleep(std::time::Duration::from_millis(650));
            let (ssid, connected) = query_wifi_ssid();
            let (w_radio, _) = query_radios_state();
            if let Ok(mut g) = live.lock() {
                let on = w_radio.unwrap_or(connected);
                g.wifi_connected = on;
                g.wifi_ssid = if on {
                    if connected { ssid } else { "On".to_string() }
                } else {
                    "Off".to_string()
                };
            }
        });
    }

    pub fn toggle_bluetooth_radio(&self) {
        let target_on = if let Ok(mut g) = self.live.lock() {
            g.bluetooth_on = !g.bluetooth_on;
            g.bluetooth_on
        } else {
            return;
        };
        let live = Arc::clone(&self.live);
        std::thread::spawn(move || {
            if !set_radio_state(RadioKind::Bluetooth, target_on) {
                shell_open("ms-settings:bluetooth", None);
            }
            std::thread::sleep(std::time::Duration::from_millis(400));
            let (_, bt) = query_radios_state();
            if let (Some(actual), Ok(mut g)) = (bt, live.lock()) {
                g.bluetooth_on = actual;
            }
        });
    }

    pub fn toggle_nearby_share(&self) {
        let next = if let Ok(mut g) = self.live.lock() {
            g.airdrop_on = !g.airdrop_on;
            g.airdrop_on
        } else {
            return;
        };
        if !write_nearby_share_enabled(next) {
            shell_open("ms-settings:crossdevice", None);
        }
    }

    pub fn set_volume(&self, v: f32) {
        let clamped = v.clamp(0.0, 1.0);
        if let Ok(mut g) = self.live.lock() {
            g.volume = clamped;
            if clamped > 0.01 {
                g.muted = false;
            }
        }
        wasapi_set_volume(clamped);
    }

    pub fn toggle_mute(&self) {
        let new_muted = wasapi_toggle_mute();
        if let Ok(mut g) = self.live.lock() {
            if let Some(m) = new_muted {
                g.muted = m;
            } else {
                g.muted = !g.muted;
            }
        }
    }

    pub fn set_brightness(&self, v: f32) {
        let clamped = v.clamp(0.05, 1.0);
        if let Ok(mut g) = self.live.lock() {
            g.brightness = clamped;
        }
        let pct = (clamped * 100.0).round() as u32;
        let _ = self.brightness_tx.send(pct);
    }

    pub fn toggle_timer(&mut self) {
        if self.timer_end.is_some() {
            self.timer_end = None;
        } else {
            self.timer_end = Some(Instant::now() + std::time::Duration::from_secs(300));
        }
    }

    pub fn timer_short(&mut self) -> Option<String> {
        let end = self.timer_end?;
        let now = Instant::now();
        if now >= end {
            self.timer_end = None;
            return None;
        }
        let secs = (end - now).as_secs();
        Some(tabular_time(secs / 60, secs % 60))
    }
}

struct SmtcSnapshot {
    title: String,
    artist: String,
    playing: bool,
    progress: f32,
    pos_label: String,
    dur_label: String,
    new_art: Option<(String, Option<Canvas>)>,
}

fn apply_smtc_snapshot(g: &mut LiveSysInfo, snap: Option<SmtcSnapshot>) {
    if let Some(s) = snap {
        g.media_title = s.title;
        g.media_artist = s.artist;
        g.media_playing = s.playing;
        g.media_progress = s.progress;
        g.media_pos_label = s.pos_label;
        g.media_dur_label = s.dur_label;
        if let Some((key, art)) = s.new_art {
            g.media_art_key = key;
            g.media_art = art;
        }
    }
}

fn read_smtc_timeline(session: &GlobalSystemMediaTransportControlsSession) -> (f32, String, String) {
    if let Ok(tl) = session.GetTimelineProperties() {
        let start_100ns = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
        let end_100ns = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
        let pos_100ns = tl.Position().map(|t| t.Duration).unwrap_or(0);
        let dur_secs = ((end_100ns - start_100ns).max(0) / 10_000_000) as u64;
        let pos_secs = ((pos_100ns - start_100ns).max(0) / 10_000_000) as u64;
        if dur_secs > 0 {
            let p = (pos_secs as f32 / dur_secs as f32).clamp(0.0, 1.0);
            return (
                p,
                tabular_time(pos_secs / 60, pos_secs % 60),
                tabular_time(dur_secs / 60, dur_secs % 60),
            );
        }
    }
    (0.0, "00:00".to_string(), "00:00".to_string())
}

fn read_thumbnail_canvas(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Canvas> {
    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as usize;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size as u32).ok()?.get().ok()?;
    let mut bytes = vec![0u8; size];
    reader.ReadBytes(&mut bytes).ok()?;
    let _ = reader.Close();
    decode_image_bytes_to_canvas(&bytes, 76, 76)
}

fn query_smtc_media(prev_key: &str) -> Option<SmtcSnapshot> {
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .ok()?
        .get()
        .ok()?;
    let session = mgr.GetCurrentSession().ok()?;
    let info = session.GetPlaybackInfo().ok()?;
    let playing = info.PlaybackStatus().ok()?
        == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.trim().is_empty() {
        return None;
    }
    let artist_raw = props.Artist().ok().map(|s| s.to_string()).unwrap_or_default();
    let artist = if artist_raw.trim().is_empty() {
        "Now Playing".to_string()
    } else {
        artist_raw
    };
    let (progress, pos_label, dur_label) = read_smtc_timeline(&session);

    let key = format!("{}|{}", title, artist);
    let new_art = if key != prev_key {
        Some((key, read_thumbnail_canvas(&props)))
    } else {
        None
    };

    Some(SmtcSnapshot {
        title,
        artist,
        playing,
        progress,
        pos_label,
        dur_label,
        new_art,
    })
}

pub fn media_toggle(cc: &ControlCenterState) {
    let cc_live = Arc::clone(&cc.live);
    std::thread::spawn(move || {
        let ok = (|| -> Option<()> {
            let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()?
                .get()
                .ok()?;
            let s = mgr.GetCurrentSession().ok()?;
            let _ = s.TryTogglePlayPauseAsync().ok()?.get();
            Some(())
        })();
        if ok.is_none() {
            media_play_pause();
        }
        std::thread::sleep(std::time::Duration::from_millis(90));
        let prev = cc_live.lock().map(|g| g.media_art_key.clone()).unwrap_or_default();
        let snap = query_smtc_media(&prev);
        if let Ok(mut g) = cc_live.lock() {
            apply_smtc_snapshot(&mut g, snap);
        }
    });
}

pub fn media_prev(cc: &ControlCenterState) {
    let cc_live = Arc::clone(&cc.live);
    std::thread::spawn(move || {
        let ok = (|| -> Option<()> {
            let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()?
                .get()
                .ok()?;
            let s = mgr.GetCurrentSession().ok()?;
            let _ = s.TrySkipPreviousAsync().ok()?.get();
            Some(())
        })();
        if ok.is_none() {
            send_media_key(VK_MEDIA_PREV_TRACK.0 as u8);
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
        let prev = cc_live.lock().map(|g| g.media_art_key.clone()).unwrap_or_default();
        let snap = query_smtc_media(&prev);
        if let Ok(mut g) = cc_live.lock() {
            apply_smtc_snapshot(&mut g, snap);
        }
    });
}

pub fn media_next(cc: &ControlCenterState) {
    let cc_live = Arc::clone(&cc.live);
    std::thread::spawn(move || {
        let ok = (|| -> Option<()> {
            let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()?
                .get()
                .ok()?;
            let s = mgr.GetCurrentSession().ok()?;
            let _ = s.TrySkipNextAsync().ok()?.get();
            Some(())
        })();
        if ok.is_none() {
            send_media_key(VK_MEDIA_NEXT_TRACK.0 as u8);
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
        let prev = cc_live.lock().map(|g| g.media_art_key.clone()).unwrap_or_default();
        let snap = query_smtc_media(&prev);
        if let Ok(mut g) = cc_live.lock() {
            apply_smtc_snapshot(&mut g, snap);
        }
    });
}

fn query_radios_state() -> (Option<bool>, Option<bool>) {
    let Ok(op) = Radio::GetRadiosAsync() else {
        return (None, None);
    };
    let Ok(radios) = op.get() else {
        return (None, None);
    };
    let mut wifi = None;
    let mut bt = None;
    for r in &radios {
        if let (Ok(kind), Ok(state)) = (r.Kind(), r.State()) {
            let is_on = state == RadioState::On;
            if kind == RadioKind::WiFi && wifi.is_none() {
                wifi = Some(is_on);
            } else if kind == RadioKind::Bluetooth && bt.is_none() {
                bt = Some(is_on);
            }
        }
    }
    (wifi, bt)
}

fn set_radio_state(target_kind: RadioKind, on: bool) -> bool {
    let Ok(op) = Radio::GetRadiosAsync() else {
        return false;
    };
    let Ok(radios) = op.get() else {
        return false;
    };
    let desired = if on { RadioState::On } else { RadioState::Off };
    let mut changed = false;
    for r in &radios {
        if r.Kind().ok() == Some(target_kind) {
            if let Ok(set_op) = r.SetStateAsync(desired) {
                if set_op.get().is_ok() {
                    changed = true;
                }
            }
        }
    }
    changed
}

fn with_endpoint_volume<T, F: FnOnce(&IAudioEndpointVolume) -> Option<T>>(f: F) -> Option<T> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let vol: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        f(&vol)
    }
}

fn wasapi_get_volume() -> Option<(f32, bool)> {
    with_endpoint_volume(|vol| unsafe {
        let level = vol.GetMasterVolumeLevelScalar().ok()?;
        let muted = vol.GetMute().ok()?.as_bool();
        Some((level.clamp(0.0, 1.0), muted))
    })
}

fn wasapi_set_volume(level: f32) {
    let _ = with_endpoint_volume(|vol| unsafe {
        let _ = vol.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null());
        if level > 0.01 {
            let _ = vol.SetMute(false, std::ptr::null());
        }
        Some(())
    });
}

fn wasapi_toggle_mute() -> Option<bool> {
    with_endpoint_volume(|vol| unsafe {
        let cur = vol.GetMute().ok()?.as_bool();
        let next = !cur;
        let _ = vol.SetMute(next, std::ptr::null());
        Some(next)
    })
}

pub(crate) fn query_wifi_ssid() -> (String, bool) {
    let out = Command::new("netsh")
        .args(["wlan", "show", "interfaces"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    if let Ok(o) = out {
        let text = String::from_utf8_lossy(&o.stdout);
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("SSID") && !trimmed.starts_with("BSSID") {
                if let Some((_, val)) = trimmed.split_once(':') {
                    let ssid = val.trim();
                    if !ssid.is_empty() {
                        return (ssid.to_string(), true);
                    }
                }
            }
        }
    }
    ("Off".to_string(), false)
}

fn query_wmi_brightness() -> Option<f32> {
    let out = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-Command",
            "(Get-WmiObject -Namespace root/WMI -Class WmiMonitorBrightness).CurrentBrightness",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let txt = String::from_utf8_lossy(&out.stdout);
    let val: f32 = txt.trim().parse().ok()?;
    Some((val / 100.0).clamp(0.0, 1.0))
}

pub fn launch_calculator() {
    shell_open("calc.exe", None);
}

pub fn launch_screen_capture() {
    shell_open("ms-screenclip:", None);
}

pub fn clamped_popover_pos(anchor_hwnd: HWND, bar_h: i32, open_t: f32) -> (i32, i32) {
    unsafe {
        let hmon = MonitorFromWindow(anchor_hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: bar_h,
                right: crate::appbar::screen_width(),
                bottom: crate::appbar::screen_height(),
            }
        };
        let slide_y = ((1.0 - open_t.clamp(0.0, 1.0)) * -10.0).round() as i32;
        let desired_x = work.right - CC_W - 8;
        let desired_y = (work.top.max(bar_h)) + 6 + slide_y;

        let x = desired_x.clamp(work.left + 6, (work.right - CC_W - 6).max(work.left + 6));
        let y = desired_y.clamp(work.top.min(bar_h), (work.bottom - CC_H - 6).max(bar_h));
        (x, y)
    }
}

const LEFT_X: f32 = TOKENS.pad_outer as f32 - 4.0;
const COL_W: f32 = 152.0;
const RIGHT_X: f32 = 176.0;
const RIGHT_W: f32 = 156.0;
const FULL_W: f32 = 320.0;

/// Exact per-card GPU HostBackdrop clip geometry matching all 14 floating Control Center modules.
pub fn control_center_glass_cards() -> Vec<GlassCardRect> {
    vec![
        GlassCardRect::new(LEFT_X, 8.0, COL_W, 68.0, 34.0),         // Wi-Fi pill
        GlassCardRect::new(15.0, 89.0, 62.0, 62.0, 31.0),           // Bluetooth circle
        GlassCardRect::new(99.0, 89.0, 62.0, 62.0, 31.0),           // AirDrop circle
        GlassCardRect::new(RIGHT_X, 8.0, RIGHT_W, 146.0, 28.0),     // Now Playing card
        GlassCardRect::new(LEFT_X, 166.0, COL_W, 66.0, 33.0),       // Focus pill
        GlassCardRect::new(178.0, 168.0, 62.0, 62.0, 31.0),         // Traffic Lights circle
        GlassCardRect::new(268.0, 168.0, 62.0, 62.0, 31.0),         // Dock Auto-Hide circle
        GlassCardRect::new(LEFT_X, 244.0, FULL_W, 68.0, 24.0),      // Display slider card
        GlassCardRect::new(LEFT_X, 324.0, FULL_W, 68.0, 24.0),      // Sound slider card
        GlassCardRect::new(15.0, 407.0, 62.0, 62.0, 31.0),          // Theme circle
        GlassCardRect::new(99.0, 407.0, 62.0, 62.0, 31.0),          // Calc circle
        GlassCardRect::new(183.0, 407.0, 62.0, 62.0, 31.0),         // Timer circle
        GlassCardRect::new(267.0, 407.0, 62.0, 62.0, 31.0),         // Capture circle
        GlassCardRect::new(106.0, 488.0, 132.0, 28.0, TOKENS.r_pill.min(14.0)), // Settings pill
    ]
}

const DISP_SLIDER_X: f32 = 46.0;
const DISP_SLIDER_W: f32 = 250.0;
const SOUND_SLIDER_X: f32 = 44.0;
const SOUND_SLIDER_W: f32 = 222.0;

pub fn brightness_from_x(lx: i32) -> f32 {
    ((lx as f32 - DISP_SLIDER_X) / DISP_SLIDER_W).clamp(0.0, 1.0)
}

pub fn volume_from_x(lx: i32) -> f32 {
    ((lx as f32 - SOUND_SLIDER_X) / SOUND_SLIDER_W).clamp(0.0, 1.0)
}

fn body_hover(base: Rgba, hovered: bool) -> Rgba {
    if hovered {
        Rgba::new(
            base.r.saturating_add(12),
            base.g.saturating_add(12),
            base.b.saturating_add(14),
            base.a.saturating_add(16),
        )
    } else {
        base
    }
}

/// Build the full optical Liquid Glass Control Center `Canvas` once (at settled anchor position).
/// During open/close animations, callers simply call `canvas.present_alpha(...)` — zero SDF/blur
/// recomputation on CPU, giving silky 60–120 FPS collapse & expand!
pub fn render_control_center_canvas(
    anchor_hwnd: HWND,
    bar_h: i32,
    cfg: &Config,
    cc: &mut ControlCenterState,
    backdrop: Option<&BackdropBuffer>,
) -> Canvas {
    let (wx, wy) = clamped_popover_pos(anchor_hwnd, bar_h, 1.0);
    let theme = Theme::from_dark(cfg.dark_mode);
    let live = cc.live.lock().map(|g| g.clone()).unwrap_or_default();
    let timer_str = cc.timer_short();

    let mut c = Canvas::new(CC_W, CC_H);
    c.clear(Rgba::new(0, 0, 0, 0));

    let blue = theme.accent;
    let white = Rgba::rgb(255, 255, 255);

    // 1. Wi-Fi Capsule Pill
    c.draw_liquid_glass_panel(
        LEFT_X,
        8.0,
        COL_W,
        68.0,
        34.0,
        wx,
        wy,
        backdrop,
        body_hover(theme.glass_body, cc.hovered == CcHit::Wifi),
        theme.glass_sheen,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    if live.wifi_connected {
        c.fill_circle(46.0, 42.0, 22.0, white);
        c.draw_wifi_icon_themed(46.0, 47.0, blue);
    } else {
        c.fill_circle(46.0, 42.0, 22.0, Rgba::new(255, 255, 255, 38));
        c.draw_wifi_icon_themed(46.0, 47.0, theme.icon_fg);
    }
    c.draw_text("Wi-Fi", 76, 23, 78, 18, 13, 2, 0, theme.text_primary);
    c.draw_text(&live.wifi_ssid, 76, 41, 78, 16, 11, 0, 0, theme.text_secondary);

    // 2. Bluetooth & Nearby Share (LAN/AirDrop) Circles (sleek proportional radii matching Focus/bottom row)
    c.draw_liquid_glass_circle(
        46.0,
        120.0,
        31.0,
        wx,
        wy,
        live.bluetooth_on,
        cc.hovered == CcHit::Bluetooth,
        backdrop,
        theme.glass_body,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    c.draw_bluetooth_icon_scaled(
        46.0,
        120.0,
        0.90,
        if live.bluetooth_on { blue } else { theme.icon_fg },
    );

    c.draw_liquid_glass_circle(
        130.0,
        120.0,
        31.0,
        wx,
        wy,
        live.airdrop_on,
        cc.hovered == CcHit::AirDrop,
        backdrop,
        theme.glass_body,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    c.draw_airdrop_icon(
        130.0,
        119.0,
        if live.airdrop_on { blue } else { theme.icon_fg },
    );

    // 3. Now Playing Square Card (Genuine SMTC Album Art clipped cleanly to rounded border!)
    c.draw_liquid_glass_panel(
        RIGHT_X,
        8.0,
        RIGHT_W,
        146.0,
        28.0,
        wx,
        wy,
        backdrop,
        body_hover(theme.glass_body, cc.hovered == CcHit::MediaCard),
        theme.glass_sheen,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    if let Some(ref art) = live.media_art {
        c.blit_scaled_rounded(art, 192.0, 22.0, 44.0, 44.0, 10.0);
        c.stroke_rounded_rect(192.0, 22.0, 44.0, 44.0, 10.0, 0.8, Rgba::new(255, 255, 255, 34));
    } else {
        c.fill_rounded_rect_grad(
            192.0,
            22.0,
            44.0,
            44.0,
            10.0,
            Rgba::new(255, 255, 255, 42),
            Rgba::new(255, 255, 255, 18),
        );
        c.fill_circle(210.0, 48.0, 3.0, theme.text_secondary);
        c.fill_circle(220.0, 46.0, 3.0, theme.text_secondary);
        c.draw_line(212.5, 48.0, 212.5, 34.0, 1.5, theme.text_secondary);
        c.draw_line(222.5, 46.0, 222.5, 32.0, 1.5, theme.text_secondary);
        c.draw_line(212.5, 34.0, 222.5, 32.0, 2.2, theme.text_secondary);
        c.stroke_rounded_rect(192.0, 22.0, 44.0, 44.0, 10.0, 0.8, Rgba::new(255, 255, 255, 28));
    }

    c.draw_text(&live.media_title, 192, 73, 126, 18, 13, 2, 0, theme.text_primary);
    c.draw_text(&live.media_artist, 192, 90, 126, 16, 11, 0, 0, theme.text_secondary);

    let cy_m = 126.0;
    let prev_col = if cc.hovered == CcHit::MediaPrev { white } else { theme.text_secondary };
    c.fill_triangle(206.0, cy_m, 214.0, cy_m - 5.5, 214.0, cy_m + 5.5, prev_col);
    c.fill_triangle(214.0, cy_m, 222.0, cy_m - 5.5, 222.0, cy_m + 5.5, prev_col);

    if live.media_playing {
        c.fill_rounded_rect(248.5, cy_m - 7.5, 4.0, 15.0, 1.4, theme.icon_fg);
        c.fill_rounded_rect(255.5, cy_m - 7.5, 4.0, 15.0, 1.4, theme.icon_fg);
    } else {
        c.fill_triangle(248.0, cy_m - 8.5, 248.0, cy_m + 8.5, 262.5, cy_m, theme.icon_fg);
    }

    let next_col = if cc.hovered == CcHit::MediaNext { white } else { theme.text_secondary };
    c.fill_triangle(294.0, cy_m, 286.0, cy_m - 5.5, 286.0, cy_m + 5.5, next_col);
    c.fill_triangle(302.0, cy_m, 294.0, cy_m - 5.5, 294.0, cy_m + 5.5, next_col);

    // 4. Focus Pill + 2 Right Circular Toggles
    c.draw_liquid_glass_panel(
        LEFT_X,
        166.0,
        COL_W,
        66.0,
        33.0,
        wx,
        wy,
        backdrop,
        body_hover(theme.glass_body, cc.hovered == CcHit::FocusDnd),
        theme.glass_sheen,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    if cc.dnd_active {
        c.fill_circle(45.0, 199.0, 20.0, white);
        c.draw_moon_icon(45.0, 199.0, Rgba::rgb(94, 92, 230));
    } else {
        c.fill_circle(45.0, 199.0, 20.0, Rgba::new(255, 255, 255, 38));
        c.draw_moon_icon(45.0, 199.0, theme.icon_fg);
    }
    c.draw_text("Focus", 74, 190, 78, 18, 13, 2, 0, theme.text_primary);

    c.draw_liquid_glass_circle(
        209.0,
        199.0,
        31.0,
        wx,
        wy,
        cfg.traffic_lights_enabled,
        cc.hovered == CcHit::StageTraffic,
        backdrop,
        theme.glass_body,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    c.draw_stage_icon(
        209.0,
        199.0,
        if cfg.traffic_lights_enabled { blue } else { theme.icon_fg },
    );

    c.draw_liquid_glass_circle(
        299.0,
        199.0,
        31.0,
        wx,
        wy,
        cfg.dock_auto_hide,
        cc.hovered == CcHit::OverlapDockHide,
        backdrop,
        theme.glass_body,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    c.draw_overlapping_windows_icon(
        299.0,
        199.0,
        if cfg.dock_auto_hide { blue } else { theme.icon_fg },
    );

    // 5. Display Capsule
    c.draw_liquid_glass_panel(
        LEFT_X,
        244.0,
        FULL_W,
        68.0,
        24.0,
        wx,
        wy,
        backdrop,
        theme.glass_body,
        theme.glass_sheen,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    c.draw_text("Display", 28, 253, 140, 18, 13, 2, 0, theme.text_primary);
    c.draw_sun_icon(29.0, 290.0, 0.78, theme.text_secondary);
    c.draw_thin_slider(DISP_SLIDER_X, 290.0, DISP_SLIDER_W, live.brightness, theme.track_off);
    c.draw_sun_icon(313.0, 290.0, 1.0, theme.icon_fg);

    // 6. Sound Capsule
    c.draw_liquid_glass_panel(
        LEFT_X,
        324.0,
        FULL_W,
        68.0,
        24.0,
        wx,
        wy,
        backdrop,
        theme.glass_body,
        theme.glass_sheen,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    c.draw_text("Sound", 28, 333, 140, 18, 13, 2, 0, theme.text_primary);
    c.draw_volume_icon(25.0, 364.0, theme.text_secondary, false);
    let eff_vol = if live.muted { 0.0 } else { live.volume };
    c.draw_thin_slider(SOUND_SLIDER_X, 370.0, SOUND_SLIDER_W, eff_vol, theme.track_off);
    c.draw_volume_icon(276.0, 364.0, theme.icon_fg, true);
    let mute_bg = if live.muted {
        theme.danger
    } else {
        Rgba::new(255, 255, 255, 52)
    };
    c.fill_circle(310.0, 370.0, 11.5, mute_bg);
    c.draw_airdrop_icon(310.0, 369.0, white);

    // 7. Four Bottom Circular Modules
    c.draw_liquid_glass_circle(
        46.0,
        438.0,
        31.0,
        wx,
        wy,
        !cfg.dark_mode,
        cc.hovered == CcHit::CircleTheme,
        backdrop,
        theme.glass_body,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    c.draw_contrast_icon(46.0, 438.0, if !cfg.dark_mode { blue } else { theme.icon_fg });

    c.draw_liquid_glass_circle(
        130.0,
        438.0,
        31.0,
        wx,
        wy,
        false,
        cc.hovered == CcHit::CircleCalc,
        backdrop,
        theme.glass_body,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    c.draw_calc_icon(130.0, 438.0, theme.icon_fg);

    let timer_on = timer_str.is_some();
    c.draw_liquid_glass_circle(
        214.0,
        438.0,
        31.0,
        wx,
        wy,
        timer_on,
        cc.hovered == CcHit::CircleTimer,
        backdrop,
        theme.glass_body,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    if let Some(ref ts) = timer_str {
        c.draw_text(ts, 184, 429, 60, 18, 12, 3, 1, blue);
    } else {
        c.draw_timer_icon(214.0, 438.0, theme.icon_fg);
    }

    c.draw_liquid_glass_circle(
        298.0,
        438.0,
        31.0,
        wx,
        wy,
        false,
        cc.hovered == CcHit::CircleCapture,
        backdrop,
        theme.glass_body,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    c.draw_capture_icon(298.0, 438.0, theme.icon_fg);

    // 8. Centered "Settings & Restore" Liquid Glass pill
    c.draw_liquid_glass_panel(
        106.0,
        488.0,
        132.0,
        28.0,
        TOKENS.r_pill.min(14.0),
        wx,
        wy,
        backdrop,
        body_hover(theme.glass_body, cc.hovered == CcHit::EditControls),
        theme.glass_sheen,
        theme.glass_border,
        theme.glass_shadow,
        cfg.dark_mode,
    );
    c.draw_text("Settings & Restore", 106, 488, 132, 28, 11, 1, 1, theme.text_primary);

    c
}

#[allow(dead_code)]
pub fn render_control_center(
    hwnd: HWND,
    anchor_hwnd: HWND,
    bar_h: i32,
    cfg: &Config,
    cc: &mut ControlCenterState,
    backdrop: Option<&BackdropBuffer>,
) {
    let t = cc.open_t.clamp(0.0, 1.0);
    if t <= 0.01 {
        return;
    }
    let (wx, wy) = clamped_popover_pos(anchor_hwnd, bar_h, t);
    let c = render_control_center_canvas(anchor_hwnd, bar_h, cfg, cc, backdrop);
    let alpha = (t * 255.0).round().clamp(0.0, 255.0) as u8;
    c.present_alpha(hwnd, wx, wy, alpha);
}

#[inline]
fn in_circle(lx: i32, ly: i32, cx: f32, cy: f32, r: f32) -> bool {
    let dx = lx as f32 - cx;
    let dy = ly as f32 - cy;
    dx * dx + dy * dy <= r * r
}

pub fn hit_test_control_center(lx: i32, ly: i32) -> CcHit {
    if lx >= 12 && lx <= 164 && ly >= 8 && ly <= 76 {
        return CcHit::Wifi;
    }
    if in_circle(lx, ly, 46.0, 120.0, 34.0) {
        return CcHit::Bluetooth;
    }
    if in_circle(lx, ly, 130.0, 120.0, 34.0) {
        return CcHit::AirDrop;
    }
    if lx >= 176 && lx <= 332 && ly >= 8 && ly <= 154 {
        if ly >= 110 && ly <= 146 {
            if lx < 234 {
                return CcHit::MediaPrev;
            }
            if lx <= 274 {
                return CcHit::MediaPlayPause;
            }
            return CcHit::MediaNext;
        }
        return CcHit::MediaCard;
    }
    if lx >= 12 && lx <= 164 && ly >= 166 && ly <= 232 {
        return CcHit::FocusDnd;
    }
    if in_circle(lx, ly, 209.0, 199.0, 33.0) {
        return CcHit::StageTraffic;
    }
    if in_circle(lx, ly, 299.0, 199.0, 33.0) {
        return CcHit::OverlapDockHide;
    }
    if lx >= 12 && lx <= 332 && ly >= 244 && ly <= 312 {
        return CcHit::BrightnessSlider;
    }
    if lx >= 12 && lx <= 332 && ly >= 324 && ly <= 392 {
        if in_circle(lx, ly, 310.0, 370.0, 16.0) {
            return CcHit::VolumeMuteBtn;
        }
        return CcHit::VolumeSlider;
    }
    if in_circle(lx, ly, 46.0, 438.0, 33.0) {
        return CcHit::CircleTheme;
    }
    if in_circle(lx, ly, 130.0, 438.0, 33.0) {
        return CcHit::CircleCalc;
    }
    if in_circle(lx, ly, 214.0, 438.0, 33.0) {
        return CcHit::CircleTimer;
    }
    if in_circle(lx, ly, 298.0, 438.0, 33.0) {
        return CcHit::CircleCapture;
    }
    if lx >= 102 && lx <= 242 && ly >= 484 && ly <= 520 {
        return CcHit::EditControls;
    }
    CcHit::None
}
