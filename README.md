# MacyShell

An ultra-lightweight **macOS 27 Golden Gate ("Liquid Glass")** UI shell layer for **Windows 11** built in **pure Rust** (`windows` crate, Win32 layered surfaces, WIC, WinRT, WASAPI).

No Electron. No WebView2. No DLL injection. No `explorer.exe` replacement. No admin rights required.

<!-- Add your screenshot to docs/screenshots/desktop-preview.png and uncomment below:
![MacyShell Preview](docs/screenshots/desktop-preview.png)
-->

## Highlights

- **~40–48 MB RAM** working set with near-zero idle CPU
- **Liquid Glass Engine** — blurred backdrop refraction, diagonal Fresnel specular rim, Dark/Light crystal modes, and `Clear ↔ Regular ↔ Tinted` slider
- **App-Aware Top Menu Bar** — real keyboard shortcuts matched to the active app category:
  - **IDEs** (Antigravity, VS Code, Cursor): New File, Command Palette, Toggle Sidebar/Terminal, Go to File/Symbol/Line
  - **Browsers** (Brave, Chrome, Edge, Firefox): New Tab/Incognito, Reopen Closed Tab, Hard Reload, DevTools, History/Downloads/Bookmarks
  - **Explorer / Libraries**, **Windows Terminal**, **Media Players** (Spotify, Apple Music, VLC), and generic Windows apps
  - Functional **Wi-Fi**, **Bluetooth** (`DEVPKEY_Device_IsConnected`), **Sound** (real default output switching via `IPolicyConfig`), **Battery** (charging bolt), expandable **background tray**, and **Control Center** popovers with smooth cached slide+fade transitions
- **Aya Dynamic Notch** — smooth morphing pill with live media controls (WinRT SMTC, `~450ms` polling, 30 FPS equalizer), deduplicated Windows notifications, **Quick Drop** (LAN HTTP + QR transfer for iOS/Android), timer/stopwatch, clipboard quick-peek, and mic/camera/recording indicators
- **Floating Liquid Glass Dock** — auto-fit icon sizing (supports 30+ icons across 1920px without clipping), GPU `SetWindowPos` auto-hide/show, spring hover magnification & tooltips, bespoke `MacyShell` cat icon, and `Libraries` slot
- **In-App Settings UI** — live frosted backdrop (`DwmFlush` on open, drag-end, and re-activation), **Manage Apps** 3-column grid (43 curated apps, zero JSON editing needed), startup toggle (`HKCU\...\Run`), `Liquid Glass` slider, and `SHAppBarMessage` work-area reservation
- **Fullscreen Auto-Hide** — automatically hides Top Bar, Notch, Dock, menus, and popovers for games (Valorant, CS2, D3D fullscreen) and F11 videos on the primary monitor, while ignoring screenshot tools (`Win+Shift+S`, Snipping Tool, etc.)
- **1-Click Restore & Safety** — snapshots taskbar/registry state to `%APPDATA%\MacyShell\snapshot.json` and restores automatically via menu, Tray, hotkey, `Drop`, `WM_ENDSESSION`, console handler, and panic hook

## Hotkeys

| Shortcut | Action |
| --- | --- |
| `Ctrl + Alt + M` | Toggle MacyShell / Restore stock Windows 11 |
| `Alt + Shift + T` | Toggle Traffic Lights overlay |
| `Esc` | Close active Control Center, menu, or popover |

## Build from Source

Requires Windows 11 and Rust (`stable-x86_64-pc-windows-gnu` with MinGW or MSVC toolchain).

```powershell
git clone https://github.com/<USERNAME>/macy-shell.git
cd macy-shell
cargo build --release
.\target\release\macy-shell.exe
```

## Project Structure

| Module | Responsibility |
| --- | --- |
| `src/main.rs` | Win32 event loop, timers, animations, fullscreen guard, hotkeys |
| `src/appbar.rs` | `SHAppBarMessage` work-area reservation & DPI helpers |
| `src/backdrop.rs` | Wallpaper & live region capture, 3-pass box blur, vibrancy |
| `src/canvas.rs` | Software ARGB renderer, Liquid Glass lens refraction, DirectWrite/GDI text |
| `src/topbar.rs` | Top Menu Bar layout, cat logo, status pills, tray strip |
| `src/topbar_popovers.rs` | Wi-Fi, Bluetooth, Sound, Battery popovers & background tray apps |
| `src/audio_switch.rs` | Real Windows default audio output switching (`IMMDeviceEnumerator` + `IPolicyConfig`) |
| `src/control_center.rs` | Frosted Control Center, WASAPI volume, WMI brightness, SMTC media polling |
| `src/notch.rs` | Aya Dynamic Notch morphing, Media/Notifs/Drop/Utils tabs |
| `src/lan_share.rs` | Local LAN HTTP file drop server & QR code generator |
| `src/dock.rs` | Floating Dock layout, auto-fit sizing, running window matching, app catalog |
| `src/macos_icons.rs` | Uniform macOS squircle icons & `MacyShell` cat emblem |
| `src/icons.rs` | Shell icon extraction & high-DPI downsampling |
| `src/glass_menu.rs` | App-aware dropdown menus, Settings UI, in-app Dock App Manager |
| `src/toggle.rs` | Custom animated iOS/macOS toggle switches |
| `src/theme.rs` | Dark & Light Liquid Glass design tokens |
| `src/state.rs` | `config.json`, `snapshot.json`, startup registry toggle, restore logic |
| `src/tray.rs` | System tray icon & `shell_open` helper |
| `src/windows_style.rs` | Fullscreen detection, DWM rounded corners, Traffic Lights overlay |

## Notes & Limitations

- **Native AirDrop** is Apple-proprietary; **Quick Drop** uses a universal LAN HTTP server + QR code that works on both iOS and Android on the same Wi-Fi.
- **Traffic Lights overlay** skips custom-titlebar apps listed in `traffic_exclusions` (e.g., Brave, Antigravity IDE, VS Code) to avoid overlapping window controls.
- **Settings live glass** captures the region behind the window on open, drag-end, and re-activation.

## Safety & Restore

- Config: `%APPDATA%\MacyShell\config.json`
- Restore snapshot: `%APPDATA%\MacyShell\snapshot.json`
- Emergency restore: **Cat Menu → Switch to Windows 11**, **System Tray → Restore Windows**, **Settings → About & Restore → 1-Click Restore Win11**, or `Ctrl + Alt + M`.

## License

MIT
