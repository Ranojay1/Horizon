use crate::geom::Rect;
use std::sync::Mutex;
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{
    IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBrush, CompositionEffectBrush, CompositionEffectSourceParameter,
    CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, SpriteVisual,
};
use windows::Win32::Foundation::{E_BOUNDS, E_INVALIDARG, HWND};
use windows::Win32::Graphics::Direct2D::CLSID_D2D1GaussianBlur;
use windows::Win32::Graphics::Dxgi::IDXGISwapChain1;
use windows::Win32::System::WinRT::Composition::{ICompositorDesktopInterop, ICompositorInterop};
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    GRAPHICS_EFFECT_PROPERTY_MAPPING, IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTYPE_THREAD_CURRENT, DQTAT_COM_NONE,
    DispatcherQueueOptions, RO_INIT_SINGLETHREADED, RoInitialize,
};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, Result, implement};
use windows::System::DispatcherQueueController;

const MAX_BACKDROP_SLOTS: usize = 4;

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct GaussianBlurEffect {
    name: Mutex<HSTRING>,
    blur_amount: f32,
    source: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for GaussianBlurEffect_Impl {}

impl IGraphicsEffect_Impl for GaussianBlurEffect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    fn SetName(&self, name: &HSTRING) -> Result<()> {
        *self.name.lock().unwrap_or_else(|e| e.into_inner()) = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for GaussianBlurEffect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        _name: &PCWSTR,
        _index: *mut u32,
        _mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        Err(E_INVALIDARG.into())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match index {
            // D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION
            0 => PropertyValue::CreateSingle(self.blur_amount)?.cast(),
            // D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION = BALANCED (1)
            1 => PropertyValue::CreateUInt32(1)?.cast(),
            // D2D1_GAUSSIANBLUR_PROP_BORDER_MODE = HARD (1)
            2 => PropertyValue::CreateUInt32(1)?.cast(),
            _ => Err(E_BOUNDS.into()),
        }
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(E_BOUNDS.into())
        }
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

pub struct WinCompBackdropContext {
    _dispatcher: DispatcherQueueController,
    compositor: Compositor,
    blur_brush: CompositionEffectBrush,
}

impl WinCompBackdropContext {
    pub fn new() -> std::result::Result<Self, String> {
        unsafe {
            // Ignore S_FALSE or RPC_E_CHANGED_MODE if WinRT/COM is already initialized on this thread.
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);

            let opts = DispatcherQueueOptions {
                dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            };
            let dispatcher = CreateDispatcherQueueController(opts)
                .map_err(|e| format!("CreateDispatcherQueueController failed: {}", e))?;

            let compositor =
                Compositor::new().map_err(|e| format!("Compositor::new failed: {}", e))?;
            let host_backdrop = compositor
                .CreateHostBackdropBrush()
                .map_err(|e| format!("CreateHostBackdropBrush failed: {}", e))?;
            let source_param: IGraphicsEffectSource =
                CompositionEffectSourceParameter::Create(&HSTRING::from("Source"))
                    .and_then(|p| p.cast())
                    .map_err(|e| format!("CompositionEffectSourceParameter failed: {}", e))?;

            let effect: IGraphicsEffect = GaussianBlurEffect {
                name: Mutex::new(HSTRING::from("HorizonBackdropBlur")),
                blur_amount: 26.0,
                source: source_param,
            }
            .into();

            let factory = compositor
                .CreateEffectFactory(&effect)
                .map_err(|e| format!("CreateEffectFactory failed: {}", e))?;
            let blur_brush = factory
                .CreateBrush()
                .map_err(|e| format!("CreateBrush failed: {}", e))?;
            let host_brush: CompositionBrush = host_backdrop
                .cast()
                .map_err(|e| format!("HostBackdropBrush cast failed: {}", e))?;
            blur_brush
                .SetSourceParameter(&HSTRING::from("Source"), &host_brush)
                .map_err(|e| format!("SetSourceParameter failed: {}", e))?;

            Ok(Self {
                _dispatcher: dispatcher,
                compositor,
                blur_brush,
            })
        }
    }
}

struct BackdropSlot {
    visual: SpriteVisual,
    geom: CompositionRoundedRectangleGeometry,
}

pub struct WinCompSurfaceBackdrop {
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
    fg_visual: SpriteVisual,
    slots: Vec<BackdropSlot>,
}

impl WinCompSurfaceBackdrop {
    pub fn new(
        ctx: &WinCompBackdropContext,
        hwnd: HWND,
        swap_chain: &IDXGISwapChain1,
        width_px: u32,
        height_px: u32,
    ) -> std::result::Result<Self, String> {
        unsafe {
            let desktop_interop: ICompositorDesktopInterop = ctx
                .compositor
                .cast()
                .map_err(|e| format!("ICompositorDesktopInterop cast failed: {}", e))?;
            let target = desktop_interop
                .CreateDesktopWindowTarget(hwnd, true)
                .map_err(|e| format!("CreateDesktopWindowTarget failed: {}", e))?;

            let root = ctx
                .compositor
                .CreateContainerVisual()
                .map_err(|e| format!("CreateContainerVisual failed: {}", e))?;
            target
                .SetRoot(&root)
                .map_err(|e| format!("DesktopWindowTarget SetRoot failed: {}", e))?;
            let children = root
                .Children()
                .map_err(|e| format!("ContainerVisual Children failed: {}", e))?;

            let blur_brush: CompositionBrush = ctx
                .blur_brush
                .cast()
                .map_err(|e| format!("blur_brush cast failed: {}", e))?;

            let mut slots = Vec::with_capacity(MAX_BACKDROP_SLOTS);
            for _ in 0..MAX_BACKDROP_SLOTS {
                let geom = ctx
                    .compositor
                    .CreateRoundedRectangleGeometry()
                    .map_err(|e| format!("CreateRoundedRectangleGeometry failed: {}", e))?;
                let clip = ctx
                    .compositor
                    .CreateGeometricClipWithGeometry(&geom)
                    .map_err(|e| format!("CreateGeometricClipWithGeometry failed: {}", e))?;
                let visual = ctx
                    .compositor
                    .CreateSpriteVisual()
                    .map_err(|e| format!("CreateSpriteVisual (backdrop) failed: {}", e))?;
                visual
                    .SetBrush(&blur_brush)
                    .map_err(|e| format!("SetBrush (backdrop) failed: {}", e))?;
                visual
                    .SetClip(&clip)
                    .map_err(|e| format!("SetClip (backdrop) failed: {}", e))?;
                visual
                    .SetIsVisible(false)
                    .map_err(|e| format!("SetIsVisible failed: {}", e))?;
                children
                    .InsertAtTop(&visual)
                    .map_err(|e| format!("InsertAtTop (backdrop) failed: {}", e))?;
                slots.push(BackdropSlot { visual, geom });
            }

            let comp_interop: ICompositorInterop = ctx
                .compositor
                .cast()
                .map_err(|e| format!("ICompositorInterop cast failed: {}", e))?;
            let comp_surface = comp_interop
                .CreateCompositionSurfaceForSwapChain(swap_chain)
                .map_err(|e| format!("CreateCompositionSurfaceForSwapChain failed: {}", e))?;
            let surface_brush = ctx
                .compositor
                .CreateSurfaceBrushWithSurface(&comp_surface)
                .map_err(|e| format!("CreateSurfaceBrushWithSurface failed: {}", e))?;
            let fg_visual = ctx
                .compositor
                .CreateSpriteVisual()
                .map_err(|e| format!("CreateSpriteVisual (fg) failed: {}", e))?;
            fg_visual
                .SetBrush(&surface_brush)
                .map_err(|e| format!("SetBrush (fg) failed: {}", e))?;
            fg_visual
                .SetSize(Vector2 {
                    X: width_px.max(1) as f32,
                    Y: height_px.max(1) as f32,
                })
                .map_err(|e| format!("SetSize (fg) failed: {}", e))?;
            children
                .InsertAtTop(&fg_visual)
                .map_err(|e| format!("InsertAtTop (fg) failed: {}", e))?;

            Ok(Self {
                _target: target,
                _root: root,
                fg_visual,
                slots,
            })
        }
    }

    pub fn resize(&self, width_px: u32, height_px: u32) {
        let _ = self.fg_visual.SetSize(Vector2 {
            X: width_px.max(1) as f32,
            Y: height_px.max(1) as f32,
        });
    }

    /// Synchronizes rounded real-blur regions underneath the D2D swap chain.
    /// `regions` are in logical DIPs `(rect, radius, opacity)` and scaled to physical pixels here.
    pub fn sync_regions(&self, regions: &[(Rect, f32, f32)], dpi_scale: f32) {
        let scale = dpi_scale.clamp(0.5, 4.0);
        for (i, slot) in self.slots.iter().enumerate() {
            if let Some(&(r, radius, opacity)) = regions.get(i)
                && r.w > 2.0
                && r.h > 2.0
                && opacity > 0.02
            {
                let px = r.x * scale;
                let py = r.y * scale;
                let pw = r.w * scale;
                let ph = r.h * scale;
                let pr = (radius * scale).clamp(0.0, pw.min(ph) * 0.5);
                let _ = slot.visual.SetOffset(Vector3 {
                    X: px,
                    Y: py,
                    Z: 0.0,
                });
                let _ = slot.visual.SetSize(Vector2 { X: pw, Y: ph });
                let _ = slot.geom.SetSize(Vector2 { X: pw, Y: ph });
                let _ = slot.geom.SetCornerRadius(Vector2 { X: pr, Y: pr });
                let _ = slot.visual.SetOpacity(opacity.clamp(0.0, 1.0));
                let _ = slot.visual.SetIsVisible(true);
            } else {
                let _ = slot.visual.SetIsVisible(false);
            }
        }
    }
}
