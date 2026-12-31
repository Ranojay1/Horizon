use crate::backdrop::{WinCompBackdropContext, WinCompSurfaceBackdrop};
use crate::color::{Color, ThemePalette};
use crate::geom::{Point, Rect};
use horizon_core::icons::BgraBitmap;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::rc::Rc;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED,
    D2D1_BORDER_MODE_SOFT, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_BRUSH_PROPERTIES1,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_CAP_STYLE_ROUND, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_EXTEND_MODE_WRAP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_GAUSSIANBLUR_PROP_BORDER_MODE, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    D2D1_LINE_JOIN_ROUND, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_PROPERTY_TYPE_ENUM,
    D2D1_PROPERTY_TYPE_FLOAT, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_UNIT_MODE_DIPS, D2D1CreateFactory, ID2D1Bitmap1,
    ID2D1BitmapBrush1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1,
    ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_SINGLETHREADED, D3D11_SDK_VERSION,
    D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIDevice3,
    IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::core::{Interface, PCWSTR};

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn to_d2d_color(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

fn to_d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.x + r.w,
        bottom: r.y + r.h,
    }
}

/// Generates a subtle 64x64 monochrome optical grain tile (deterministic PRNG, zero deps).
fn build_grain_bitmap_pixels() -> Vec<u8> {
    const SZ: usize = 64 * 64;
    let mut px = vec![0u8; SZ * 4];
    let mut state: u32 = 0x9E37_79B9;
    for chunk in px.as_chunks_mut::<4>().0 {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let luma = ((state >> 24) & 0xFF) as u8;
        let alpha = 28u8; // premultiplied subtle frosted grain
        let premul = ((luma as u32 * alpha as u32 + 127) / 255) as u8;
        chunk[0] = premul;
        chunk[1] = premul;
        chunk[2] = premul;
        chunk[3] = alpha;
    }
    px
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontKind {
    DisplayBold,
    DisplaySemiBold,
    Body,
    BodyMedium,
    BodySemiBold,
    Mono,
}

const MAX_GPU_BITMAP_CACHE: usize = 64;
const MAX_FORMAT_CACHE: usize = 48;

struct SharedGpu {
    _d3d_device: ID3D11Device,
    dxgi_device: IDXGIDevice,
    dxgi_factory: IDXGIFactory2,
    dcomp_device: IDCompositionDevice,
    wincomp: Option<WinCompBackdropContext>,
    d2d_factory_base: ID2D1Factory,
    _d2d_device: ID2D1Device,
    dc: ID2D1DeviceContext,
    rt: ID2D1RenderTarget,
    dwrite: IDWriteFactory,
    brush: ID2D1SolidColorBrush,
    round_stroke: Option<ID2D1StrokeStyle>,
    grain_brush: Option<ID2D1BitmapBrush1>,
    shadow_bmp: Option<ID2D1Bitmap1>,
    bitmap_cache: HashMap<String, ID2D1Bitmap1>,
    format_cache: HashMap<(u8, u32, u8, bool), IDWriteTextFormat>,
}

/// Bakes a single 128x128 GPU Gaussian soft drop-shadow texture once at startup (64 KB VRAM)
/// so every panel gets silky macOS-grade 9-slice elevation shadows without per-frame blur cost.
unsafe fn bake_soft_shadow_bitmap(
    dc: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
) -> Option<ID2D1Bitmap1> {
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
        ..Default::default()
    };
    let size = D2D_SIZE_U {
        width: 128,
        height: 128,
    };
    let src = unsafe { dc.CreateBitmap(size, None, 0, &props).ok()? };
    let dst = unsafe { dc.CreateBitmap(size, None, 0, &props).ok()? };
    let blur = unsafe { dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok()? };

    unsafe {
        dc.SetTarget(&src);
        dc.BeginDraw();
        dc.Clear(Some(&to_d2d_color(Color::TRANSPARENT)));
        brush.SetColor(&to_d2d_color(Color::rgba(0.0, 0.0, 0.0, 1.0)));
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 28.0,
                top: 28.0,
                right: 100.0,
                bottom: 100.0,
            },
            radiusX: 20.0,
            radiusY: 20.0,
        };
        dc.FillRoundedRectangle(&rr, brush);
        if dc.EndDraw(None, None).is_err() {
            dc.SetTarget(None);
            return None;
        }

        blur.SetInput(0, &src, true);
        let sigma: f32 = 10.0;
        let _ = blur.SetValue(
            D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
            D2D1_PROPERTY_TYPE_FLOAT,
            &sigma.to_le_bytes(),
        );
        let border_mode: u32 = D2D1_BORDER_MODE_SOFT.0 as u32;
        let _ = blur.SetValue(
            D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
            D2D1_PROPERTY_TYPE_ENUM,
            &border_mode.to_le_bytes(),
        );
        let Ok(output) = blur.GetOutput() else {
            dc.SetTarget(None);
            return None;
        };

        dc.SetTarget(&dst);
        dc.BeginDraw();
        dc.Clear(Some(&to_d2d_color(Color::TRANSPARENT)));
        dc.DrawImage(
            &output,
            None,
            None,
            D2D1_INTERPOLATION_MODE_LINEAR,
            D2D1_COMPOSITE_MODE_SOURCE_OVER,
        );
        let ok = dc.EndDraw(None, None).is_ok();
        dc.SetTarget(None);
        if ok { Some(dst) } else { None }
    }
}

/// Shared single-device GPU context reused by both Zenith and Harbor surfaces
/// (halves D3D11 + D2D + DirectComposition + DirectWrite RAM/VRAM overhead).
#[derive(Clone)]
pub struct GpuContext {
    shared: Rc<RefCell<SharedGpu>>,
}

impl GpuContext {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let feature_levels = [
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_10_0,
            ];
            let mut d3d_device: Option<ID3D11Device> = None;
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED;

            let hr = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                flags,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                None,
            );
            if hr.is_err() || d3d_device.is_none() {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    None,
                    flags,
                    Some(&feature_levels),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d_device),
                    None,
                    None,
                )
                .map_err(|e| format!("D3D11CreateDevice failed: {}", e))?;
            }
            let d3d_device = d3d_device.ok_or("No D3D11 device created")?;
            let dxgi_device: IDXGIDevice = d3d_device.cast().map_err(|e| e.to_string())?;
            let adapter = dxgi_device.GetAdapter().map_err(|e| e.to_string())?;
            let dxgi_factory: IDXGIFactory2 =
                adapter.GetParent().map_err(|e| e.to_string())?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1CreateFactory failed: {}", e))?;
            let d2d_factory_base: ID2D1Factory =
                d2d_factory.cast().map_err(|e| e.to_string())?;
            let d2d_device = d2d_factory
                .CreateDevice(&dxgi_device)
                .map_err(|e| format!("D2D CreateDevice failed: {}", e))?;
            let dc = d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| format!("D2D CreateDeviceContext failed: {}", e))?;
            dc.SetUnitMode(D2D1_UNIT_MODE_DIPS);

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)
                .map_err(|e| format!("DCompositionCreateDevice failed: {}", e))?;

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory failed: {}", e))?;
            let rt: ID2D1RenderTarget = dc.cast().map_err(|e| e.to_string())?;
            let brush = rt
                .CreateSolidColorBrush(&to_d2d_color(Color::WHITE), None)
                .map_err(|e| e.to_string())?;

            let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 2.0,
                ..Default::default()
            };
            let round_stroke = d2d_factory_base
                .CreateStrokeStyle(&stroke_props, None)
                .ok();

            let grain_px = build_grain_bitmap_pixels();
            let grain_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let grain_brush = dc
                .CreateBitmap(
                    D2D_SIZE_U {
                        width: 64,
                        height: 64,
                    },
                    Some(grain_px.as_ptr() as *const _),
                    64 * 4,
                    &grain_props,
                )
                .ok()
                .and_then(|bmp| {
                    let bb_props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                        extendModeX: D2D1_EXTEND_MODE_WRAP,
                        extendModeY: D2D1_EXTEND_MODE_WRAP,
                        interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    };
                    dc.CreateBitmapBrush(&bmp, Some(&bb_props), None)
                        .ok()
                        .inspect(|b| b.SetOpacity(0.24))
                });

            let wincomp = WinCompBackdropContext::new().ok();
            let shadow_bmp = bake_soft_shadow_bitmap(&dc, &brush);

            Ok(Self {
                shared: Rc::new(RefCell::new(SharedGpu {
                    _d3d_device: d3d_device,
                    dxgi_device,
                    dxgi_factory,
                    dcomp_device,
                    wincomp,
                    d2d_factory_base,
                    _d2d_device: d2d_device,
                    dc,
                    rt,
                    dwrite,
                    brush,
                    round_stroke,
                    grain_brush,
                    shadow_bmp,
                    bitmap_cache: HashMap::new(),
                    format_cache: HashMap::new(),
                })),
            })
        }
    }

    pub fn trim(&self) {
        let g = self.shared.borrow();
        unsafe {
            if let Ok(d3) = g.dxgi_device.cast::<IDXGIDevice3>() {
                d3.Trim();
            }
        }
    }

    pub fn clear_bitmap_cache(&self) {
        self.shared.borrow_mut().bitmap_cache.clear();
    }

    pub fn evict_bitmap(&self, key: &str) {
        self.shared.borrow_mut().bitmap_cache.remove(key);
    }
}

enum SurfaceHost {
    WinComp(WinCompSurfaceBackdrop),
    DComp {
        _target: IDCompositionTarget,
        _visual: IDCompositionVisual,
    },
}

pub struct GpuSurface {
    shared: Rc<RefCell<SharedGpu>>,
    swap_chain: IDXGISwapChain1,
    backbuffer: Option<ID2D1Bitmap1>,
    host: SurfaceHost,
    width_px: u32,
    height_px: u32,
    dpi_scale: f32,
    theme: ThemePalette,
    cursor: Option<Point>,
    backdrop_enabled: bool,
    frame_backdrops: RefCell<Vec<(Rect, f32, f32)>>,
}

impl GpuSurface {
    pub fn new(
        ctx: &GpuContext,
        hwnd: HWND,
        width_px: u32,
        height_px: u32,
        dpi_scale: f32,
    ) -> Result<Self, String> {
        let w = width_px.max(1);
        let h = height_px.max(1);
        let scale = dpi_scale.clamp(0.5, 4.0);

        let (swap_chain, host) = {
            let g = ctx.shared.borrow();
            let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            unsafe {
                let swap_chain = g
                    .dxgi_factory
                    .CreateSwapChainForComposition(&g.dxgi_device, &sc_desc, None)
                    .map_err(|e| format!("CreateSwapChainForComposition failed: {}", e))?;

                let host = if let Some(ref wc_ctx) = g.wincomp
                    && let Ok(wc_surf) =
                        WinCompSurfaceBackdrop::new(wc_ctx, hwnd, &swap_chain, w, h)
                {
                    SurfaceHost::WinComp(wc_surf)
                } else {
                    let dcomp_target = g
                        .dcomp_device
                        .CreateTargetForHwnd(hwnd, true)
                        .map_err(|e| format!("CreateTargetForHwnd failed: {}", e))?;
                    let dcomp_visual = g
                        .dcomp_device
                        .CreateVisual()
                        .map_err(|e| format!("CreateVisual failed: {}", e))?;
                    dcomp_visual
                        .SetContent(&swap_chain)
                        .map_err(|e| e.to_string())?;
                    dcomp_target
                        .SetRoot(&dcomp_visual)
                        .map_err(|e| e.to_string())?;
                    g.dcomp_device.Commit().map_err(|e| e.to_string())?;
                    SurfaceHost::DComp {
                        _target: dcomp_target,
                        _visual: dcomp_visual,
                    }
                };
                (swap_chain, host)
            }
        };

        let mut surface = Self {
            shared: Rc::clone(&ctx.shared),
            swap_chain,
            backbuffer: None,
            host,
            width_px: w,
            height_px: h,
            dpi_scale: scale,
            theme: ThemePalette::dark(),
            cursor: None,
            backdrop_enabled: true,
            frame_backdrops: RefCell::new(Vec::with_capacity(4)),
        };
        surface.bind_backbuffer()?;
        Ok(surface)
    }

    pub fn set_frame_context(
        &mut self,
        theme: ThemePalette,
        cursor: Option<Point>,
        backdrop_enabled: bool,
    ) {
        self.theme = theme;
        self.cursor = cursor;
        self.backdrop_enabled = backdrop_enabled;
    }

    pub fn theme(&self) -> ThemePalette {
        self.theme
    }

    pub fn has_real_blur(&self) -> bool {
        matches!(self.host, SurfaceHost::WinComp(_))
    }

    fn bind_backbuffer(&mut self) -> Result<(), String> {
        let g = self.shared.borrow();
        unsafe {
            g.dc.SetTarget(None);
            let surface: IDXGISurface = self
                .swap_chain
                .GetBuffer(0)
                .map_err(|e| format!("SwapChain GetBuffer failed: {}", e))?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * self.dpi_scale,
                dpiY: 96.0 * self.dpi_scale,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let target: ID2D1Bitmap1 = g
                .dc
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))
                .map_err(|e| format!("CreateBitmapFromDxgiSurface failed: {}", e))?;
            self.backbuffer = Some(target);
            Ok(())
        }
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32, dpi_scale: f32) -> Result<(), String> {
        let w = width_px.max(1);
        let h = height_px.max(1);
        let scale = dpi_scale.clamp(0.5, 4.0);
        if w == self.width_px && h == self.height_px && (scale - self.dpi_scale).abs() < 0.01 {
            return Ok(());
        }
        self.backbuffer = None;
        {
            let g = self.shared.borrow();
            unsafe {
                g.dc.SetTarget(None);
                if w != self.width_px || h != self.height_px {
                    self.swap_chain
                        .ResizeBuffers(2, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SWAP_CHAIN_FLAG(0))
                        .map_err(|e| format!("ResizeBuffers failed: {}", e))?;
                    self.width_px = w;
                    self.height_px = h;
                    if let SurfaceHost::WinComp(ref wc) = self.host {
                        wc.resize(w, h);
                    }
                }
                self.dpi_scale = scale;
            }
        }
        self.bind_backbuffer()
    }

    pub fn logical_size(&self) -> (f32, f32) {
        (
            self.width_px as f32 / self.dpi_scale,
            self.height_px as f32 / self.dpi_scale,
        )
    }

    pub fn begin_draw(&self) {
        self.frame_backdrops.borrow_mut().clear();
        let g = self.shared.borrow();
        unsafe {
            g.dc.SetDpi(96.0 * self.dpi_scale, 96.0 * self.dpi_scale);
            if let Some(ref bb) = self.backbuffer {
                g.dc.SetTarget(bb);
            } else {
                g.dc.SetTarget(None);
            }
            g.dc.BeginDraw();
            g.dc.Clear(Some(&to_d2d_color(Color::TRANSPARENT)));
        }
    }

    pub fn end_draw(&self) -> Result<(), String> {
        let g = self.shared.borrow();
        unsafe {
            let end_res = g.dc.EndDraw(None, None);
            g.dc.SetTarget(None);
            end_res.map_err(|e| format!("EndDraw failed: {}", e))?;
            if let SurfaceHost::WinComp(ref wc) = self.host {
                if self.backdrop_enabled {
                    wc.sync_regions(&self.frame_backdrops.borrow(), self.dpi_scale);
                } else {
                    wc.sync_regions(&[], self.dpi_scale);
                }
            }
            let _ = self.swap_chain.Present(0, DXGI_PRESENT(0));
            if matches!(self.host, SurfaceHost::DComp { .. }) {
                let _ = g.dcomp_device.Commit();
            }
        }
        Ok(())
    }

    pub fn push_clip(&self, rect: Rect) {
        let g = self.shared.borrow();
        unsafe {
            g.rt
                .PushAxisAlignedClip(&to_d2d_rect(rect), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub fn pop_clip(&self) {
        let g = self.shared.borrow();
        unsafe {
            g.rt.PopAxisAlignedClip();
        }
    }

    pub fn fill_rounded_rect(&self, rect: Rect, radius: f32, color: Color) {
        let g = self.shared.borrow();
        unsafe {
            g.brush.SetColor(&to_d2d_color(color));
            let rr = D2D1_ROUNDED_RECT {
                rect: to_d2d_rect(rect),
                radiusX: radius,
                radiusY: radius,
            };
            g.dc.FillRoundedRectangle(&rr, &g.brush);
        }
    }

    pub fn stroke_rounded_rect(&self, rect: Rect, radius: f32, color: Color, stroke_width: f32) {
        let g = self.shared.borrow();
        unsafe {
            g.brush.SetColor(&to_d2d_color(color));
            let rr = D2D1_ROUNDED_RECT {
                rect: to_d2d_rect(rect),
                radiusX: radius,
                radiusY: radius,
            };
            g.dc
                .DrawRoundedRectangle(&rr, &g.brush, stroke_width, None);
        }
    }

    pub fn stroke_rounded_rect_round(
        &self,
        rect: Rect,
        radius: f32,
        color: Color,
        stroke_width: f32,
    ) {
        let g = self.shared.borrow();
        unsafe {
            g.brush.SetColor(&to_d2d_color(color));
            let rr = D2D1_ROUNDED_RECT {
                rect: to_d2d_rect(rect),
                radiusX: radius,
                radiusY: radius,
            };
            g.dc
                .DrawRoundedRectangle(&rr, &g.brush, stroke_width, g.round_stroke.as_ref());
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, color: Color) {
        let g = self.shared.borrow();
        unsafe {
            g.brush.SetColor(&to_d2d_color(color));
            g.dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: r,
                    radiusY: r,
                },
                &g.brush,
            );
        }
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, r: f32, color: Color, stroke_width: f32) {
        let g = self.shared.borrow();
        unsafe {
            g.brush.SetColor(&to_d2d_color(color));
            g.dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: r,
                    radiusY: r,
                },
                &g.brush,
                stroke_width,
                g.round_stroke.as_ref(),
            );
        }
    }

    pub fn fill_triangle(&self, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), color: Color) {
        let g = self.shared.borrow();
        unsafe {
            let Ok(geom) = g.d2d_factory_base.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = geom.Open() else {
                return;
            };
            sink.BeginFigure(
                D2D_POINT_2F { x: p0.0, y: p0.1 },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(D2D_POINT_2F { x: p1.0, y: p1.1 });
            sink.AddLine(D2D_POINT_2F { x: p2.0, y: p2.1 });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_err() {
                return;
            }
            g.brush.SetColor(&to_d2d_color(color));
            g.dc.FillGeometry(&geom, &g.brush, None);
        }
    }

    pub fn fill_linear_gradient_v(
        &self,
        rect: Rect,
        radius: f32,
        top_color: Color,
        bottom_color: Color,
    ) {
        let g = self.shared.borrow();
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: to_d2d_color(top_color),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: to_d2d_color(bottom_color),
            },
        ];
        unsafe {
            let Ok(coll) =
                g.rt
                    .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            else {
                return;
            };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: rect.x,
                    y: rect.y,
                },
                endPoint: D2D_POINT_2F {
                    x: rect.x,
                    y: rect.bottom(),
                },
            };
            let Ok(grad) = g.rt.CreateLinearGradientBrush(&props, None, &coll) else {
                return;
            };
            let rr = D2D1_ROUNDED_RECT {
                rect: to_d2d_rect(rect),
                radiusX: radius,
                radiusY: radius,
            };
            g.dc.FillRoundedRectangle(&rr, &grad);
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color, width: f32) {
        let g = self.shared.borrow();
        unsafe {
            g.brush.SetColor(&to_d2d_color(color));
            g.dc.DrawLine(
                D2D_POINT_2F { x: x1, y: y1 },
                D2D_POINT_2F { x: x2, y: y2 },
                &g.brush,
                width,
                None,
            );
        }
    }

    pub fn draw_line_round(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color, width: f32) {
        let g = self.shared.borrow();
        unsafe {
            g.brush.SetColor(&to_d2d_color(color));
            g.dc.DrawLine(
                D2D_POINT_2F { x: x1, y: y1 },
                D2D_POINT_2F { x: x2, y: y2 },
                &g.brush,
                width,
                g.round_stroke.as_ref(),
            );
        }
    }

    pub fn draw_hairline_h(&self, x1: f32, x2: f32, y: f32) {
        self.draw_line(x1, y, x2, y, self.theme.hairline, 1.0);
    }

    pub fn draw_hairline_v(&self, x: f32, y1: f32, y2: f32) {
        self.draw_line(x, y1, x, y2, self.theme.hairline, 1.0);
    }

    /// Draws a silky 9-slice GPU Gaussian soft elevation shadow (macOS depth without banding).
    fn draw_soft_shadow(&self, rect: Rect, radius: f32, alpha: f32) {
        let a = alpha.clamp(0.0, 1.0);
        if a <= 0.01 {
            return;
        }
        let g = self.shared.borrow();
        if let Some(ref bmp) = g.shadow_bmp {
            let outset = 22.0;
            let dst = Rect::new(
                rect.x - outset,
                rect.y - outset + 6.0,
                rect.w + outset * 2.0,
                rect.h + outset * 2.0,
            );
            let sc = 38.0_f32; // source corner slice in 128x128 baked shadow bitmap
            let dc_sz = sc.min(dst.w * 0.5).min(dst.h * 0.5);
            let sx = [0.0, sc, 128.0 - sc, 128.0];
            let sy = [0.0, sc, 128.0 - sc, 128.0];
            let dx = [dst.x, dst.x + dc_sz, dst.right() - dc_sz, dst.right()];
            let dy = [dst.y, dst.y + dc_sz, dst.bottom() - dc_sz, dst.bottom()];
            unsafe {
                for row in 0..3 {
                    let dh = dy[row + 1] - dy[row];
                    if dh <= 0.1 {
                        continue;
                    }
                    for col in 0..3 {
                        let dw = dx[col + 1] - dx[col];
                        if dw <= 0.1 {
                            continue;
                        }
                        let src_r = D2D_RECT_F {
                            left: sx[col],
                            top: sy[row],
                            right: sx[col + 1],
                            bottom: sy[row + 1],
                        };
                        let dst_r = D2D_RECT_F {
                            left: dx[col],
                            top: dy[row],
                            right: dx[col + 1],
                            bottom: dy[row + 1],
                        };
                        g.dc.DrawBitmap(
                            bmp,
                            Some(&dst_r),
                            a,
                            D2D1_INTERPOLATION_MODE_LINEAR,
                            Some(&src_r),
                            None,
                        );
                    }
                }
            }
            return;
        }
        drop(g);
        // Fallback when D2D GaussianBlur effect is unavailable
        self.fill_rounded_rect(
            Rect::new(rect.x, rect.y + 2.0, rect.w, rect.h + 1.0),
            radius + 0.5,
            Color::rgba(0.0, 0.0, 0.0, 0.22 * a),
        );
        self.fill_rounded_rect(
            Rect::new(rect.x - 1.5, rect.y + 6.0, rect.w + 3.0, rect.h + 2.0),
            radius + 2.5,
            Color::rgba(0.0, 0.0, 0.0, 0.14 * a),
        );
        self.fill_rounded_rect(
            Rect::new(rect.x - 3.5, rect.y + 11.0, rect.w + 7.0, rect.h + 4.0),
            radius + 5.0,
            Color::rgba(0.0, 0.0, 0.0, 0.08 * a),
        );
    }

    /// Draws an ambient radial color wash clipped to a rounded rect (album-art Liquid Glass glow).
    pub fn draw_ambient_radial_glow(
        &self,
        rect: Rect,
        radius: f32,
        center: (f32, f32),
        rx: f32,
        ry: f32,
        color: Color,
    ) {
        if color.a <= 0.004 || rx <= 1.0 || ry <= 1.0 {
            return;
        }
        let g = self.shared.borrow();
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: to_d2d_color(color),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: to_d2d_color(color.with_alpha(0.0)),
            },
        ];
        unsafe {
            let Ok(coll) =
                g.rt
                    .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            else {
                return;
            };
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: D2D_POINT_2F {
                    x: center.0,
                    y: center.1,
                },
                gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                radiusX: rx,
                radiusY: ry,
            };
            let Ok(grad) = g.rt.CreateRadialGradientBrush(&props, None, &coll) else {
                return;
            };
            let rr = D2D1_ROUNDED_RECT {
                rect: to_d2d_rect(rect),
                radiusX: radius,
                radiusY: radius,
            };
            g.dc.FillRoundedRectangle(&rr, &grad);
        }
    }

    /// Spring-animated iOS/macOS toggle switch with tactile horizontal stretch on press.
    pub fn draw_toggle_switch(
        &self,
        rect: Rect,
        t: f32,
        accent_rgb: [f32; 3],
        hovered: bool,
        pressed: bool,
        alpha: f32,
    ) {
        let t = t.clamp(0.0, 1.0);
        let a = alpha.clamp(0.0, 1.0);
        let r = rect.h * 0.5;
        let off_col = if hovered {
            self.theme.surface_active.lerp(self.theme.text_primary, 0.08)
        } else {
            self.theme.surface_active
        };
        let on_col = Color::from_rgb_f32(accent_rgb, 0.94);
        let track_col = off_col.lerp(on_col, t).with_alpha(
            (off_col.a + (on_col.a - off_col.a) * t) * a,
        );
        self.fill_rounded_rect(rect, r, track_col);
        if self.theme.light_t > 0.1 && t < 0.8 {
            self.stroke_rounded_rect(
                rect.inset(0.5),
                (r - 0.5).max(0.0),
                self.theme.glass_outer_rim.with_alpha((1.0 - t) * a * self.theme.glass_outer_rim.a),
                1.0,
            );
        }

        let pad = 2.5;
        let knob_h = (rect.h - pad * 2.0).max(6.0);
        let stretch = if pressed { 2.5 } else { 0.0 };
        let knob_w = knob_h + stretch;
        let travel = (rect.w - pad * 2.0 - knob_w).max(0.0);
        let knob_x = rect.x + pad + travel * t;
        let knob_y = rect.y + pad;
        let knob_r = Rect::new(knob_x, knob_y, knob_w, knob_h);

        self.fill_rounded_rect(
            Rect::new(knob_x, knob_y + 1.0, knob_w, knob_h),
            knob_h * 0.5,
            Color::rgba(0.0, 0.0, 0.0, 0.22 * a),
        );
        self.fill_rounded_rect(knob_r, knob_h * 0.5, Color::WHITE.with_alpha(a));
    }

    /// Auto-hiding macOS/Windows 11 pill scrollbar that widens subtly on hover.
    pub fn draw_scrollbar(
        &self,
        track: Rect,
        content_ratio: f32,
        scroll_frac: f32,
        alpha: f32,
        hovered: bool,
    ) {
        let a = alpha.clamp(0.0, 1.0);
        if a <= 0.02 || track.h <= 10.0 {
            return;
        }
        let ratio = content_ratio.clamp(0.01, 1.0);
        let min_thumb = 20.0_f32.min(track.h);
        let thumb_h = (track.h * ratio).clamp(min_thumb, track.h);
        let frac = scroll_frac.clamp(0.0, 1.0);
        let thumb_y = track.y + (track.h - thumb_h) * frac;
        let bar_w = if hovered { 4.5 } else { 2.5 };
        let bar_x = track.right() - bar_w;
        let col = self
            .theme
            .text_muted
            .with_alpha((if hovered { 0.72 } else { 0.48 }) * a);
        self.fill_rounded_rect(
            Rect::new(bar_x, thumb_y, bar_w, thumb_h),
            bar_w * 0.5,
            col,
        );
    }

    /// Apple Liquid Glass + Windows 11 Fluent 2 frosted surface:
    /// real Composition backdrop blur (with fallback), 9-slice GPU Gaussian shadow,
    /// adaptive dark/light translucent tint, specular sheen, optical grain,
    /// cursor-tracking Fluent Reveal radial border light, and crisp glass rims.
    pub fn draw_glass_panel(
        &self,
        rect: Rect,
        radius: f32,
        opacity: f32,
        accent_rgb: [f32; 3],
        accent_strength: f32,
    ) {
        let t = self.theme;
        let op_in = opacity.clamp(0.0, 1.0);
        let real_blur = self.backdrop_enabled && self.has_real_blur();
        if real_blur && op_in > 0.04 {
            self.frame_backdrops
                .borrow_mut()
                .push((rect, radius, (op_in / 0.72).clamp(0.0, 1.0)));
        }

        // 1. Silky Gaussian drop shadow
        self.draw_soft_shadow(rect, radius, t.shadow_alpha * (op_in / 0.80).clamp(0.0, 1.0));

        // 2. Adaptive glass base (lighter alpha when real blurred desktop shines behind)
        let base_op = if real_blur {
            (op_in * (0.72 + 0.08 * t.light_t)).clamp(0.42, 0.90)
        } else {
            op_in.clamp(0.74, 0.95)
        };
        self.fill_rounded_rect(rect, radius, t.glass_base.with_alpha(base_op));

        // 3. Top-to-bottom specular sheen (stronger pearlescent finish in light mode)
        let top_sheen = 0.09 + 0.23 * t.light_t;
        let bot_sheen = 0.01 + 0.03 * t.light_t;
        self.fill_linear_gradient_v(
            rect,
            radius,
            Color::rgba(1.0, 1.0, 1.0, top_sheen * (op_in / 0.80).clamp(0.0, 1.0)),
            Color::rgba(1.0, 1.0, 1.0, bot_sheen * (op_in / 0.80).clamp(0.0, 1.0)),
        );

        // 4. Optional whisper-quiet accent tint
        let tint = accent_strength.clamp(0.0, 1.0) * (0.08 + 0.03 * t.light_t);
        if tint > 0.004 {
            self.fill_linear_gradient_v(
                rect,
                radius,
                Color::from_rgb_f32(accent_rgb, tint),
                Color::TRANSPARENT,
            );
        }

        // 5. Single-draw-call procedural optical grain clipped to rounded corners
        {
            let g = self.shared.borrow();
            if let Some(ref grain_brush) = g.grain_brush {
                let inner = rect.inset(0.5);
                let inner_r = (radius - 0.5).max(0.0);
                let rr = D2D1_ROUNDED_RECT {
                    rect: to_d2d_rect(inner),
                    radiusX: inner_r,
                    radiusY: inner_r,
                };
                unsafe {
                    grain_brush.SetOpacity(t.grain_opacity);
                    g.dc.FillRoundedRectangle(&rr, grain_brush);
                }
            }
        }

        // 6. Cursor-tracking Fluent Reveal / Liquid Glass specular highlight
        if let Some(c) = self.cursor {
            let expanded = rect.expand(180.0);
            if expanded.contains(c) && op_in > 0.1 {
                let glow_a = (0.055 + 0.105 * t.light_t) * (op_in / 0.85).clamp(0.0, 1.0);
                let rim_a = (0.34 + 0.51 * t.light_t) * (op_in / 0.85).clamp(0.0, 1.0);
                let g = self.shared.borrow();
                let rad = 150.0;
                unsafe {
                    let fill_stops = [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: to_d2d_color(Color::rgba(1.0, 1.0, 1.0, glow_a)),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: to_d2d_color(Color::rgba(1.0, 1.0, 1.0, 0.0)),
                        },
                    ];
                    let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                        center: D2D_POINT_2F { x: c.x, y: c.y },
                        gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                        radiusX: rad,
                        radiusY: rad,
                    };
                    if let Ok(fc) = g.rt.CreateGradientStopCollection(
                        &fill_stops,
                        D2D1_GAMMA_2_2,
                        D2D1_EXTEND_MODE_CLAMP,
                    ) && let Ok(fb) = g.rt.CreateRadialGradientBrush(&props, None, &fc)
                    {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(rect),
                            radiusX: radius,
                            radiusY: radius,
                        };
                        g.dc.FillRoundedRectangle(&rr, &fb);
                    }

                    let rim_stops = [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: to_d2d_color(Color::rgba(1.0, 1.0, 1.0, rim_a)),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: to_d2d_color(Color::rgba(1.0, 1.0, 1.0, 0.0)),
                        },
                    ];
                    if let Ok(rc) = g.rt.CreateGradientStopCollection(
                        &rim_stops,
                        D2D1_GAMMA_2_2,
                        D2D1_EXTEND_MODE_CLAMP,
                    ) && let Ok(rb) = g.rt.CreateRadialGradientBrush(&props, None, &rc)
                    {
                        let inner = rect.inset(0.5);
                        let rr = D2D1_ROUNDED_RECT {
                            rect: to_d2d_rect(inner),
                            radiusX: (radius - 0.5).max(0.0),
                            radiusY: (radius - 0.5).max(0.0),
                        };
                        g.dc.DrawRoundedRectangle(&rr, &rb, 1.0, None);
                    }
                }
            }
        }

        // 7. Outer contrast hairline + crisp inner 1px glass rim + top edge specular catchlight
        self.stroke_rounded_rect(rect, radius, t.glass_outer_rim, 0.75);
        self.stroke_rounded_rect(rect.inset(0.5), (radius - 0.5).max(0.0), t.glass_rim, 1.0);

        let pad = radius.min(rect.w * 0.35);
        if rect.w > pad * 2.0 + 4.0 {
            self.draw_line(
                rect.x + pad,
                rect.y + 0.75,
                rect.right() - pad,
                rect.y + 0.75,
                t.glass_specular,
                1.0,
            );
        }
    }

    pub fn draw_slider(
        &self,
        rect: Rect,
        fraction: f32,
        accent_rgb: [f32; 3],
        muted: bool,
        active: bool,
    ) {
        let t = self.theme;
        let frac = fraction.clamp(0.0, 1.0);
        let track_h = 4.0;
        let track_y = rect.center_y() - track_h * 0.5;
        let track = Rect::new(rect.x, track_y, rect.w, track_h);
        self.fill_rounded_rect(track, track_h * 0.5, t.surface_active);

        let fill_w = (rect.w * frac).max(0.0);
        if fill_w > 1.0 {
            let fill_color = if muted {
                t.text_muted.with_alpha(0.55)
            } else {
                Color::from_rgb_f32(accent_rgb, 0.94)
            };
            self.fill_rounded_rect(
                Rect::new(rect.x, track_y, fill_w, track_h),
                track_h * 0.5,
                fill_color,
            );
        }

        let thumb_x = rect.x + fill_w;
        let thumb_r = if active { 6.5 } else { 5.0 };
        self.fill_circle(
            thumb_x,
            rect.center_y() + 1.0,
            thumb_r + 1.0,
            Color::rgba(0.0, 0.0, 0.0, 0.24),
        );
        self.fill_circle(
            thumb_x,
            rect.center_y(),
            thumb_r,
            if muted {
                t.text_secondary
            } else if t.light_t > 0.5 {
                Color::WHITE
            } else {
                t.text_primary
            },
        );
    }

    fn get_text_format(
        &mut self,
        kind: FontKind,
        size: f32,
        align: TextAlign,
        wrap: bool,
    ) -> Option<IDWriteTextFormat> {
        let mut g = self.shared.borrow_mut();
        let kind_key = match kind {
            FontKind::DisplayBold => 0,
            FontKind::DisplaySemiBold => 1,
            FontKind::Body => 2,
            FontKind::BodyMedium => 3,
            FontKind::BodySemiBold => 4,
            FontKind::Mono => 5,
        };
        let size_key = (size * 10.0).round() as u32;
        let align_key = match align {
            TextAlign::Left => 0,
            TextAlign::Center => 1,
            TextAlign::Right => 2,
        };
        let key = (kind_key, size_key, align_key, wrap);
        if let Some(fmt) = g.format_cache.get(&key) {
            return Some(fmt.clone());
        }

        let (family, weight) = match kind {
            FontKind::DisplayBold => ("Segoe UI Variable Display", DWRITE_FONT_WEIGHT_BOLD),
            FontKind::DisplaySemiBold => ("Segoe UI Variable Display", DWRITE_FONT_WEIGHT_SEMI_BOLD),
            FontKind::Body => ("Segoe UI Variable Text", DWRITE_FONT_WEIGHT_NORMAL),
            FontKind::BodyMedium => ("Segoe UI Variable Text", DWRITE_FONT_WEIGHT_MEDIUM),
            FontKind::BodySemiBold => ("Segoe UI Variable Text", DWRITE_FONT_WEIGHT_SEMI_BOLD),
            FontKind::Mono => ("Cascadia Mono", DWRITE_FONT_WEIGHT_NORMAL),
        };

        let family_w = to_wide(family);
        let locale_w = to_wide("es-ES");
        unsafe {
            let fmt = g
                .dwrite
                .CreateTextFormat(
                    PCWSTR(family_w.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    PCWSTR(locale_w.as_ptr()),
                )
                .ok()?;

            let _ = fmt.SetTextAlignment(match align {
                TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = fmt.SetParagraphAlignment(if wrap {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            });
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            if !wrap {
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                if let Ok(ellipsis) = g.dwrite.CreateEllipsisTrimmingSign(&fmt) {
                    let _ = fmt.SetTrimming(&trimming, &ellipsis);
                }
            }
            if g.format_cache.len() >= MAX_FORMAT_CACHE {
                g.format_cache.clear();
            }
            g.format_cache.insert(key, fmt.clone());
            Some(fmt)
        }
    }

    pub fn draw_text(
        &mut self,
        text: &str,
        rect: Rect,
        size: f32,
        color: Color,
        kind: FontKind,
        align: TextAlign,
    ) {
        if text.is_empty() || rect.w <= 1.0 || rect.h <= 1.0 {
            return;
        }
        let Some(fmt) = self.get_text_format(kind, size, align, false) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let g = self.shared.borrow();
        unsafe {
            g.brush.SetColor(&to_d2d_color(color));
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            g.dc.DrawText(
                &wide,
                &fmt,
                &to_d2d_rect(rect),
                &g.brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    pub fn draw_text_top(
        &mut self,
        text: &str,
        rect: Rect,
        size: f32,
        color: Color,
        kind: FontKind,
        align: TextAlign,
    ) {
        if text.is_empty() || rect.w <= 1.0 || rect.h <= 1.0 {
            return;
        }
        let Some(fmt) = self.get_text_format(kind, size, align, false) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let g = self.shared.borrow();
        unsafe {
            g.brush.SetColor(&to_d2d_color(color));
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            g.dc.DrawText(
                &wide,
                &fmt,
                &to_d2d_rect(rect),
                &g.brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
    }

    pub fn measure_text_wrapped_height(
        &mut self,
        text: &str,
        max_width: f32,
        size: f32,
        kind: FontKind,
    ) -> f32 {
        let min_h = (size * 1.35).max(14.0);
        if text.is_empty() || max_width <= 1.0 {
            return min_h;
        }
        let Some(fmt) = self.get_text_format(kind, size, TextAlign::Left, true) else {
            return min_h;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let g = self.shared.borrow();
        unsafe {
            let Ok(layout) = g.dwrite.CreateTextLayout(&wide, &fmt, max_width, 16384.0) else {
                return min_h;
            };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_err() {
                return min_h;
            }
            metrics.height.ceil().max(min_h)
        }
    }

    pub fn draw_text_wrapped(
        &mut self,
        text: &str,
        rect: Rect,
        size: f32,
        color: Color,
        kind: FontKind,
        align: TextAlign,
    ) {
        if text.is_empty() || rect.w <= 1.0 || rect.h <= 1.0 {
            return;
        }
        let Some(fmt) = self.get_text_format(kind, size, align, true) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let g = self.shared.borrow();
        unsafe {
            g.brush.SetColor(&to_d2d_color(color));
            g.dc.DrawText(
                &wide,
                &fmt,
                &to_d2d_rect(rect),
                &g.brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn ensure_bitmap_uploaded(&mut self, key: &str, bmp: &BgraBitmap) -> Option<ID2D1Bitmap1> {
        let mut g = self.shared.borrow_mut();
        if bmp.width == 0
            || bmp.height == 0
            || bmp.pixels.len() < (bmp.width * bmp.height * 4) as usize
        {
            return None;
        }
        if !g.bitmap_cache.contains_key(key) {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let size = D2D_SIZE_U {
                width: bmp.width,
                height: bmp.height,
            };
            let pitch = bmp.width * 4;
            let created = unsafe {
                g.dc
                    .CreateBitmap(size, Some(bmp.pixels.as_ptr() as *const _), pitch, &props)
            };
            if let Ok(d2d_bmp) = created {
                if g.bitmap_cache.len() >= MAX_GPU_BITMAP_CACHE {
                    g.bitmap_cache.clear();
                }
                g.bitmap_cache.insert(key.to_string(), d2d_bmp);
            }
        }
        g.bitmap_cache.get(key).cloned()
    }

    pub fn draw_bgra_bitmap(&mut self, key: &str, bmp: &BgraBitmap, dest: Rect, opacity: f32) {
        let Some(d2d_bmp) = self.ensure_bitmap_uploaded(key, bmp) else {
            return;
        };
        let g = self.shared.borrow();
        unsafe {
            g.dc.DrawBitmap(
                &d2d_bmp,
                Some(&to_d2d_rect(dest)),
                opacity.clamp(0.0, 1.0),
                windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        }
    }

    pub fn draw_bgra_bitmap_rounded(
        &mut self,
        key: &str,
        bmp: &BgraBitmap,
        dest: Rect,
        radius: f32,
        opacity: f32,
    ) {
        let Some(d2d_bmp) = self.ensure_bitmap_uploaded(key, bmp) else {
            return;
        };
        let sx = dest.w / bmp.width.max(1) as f32;
        let sy = dest.h / bmp.height.max(1) as f32;
        let bb_props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode:
                windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
        };
        let brush_opt = unsafe {
            self.shared
                .borrow()
                .dc
                .CreateBitmapBrush(&d2d_bmp, Some(&bb_props), None)
                .ok()
        };
        let Some(brush) = brush_opt else {
            self.draw_bgra_bitmap(key, bmp, dest, opacity);
            return;
        };
        let g = self.shared.borrow();
        unsafe {
            brush.SetOpacity(opacity.clamp(0.0, 1.0));
            let transform = windows::Foundation::Numerics::Matrix3x2 {
                M11: sx,
                M12: 0.0,
                M21: 0.0,
                M22: sy,
                M31: dest.x,
                M32: dest.y,
            };
            brush.SetTransform(&transform);
            let rr = D2D1_ROUNDED_RECT {
                rect: to_d2d_rect(dest),
                radiusX: radius,
                radiusY: radius,
            };
            g.dc.FillRoundedRectangle(&rr, &brush);
        }
    }
}

pub fn hwnd_client_size(hwnd: HWND) -> (u32, u32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
    }
    (
        (rc.right - rc.left).max(1) as u32,
        (rc.bottom - rc.top).max(1) as u32,
    )
}
