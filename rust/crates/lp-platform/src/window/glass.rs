use super::{WindowBackdrop, WindowHandle};
use std::cell::OnceCell;
use windows::{
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
    },
    System::{DispatcherQueue, DispatcherQueueController},
    UI::Composition::{
        CompositionEffectBrush, CompositionEffectSourceParameter, Compositor,
        Desktop::DesktopWindowTarget, SpriteVisual,
    },
    Win32::{
        Foundation::{E_INVALIDARG, RECT},
        System::WinRT::{
            Composition::ICompositorDesktopInterop,
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
            Graphics::Direct2D::{
                GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
                IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl,
            },
        },
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::GetClientRect},
    },
    core::{GUID, HSTRING, Interface, PCWSTR, Result, implement},
};
use windows_collections::IIterable;
use windows_numerics::Vector2;

// The WinRT compositor asks the effect for the Direct2D GaussianBlur properties in ABI order.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Gaussian(CompositionEffectSourceParameter);

impl IGraphicsEffectSource_Impl for Gaussian_Impl {}
impl IGraphicsEffect_Impl for Gaussian_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok("Blur".into())
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}
impl IGraphicsEffectD2D1Interop_Impl for Gaussian_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(GUID::from_u128(0x1feb6d69_2fe6_4ac9_8c58_1d7f93e7a6a5))
    }
    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        // SAFETY: WinRT supplies a nul-terminated name and two writable output parameters.
        unsafe {
            if name.is_null()
                || index.is_null()
                || mapping.is_null()
                || name.as_wide() != windows::core::w!("StandardDeviation").as_wide()
            {
                return Err(E_INVALIDARG.into());
            }
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingle(0.)?.cast(),
            1 | 2 => PropertyValue::CreateUInt32(1)?.cast(),
            _ => Err(E_INVALIDARG.into()),
        }
    }
    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        if index == 0 {
            self.0.cast()
        } else {
            Err(E_INVALIDARG.into())
        }
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

thread_local! {
    static QUEUE: OnceCell<DispatcherQueueController> = const {OnceCell::new()};
}

struct BlurLayer {
    target: DesktopWindowTarget,
    sprite: SpriteVisual,
    brush: CompositionEffectBrush,
    _compositor: Compositor,
    last: Option<(i32, i32, f32, f32)>,
}

impl BlurLayer {
    fn new(window: WindowHandle) -> Result<Self> {
        if DispatcherQueue::GetForCurrentThread().is_err() {
            let options = DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            };
            // SAFETY: called only on the owning UI thread with a running message loop.
            let queue = unsafe { CreateDispatcherQueueController(options)? };
            QUEUE.with(|q| {
                let _ = q.set(queue);
            });
        }
        let compositor = Compositor::new()?;
        let desktop: ICompositorDesktopInterop = compositor.cast()?;
        // The topmost composition target is reserved for lp-render and the WebView.
        let target = unsafe { desktop.CreateDesktopWindowTarget(window.hwnd(), false)? };
        let parameter = CompositionEffectSourceParameter::Create(&"Backdrop".into())?;
        let effect: IGraphicsEffect = Gaussian(parameter).into();
        let paths: IIterable<HSTRING> = vec!["Blur.StandardDeviation".into()].into();
        let brush = compositor
            .CreateEffectFactoryWithProperties(&effect, &paths)?
            .CreateBrush()?;
        brush.SetSourceParameter(&"Backdrop".into(), &compositor.CreateBackdropBrush()?)?;
        let sprite = compositor.CreateSpriteVisual()?;
        sprite.SetBrush(&brush)?;
        target.SetRoot(&sprite)?;
        Ok(Self {
            target,
            sprite,
            brush,
            _compositor: compositor,
            last: None,
        })
    }

    fn update(&mut self, window: WindowHandle, strength: f32, opacity: f32) -> Result<()> {
        let mut rect = RECT::default();
        // SAFETY: the target belongs to the given live HWND.
        let dpi = unsafe {
            GetClientRect(window.hwnd(), &mut rect)?;
            GetDpiForWindow(window.hwnd())
        };
        let radius = 60. * strength * strength * (dpi as f32 / 96.);
        let next = (rect.right, rect.bottom, radius, opacity);
        if self.last == Some(next) {
            return Ok(());
        }
        self.sprite.SetSize(Vector2 {
            x: rect.right as f32,
            y: rect.bottom as f32,
        })?;
        self.sprite.SetOpacity(opacity)?;
        self.brush
            .Properties()?
            .InsertScalar(&"Blur.StandardDeviation".into(), radius)?;
        self.last = Some(next);
        Ok(())
    }
}
impl Drop for BlurLayer {
    fn drop(&mut self) {
        let _ = self
            .target
            .SetRoot(None::<&windows::UI::Composition::Visual>);
        let _ = self.target.Close();
    }
}

/// Per-window material. Fall back to the system acrylic preset on older shells.
#[derive(Default)]
pub struct WindowMaterial {
    blur: Option<BlurLayer>,
    unavailable: bool,
    applied: Option<(WindowBackdrop, bool, bool)>,
}

impl WindowMaterial {
    pub fn sync(&mut self, window: WindowHandle, dark: bool, strength: f32, opacity: f32) -> bool {
        let enabled = strength > 0.001;
        if enabled && !self.unavailable && self.blur.is_none() {
            match BlurLayer::new(window) {
                Ok(layer) => self.blur = Some(layer),
                Err(e) => {
                    eprintln!("Gaussian backdrop unavailable: {e}");
                    self.unavailable = true;
                }
            }
        }
        if let Some(layer) = &mut self.blur
            && let Err(e) = layer.update(window, strength, if enabled { opacity } else { 0. })
        {
            eprintln!("Gaussian backdrop update failed: {e}");
            self.blur = None;
            self.unavailable = true;
        }
        let mode = if enabled && self.unavailable {
            WindowBackdrop::Frosted
        } else {
            WindowBackdrop::Solid
        };
        if let Some((prev, was_dark, ok)) = self.applied
            && (prev, was_dark) == (mode, dark)
        {
            return ok;
        }
        let ok = window.set_backdrop(mode, dark);
        self.applied = Some((mode, dark, ok));
        ok
    }
    pub fn has_gaussian(&self) -> bool {
        self.blur.is_some()
    }
}
