use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_BINARY, REG_DWORD,
    REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::Foundation::LPARAM;
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOW,
};

/// `ABS_AUTOHIDE` flag for `ABM_GETSTATE` / `ABM_SETSTATE`.
const ABS_AUTOHIDE: u32 = 0x1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub active_mode: bool,
    pub dark_mode: bool,
    /// macOS 27 Liquid Glass slider: `0.0` (Ultra Clear) .. `0.5` (Regular) .. `1.0` (Tinted/Frosted).
    pub glass_tint: f32,
    pub topbar_enabled: bool,
    pub notch_enabled: bool,
    pub notch_auto_expand: bool,
    pub dock_enabled: bool,
    pub dock_auto_hide: bool,
    pub dock_icon_size: i32,
    pub dock_magnification: bool,
    pub rounded_corners_enabled: bool,
    pub traffic_lights_enabled: bool,
    pub hide_taskbar: bool,
    pub safe_registry_tweaks: bool,
    pub start_with_windows: bool,
    pub pinned_apps: Vec<String>,
    pub traffic_exclusions: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            active_mode: true,
            dark_mode: true,
            glass_tint: 0.18,
            topbar_enabled: true,
            notch_enabled: true,
            notch_auto_expand: true,
            dock_enabled: true,
            dock_auto_hide: false,
            dock_icon_size: 44,
            dock_magnification: true,
            rounded_corners_enabled: true,
            traffic_lights_enabled: false,
            hide_taskbar: true,
            safe_registry_tweaks: false,
            start_with_windows: false,
            pinned_apps: vec![
                "libraries".to_string(),
                "browser".to_string(),
                "terminal".to_string(),
                "editor".to_string(),
                "figma".to_string(),
                "discord".to_string(),
                "linkedin".to_string(),
                "whatsapp".to_string(),
                "word".to_string(),
                "excel".to_string(),
                "blender".to_string(),
                "aftereffects".to_string(),
                "photoshop".to_string(),
            ],
            traffic_exclusions: vec![
                "brave.exe".to_string(),
                "antigravity.exe".to_string(),
                "code.exe".to_string(),
                "chrome.exe".to_string(),
                "msedge.exe".to_string(),
                "discord.exe".to_string(),
                "spotify.exe".to_string(),
                "steamwebhelper.exe".to_string(),
                "applicationframehost.exe".to_string(),
                "antigravity".to_string(),
                "visual studio code".to_string(),
            ],
        }
    }
}

/// Complete snapshot of every Windows registry/shell value MacyShell can ever touch.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RegistrySnapshot {
    pub taskbar_auto_hide_byte: Option<u8>,
    /// Original `ABM_GETSTATE` value of the Windows taskbar (auto-hide / always-on-top bits).
    pub taskbar_abm_state: Option<u32>,
    pub taskbar_al: Option<u32>,
    pub near_share_policy: Option<u32>,
    pub cdp_session_policy: Option<u32>,
    pub tweaks_applied: bool,
    pub snapshot_taken: bool,
}

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    let dir = PathBuf::from(base).join("MacyShell");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn receive_drop_dir() -> PathBuf {
    let prof = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".to_string());
    let dir = PathBuf::from(prof).join("Downloads").join("MacyDrop");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

pub fn snapshot_path() -> PathBuf {
    app_data_dir().join("snapshot.json")
}

pub fn load_config() -> Config {
    match fs::read_to_string(config_path()) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => {
            let cfg = Config::default();
            save_config(&cfg);
            cfg
        }
    }
}

pub fn save_config(cfg: &Config) {
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(config_path(), json);
    }
}

pub fn load_snapshot() -> RegistrySnapshot {
    match fs::read_to_string(snapshot_path()) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => RegistrySnapshot::default(),
    }
}

pub fn save_snapshot(snap: &RegistrySnapshot) {
    if let Ok(json) = serde_json::to_string_pretty(snap) {
        let _ = fs::write(snapshot_path(), json);
    }
}

fn taskbar_abm_state() -> u32 {
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        SHAppBarMessage(ABM_GETSTATE, &mut abd) as u32
    }
}

fn set_taskbar_abm_state(state: u32) {
    unsafe {
        let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) else {
            return;
        };
        if tray.0.is_null() {
            return;
        }
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: tray,
            lParam: LPARAM(state as isize),
            ..Default::default()
        };
        let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
    }
}

/// Cheap guard for the fast timer: Explorer may re-show an auto-hidden taskbar on edge hover.
pub fn enforce_taskbar_hidden() {
    unsafe {
        for cls in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            if let Ok(h) = FindWindowW(cls, PCWSTR::null()) {
                if !h.0.is_null() && IsWindowVisible(h).as_bool() {
                    let _ = ShowWindow(h, SW_HIDE);
                }
            }
        }
    }
}

/// Hide/show the Windows taskbar. A merely hidden taskbar still reserves its 48px work area,
/// so while hidden it is switched to auto-hide (runtime `ABM_SETSTATE`, snapshotted first) and
/// the original state is put back when shown again.
pub fn set_taskbar_visible(visible: bool) {
    if visible {
        let snap = load_snapshot();
        if let Some(orig) = snap.taskbar_abm_state {
            if taskbar_abm_state() & ABS_AUTOHIDE != orig & ABS_AUTOHIDE {
                set_taskbar_abm_state(orig);
            }
        }
    } else {
        let cur = taskbar_abm_state();
        if cur & ABS_AUTOHIDE == 0 {
            let mut snap = load_snapshot();
            if snap.taskbar_abm_state.is_none() {
                snap.taskbar_abm_state = Some(cur);
                save_snapshot(&snap);
            }
            set_taskbar_abm_state(cur | ABS_AUTOHIDE);
        }
    }
    unsafe {
        let cmd = if visible { SW_SHOW } else { SW_HIDE };
        if let Ok(primary) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            if !primary.0.is_null() {
                let _ = ShowWindow(primary, cmd);
            }
        }
        if let Ok(secondary) = FindWindowW(w!("Shell_SecondaryTrayWnd"), PCWSTR::null()) {
            if !secondary.0.is_null() {
                let _ = ShowWindow(secondary, cmd);
            }
        }
    }
}

fn read_hkcu_dword(subkey: PCWSTR, value_name: PCWSTR) -> Option<u32> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut val: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let mut typ = REG_VALUE_TYPE::default();
        let res = RegQueryValueExW(
            hkey,
            value_name,
            None,
            Some(&mut typ),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        );
        let _ = RegCloseKey(hkey);
        if res.is_ok() && typ == REG_DWORD {
            Some(val)
        } else {
            None
        }
    }
}

fn write_hkcu_dword(subkey: PCWSTR, value_name: PCWSTR, val: u32) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_err()
        {
            return false;
        }
        let bytes = val.to_le_bytes();
        let res = RegSetValueExW(hkey, value_name, 0, REG_DWORD, Some(&bytes));
        let _ = RegCloseKey(hkey);
        res.is_ok()
    }
}

fn read_stuck_rects3() -> Option<Vec<u8>> {
    unsafe {
        let mut hkey = HKEY::default();
        let sub = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StuckRects3");
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut size: u32 = 0;
        let mut typ = REG_VALUE_TYPE::default();
        if RegQueryValueExW(hkey, w!("Settings"), None, Some(&mut typ), None, Some(&mut size))
            .is_err()
            || typ != REG_BINARY
            || size < 9
        {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let res = RegQueryValueExW(
            hkey,
            w!("Settings"),
            None,
            Some(&mut typ),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        );
        let _ = RegCloseKey(hkey);
        if res.is_ok() {
            Some(buf)
        } else {
            None
        }
    }
}

fn write_stuck_rects3(buf: &[u8]) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let sub = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StuckRects3");
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub, 0, KEY_WRITE, &mut hkey).is_err() {
            return false;
        }
        let res = RegSetValueExW(hkey, w!("Settings"), 0, REG_BINARY, Some(buf));
        let _ = RegCloseKey(hkey);
        res.is_ok()
    }
}

pub fn ensure_snapshot(snap: &mut RegistrySnapshot) {
    if snap.taskbar_abm_state.is_none() {
        snap.taskbar_abm_state = Some(taskbar_abm_state());
        if snap.snapshot_taken {
            save_snapshot(snap);
        }
    }
    if snap.snapshot_taken {
        return;
    }
    let adv_key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let cdp_key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\CDP");
    snap.taskbar_al = read_hkcu_dword(adv_key, w!("TaskbarAl"));
    snap.taskbar_auto_hide_byte = read_stuck_rects3().and_then(|b| b.get(8).copied());
    snap.near_share_policy = read_hkcu_dword(cdp_key, w!("NearShareChannelUserAuthzPolicy"));
    snap.cdp_session_policy = read_hkcu_dword(cdp_key, w!("CdpSessionUserAuthzPolicy"));
    snap.snapshot_taken = true;
    save_snapshot(snap);
}

pub fn apply_safe_registry_tweaks(snap: &mut RegistrySnapshot) {
    ensure_snapshot(snap);
    let adv_key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let _ = write_hkcu_dword(adv_key, w!("TaskbarAl"), 1);
    snap.tweaks_applied = true;
    save_snapshot(snap);
}

pub fn read_nearby_share_enabled() -> bool {
    let cdp_key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\CDP");
    read_hkcu_dword(cdp_key, w!("NearShareChannelUserAuthzPolicy")).unwrap_or(0) > 0
}

pub fn write_nearby_share_enabled(enable: bool) -> bool {
    let cdp_key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\CDP");
    let v = if enable { 2 } else { 0 };
    write_hkcu_dword(cdp_key, w!("NearShareChannelUserAuthzPolicy"), v)
        && write_hkcu_dword(cdp_key, w!("CdpSessionUserAuthzPolicy"), v)
}

/// Check if any app is currently actively using Microphone or Webcam via Windows Privacy ConsentStore.
pub fn query_mic_camera_active() -> (bool, bool) {
    let mic = is_capability_in_use(w!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone\\NonPackaged"
    )) || is_capability_in_use(w!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone"
    ));
    let cam = is_capability_in_use(w!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\webcam\\NonPackaged"
    )) || is_capability_in_use(w!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\webcam"
    ));
    (mic, cam)
}

fn is_capability_in_use(parent_subkey: PCWSTR) -> bool {
    use windows::Win32::System::Registry::{RegEnumKeyExW, REG_QWORD};
    unsafe {
        let mut hparent = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, parent_subkey, 0, KEY_READ, &mut hparent).is_err() {
            return false;
        }
        let mut index = 0u32;
        let mut active = false;
        loop {
            let mut name_buf = [0u16; 260];
            let mut name_len = name_buf.len() as u32;
            if RegEnumKeyExW(
                hparent,
                index,
                windows::core::PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                windows::core::PWSTR::null(),
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            index += 1;
            let mut hsub = HKEY::default();
            if RegOpenKeyExW(hparent, PCWSTR(name_buf.as_ptr()), 0, KEY_READ, &mut hsub).is_ok() {
                let mut start_t: u64 = 0;
                let mut stop_t: u64 = 1;
                let mut sz1 = 8u32;
                let mut sz2 = 8u32;
                let mut t1 = REG_VALUE_TYPE::default();
                let mut t2 = REG_VALUE_TYPE::default();
                let ok1 = RegQueryValueExW(
                    hsub,
                    w!("LastUsedTimeStart"),
                    None,
                    Some(&mut t1),
                    Some(&mut start_t as *mut u64 as *mut u8),
                    Some(&mut sz1),
                )
                .is_ok()
                    && t1 == REG_QWORD;
                let ok2 = RegQueryValueExW(
                    hsub,
                    w!("LastUsedTimeStop"),
                    None,
                    Some(&mut t2),
                    Some(&mut stop_t as *mut u64 as *mut u8),
                    Some(&mut sz2),
                )
                .is_ok()
                    && t2 == REG_QWORD;
                let _ = RegCloseKey(hsub);
                if ok1 && ok2 && start_t > 0 && stop_t == 0 {
                    active = true;
                    break;
                }
            }
        }
        let _ = RegCloseKey(hparent);
        active
    }
}

pub fn restore_registry_defaults(snap: &mut RegistrySnapshot) {
    let adv_key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let cdp_key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\CDP");
    if snap.snapshot_taken {
        if let Some(orig_al) = snap.taskbar_al {
            let _ = write_hkcu_dword(adv_key, w!("TaskbarAl"), orig_al);
        }
        if let Some(orig_ns) = snap.near_share_policy {
            let _ = write_hkcu_dword(cdp_key, w!("NearShareChannelUserAuthzPolicy"), orig_ns);
        }
        if let Some(orig_cdp) = snap.cdp_session_policy {
            let _ = write_hkcu_dword(cdp_key, w!("CdpSessionUserAuthzPolicy"), orig_cdp);
        }
        if let Some(orig_byte) = snap.taskbar_auto_hide_byte {
            if let Some(mut buf) = read_stuck_rects3() {
                if buf.len() > 8 && buf[8] != orig_byte {
                    buf[8] = orig_byte;
                    let _ = write_stuck_rects3(&buf);
                }
            }
        }
    }
    snap.tweaks_applied = false;
    save_snapshot(snap);
}

pub fn restore_windows_everything(cfg: &mut Config, snap: &mut RegistrySnapshot) {
    cfg.active_mode = false;
    cfg.topbar_enabled = false;
    cfg.notch_enabled = false;
    cfg.dock_enabled = false;
    cfg.rounded_corners_enabled = false;
    cfg.traffic_lights_enabled = false;
    cfg.hide_taskbar = false;
    cfg.safe_registry_tweaks = false;
    save_config(cfg);
    restore_registry_defaults(snap);
    set_taskbar_visible(true);
}

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VAL: PCWSTR = w!("MacyShell");

/// Check whether MacyShell is registered to launch on Windows sign-in (`HKCU\...\Run`).
pub fn is_startup_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, 0, KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let mut vtype = REG_VALUE_TYPE(0);
        let mut sz = 0u32;
        let ok = RegQueryValueExW(hkey, RUN_VAL, None, Some(&mut vtype), None, Some(&mut sz)).is_ok()
            && sz > 2;
        let _ = RegCloseKey(hkey);
        ok
    }
}

/// Register or remove MacyShell in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (zero admin).
pub fn set_startup_enabled(enable: bool) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_err()
        {
            return false;
        }
        let ok = if enable {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\"", exe.to_string_lossy());
                let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
                let bytes =
                    std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                RegSetValueExW(hkey, RUN_VAL, 0, REG_SZ, Some(bytes)).is_ok()
            } else {
                false
            }
        } else {
            let _ = RegDeleteValueW(hkey, RUN_VAL);
            true
        };
        let _ = RegCloseKey(hkey);
        ok
    }
}
