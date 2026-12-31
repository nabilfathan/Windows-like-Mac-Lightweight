use crate::backdrop::BackdropBuffer;
use crate::canvas::{Canvas, Rgba};
use crate::gpu_glass::GlassCardRect;
use crate::macos_icons;
use crate::state::Config;
use crate::theme::{Theme, TOKENS};
use crate::tray::shell_open;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SetForegroundWindow,
    ShowWindow, GWL_EXSTYLE, SW_MINIMIZE, SW_RESTORE, WM_CLOSE, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW,
};

pub const DOCK_PAD_X: i32 = 18;
pub const DOCK_PAD_TOP: i32 = 10;
pub const DOCK_PAD_BOTTOM: i32 = 13;
pub const DOCK_TOP_PAD: i32 = 44;
pub const DOCK_BOTTOM_MARGIN: i32 = 8;
/// Breathing room between a maximized window's bottom edge and the top of the dock pill.
pub const DOCK_WINDOW_GAP: i32 = 4;

/// Total pill height for an icon size with Yadokari-style top/bottom breathing room.
#[inline]
pub fn dock_pill_height(icon_size: i32) -> i32 {
    icon_size + DOCK_PAD_TOP + DOCK_PAD_BOTTOM
}

/// Work-area height to reserve so maximized windows end right above the dock pill.
pub fn dock_reserved_h(cfg: &Config) -> i32 {
    dock_pill_height(cfg.dock_icon_size.clamp(38, 54)) + DOCK_BOTTOM_MARGIN + DOCK_WINDOW_GAP
}

#[derive(Clone)]
pub struct DockItem {
    pub key: String,
    pub label: String,
    pub cmd: String,
    pub arg: Option<String>,
    pub exe_match: String,
    pub is_settings: bool,
    pub is_libraries: bool,
    pub is_trash: bool,
    pub is_pinned: bool,
    pub hwnd: Option<HWND>,
    pub sprite: Canvas,
}

fn get_hwnd_class(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 128];
        let len = GetClassNameW(hwnd, &mut buf);
        if len <= 0 {
            return String::new();
        }
        OsString::from_wide(&buf[..len as usize])
            .to_string_lossy()
            .into_owned()
    }
}

pub fn get_hwnd_exe_full(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let hproc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let mut sz = buf.len() as u32;
        let ok =
            QueryFullProcessImageNameW(hproc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut sz)
                .is_ok();
        let _ = CloseHandle(hproc);
        if !ok || sz == 0 {
            return None;
        }
        Some(
            OsString::from_wide(&buf[..sz as usize])
                .to_string_lossy()
                .into_owned(),
        )
    }
}

fn get_hwnd_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return String::new();
        }
        OsString::from_wide(&buf[..copied as usize])
            .to_string_lossy()
            .into_owned()
    }
}

fn find_browser() -> (&'static str, &'static str, &'static str) {
    let brave = r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe";
    if Path::new(brave).exists() {
        return ("Brave", brave, "brave.exe");
    }
    let chrome = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    if Path::new(chrome).exists() {
        return ("Chrome", chrome, "chrome.exe");
    }
    (
        "Microsoft Edge",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        "msedge.exe",
    )
}

fn find_terminal() -> (&'static str, String, &'static str) {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let wt = format!(r"{}\Microsoft\WindowsApps\wt.exe", local);
        if Path::new(&wt).exists() {
            return ("Windows Terminal", wt, "windowsterminal.exe");
        }
    }
    (
        "PowerShell",
        r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe".to_string(),
        "powershell.exe",
    )
}

fn find_editor() -> Option<(&'static str, String, &'static str)> {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let agy_ide = format!(r"{}\Programs\Antigravity IDE\Antigravity IDE.exe", local);
        if Path::new(&agy_ide).exists() {
            return Some(("Antigravity", agy_ide, "antigravity ide.exe"));
        }
        let agy = format!(r"{}\Programs\Antigravity\Antigravity.exe", local);
        if Path::new(&agy).exists() {
            return Some(("Antigravity", agy, "antigravity.exe"));
        }
        let vsc = format!(r"{}\Programs\Microsoft VS Code\Code.exe", local);
        if Path::new(&vsc).exists() {
            return Some(("VS Code", vsc, "code.exe"));
        }
    }
    None
}

fn find_capcut() -> String {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let apps_dir = format!(r"{}\CapCut\Apps", local);
        if let Ok(entries) = std::fs::read_dir(&apps_dir) {
            let mut best: Option<(String, String)> = None;
            for ent in entries.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    let exe = p.join("CapCut.exe");
                    if exe.exists() {
                        let ver = ent.file_name().to_string_lossy().into_owned();
                        let path_s = exe.to_string_lossy().into_owned();
                        if best.as_ref().map(|(bv, _)| ver > *bv).unwrap_or(true) {
                            best = Some((ver, path_s));
                        }
                    }
                }
            }
            if let Some((_, p)) = best {
                return p;
            }
        }
        let direct = format!(r"{}\CapCut\Apps\CapCut.exe", local);
        if Path::new(&direct).exists() {
            return direct;
        }
    }
    r"shell:AppsFolder\c:.users.asus.appdata.local.capcut.apps.9.9.0.4252.capcut.exe".to_string()
}

fn make_pinned_item(raw_key: &str, local: &str) -> Option<DockItem> {
    let k = raw_key.trim().to_ascii_lowercase().replace(['-', '_', ' '], "");
    let item = match k.as_str() {
        "libraries" | "finder" | "explorer" => DockItem {
            key: "libraries".to_string(),
            label: "Libraries".to_string(),
            cmd: r"C:\Windows\explorer.exe".to_string(),
            arg: Some("shell:Libraries".to_string()),
            exe_match: "explorer.exe".to_string(),
            is_settings: false,
            is_libraries: true,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::libraries_icon(),
        },
        "browser" | "brave" => {
            let (lbl, path, exe) = find_browser();
            DockItem {
                key: "browser".to_string(),
                label: lbl.to_string(),
                cmd: path.to_string(),
                arg: None,
                exe_match: exe.to_string(),
                is_settings: false,
                is_libraries: false,
                is_trash: false,
                is_pinned: true,
                hwnd: None,
                sprite: macos_icons::brave_icon(path),
            }
        }
        "terminal" | "wt" | "windowsterminal" => {
            let (lbl, path, exe) = find_terminal();
            DockItem {
                key: "terminal".to_string(),
                label: lbl.to_string(),
                cmd: path,
                arg: None,
                exe_match: exe.to_string(),
                is_settings: false,
                is_libraries: false,
                is_trash: false,
                is_pinned: true,
                hwnd: None,
                sprite: macos_icons::terminal_icon(),
            }
        }
        "editor" | "antigravity" | "vscode" => {
            if k == "vscode" {
                let exe = format!(r"{}\Programs\Microsoft VS Code\Code.exe", local);
                DockItem {
                    key: "vscode".to_string(),
                    label: "VS Code".to_string(),
                    cmd: exe,
                    arg: None,
                    exe_match: "code.exe".to_string(),
                    is_settings: false,
                    is_libraries: false,
                    is_trash: false,
                    is_pinned: true,
                    hwnd: None,
                    sprite: macos_icons::vscode_icon(),
                }
            } else {
                let (lbl, path, exe) = find_editor()?;
                DockItem {
                    key: "editor".to_string(),
                    label: lbl.to_string(),
                    cmd: path.clone(),
                    arg: None,
                    exe_match: exe.to_string(),
                    is_settings: false,
                    is_libraries: false,
                    is_trash: false,
                    is_pinned: true,
                    hwnd: None,
                    sprite: macos_icons::antigravity_icon(&path),
                }
            }
        }
        "figma" => {
            let exe = format!(r"{}\Figma\Figma.exe", local);
            DockItem {
                key: "figma".to_string(),
                label: "Figma".to_string(),
                cmd: if Path::new(&exe).exists() {
                    exe
                } else {
                    "https://www.figma.com".to_string()
                },
                arg: None,
                exe_match: "figma.exe".to_string(),
                is_settings: false,
                is_libraries: false,
                is_trash: false,
                is_pinned: true,
                hwnd: None,
                sprite: macos_icons::figma_icon(),
            }
        }
        "discord" => {
            let upd = format!(r"{}\Discord\Update.exe", local);
            let exists = Path::new(&upd).exists();
            DockItem {
                key: "discord".to_string(),
                label: "Discord".to_string(),
                cmd: if exists {
                    upd
                } else {
                    "https://discord.com/app".to_string()
                },
                arg: if exists {
                    Some("--processStart Discord.exe".to_string())
                } else {
                    None
                },
                exe_match: "discord.exe".to_string(),
                is_settings: false,
                is_libraries: false,
                is_trash: false,
                is_pinned: true,
                hwnd: None,
                sprite: macos_icons::discord_icon(),
            }
        }
        "linkedin" => DockItem {
            key: "linkedin".to_string(),
            label: "LinkedIn".to_string(),
            cmd: "https://www.linkedin.com/feed/".to_string(),
            arg: None,
            exe_match: String::new(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::linkedin_icon(),
        },
        "whatsapp" => DockItem {
            key: "whatsapp".to_string(),
            label: "WhatsApp".to_string(),
            cmd: r"shell:AppsFolder\5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App".to_string(),
            arg: None,
            exe_match: "whatsapp.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::whatsapp_icon(),
        },
        "word" => DockItem {
            key: "word".to_string(),
            label: "Word".to_string(),
            cmd: r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE".to_string(),
            arg: None,
            exe_match: "winword.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::word_icon(),
        },
        "excel" => DockItem {
            key: "excel".to_string(),
            label: "Excel".to_string(),
            cmd: r"C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE".to_string(),
            arg: None,
            exe_match: "excel.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::excel_icon(),
        },
        "illustrator" | "ai" => DockItem {
            key: "illustrator".to_string(),
            label: "Illustrator".to_string(),
            cmd: r"C:\Program Files\Adobe\Adobe Illustrator 2022\Support Files\Contents\Windows\Illustrator.exe".to_string(),
            arg: None,
            exe_match: "illustrator.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::illustrator_icon(),
        },
        "premiere" | "pr" => DockItem {
            key: "premiere".to_string(),
            label: "Premiere Pro".to_string(),
            cmd: r"C:\Program Files\Adobe\Adobe Premiere Pro 2020\Adobe Premiere Pro.exe".to_string(),
            arg: None,
            exe_match: "adobe premiere pro.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::premiere_icon(),
        },
        "onenote" => DockItem {
            key: "onenote".to_string(),
            label: "OneNote".to_string(),
            cmd: r"C:\Program Files\Microsoft Office\root\Office16\ONENOTE.EXE".to_string(),
            arg: None,
            exe_match: "onenote.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::onenote_icon(),
        },
        "outlook" => DockItem {
            key: "outlook".to_string(),
            label: "Outlook".to_string(),
            cmd: r"shell:AppsFolder\Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows".to_string(),
            arg: None,
            exe_match: "olk.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::outlook_icon(),
        },
        "applemusic" => DockItem {
            key: "applemusic".to_string(),
            label: "Apple Music".to_string(),
            cmd: r"shell:AppsFolder\AppleInc.AppleMusicWin_nzyj5cx40ttqa!App".to_string(),
            arg: None,
            exe_match: "applemusic.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::apple_music_icon(),
        },
        "obs" | "obsstudio" => DockItem {
            key: "obs".to_string(),
            label: "OBS Studio".to_string(),
            cmd: r"C:\Program Files\obs-studio\bin\64bit\obs64.exe".to_string(),
            arg: None,
            exe_match: "obs64.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::obs_icon(),
        },
        "vlc" => DockItem {
            key: "vlc".to_string(),
            label: "VLC".to_string(),
            cmd: r"C:\Program Files\VideoLAN\VLC\vlc.exe".to_string(),
            arg: None,
            exe_match: "vlc.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::vlc_icon(),
        },
        "valorant" => DockItem {
            key: "valorant".to_string(),
            label: "Valorant".to_string(),
            cmd: r"C:\Riot Games\Riot Client\RiotClientServices.exe".to_string(),
            arg: Some("--launch-product=valorant --launch-patchline=live".to_string()),
            exe_match: "valorant-win64-shipping.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::valorant_icon(),
        },
        "tradingview" => DockItem {
            key: "tradingview".to_string(),
            label: "TradingView".to_string(),
            cmd: r"shell:AppsFolder\TradingView.Desktop_n534cwy3pjxzj!TradingView.Desktop".to_string(),
            arg: None,
            exe_match: "tradingview.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::tradingview_icon(),
        },
        "tiktok" => DockItem {
            key: "tiktok".to_string(),
            label: "TikTok".to_string(),
            cmd: r"shell:AppsFolder\BytedancePte.Ltd.TikTok_6yccndn6064se!App".to_string(),
            arg: None,
            exe_match: "tiktok.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::tiktok_icon(),
        },
        "clock" => DockItem {
            key: "clock".to_string(),
            label: "Clock".to_string(),
            cmd: r"shell:AppsFolder\Microsoft.WindowsAlarms_8wekyb3d8bbwe!App".to_string(),
            arg: None,
            exe_match: "time.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::clock_icon(),
        },
        "localsend" => DockItem {
            key: "localsend".to_string(),
            label: "LocalSend".to_string(),
            cmd: r"C:\Program Files\LocalSend\localsend_app.exe".to_string(),
            arg: None,
            exe_match: "localsend_app.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::localsend_icon(),
        },
        "davinciresolve" | "resolve" => DockItem {
            key: "davinciresolve".to_string(),
            label: "DaVinci Resolve".to_string(),
            cmd: r"C:\Program Files\Blackmagic Design\DaVinci Resolve\Resolve.exe".to_string(),
            arg: None,
            exe_match: "resolve.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::davinci_icon(),
        },
        "crystaldiskinfo" | "crystaldisk" => DockItem {
            key: "crystaldiskinfo".to_string(),
            label: "CrystalDiskInfo".to_string(),
            cmd: r"C:\Program Files\CrystalDiskInfo\DiskInfo64.exe".to_string(),
            arg: None,
            exe_match: "diskinfo64.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::crystaldisk_icon(),
        },
        "riot" | "riotclient" => DockItem {
            key: "riot".to_string(),
            label: "Riot Client".to_string(),
            cmd: r"C:\Riot Games\Riot Client\RiotClientServices.exe".to_string(),
            arg: None,
            exe_match: "riotclientux.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::riot_icon(),
        },
        "wiztree" => DockItem {
            key: "wiztree".to_string(),
            label: "WizTree".to_string(),
            cmd: r"C:\Program Files\WizTree\WizTree64.exe".to_string(),
            arg: None,
            exe_match: "wiztree64.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::wiztree_icon(),
        },
        "powerpoint" => DockItem {
            key: "powerpoint".to_string(),
            label: "PowerPoint".to_string(),
            cmd: r"C:\Program Files\Microsoft Office\root\Office16\POWERPNT.EXE".to_string(),
            arg: None,
            exe_match: "powerpnt.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::powerpoint_icon(),
        },
        "blender" => {
            let exe = r"C:\Program Files\Blender Foundation\Blender 4.3\blender-launcher.exe";
            DockItem {
                key: "blender".to_string(),
                label: "Blender".to_string(),
                cmd: exe.to_string(),
                arg: None,
                exe_match: "blender.exe".to_string(),
                is_settings: false,
                is_libraries: false,
                is_trash: false,
                is_pinned: true,
                hwnd: None,
                sprite: macos_icons::blender_icon(exe),
            }
        }
        "aftereffects" | "ae" => DockItem {
            key: "aftereffects".to_string(),
            label: "After Effects".to_string(),
            cmd: r"C:\Program Files\Adobe\Adobe After Effects 2020\Support Files\AfterFX.exe"
                .to_string(),
            arg: None,
            exe_match: "afterfx.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::after_effects_icon(),
        },
        "photoshop" | "ps" => DockItem {
            key: "photoshop".to_string(),
            label: "Photoshop".to_string(),
            cmd: r"C:\Program Files\Adobe\Adobe Photoshop 2022\Photoshop.exe".to_string(),
            arg: None,
            exe_match: "photoshop.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::photoshop_icon(),
        },
        "capcut" => DockItem {
            key: "capcut".to_string(),
            label: "CapCut".to_string(),
            cmd: find_capcut(),
            arg: None,
            exe_match: "capcut.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::capcut_icon(),
        },
        "microsoftstore" | "store" => DockItem {
            key: "microsoftstore".to_string(),
            label: "Microsoft Store".to_string(),
            cmd: r"shell:AppsFolder\Microsoft.WindowsStore_8wekyb3d8bbwe!App".to_string(),
            arg: None,
            exe_match: "winstore.app.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::microsoft_store_icon(),
        },
        "controlpanel" => DockItem {
            key: "controlpanel".to_string(),
            label: "Control Panel".to_string(),
            cmd: "control.exe".to_string(),
            arg: None,
            exe_match: "control.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::control_panel_icon(),
        },
        "dolby" | "dolbyaccess" => DockItem {
            key: "dolbyaccess".to_string(),
            label: "Dolby Access".to_string(),
            cmd: r"shell:AppsFolder\DolbyLaboratories.DolbyAccess_rz1tebttyb220!App".to_string(),
            arg: None,
            exe_match: "dolbyaccess.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::dolby_access_icon(),
        },
        "notepad" => DockItem {
            key: "notepad".to_string(),
            label: "Notepad".to_string(),
            cmd: "notepad.exe".to_string(),
            arg: None,
            exe_match: "notepad.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::notepad_icon(),
        },
        "winsettings" | "windowssettings" | "windows" => DockItem {
            key: "winsettings".to_string(),
            label: "Windows Settings".to_string(),
            cmd: "ms-settings:".to_string(),
            arg: None,
            exe_match: "systemsettings.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::windows_settings_icon(),
        },
        "spotify" => DockItem {
            key: "spotify".to_string(),
            label: "Spotify".to_string(),
            cmd: "spotify:".to_string(),
            arg: None,
            exe_match: "spotify.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::spotify_icon(),
        },
        "telegram" => DockItem {
            key: "telegram".to_string(),
            label: "Telegram".to_string(),
            cmd: "tg:".to_string(),
            arg: None,
            exe_match: "telegram.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::telegram_icon(),
        },
        "notion" => DockItem {
            key: "notion".to_string(),
            label: "Notion".to_string(),
            cmd: "notion:".to_string(),
            arg: None,
            exe_match: "notion.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::notion_icon(),
        },
        "steam" => DockItem {
            key: "steam".to_string(),
            label: "Steam".to_string(),
            cmd: "steam://open/main".to_string(),
            arg: None,
            exe_match: "steam.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::steam_icon(),
        },
        "taskmanager" | "taskmgr" => DockItem {
            key: "taskmanager".to_string(),
            label: "Task Manager".to_string(),
            cmd: "taskmgr.exe".to_string(),
            arg: None,
            exe_match: "taskmgr.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::task_manager_icon(),
        },
        "calculator" | "calc" => DockItem {
            key: "calculator".to_string(),
            label: "Calculator".to_string(),
            cmd: "calc.exe".to_string(),
            arg: None,
            exe_match: "calculatorapp.exe".to_string(),
            is_settings: false,
            is_libraries: false,
            is_trash: false,
            is_pinned: true,
            hwnd: None,
            sprite: macos_icons::calculator_icon(),
        },
        "setting" | "settings" | "macysettings" => {
            return None; // Always pinned cleanly right after the Dock divider
        }
        _ => return None,
    };
    Some(item)
}

/// Build the Dock directly from `cfg.pinned_apps` (honoring `config.json` reloads in real time!),
/// keeping uniform `macosicons.com`-style macOS squircle icons plus Settings & Recycle Bin.
/// Curated catalog of toggleable Dock apps exposed in Settings -> Desktop & Dock -> Manage Apps.
/// Keys match `make_pinned_item()` exactly (`MacyShell` and `Recycle Bin` stay pinned after the divider).
pub const DOCK_APP_CATALOG: &[(&str, &str)] = &[
    ("libraries", "Libraries"),
    ("browser", "Brave"),
    ("terminal", "Terminal"),
    ("editor", "Antigravity"),
    ("vscode", "VS Code"),
    ("figma", "Figma"),
    ("discord", "Discord"),
    ("linkedin", "LinkedIn"),
    ("whatsapp", "WhatsApp"),
    ("telegram", "Telegram"),
    ("notion", "Notion"),
    ("word", "Word"),
    ("excel", "Excel"),
    ("powerpoint", "PowerPoint"),
    ("onenote", "OneNote"),
    ("outlook", "Outlook"),
    ("blender", "Blender"),
    ("aftereffects", "After Effects"),
    ("photoshop", "Photoshop"),
    ("illustrator", "Illustrator"),
    ("premiere", "Premiere Pro"),
    ("capcut", "CapCut"),
    ("davinciresolve", "DaVinci"),
    ("obs", "OBS Studio"),
    ("spotify", "Spotify"),
    ("applemusic", "Apple Music"),
    ("vlc", "VLC"),
    ("steam", "Steam"),
    ("riot", "Riot Client"),
    ("valorant", "Valorant"),
    ("localsend", "LocalSend"),
    ("crystaldiskinfo", "CrystalDisk"),
    ("wiztree", "WizTree"),
    ("tradingview", "TradingView"),
    ("tiktok", "TikTok"),
    ("microsoftstore", "MS Store"),
    ("controlpanel", "Control Panel"),
    ("dolbyaccess", "Dolby Access"),
    ("taskmanager", "Task Manager"),
    ("calculator", "Calculator"),
    ("clock", "Clock"),
    ("notepad", "Notepad"),
    ("winsettings", "Win Settings"),
];

pub fn build_dock_items(cfg: &Config, own_hwnds: &[HWND]) -> Vec<DockItem> {
    let mut items = Vec::new();
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let mut seen = HashSet::new();

    for raw_key in &cfg.pinned_apps {
        if let Some(item) = make_pinned_item(raw_key, &local) {
            if seen.insert(item.key.clone()) {
                items.push(item);
            }
        }
    }

    // Fallback safety so the Dock is never completely empty if config.json has a blank list
    if items.is_empty() {
        for fallback in ["libraries", "browser", "terminal", "editor"] {
            if let Some(item) = make_pinned_item(fallback, &local) {
                items.push(item);
            }
        }
    }

    // Always append bespoke MacyShell cat icon (NOT a confusing gear!) & Recycle Bin after divider
    items.push(DockItem {
        key: "settings".to_string(),
        label: "MacyShell".to_string(),
        cmd: String::new(),
        arg: None,
        exe_match: String::new(),
        is_settings: true,
        is_libraries: false,
        is_trash: false,
        is_pinned: true,
        hwnd: None,
        sprite: macos_icons::macyshell_icon(),
    });

    items.push(DockItem {
        key: "recycle".to_string(),
        label: "Recycle Bin".to_string(),
        cmd: r"C:\Windows\explorer.exe".to_string(),
        arg: Some("shell:RecycleBinFolder".to_string()),
        exe_match: String::new(),
        is_settings: false,
        is_libraries: false,
        is_trash: true,
        is_pinned: true,
        hwnd: None,
        sprite: macos_icons::recycle_icon(),
    });

    let mut icon_cache = HashMap::new();
    refresh_running_windows(&mut items, own_hwnds, &mut icon_cache);
    items
}

/// Match running top-level windows to pinned Dock items AND dynamically surface unpinned running apps with their real `.exe` icons!
pub fn refresh_running_windows(
    items: &mut Vec<DockItem>,
    own_hwnds: &[HWND],
    icon_cache: &mut HashMap<String, Canvas>,
) -> bool {
    let prev_len = items.len();
    // Remove stale unpinned dynamic items before re-matching
    items.retain(|it| it.is_pinned);
    for item in items.iter_mut() {
        item.hwnd = None;
    }

    struct FoundWin {
        hwnd: HWND,
        cls: String,
        exe_full: String,
        exe_name: String,
        title: String,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = &mut *(lparam.0 as *mut Vec<FoundWin>);
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0 {
            return BOOL(1);
        }
        let title = get_hwnd_title(hwnd);
        let t_low = title.trim().to_lowercase();
        if t_low.is_empty()
            || t_low == "program manager"
            || t_low == "windows input experience"
            || t_low == "settings" && get_hwnd_class(hwnd) == "Windows.UI.Core.CoreWindow"
        {
            return BOOL(1);
        }
        let cls = get_hwnd_class(hwnd);
        if cls == "Progman" || cls == "WorkerW" || cls == "Shell_TrayWnd" {
            return BOOL(1);
        }
        if let Some(exe_full) = get_hwnd_exe_full(hwnd) {
            let exe_name = exe_full
                .rsplit('\\')
                .next()
                .unwrap_or("")
                .to_lowercase();
            if !exe_name.is_empty() && exe_name != "macy-shell.exe" {
                out.push(FoundWin {
                    hwnd,
                    cls,
                    exe_full,
                    exe_name,
                    title,
                });
            }
        }
        BOOL(1)
    }

    let mut wins: Vec<FoundWin> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut wins as *mut Vec<FoundWin> as isize));
    }

    let mut matched_slots = HashSet::new();
    let mut dynamic_exes = HashSet::new();
    let mut dynamic_to_insert = Vec::new();

    for w in wins {
        if own_hwnds.iter().any(|h| h.0 == w.hwnd.0) {
            continue;
        }
        let mut matched = false;
        for (idx, item) in items.iter_mut().enumerate() {
            if item.is_settings || item.is_trash {
                continue;
            }
            let t_low = w.title.to_lowercase();
            let is_hit = if item.is_libraries {
                w.cls == "CabinetWClass"
            } else if item.key == "whatsapp" {
                w.exe_name == "whatsapp.root.exe"
                    || w.exe_name == "whatsapp.exe"
                    || (w.exe_name == "applicationframehost.exe" && t_low.contains("whatsapp"))
            } else {
                !item.exe_match.is_empty() && item.exe_match == w.exe_name
            };
            if is_hit {
                if !matched_slots.contains(&idx) {
                    item.hwnd = Some(w.hwnd);
                    matched_slots.insert(idx);
                }
                matched = true;
                break;
            }
        }

        // Ignore background/overlay system windows so they never clutter the Dock
        let is_noise = matches!(
            w.exe_name.as_str(),
            "explorer.exe"
                | "searchhost.exe"
                | "shellexperiencehost.exe"
                | "startmenuexperiencehost.exe"
                | "textinputhost.exe"
                | "rainmeter.exe"
                | "nvidia overlay.exe"
                | "translucenttb.exe"
                | "lockapp.exe"
                | "gamebar.exe"
                | "applicationframehost.exe"
        );

        // Dynamically show running unpinned user apps (up to 4) using uniform macOS squircle icons!
        if !matched && !is_noise && !dynamic_exes.contains(&w.exe_name) && dynamic_to_insert.len() < 4
        {
            dynamic_exes.insert(w.exe_name.clone());
            let label = crate::windows_style::friendly_app_name(w.hwnd);
            let sprite = icon_cache
                .entry(w.exe_full.clone())
                .or_insert_with(|| {
                    macos_icons::resolve_icon_for_app(&w.exe_name, &w.exe_full, &w.title)
                })
                .clone();
            dynamic_to_insert.push(DockItem {
                key: w.exe_full.clone(),
                label,
                cmd: w.exe_full,
                arg: None,
                exe_match: w.exe_name,
                is_settings: false,
                is_libraries: false,
                is_trash: false,
                is_pinned: false,
                hwnd: Some(w.hwnd),
                sprite,
            });
        }
    }

    // Insert dynamic running apps right before Settings & Recycle Bin
    let insert_pos = items.len().saturating_sub(2);
    for (offset, dyn_item) in dynamic_to_insert.into_iter().enumerate() {
        items.insert(insert_pos + offset, dyn_item);
    }

    items.len() != prev_len
}

/// Auto-fit Dock icon size cleanly so even 30+ icons stay near-edge-to-edge without EVER clipping!
pub fn effective_icon_size(items: &[DockItem], cfg_icon_size: i32, screen_w: i32) -> i32 {
    let base = cfg_icon_size.clamp(38, 54);
    let n = items.len().max(1) as i32;
    let overhead = DOCK_PAD_X * 2 + (n - 1).max(0) * TOKENS.dock_gap + 14 + 32 + 48;
    let avail = (screen_w - overhead).max(n * 28);
    let max_fit = (avail / n).clamp(28, base);
    max_fit
}

pub fn dock_total_width(items: &[DockItem], icon_size: i32) -> i32 {
    let n = items.len() as i32;
    DOCK_PAD_X * 2 + n * icon_size + (n - 1).max(0) * TOKENS.dock_gap + 14 + 32
}

pub fn dock_pill_rect(items: &[DockItem], hover_scales: &[f32], cfg: &Config) -> (f32, f32, f32, f32) {
    let icon_size = effective_icon_size(items, cfg.dock_icon_size, crate::appbar::screen_width());
    let dock_h = dock_pill_height(icon_size);
    let extra_sum: f32 = if cfg.dock_magnification {
        hover_scales.iter().map(|s| s * 10.0).sum()
    } else {
        0.0
    };
    let base_pill_w = DOCK_PAD_X * 2
        + items.len() as i32 * icon_size
        + (items.len() as i32 - 1).max(0) * TOKENS.dock_gap
        + 14;
    let pill_w = (base_pill_w as f32 + extra_sum).round();
    let canvas_w = (dock_total_width(items, icon_size) + 64) as f32;
    let pill_x = ((canvas_w - pill_w) * 0.5).floor();
    (pill_x, DOCK_TOP_PAD as f32, pill_w, dock_h as f32)
}

/// Fast GPU-composited move of the Dock HWND (0px rerender, ~0.01ms!) for silky 120 FPS auto-hide/show!
pub fn position_dock_window(
    hwnd: HWND,
    screen_w: i32,
    screen_h: i32,
    items: &[DockItem],
    cfg: &Config,
    hide_offset_y: i32,
) {
    let icon_size = effective_icon_size(items, cfg.dock_icon_size, screen_w);
    let dock_h = dock_pill_height(icon_size);
    let canvas_w = dock_total_width(items, icon_size) + 64;
    let wx = (screen_w - canvas_w) / 2;
    let wy = screen_h - dock_h - DOCK_TOP_PAD - DOCK_BOTTOM_MARGIN + hide_offset_y;
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST,
            wx,
            wy,
            0,
            0,
            windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct DockGlassKey {
    canvas_w: i32,
    canvas_h: i32,
    pill_x_bits: u32,
    body_y_bits: u32,
    pill_w_bits: u32,
    pill_h_bits: u32,
    wx: i32,
    wy: i32,
    dark_mode: bool,
    backdrop_ver: u64,
}

struct DockGlassCache {
    key: DockGlassKey,
    pixels: Vec<u32>,
}

thread_local! {
    static DOCK_GLASS_CACHE: std::cell::RefCell<Option<DockGlassCache>> = const { std::cell::RefCell::new(None) };
}

pub fn dock_window_pos(
    screen_w: i32,
    screen_h: i32,
    items: &[DockItem],
    cfg: &Config,
    hide_offset_y: i32,
) -> (i32, i32) {
    let icon_size = effective_icon_size(items, cfg.dock_icon_size, screen_w);
    let dock_h = dock_pill_height(icon_size);
    let canvas_w = dock_total_width(items, icon_size) + 64;
    let wx = (screen_w - canvas_w) / 2;
    let wy = screen_h - dock_h - DOCK_TOP_PAD - DOCK_BOTTOM_MARGIN + hide_offset_y;
    (wx, wy)
}

#[allow(clippy::too_many_arguments)]
pub fn render_dock_canvas(
    screen_w: i32,
    screen_h: i32,
    items: &[DockItem],
    hovered: i32,
    hover_scales: &[f32],
    cfg: &Config,
    hide_offset_y: i32,
    backdrop: Option<&BackdropBuffer>,
) -> (Canvas, i32, i32, Vec<GlassCardRect>) {
    let theme = Theme::from_dark(cfg.dark_mode);
    let icon_size = effective_icon_size(items, cfg.dock_icon_size, screen_w);
    let dock_h = dock_pill_height(icon_size);
    let canvas_w = dock_total_width(items, icon_size) + 64;
    let canvas_h = dock_h + DOCK_TOP_PAD + 8;
    let wx = (screen_w - canvas_w) / 2;
    let wy = screen_h - dock_h - DOCK_TOP_PAD - DOCK_BOTTOM_MARGIN + hide_offset_y;

    let mut c = Canvas::new(canvas_w, canvas_h);
    let (pill_x, body_y, pill_w, pill_h) = dock_pill_rect(items, hover_scales, cfg);
    let pill_r = (pill_h * 0.36).clamp(19.0, 26.0);
    let mut cards = vec![GlassCardRect::new(pill_x, body_y, pill_w, pill_h, pill_r)];

    // Exact-key optical Liquid Glass pill cache: bit-for-bit identical output, 0ms blit when
    // pill geometry matches. In GPU mode (backdrop == None), wx/wy don't affect the overlay!
    let cache_key = DockGlassKey {
        canvas_w,
        canvas_h,
        pill_x_bits: pill_x.to_bits(),
        body_y_bits: body_y.to_bits(),
        pill_w_bits: pill_w.to_bits(),
        pill_h_bits: pill_h.to_bits(),
        wx: if backdrop.is_some() { wx } else { 0 },
        wy: if backdrop.is_some() { wy } else { 0 },
        dark_mode: cfg.dark_mode,
        backdrop_ver: backdrop.map(|b| b.version).unwrap_or(0),
    };
    let cache_hit = DOCK_GLASS_CACHE.with(|cell| {
        if let Some(entry) = cell.borrow().as_ref() {
            if entry.key == cache_key && entry.pixels.len() == c.pixels.len() {
                c.pixels.copy_from_slice(&entry.pixels);
                return true;
            }
        }
        false
    });
    if !cache_hit {
        c.clear(Rgba::new(0, 0, 0, 0));
        c.draw_yadokari_dock_glass(
            pill_x,
            body_y,
            pill_w,
            pill_h,
            pill_r,
            wx,
            wy,
            backdrop,
            cfg.dark_mode,
            theme.glass_shadow,
        );
        DOCK_GLASS_CACHE.with(|cell| {
            *cell.borrow_mut() = Some(DockGlassCache {
                key: cache_key,
                pixels: c.pixels.clone(),
            });
        });
    }

    let mut x = pill_x + DOCK_PAD_X as f32;
    let sep_idx = items.len().saturating_sub(2); // Separator before Settings & Recycle Bin

    for (i, item) in items.iter().enumerate() {
        if i == sep_idx && items.len() > 2 {
            c.fill_rect(
                (x + 2.0) as i32,
                body_y as i32 + DOCK_PAD_TOP + 4,
                1,
                icon_size - 8,
                theme.divider,
            );
            x += 14.0;
        }

        let sc = if cfg.dock_magnification {
            hover_scales.get(i).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        let extra = sc * 10.0;
        let lift = sc * 8.0;
        let sz = icon_size as f32 + extra;
        let iy = body_y + DOCK_PAD_TOP as f32 - lift;

        if hovered == i as i32 {
            let tw = (item.label.chars().count() as i32 * 7 + 26).max(66);
            let icon_cx = x + sz * 0.5;
            let tx = (icon_cx as i32 - tw / 2).clamp(4, canvas_w - tw - 4);
            let th = 24.0;
            // Pointer tip gently clears the top edge of the hovered icon
            let ty = (iy - 7.0 - th).max(2.0);
            let ptr_cx = icon_cx.clamp(tx as f32 + 16.0, (tx + tw) as f32 - 16.0);
            cards.push(GlassCardRect::new(tx as f32, ty, tw as f32, th, th * 0.5));
            c.draw_dock_tooltip(tx as f32, ty, tw as f32, th, ptr_cx, wx, wy, backdrop, cfg.dark_mode);
            let fg = if cfg.dark_mode {
                Rgba::rgb(252, 250, 247)
            } else {
                theme.text_primary
            };
            c.draw_text(&item.label, tx, ty.round() as i32, tw, th as i32, 12, 1, 1, fg);
        }

        // Whisper-soft contact shadow so squircles sit cleanly inside the clear glass slab
        if !item.is_trash {
            let rr = sz * 0.225;
            c.fill_rounded_rect(x + 1.5, iy + 2.5, sz - 3.0, sz - 1.5, rr, Rgba::new(0, 0, 0, 26));
            c.fill_rounded_rect(x + 3.0, iy + 4.5, sz - 6.0, sz - 3.0, rr, Rgba::new(0, 0, 0, 14));
        }
        c.blit_scaled(&item.sprite, x, iy, sz, sz);

        // Yadokari-style tiny crisp circular active indicator dot centered in bottom glass cushion
        if item.hwnd.is_some() {
            let dot_cx = x + sz * 0.5;
            let dot_cy = body_y + DOCK_PAD_TOP as f32 + icon_size as f32 + (DOCK_PAD_BOTTOM as f32 * 0.52);
            let dot_col = if cfg.dark_mode {
                Rgba::new(255, 255, 255, 235)
            } else {
                Rgba::new(16, 20, 28, 225)
            };
            c.fill_circle(dot_cx, dot_cy, 2.0, dot_col);
        }

        x += sz + TOKENS.dock_gap as f32;
    }

    (c, wx, wy, cards)
}

#[allow(clippy::too_many_arguments)]
pub fn render_dock(
    hwnd: HWND,
    screen_w: i32,
    screen_h: i32,
    items: &[DockItem],
    hovered: i32,
    hover_scales: &[f32],
    cfg: &Config,
    hide_offset_y: i32,
    backdrop: Option<&BackdropBuffer>,
) {
    let (c, wx, wy, _) =
        render_dock_canvas(screen_w, screen_h, items, hovered, hover_scales, cfg, hide_offset_y, backdrop);
    c.present(hwnd, wx, wy);
}

pub fn hit_test_dock(
    lx: i32,
    ly: i32,
    items: &[DockItem],
    hover_scales: &[f32],
    cfg: &Config,
) -> i32 {
    let (pill_x, body_y, pill_w, pill_h) = dock_pill_rect(items, hover_scales, cfg);
    if (ly as f32) < body_y - 6.0
        || (ly as f32) > body_y + pill_h + 4.0
        || (lx as f32) < pill_x
        || (lx as f32) > pill_x + pill_w
    {
        return -1;
    }
    let icon_size = effective_icon_size(items, cfg.dock_icon_size, crate::appbar::screen_width());
    let mut x = pill_x + DOCK_PAD_X as f32;
    let sep_idx = items.len().saturating_sub(2);

    for (i, _) in items.iter().enumerate() {
        if i == sep_idx && items.len() > 2 {
            x += 14.0;
        }
        let sc = if cfg.dock_magnification {
            hover_scales.get(i).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        let sz = icon_size as f32 + sc * 10.0;
        if (lx as f32) >= x - 3.0 && (lx as f32) <= x + sz + 3.0 {
            return i as i32;
        }
        x += sz + TOKENS.dock_gap as f32;
    }
    -1
}

pub fn is_inside_dock_pill(lx: i32, ly: i32, items: &[DockItem], hover_scales: &[f32], cfg: &Config) -> bool {
    let (px, py, pw, ph) = dock_pill_rect(items, hover_scales, cfg);
    (lx as f32) >= px && (lx as f32) <= px + pw && (ly as f32) >= py - 4.0 && (ly as f32) <= py + ph
}

pub fn activate_dock_item(item: &DockItem) {
    if let Some(target) = item.hwnd {
        unsafe {
            if IsIconic(target).as_bool() {
                let _ = ShowWindow(target, SW_RESTORE);
                let _ = SetForegroundWindow(target);
            } else if windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 == target.0 {
                let _ = ShowWindow(target, SW_MINIMIZE);
            } else {
                let _ = SetForegroundWindow(target);
            }
        }
        return;
    }
    launch_new_instance(item);
}

pub fn launch_new_instance(item: &DockItem) {
    if item.cmd.is_empty() {
        return;
    }
    shell_open(&item.cmd, item.arg.as_deref());
}

pub fn close_dock_window(item: &DockItem) {
    if let Some(target) = item.hwnd {
        unsafe {
            let _ = PostMessageW(target, WM_CLOSE, None, None);
        }
    }
}
