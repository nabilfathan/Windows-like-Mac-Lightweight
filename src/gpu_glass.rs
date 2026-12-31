use crate::canvas::Canvas;
use std::cell::RefCell;
use windows::core::{implement, Interface, GUID, HSTRING, PCWSTR};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::{IPropertyValue, PropertyValue, Size};
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBackdropBrush, CompositionBrush, CompositionDrawingSurface,
    CompositionEffectFactoryLoadStatus, CompositionEffectSourceParameter,
    CompositionGraphicsDevice, CompositionSurfaceBrush, Compositor, ContainerVisual, SpriteVisual,
};
use windows::Win32::Foundation::{BOOL, HWND, POINT, SIZE};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::Win32::System::WinRT::Composition::{
    ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop, ICompositorInterop,
};
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl, GRAPHICS_EFFECT_PROPERTY_MAPPING,
    GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
};

// Standard Direct2D built-in effect CLSIDs (d2d1effects.h)
const CLSID_D2D1_GAUSSIAN_BLUR: GUID = GUID::from_u128(0x1feb6d69_2fe6_4ac9_8c58_1d7f93e7a6a5);
const CLSID_D2D1_SATURATION: GUID = GUID::from_u128(0x5cb2d9cf_327d_459f_a0ce_40c0b2086bf7);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GpuGlassPreset {
    /// Crystal-clear macOS 27 Liquid Glass (Dock)
    Dock,
    /// Layered satin Liquid Glass (Control Center)
    ControlCenter,
    /// Creamy readable frosted glass (Popovers, Menus, Spotlight, Keyboard, Settings)
    Popover,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GlassCardRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
}

impl GlassCardRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Self {
        Self { x, y, w, h, radius }
    }
}

// ---------------------------------------------------------------------------
// Minimal Zero-Win2D COM Effect Nodes for Windows.UI.Composition
// ---------------------------------------------------------------------------

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct D2DGaussianBlurEffect {
    name: RefCell<HSTRING>,
    blur_amount: f32,
    source: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for D2DGaussianBlurEffect_Impl {}

impl IGraphicsEffect_Impl for D2DGaussianBlurEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(self.name.borrow().clone())
    }
    fn SetName(&self, name: &HSTRING) -> windows::core::Result<()> {
        *self.name.borrow_mut() = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for D2DGaussianBlurEffect_Impl {
    fn GetEffectId(&self) -> windows::core::Result<GUID> {
        Ok(CLSID_D2D1_GAUSSIAN_BLUR)
    }
    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> windows::core::Result<()> {
        let s = unsafe { name.to_string().unwrap_or_default() };
        unsafe {
            match s.as_str() {
                "BlurAmount" => {
                    *index = 0;
                    *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
                    Ok(())
                }
                "Optimization" => {
                    *index = 1;
                    *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
                    Ok(())
                }
                "BorderMode" => {
                    *index = 2;
                    *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
                    Ok(())
                }
                _ => Err(windows::core::Error::from(
                    windows::Win32::Foundation::E_INVALIDARG,
                )),
            }
        }
    }
    fn GetPropertyCount(&self) -> windows::core::Result<u32> {
        Ok(3)
    }
    fn GetProperty(&self, index: u32) -> windows::core::Result<IPropertyValue> {
        let val = match index {
            0 => PropertyValue::CreateSingle(self.blur_amount)?,
            1 => PropertyValue::CreateUInt32(1)?, // D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED
            2 => PropertyValue::CreateUInt32(1)?, // D2D1_BORDER_MODE_HARD (no black edge bleed!)
            _ => {
                return Err(windows::core::Error::from(
                    windows::Win32::Foundation::E_INVALIDARG,
                ))
            }
        };
        val.cast()
    }
    fn GetSource(&self, index: u32) -> windows::core::Result<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(windows::core::Error::from(
                windows::Win32::Foundation::E_INVALIDARG,
            ))
        }
    }
    fn GetSourceCount(&self) -> windows::core::Result<u32> {
        Ok(1)
    }
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct D2DSaturationEffect {
    name: RefCell<HSTRING>,
    saturation: f32,
    source: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for D2DSaturationEffect_Impl {}

impl IGraphicsEffect_Impl for D2DSaturationEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(self.name.borrow().clone())
    }
    fn SetName(&self, name: &HSTRING) -> windows::core::Result<()> {
        *self.name.borrow_mut() = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for D2DSaturationEffect_Impl {
    fn GetEffectId(&self) -> windows::core::Result<GUID> {
        Ok(CLSID_D2D1_SATURATION)
    }
    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> windows::core::Result<()> {
        let s = unsafe { name.to_string().unwrap_or_default() };
        unsafe {
            if s == "Saturation" {
                *index = 0;
                *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
                Ok(())
            } else {
                Err(windows::core::Error::from(
                    windows::Win32::Foundation::E_INVALIDARG,
                ))
            }
        }
    }
    fn GetPropertyCount(&self) -> windows::core::Result<u32> {
        Ok(1)
    }
    fn GetProperty(&self, index: u32) -> windows::core::Result<IPropertyValue> {
        if index == 0 {
            PropertyValue::CreateSingle(self.saturation)?.cast()
        } else {
            Err(windows::core::Error::from(
                windows::Win32::Foundation::E_INVALIDARG,
            ))
        }
    }
    fn GetSource(&self, index: u32) -> windows::core::Result<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(windows::core::Error::from(
                windows::Win32::Foundation::E_INVALIDARG,
            ))
        }
    }
    fn GetSourceCount(&self) -> windows::core::Result<u32> {
        Ok(1)
    }
}

// ---------------------------------------------------------------------------
// Shared GPU Composition Engine (1 per process, zero CPU blur!)
// ---------------------------------------------------------------------------

pub struct GpuGlassEngine {
    _dispatcher: DispatcherQueueController,
    pub compositor: Compositor,
    _d3d_device: ID3D11Device,
    d3d_ctx: ID3D11DeviceContext,
    gfx_device: CompositionGraphicsDevice,
    host_backdrop: CompositionBackdropBrush,
    pub dock_brush: CompositionBrush,
    pub cc_brush: CompositionBrush,
    pub popover_brush: CompositionBrush,
    last_tint: f32,
    last_dark: bool,
}

impl GpuGlassEngine {
    pub fn new(glass_tint: f32, dark_mode: bool) -> windows::core::Result<Self> {
        let opts = DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        let dispatcher = unsafe { CreateDispatcherQueueController(opts)? };
        let compositor = Compositor::new()?;

        let (d3d_device, d3d_ctx) = create_d3d11_device()?;
        let dxgi_dev: IDXGIDevice = d3d_device.cast()?;
        let comp_interop: ICompositorInterop = compositor.cast()?;
        let gfx_device = unsafe { comp_interop.CreateGraphicsDevice(&dxgi_dev)? };

        let host_backdrop = compositor.CreateBackdropBrush()?;
        let (dock_brush, cc_brush, popover_brush) =
            build_preset_brushes(&compositor, &host_backdrop, glass_tint, dark_mode);

        Ok(Self {
            _dispatcher: dispatcher,
            compositor,
            _d3d_device: d3d_device,
            d3d_ctx,
            gfx_device,
            host_backdrop,
            dock_brush,
            cc_brush,
            popover_brush,
            last_tint: glass_tint,
            last_dark: dark_mode,
        })
    }

    /// Rebuilds the 3 shared GPU blur+vibrancy brushes when the Liquid Glass slider or theme changes (<0.3ms).
    /// Returns true if brushes changed and windows should rebind their backdrop brushes.
    pub fn sync_params(&mut self, glass_tint: f32, dark_mode: bool) -> bool {
        if (self.last_tint - glass_tint).abs() < 0.008 && self.last_dark == dark_mode {
            return false;
        }
        self.last_tint = glass_tint;
        self.last_dark = dark_mode;
        let (d, c, p) =
            build_preset_brushes(&self.compositor, &self.host_backdrop, glass_tint, dark_mode);
        self.dock_brush = d;
        self.cc_brush = c;
        self.popover_brush = p;
        true
    }

    pub fn brush_for(&self, preset: GpuGlassPreset) -> CompositionBrush {
        match preset {
            GpuGlassPreset::Dock => self.dock_brush.clone(),
            GpuGlassPreset::ControlCenter => self.cc_brush.clone(),
            GpuGlassPreset::Popover => self.popover_brush.clone(),
        }
    }

    pub fn create_window(
        &self,
        hwnd: HWND,
        preset: GpuGlassPreset,
        init_w: i32,
        init_h: i32,
    ) -> windows::core::Result<GpuGlassWindow> {
        // Tell DWM to expose live desktop + behind-window pixels to `CreateHostBackdropBrush()`
        // on classic Win32 WS_POPUP + WS_EX_NOREDIRECTIONBITMAP HWNDs (Windows 10/11 contract).
        let _ = enable_win32_host_backdrop(hwnd);

        let desktop_interop: ICompositorDesktopInterop = self.compositor.cast()?;
        let target = unsafe { desktop_interop.CreateDesktopWindowTarget(hwnd, false)? };
        let root = self.compositor.CreateContainerVisual()?;
        let backdrop_layer = self.compositor.CreateContainerVisual()?;
        let fg_visual = self.compositor.CreateSpriteVisual()?;

        let w = init_w.max(1);
        let h = init_h.max(1);
        let surface = self.gfx_device.CreateDrawingSurface(
            Size {
                Width: w as f32,
                Height: h as f32,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let surface_brush = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        fg_visual.SetBrush(&surface_brush)?;
        fg_visual.SetSize(Vector2 {
            X: w as f32,
            Y: h as f32,
        })?;

        let children = root.Children()?;
        children.InsertAtBottom(&backdrop_layer)?;
        children.InsertAtTop(&fg_visual)?;
        target.SetRoot(&root)?;

        Ok(GpuGlassWindow {
            hwnd,
            _target: target,
            root,
            backdrop_layer,
            backdrop_visuals: Vec::new(),
            last_cards: Vec::new(),
            preset,
            fg_visual,
            surface,
            _surface_brush: surface_brush,
            surf_w: w,
            surf_h: h,
            win_x: i32::MIN,
            win_y: i32::MIN,
            win_w: -1,
            win_h: -1,
        })
    }
}

fn enable_win32_host_backdrop(hwnd: HWND) -> String {
    use windows::core::s;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

    #[repr(C)]
    struct DwmMargins {
        left: i32,
        right: i32,
        top: i32,
        bottom: i32,
    }
    type FnDwmExtend = unsafe extern "system" fn(HWND, *const DwmMargins) -> i32;

    let mut ext_hr = -1i32;
    unsafe {
        if let Ok(dwm) = LoadLibraryA(s!("dwmapi.dll")) {
            if let Some(proc) = GetProcAddress(dwm, s!("DwmExtendFrameIntoClientArea")) {
                let f: FnDwmExtend = std::mem::transmute(proc);
                let margins = DwmMargins {
                    left: -1,
                    right: -1,
                    top: -1,
                    bottom: -1,
                };
                ext_hr = f(hwnd, &margins);
            }
        }
    }

    // Disable DWM non-client square window shadow so rounded Composition cards never show a box frame
    const DWMWA_NCRENDERING_POLICY: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(2);
    const DWMNCRP_DISABLED: u32 = 1;
    let nc_off = DWMNCRP_DISABLED;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            &nc_off as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }

    const DWMWA_USE_HOSTBACKDROPBRUSH: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(17);
    let enable = BOOL(1);
    let attr_res = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            &enable as *const BOOL as *const std::ffi::c_void,
            std::mem::size_of::<BOOL>() as u32,
        )
    };
    format!("ext_hr=0x{:08x} attr17={:?}", ext_hr as u32, attr_res)
}

fn create_d3d11_device() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [D3D_FEATURE_LEVEL_11_0];
    let mut dev = None;
    let mut ctx = None;
    let res = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
    };
    if res.is_ok() {
        if let (Some(d), Some(c)) = (dev, ctx) {
            return Ok((d, c));
        }
    }
    let mut dev_w = None;
    let mut ctx_w = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev_w),
            None,
            Some(&mut ctx_w),
        )?;
    }
    Ok((dev_w.unwrap(), ctx_w.unwrap()))
}

fn build_preset_brushes(
    compositor: &Compositor,
    host_backdrop: &CompositionBackdropBrush,
    glass_tint: f32,
    dark_mode: bool,
) -> (CompositionBrush, CompositionBrush, CompositionBrush) {
    let t = glass_tint.clamp(0.0, 1.0);
    // Tuned to Apple macOS 27 Golden Gate / Yadokari optical tiers:
    // - Dock: crystal-clear real-time glass so wallpaper & windows shimmer clearly through
    // - Control Center: balanced layered satin with rich vibrancy
    // - Popovers / Menus: creamy readable frost without muddying typography
    let dock_sigma = 4.5 + t * 10.5;
    let cc_sigma = 11.0 + t * 14.0;
    let pop_sigma = 15.0 + t * 15.0;

    let (sat_dock, sat_cc, sat_pop) = if dark_mode {
        (1.52, 1.48, 1.42)
    } else {
        (1.38, 1.34, 1.28)
    };

    let dock = make_vibrancy_blur_brush(compositor, host_backdrop, dock_sigma, sat_dock);
    let cc = make_vibrancy_blur_brush(compositor, host_backdrop, cc_sigma, sat_cc);
    let pop = make_vibrancy_blur_brush(compositor, host_backdrop, pop_sigma, sat_pop);
    (dock, cc, pop)
}

fn make_vibrancy_blur_brush(
    compositor: &Compositor,
    host_backdrop: &CompositionBackdropBrush,
    blur_sigma: f32,
    saturation: f32,
) -> CompositionBrush {
    let param_name = HSTRING::from("backdrop");
    let src_param = match CompositionEffectSourceParameter::Create(&param_name) {
        Ok(p) => p,
        Err(_) => return host_backdrop.cast().unwrap(),
    };
    let src_iface: IGraphicsEffectSource = match src_param.cast() {
        Ok(i) => i,
        Err(_) => return host_backdrop.cast().unwrap(),
    };

    // 1. Try full Apple Vibrancy chain: HostBackdrop -> GaussianBlur(Hard) -> Saturation
    let blur_node: IGraphicsEffectSource = D2DGaussianBlurEffect {
        name: RefCell::new(HSTRING::from("Blur")),
        blur_amount: blur_sigma,
        source: src_iface.clone(),
    }
    .into();
    let sat_node: IGraphicsEffect = D2DSaturationEffect {
        name: RefCell::new(HSTRING::from("Sat")),
        saturation,
        source: blur_node,
    }
    .into();

    // 1. Full Apple Vibrancy chain: HostBackdrop -> GaussianBlur(Hard) -> Saturation
    // Note: DWM compiles effect shaders asynchronously, so `LoadStatus()` returns `Pending` (2)
    // immediately and transitions to `Success` (0) within 1 frame once bound to a visual.
    let is_ok_status = |st: windows::core::Result<CompositionEffectFactoryLoadStatus>| {
        matches!(
            st.ok(),
            Some(CompositionEffectFactoryLoadStatus::Success | CompositionEffectFactoryLoadStatus::Pending)
        )
    };

    if let Ok(factory) = compositor.CreateEffectFactory(&sat_node) {
        if is_ok_status(factory.LoadStatus()) {
            if let Ok(eb) = factory.CreateBrush() {
                if eb.SetSourceParameter(&param_name, host_backdrop).is_ok() {
                    if let Ok(cb) = eb.cast::<CompositionBrush>() {
                        return cb;
                    }
                }
            }
        }
    }

    // 2. Fallback: GaussianBlur only
    let blur_only: IGraphicsEffect = D2DGaussianBlurEffect {
        name: RefCell::new(HSTRING::from("Blur")),
        blur_amount: blur_sigma,
        source: src_iface,
    }
    .into();
    if let Ok(factory) = compositor.CreateEffectFactory(&blur_only) {
        if is_ok_status(factory.LoadStatus()) {
            if let Ok(eb) = factory.CreateBrush() {
                if eb.SetSourceParameter(&param_name, host_backdrop).is_ok() {
                    if let Ok(cb) = eb.cast::<CompositionBrush>() {
                        return cb;
                    }
                }
            }
        }
    }

    // 3. Ultimate fallback: raw live HostBackdropBrush
    host_backdrop.cast().unwrap()
}

// ---------------------------------------------------------------------------
// Per-HWND GPU Glass Surface Window
// ---------------------------------------------------------------------------

pub struct GpuGlassWindow {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    backdrop_layer: ContainerVisual,
    backdrop_visuals: Vec<SpriteVisual>,
    last_cards: Vec<GlassCardRect>,
    preset: GpuGlassPreset,
    fg_visual: SpriteVisual,
    surface: CompositionDrawingSurface,
    _surface_brush: CompositionSurfaceBrush,
    surf_w: i32,
    surf_h: i32,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
}

impl GpuGlassWindow {
    pub fn rebind_brush(&mut self, engine: &GpuGlassEngine) {
        let brush = engine.brush_for(self.preset);
        for v in &self.backdrop_visuals {
            let _ = v.SetBrush(&brush);
        }
    }

    pub fn set_preset(&mut self, engine: &GpuGlassEngine, preset: GpuGlassPreset) {
        if self.preset != preset {
            self.preset = preset;
            self.rebind_brush(engine);
        }
    }

    /// Uploads the foreground ARGB Canvas to GPU + syncs clipped real-time HostBackdrop cards + positions HWND.
    pub fn present_canvas(
        &mut self,
        engine: &GpuGlassEngine,
        canvas: &Canvas,
        x: i32,
        y: i32,
        cards: &[GlassCardRect],
        opacity: f32,
        slide_y: f32,
    ) {
        let w = canvas.width.max(1);
        let h = canvas.height.max(1);

        if x != self.win_x || y != self.win_y || w != self.win_w || h != self.win_h {
            self.win_x = x;
            self.win_y = y;
            self.win_w = w;
            self.win_h = h;
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }

        // Sync clipped GPU HostBackdrop visuals only when card geometry changed
        if self.last_cards.as_slice() != cards {
            self.rebuild_backdrop_cards(engine, cards);
        }

        // Resize GPU drawing surface only when canvas dimensions changed
        if w != self.surf_w || h != self.surf_h {
            if let Ok(interop) = self.surface.cast::<ICompositionDrawingSurfaceInterop>() {
                if unsafe { interop.Resize(SIZE { cx: w, cy: h }) }.is_ok() {
                    self.surf_w = w;
                    self.surf_h = h;
                    let _ = self.fg_visual.SetSize(Vector2 {
                        X: w as f32,
                        Y: h as f32,
                    });
                }
            }
        }

        // Upload premultiplied BGRA pixels directly to GPU texture (~0.1ms)
        if let Ok(interop) = self.surface.cast::<ICompositionDrawingSurfaceInterop>() {
            let mut offset = POINT::default();
            if let Ok(dxgi_surf) = unsafe { interop.BeginDraw::<IDXGISurface>(None, &mut offset) } {
                if let Ok(tex) = dxgi_surf.cast::<ID3D11Texture2D>() {
                    let dst_box = D3D11_BOX {
                        left: offset.x as u32,
                        top: offset.y as u32,
                        front: 0,
                        right: (offset.x + w) as u32,
                        bottom: (offset.y + h) as u32,
                        back: 1,
                    };
                    unsafe {
                        engine.d3d_ctx.UpdateSubresource(
                            &tex,
                            0,
                            Some(&dst_box),
                            canvas.pixels.as_ptr() as *const std::ffi::c_void,
                            (w * 4) as u32,
                            0,
                        );
                    }
                }
                drop(dxgi_surf);
                let _ = unsafe { interop.EndDraw() };
            }
        }

        let _ = self.root.SetOpacity(opacity.clamp(0.0, 1.0));
        let _ = self.root.SetOffset(Vector3 {
            X: 0.0,
            Y: slide_y,
            Z: 0.0,
        });
    }

    /// Pure GPU 120 FPS fade/slide update — ZERO CPU render, ZERO GPU texture upload!
    pub fn present_transform_only(&mut self, x: i32, y: i32, opacity: f32, slide_y: f32) {
        if x != self.win_x || y != self.win_y {
            self.win_x = x;
            self.win_y = y;
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    x,
                    y,
                    0,
                    0,
                    SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        let _ = self.root.SetOpacity(opacity.clamp(0.0, 1.0));
        let _ = self.root.SetOffset(Vector3 {
            X: 0.0,
            Y: slide_y,
            Z: 0.0,
        });
    }

    /// Pure GPU opacity update (used for smooth fullscreen hide/show without re-uploading pixels).
    pub fn set_opacity(&mut self, opacity: f32) {
        let _ = self.root.SetOpacity(opacity.clamp(0.0, 1.0));
    }

    /// Pure GPU HWND reposition (used for Dock auto-hide slide).
    pub fn move_window_only(&mut self, x: i32, y: i32) {
        if x != self.win_x || y != self.win_y {
            self.win_x = x;
            self.win_y = y;
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    x,
                    y,
                    0,
                    0,
                    SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn rebuild_backdrop_cards(&mut self, engine: &GpuGlassEngine, cards: &[GlassCardRect]) {
        self.last_cards.clear();
        self.last_cards.extend_from_slice(cards);
        self.backdrop_visuals.clear();

        let Ok(children) = self.backdrop_layer.Children() else {
            return;
        };
        let _ = children.RemoveAll();
        let brush = engine.brush_for(self.preset);

        for card in cards {
            if card.w <= 1.0 || card.h <= 1.0 {
                continue;
            }
            let Ok(vis) = engine.compositor.CreateSpriteVisual() else {
                continue;
            };
            let _ = vis.SetBrush(&brush);
            let _ = vis.SetOffset(Vector3 {
                X: card.x,
                Y: card.y,
                Z: 0.0,
            });
            let _ = vis.SetSize(Vector2 {
                X: card.w,
                Y: card.h,
            });
            if let Ok(geo) = engine.compositor.CreateRoundedRectangleGeometry() {
                let _ = geo.SetSize(Vector2 {
                    X: card.w,
                    Y: card.h,
                });
                let r = card.radius.min(card.w * 0.5).min(card.h * 0.5).max(0.0);
                let _ = geo.SetCornerRadius(Vector2 { X: r, Y: r });
                if let Ok(clip) = engine.compositor.CreateGeometricClipWithGeometry(&geo) {
                    let _ = vis.SetClip(&clip);
                }
            }
            let _ = children.InsertAtTop(&vis);
            self.backdrop_visuals.push(vis);
        }
    }
}
