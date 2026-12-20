use std::path::Path;
use std::slice::from_raw_parts;

use anyhow::{Context, Result, anyhow};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING, ID3D11Device, ID3D11DeviceContext, ID3D11RenderTargetView,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGISwapChain1,
};

use crate::renderer::{Renderer, is_device_lost_hresult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentOutcome {
    Ok,
    DeviceLost,
}

/// Per-window DXGI composition swap chain + DirectComposition target/visual + RTV.
pub struct SurfaceTarget {
    hwnd: HWND,
    swap_chain: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    _dcomp_target: Option<IDCompositionTarget>,
    visual: IDCompositionVisual,
    width: u32,
    height: u32,
}

impl SurfaceTarget {
    pub fn new(renderer: &Renderer, hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        let mut surface = Self::new_layer(renderer, hwnd, width, height)?;
        // SAFETY: the window and the visual belong to this UI thread and device.
        unsafe {
            let target = renderer
                .dcomp_device()
                .CreateTargetForHwnd(hwnd, true)
                .context("CreateTargetForHwnd")?;
            target
                .SetRoot(&surface.visual)
                .context("IDCompositionTarget::SetRoot")?;
            renderer
                .dcomp_device()
                .Commit()
                .context("IDCompositionDevice::Commit")?;
            surface._dcomp_target = Some(target);
        }
        Ok(surface)
    }

    fn new_layer(renderer: &Renderer, hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let desc = DXGI_SWAP_CHAIN_DESC1 {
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
            Scaling: windows::Win32::Graphics::Dxgi::DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };

        // SAFETY: Valid `ID3D11Device`, `HWND`, and `DXGI_SWAP_CHAIN_DESC1` for composition swap chain.
        let swap_chain = unsafe {
            renderer
                .dxgi_factory()
                .CreateSwapChainForComposition(renderer.device(), &desc, None)
                .context("CreateSwapChainForComposition")?
        };
        let dcomp_visual = unsafe {
            renderer
                .dcomp_device()
                .CreateVisual()
                .context("CreateVisual")?
        };
        unsafe {
            dcomp_visual
                .SetContent(&swap_chain)
                .context("IDCompositionVisual::SetContent")?;
        }

        let rtv = create_backbuffer_rtv(renderer.device(), &swap_chain)?;
        Ok(Self {
            hwnd,
            swap_chain,
            rtv: Some(rtv),
            _dcomp_target: None,
            visual: dcomp_visual,
            width: w,
            height: h,
        })
    }

    pub fn recreate(renderer: &Renderer, hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        Self::new(renderer, hwnd, width, height)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub(crate) fn rtv(&self) -> Option<&ID3D11RenderTargetView> {
        self.rtv.as_ref()
    }

    /// Resizes the composition swap chain if dimensions changed.
    /// Marks device lost on `DXGI_ERROR_DEVICE_REMOVED/RESET`.
    pub fn resize(&mut self, renderer: &mut Renderer, width: u32, height: u32) -> Result<()> {
        let w = width.max(1);
        let h = height.max(1);
        if w == self.width && h == self.height && self.rtv.is_some() {
            return Ok(());
        }

        // Release all references to backbuffer before calling ResizeBuffers.
        // SAFETY: Valid D3D11 immediate context.
        unsafe {
            renderer.context().OMSetRenderTargets(None, None);
        }
        self.rtv = None;

        // SAFETY: Valid composition swap chain and released RTVs.
        let res = unsafe {
            self.swap_chain.ResizeBuffers(
                2,
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG(0),
            )
        };
        if let Err(err) = res {
            if is_device_lost_hresult(err.code()) {
                renderer.mark_device_lost();
                return Ok(());
            }
            return Err(anyhow!("ResizeBuffers({w}x{h}) failed: {err}"));
        }

        self.rtv = Some(create_backbuffer_rtv(renderer.device(), &self.swap_chain)?);
        self.width = w;
        self.height = h;
        Ok(())
    }

    /// Presents with vsync (`Present(1, 0)`), reporting `DeviceLost` when DXGI device reset/removed occurs.
    pub fn present(&mut self, renderer: &mut Renderer) -> Result<PresentOutcome> {
        // SAFETY: Valid composition swap chain.
        let hr = unsafe { self.swap_chain.Present(1, DXGI_PRESENT(0)) };
        if is_device_lost_hresult(hr) {
            renderer.mark_device_lost();
            return Ok(PresentOutcome::DeviceLost);
        }
        hr.ok().context("IDXGISwapChain1::Present")?;
        Ok(PresentOutcome::Ok)
    }

    /// Reads the current swap chain backbuffer via a staging texture and writes an unpremultiplied PNG.
    /// Call right after `Renderer::render` and before `SurfaceTarget::present` in flip-model chains.
    pub fn capture_png(&self, renderer: &Renderer, path: &Path) -> Result<()> {
        // SAFETY: Valid swap chain backbuffer 0.
        let backbuffer: ID3D11Texture2D = unsafe {
            self.swap_chain
                .GetBuffer(0)
                .context("IDXGISwapChain1::GetBuffer(0) for capture")?
        };
        let rgba = copy_texture_rgba(
            renderer.device(),
            renderer.context(),
            &backbuffer,
            self.width,
            self.height,
        )?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let img = image::RgbaImage::from_raw(self.width, self.height, rgba)
            .ok_or_else(|| anyhow!("invalid RGBA dimensions {}x{}", self.width, self.height))?;
        img.save(path).context("save composition PNG")?;
        Ok(())
    }
}

/// Optional DComp subtree. The window's existing swap chain is the background.
/// Attach only while showing a web page, and drop before device recreation.
pub struct PageLayers {
    device: IDCompositionDevice,
    parent: IDCompositionVisual,
    group: IDCompositionVisual,
    web: IDCompositionVisual,
    overlay: SurfaceTarget,
}

impl PageLayers {
    pub fn attach(renderer: &Renderer, surface: &SurfaceTarget) -> Result<Self> {
        let device = renderer.dcomp_device().clone();
        let overlay =
            SurfaceTarget::new_layer(renderer, surface.hwnd, surface.width, surface.height)?;
        let parent = surface.visual.clone();
        // SAFETY: these are fresh visuals on the same DComp device. Publish the
        // subtree in one commit, with the transparent egui overlay above the page.
        unsafe {
            let group = device.CreateVisual()?;
            let web = device.CreateVisual()?;
            group.AddVisual(&web, false, None)?;
            group.AddVisual(&overlay.visual, true, &web)?;
            parent.AddVisual(&group, true, None)?;
            let layers = Self {
                device,
                parent,
                group,
                web,
                overlay,
            };
            layers.commit()?;
            Ok(layers)
        }
    }

    pub fn web_visual(&self) -> &IDCompositionVisual {
        &self.web
    }

    pub fn overlay(&mut self) -> &mut SurfaceTarget {
        &mut self.overlay
    }

    pub fn commit(&self) -> Result<()> {
        // SAFETY: all visuals remain alive for this commit.
        unsafe { self.device.Commit().context("Commit page composition") }
    }
}

impl Drop for PageLayers {
    fn drop(&mut self) {
        // SAFETY: holding the parent keeps it alive even during window teardown.
        unsafe {
            let _ = self.parent.RemoveVisual(&self.group);
            let _ = self.device.Commit();
        }
    }
}

fn create_backbuffer_rtv(
    device: &ID3D11Device,
    swap_chain: &IDXGISwapChain1,
) -> Result<ID3D11RenderTargetView> {
    // SAFETY: `GetBuffer(0)` returns backbuffer 0; `CreateRenderTargetView` binds default view.
    unsafe {
        let backbuffer: ID3D11Texture2D = swap_chain
            .GetBuffer(0)
            .context("IDXGISwapChain1::GetBuffer(0)")?;
        let mut rtv_opt: Option<ID3D11RenderTargetView> = None;
        device
            .CreateRenderTargetView(&backbuffer, None, Some(&raw mut rtv_opt))
            .context("CreateRenderTargetView")?;
        rtv_opt.ok_or_else(|| anyhow!("CreateRenderTargetView returned None"))
    }
}

pub(crate) fn copy_texture_rgba(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    src: &ID3D11Texture2D,
    width: u32,
    height: u32,
) -> Result<Vec<u8>> {
    let staging_desc = D3D11_TEXTURE2D_DESC {
        Width: width.max(1),
        Height: height.max(1),
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut staging_opt: Option<ID3D11Texture2D> = None;
    // SAFETY: Valid staging texture descriptor and source texture with identical format/size.
    unsafe {
        device
            .CreateTexture2D(&staging_desc, None, Some(&raw mut staging_opt))
            .context("CreateTexture2D staging")?;
    }
    let staging = staging_opt.ok_or_else(|| anyhow!("staging texture returned None"))?;

    // SAFETY: `CopyResource` copies GPU -> CPU staging, then `Map(READ)` reads rows up to `RowPitch`.
    unsafe {
        context.CopyResource(&staging, src);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
            .context("Map staging texture")?;

        let row_bytes = (width as usize) * 4;
        let mut rgba = vec![0u8; row_bytes * (height as usize)];
        let src_base = mapped.pData.cast::<u8>();
        let pitch = mapped.RowPitch as usize;

        for y in 0..(height as usize) {
            let src_row = from_raw_parts(src_base.add(y * pitch), row_bytes);
            let dst_row = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
            let (dst_pixels, _) = dst_row.as_chunks_mut::<4>();
            let (src_pixels, _) = src_row.as_chunks::<4>();
            for (dst_px, src_px) in dst_pixels.iter_mut().zip(src_pixels.iter()) {
                let b = src_px[0];
                let g = src_px[1];
                let r = src_px[2];
                let a = src_px[3];
                // Backbuffer is premultiplied BGRA; PNG expects straight RGBA.
                *dst_px = unpremultiply_rgba(r, g, b, a);
            }
        }

        context.Unmap(&staging, 0);
        Ok(rgba)
    }
}

fn unpremultiply_rgba(r: u8, g: u8, b: u8, a: u8) -> [u8; 4] {
    match a {
        0 => [0, 0, 0, 0],
        255 => [r, g, b, 255],
        _ => {
            let alpha = u32::from(a);
            let half = alpha / 2;
            let unp = |c: u8| -> u8 { ((u32::from(c) * 255 + half) / alpha).min(255) as u8 };
            [unp(r), unp(g), unp(b), a]
        }
    }
}
