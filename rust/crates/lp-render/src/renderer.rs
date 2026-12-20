use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use std::ptr::copy_nonoverlapping;

use anyhow::{Context, Result, anyhow};
use egui::epaint::{ImageData, Primitive, Vertex};
use egui::{
    ClippedPrimitive, TextureFilter, TextureId, TextureOptions, TextureWrapMode, TexturesDelta,
};
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_11_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_INDEX_BUFFER, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BIND_VERTEX_BUFFER, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE,
    D3D11_BLEND_OP_ADD, D3D11_BOX, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL,
    D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CULL_NONE, D3D11_DEPTH_STENCIL_DESC, D3D11_FILL_SOLID, D3D11_FILTER,
    D3D11_FILTER_MIN_LINEAR_MAG_MIP_POINT, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_FILTER_MIN_MAG_MIP_POINT, D3D11_FILTER_MIN_POINT_MAG_LINEAR_MIP_POINT,
    D3D11_INPUT_ELEMENT_DESC, D3D11_INPUT_PER_VERTEX_DATA, D3D11_MAP_WRITE_DISCARD,
    D3D11_MAPPED_SUBRESOURCE, D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC,
    D3D11_SAMPLER_DESC, D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_TEXTURE_ADDRESS_MIRROR, D3D11_TEXTURE_ADDRESS_MODE, D3D11_TEXTURE_ADDRESS_WRAP,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT,
    D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device,
    ID3D11DeviceContext, ID3D11InputLayout, ID3D11PixelShader, ID3D11RasterizerState,
    ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
    ID3D11VertexShader,
};
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R32G32_FLOAT, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_ERROR_DEVICE_HUNG,
    DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DRIVER_INTERNAL_ERROR,
    IDXGIDevice, IDXGIFactory2,
};
use windows::core::{HRESULT, Interface, PCSTR, s};

use crate::surface::SurfaceTarget;

const HLSL_SOURCE: &str = r#"
cbuffer Constants : register(b0) {
    float2 screen_size_points;
    float2 _pad;
};

struct VSInput {
    float2 pos : POSITION;
    float2 uv  : TEXCOORD0;
    float4 col : COLOR0;
};

struct VSOutput {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
    float4 col : COLOR0;
};

VSOutput vs_main(VSInput input) {
    VSOutput output;
    output.pos = float4(
        2.0 * input.pos.x / screen_size_points.x - 1.0,
        1.0 - 2.0 * input.pos.y / screen_size_points.y,
        0.0,
        1.0
    );
    output.uv = input.uv;
    output.col = input.col;
    return output;
}

Texture2D tex0 : register(t0);
SamplerState samp0 : register(s0);

float4 ps_main(VSOutput input) : SV_TARGET {
    return input.col * tex0.Sample(samp0, input.uv);
}
"#;

const D3DCOMPILE_OPTIMIZATION_LEVEL3: u32 = 1 << 15;
const MIN_VERTEX_CAPACITY: usize = 4096;
const MIN_INDEX_CAPACITY: usize = 8192;

#[repr(C)]
#[derive(Clone, Copy)]
struct ShaderConstants {
    screen_size_points: [f32; 2],
    _pad: [f32; 2],
}

#[derive(Clone, Default)]
struct NativeViews(Vec<ID3D11ShaderResourceView>);

pub fn video_device(ctx: &egui::Context) -> Option<ID3D11Device> {
    ctx.data(|data| data.get_temp(egui::Id::unique("lp-video-device")))
}

/// Registers a view only for the current frame of this window.
pub fn register_native_texture(ctx: &egui::Context, srv: ID3D11ShaderResourceView) -> TextureId {
    let id = TextureId::User(srv.as_raw() as usize as u64);
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<NativeViews>(egui::Id::NULL)
            .0
            .push(srv)
    });
    id
}

struct GpuTexture {
    texture: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    options: TextureOptions,
    width: u32,
    height: u32,
}

/// Per-window (`egui::Context`) D3D11 texture table.
/// Isolates `TextureId` namespaces across independent windows sharing one `Renderer`
/// and automatically releases a secondary window's GPU textures when that window closes.
#[derive(Default)]
pub struct WindowTextures {
    map: HashMap<TextureId, GpuTexture>,
    native_ids: Vec<TextureId>,
}

impl WindowTextures {
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.native_ids.clear();
    }

    pub fn free<'a>(&mut self, ids: impl IntoIterator<Item = &'a TextureId>) {
        for id in ids {
            self.map.remove(id);
        }
    }
}

struct DeviceResources {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    dxgi_factory: IDXGIFactory2,
    dcomp_device: IDCompositionDevice,
    max_texture_side: usize,
    is_warp: bool,
    video_capable: bool,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    input_layout: ID3D11InputLayout,
    cbuffer: ID3D11Buffer,
    blend_premul: ID3D11BlendState,
    blend_overwrite: ID3D11BlendState,
    rasterizer: ID3D11RasterizerState,
    depth_stencil: ID3D11DepthStencilState,
    samplers: HashMap<TextureOptions, ID3D11SamplerState>,
    vb: Option<ID3D11Buffer>,
    vb_capacity_verts: usize,
    ib: Option<ID3D11Buffer>,
    ib_capacity_indices: usize,
    staging_verts: Vec<Vertex>,
    staging_indices: Vec<u32>,
    draw_cmds: Vec<DrawCmd>,
}

enum DrawCmd {
    Mesh {
        clip: RECT,
        tex_id: TextureId,
        index_count: u32,
        start_index: u32,
        base_vertex: i32,
    },
    ClearRect {
        clip: RECT,
        rect: egui::Rect,
    },
}

/// Shared D3D11 + DirectComposition egui renderer for all application windows.
pub struct Renderer {
    res: DeviceResources,
    device_lost: bool,
}

impl Renderer {
    /// Initializes D3D11 device (with WARP fallback), DXGI/DComp factories, and egui shaders.
    pub fn new() -> Result<Self> {
        let res = create_device_resources()?;
        Ok(Self {
            res,
            device_lost: false,
        })
    }

    pub fn max_texture_side(&self) -> usize {
        self.res.max_texture_side
    }

    pub(crate) fn begin_native(&self, ctx: &egui::Context) {
        ctx.data_mut(|data| {
            let key = egui::Id::unique("lp-video-device");
            if self.res.video_capable {
                data.insert_temp(key, self.res.device.clone());
            } else {
                data.remove::<ID3D11Device>(key);
            }
        });
    }

    pub(crate) fn sync_native(
        &mut self,
        ctx: &egui::Context,
        textures: &mut WindowTextures,
    ) -> Result<()> {
        let views = ctx
            .data_mut(|data| data.remove_temp::<NativeViews>(egui::Id::NULL))
            .unwrap_or_default();
        for id in textures.native_ids.drain(..) {
            textures.map.remove(&id);
        }
        if !views.0.is_empty() {
            self.ensure_sampler(TextureOptions::LINEAR)?;
        }
        for srv in views.0 {
            // SAFETY: the view keeps its resource alive. Never bind across device resets.
            let texture: ID3D11Texture2D = unsafe { srv.GetResource()? }.cast()?;
            if unsafe { texture.GetDevice()? } != self.res.device {
                continue;
            }
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { texture.GetDesc(&mut desc) };
            let id = TextureId::User(srv.as_raw() as usize as u64);
            textures.native_ids.push(id);
            textures.map.insert(
                id,
                GpuTexture {
                    texture,
                    srv,
                    options: TextureOptions::LINEAR,
                    width: desc.Width,
                    height: desc.Height,
                },
            );
        }
        Ok(())
    }

    pub fn is_warp(&self) -> bool {
        self.res.is_warp
    }

    pub fn device_lost(&self) -> bool {
        if self.device_lost {
            return true;
        }
        // SAFETY: Valid `ID3D11Device` COM interface owned by `Renderer`.
        unsafe { self.res.device.GetDeviceRemovedReason().is_err() }
    }

    pub fn mark_device_lost(&mut self) {
        self.device_lost = true;
    }

    /// Rebuilds the D3D11 device, DComp device, shaders, pipeline states, and clears GPU textures.
    pub fn recreate(&mut self) -> Result<()> {
        self.res = create_device_resources()?;
        self.device_lost = false;
        Ok(())
    }

    pub(crate) fn device(&self) -> &ID3D11Device {
        &self.res.device
    }

    pub(crate) fn context(&self) -> &ID3D11DeviceContext {
        &self.res.context
    }

    pub(crate) fn dxgi_factory(&self) -> &IDXGIFactory2 {
        &self.res.dxgi_factory
    }

    pub(crate) fn dcomp_device(&self) -> &IDCompositionDevice {
        &self.res.dcomp_device
    }

    /// Uploads created or modified textures from `TexturesDelta::set` into `textures`.
    /// Call `textures.free(&delta.free)` after `render` completes.
    pub fn update_textures(
        &mut self,
        textures: &mut WindowTextures,
        delta: &TexturesDelta,
    ) -> Result<()> {
        if self.device_lost() {
            return Ok(());
        }
        for (id, image_deltas) in &delta.set {
            for image_delta in image_deltas {
                if let Err(err) = self.upload_texture(textures, *id, image_delta) {
                    if self.check_and_mark_device_lost() {
                        return Ok(());
                    }
                    return Err(err);
                }
            }
        }
        Ok(())
    }

    /// Renders egui clipped primitives onto `target` with premultiplied alpha clear color.
    pub fn render(
        &mut self,
        target: &mut SurfaceTarget,
        textures: &WindowTextures,
        primitives: &[ClippedPrimitive],
        pixels_per_point: f32,
        clear: [f32; 4],
    ) -> Result<()> {
        if self.device_lost() {
            return Ok(());
        }
        let (target_w, target_h) = target.size();
        if target_w == 0 || target_h == 0 {
            return Ok(());
        }
        let Some(rtv) = target.rtv() else {
            return Ok(());
        };
        let ppp = if pixels_per_point.is_finite() && pixels_per_point > 0.0 {
            pixels_per_point
        } else {
            1.0
        };

        self.res.staging_verts.clear();
        self.res.staging_indices.clear();
        self.res.draw_cmds.clear();

        for ClippedPrimitive {
            clip_rect,
            primitive,
        } in primitives
        {
            let Some(clip) = clip_to_scissor(*clip_rect, ppp, target_w, target_h) else {
                continue;
            };
            match primitive {
                Primitive::Mesh(mesh) => {
                    if mesh.vertices.is_empty()
                        || mesh.indices.is_empty()
                        || !textures.map.contains_key(&mesh.texture_id)
                    {
                        continue;
                    }
                    let base_vertex = i32::try_from(self.res.staging_verts.len())
                        .context("vertex buffer offset overflow")?;
                    let start_index = u32::try_from(self.res.staging_indices.len())
                        .context("index buffer offset overflow")?;
                    let index_count =
                        u32::try_from(mesh.indices.len()).context("index count overflow")?;
                    self.res.staging_verts.extend_from_slice(&mesh.vertices);
                    self.res.staging_indices.extend_from_slice(&mesh.indices);
                    self.res.draw_cmds.push(DrawCmd::Mesh {
                        clip,
                        tex_id: mesh.texture_id,
                        index_count,
                        start_index,
                        base_vertex,
                    });
                }
                Primitive::Clear(rect) => {
                    self.res
                        .draw_cmds
                        .push(DrawCmd::ClearRect { clip, rect: *rect });
                }
                Primitive::Callback(_) => {}
            }
        }

        // Reserve vertices for any ClearRect quads using WHITE_UV (0,0) on TextureId::default().
        let mut clear_quads: Vec<(RECT, u32, i32)> = Vec::new();
        for cmd in &self.res.draw_cmds {
            if let DrawCmd::ClearRect { clip, rect } = cmd {
                let base_vertex =
                    i32::try_from(self.res.staging_verts.len()).context("clear vertex overflow")?;
                let start_index = u32::try_from(self.res.staging_indices.len())
                    .context("clear index overflow")?;
                let c = egui::Color32::TRANSPARENT;
                self.res.staging_verts.extend_from_slice(&[
                    Vertex::untextured(rect.left_top(), c),
                    Vertex::untextured(rect.right_top(), c),
                    Vertex::untextured(rect.right_bottom(), c),
                    Vertex::untextured(rect.left_bottom(), c),
                ]);
                self.res
                    .staging_indices
                    .extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                clear_quads.push((*clip, start_index, base_vertex));
            }
        }

        if let Err(err) = self.upload_geometry_and_constants(target_w, target_h, ppp) {
            if self.check_and_mark_device_lost() {
                return Ok(());
            }
            return Err(err);
        }

        self.record_draw_commands(rtv, textures, target_w, target_h, &clear, &clear_quads);
        if self.check_and_mark_device_lost() {
            return Ok(());
        }
        Ok(())
    }

    /// Renders directly to a caller-provided render target view (used by unit tests).
    #[cfg(test)]
    fn render_to_rtv(
        &mut self,
        rtv: &ID3D11RenderTargetView,
        textures: &WindowTextures,
        (target_w, target_h): (u32, u32),
        primitives: &[ClippedPrimitive],
        pixels_per_point: f32,
        clear: [f32; 4],
    ) -> Result<()> {
        let mut dummy = vec![];
        std::mem::swap(&mut self.res.draw_cmds, &mut dummy);
        self.res.staging_verts.clear();
        self.res.staging_indices.clear();
        self.res.draw_cmds.clear();

        for ClippedPrimitive {
            clip_rect,
            primitive,
        } in primitives
        {
            let Some(clip) = clip_to_scissor(*clip_rect, pixels_per_point, target_w, target_h)
            else {
                continue;
            };
            if let Primitive::Mesh(mesh) = primitive
                && !mesh.vertices.is_empty()
                && !mesh.indices.is_empty()
                && textures.map.contains_key(&mesh.texture_id)
            {
                let base_vertex = self.res.staging_verts.len() as i32;
                let start_index = self.res.staging_indices.len() as u32;
                let index_count = mesh.indices.len() as u32;
                self.res.staging_verts.extend_from_slice(&mesh.vertices);
                self.res.staging_indices.extend_from_slice(&mesh.indices);
                self.res.draw_cmds.push(DrawCmd::Mesh {
                    clip,
                    tex_id: mesh.texture_id,
                    index_count,
                    start_index,
                    base_vertex,
                });
            }
        }
        self.upload_geometry_and_constants(target_w, target_h, pixels_per_point)?;
        self.record_draw_commands(rtv, textures, target_w, target_h, &clear, &[]);
        Ok(())
    }

    fn upload_texture(
        &mut self,
        textures: &mut WindowTextures,
        id: TextureId,
        delta: &egui::epaint::ImageDelta,
    ) -> Result<()> {
        let ImageData::Color(image) = &delta.image;
        let width = u32::try_from(image.width()).context("texture width overflow")?;
        let height = u32::try_from(image.height()).context("texture height overflow")?;
        if width == 0 || height == 0 {
            return Ok(());
        }

        let pixels = image.pixels();
        let expected_pixels = (width as usize) * (height as usize);
        if pixels.len() != expected_pixels {
            return Err(anyhow!(
                "texture pixel buffer size mismatch: got {}, expected {}",
                pixels.len(),
                expected_pixels
            ));
        }

        // Ensure sampler exists for these options before drawing.
        self.ensure_sampler(delta.options)?;

        let byte_ptr = pixels.as_ptr().cast::<c_void>();
        let row_pitch = width * 4;

        if let Some([x, y]) = delta.pos {
            let x = u32::try_from(x).context("partial texture x overflow")?;
            let y = u32::try_from(y).context("partial texture y overflow")?;
            let Some(existing) = textures.map.get_mut(&id) else {
                return Err(anyhow!("partial update for missing texture {id:?}"));
            };
            if x + width > existing.width || y + height > existing.height {
                return Err(anyhow!(
                    "partial update out of bounds ({x}+{width} > {} or {y}+{height} > {})",
                    existing.width,
                    existing.height
                ));
            }
            existing.options = delta.options;
            let region = D3D11_BOX {
                left: x,
                top: y,
                front: 0,
                right: x + width,
                bottom: y + height,
                back: 1,
            };
            // SAFETY: `existing.texture` is a valid RGBA8 Texture2D, `region` is in bounds,
            // and `byte_ptr` points to `height * row_pitch` initialized bytes.
            unsafe {
                self.res.context.UpdateSubresource(
                    &existing.texture,
                    0,
                    Some(&region),
                    byte_ptr,
                    row_pitch,
                    0,
                );
            }
            return Ok(());
        }

        if let Some(existing) = textures.map.get_mut(&id)
            && existing.width == width
            && existing.height == height
        {
            existing.options = delta.options;
            // SAFETY: `existing.texture` matches `width x height` RGBA8 and `byte_ptr` holds full data.
            unsafe {
                self.res.context.UpdateSubresource(
                    &existing.texture,
                    0,
                    None,
                    byte_ptr,
                    row_pitch,
                    0,
                );
            }
            return Ok(());
        }

        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: byte_ptr,
            SysMemPitch: row_pitch,
            SysMemSlicePitch: 0,
        };
        let mut tex_opt: Option<ID3D11Texture2D> = None;
        // SAFETY: Valid `D3D11_TEXTURE2D_DESC` and initialized pixel data matching `row_pitch * height`.
        unsafe {
            self.res
                .device
                .CreateTexture2D(&desc, Some(&init), Some(&raw mut tex_opt))
                .context("CreateTexture2D")?;
        }
        let texture = tex_opt.ok_or_else(|| anyhow!("CreateTexture2D returned None"))?;

        let mut srv_opt: Option<ID3D11ShaderResourceView> = None;
        // SAFETY: `texture` has `D3D11_BIND_SHADER_RESOURCE`; default SRV matches `R8G8B8A8_UNORM`.
        unsafe {
            self.res
                .device
                .CreateShaderResourceView(&texture, None, Some(&raw mut srv_opt))
                .context("CreateShaderResourceView")?;
        }
        let srv = srv_opt.ok_or_else(|| anyhow!("CreateShaderResourceView returned None"))?;

        textures.map.insert(
            id,
            GpuTexture {
                texture,
                srv,
                options: delta.options,
                width,
                height,
            },
        );
        Ok(())
    }

    fn ensure_sampler(&mut self, options: TextureOptions) -> Result<ID3D11SamplerState> {
        if let Some(s) = self.res.samplers.get(&options) {
            return Ok(s.clone());
        }
        let filter = d3d_filter(options);
        let addr = d3d_address_mode(options.wrap_mode);
        let desc = D3D11_SAMPLER_DESC {
            Filter: filter,
            AddressU: addr,
            AddressV: addr,
            AddressW: addr,
            MipLODBias: 0.0,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            BorderColor: [0.0; 4],
            MinLOD: 0.0,
            MaxLOD: f32::MAX,
        };
        let mut samp_opt: Option<ID3D11SamplerState> = None;
        // SAFETY: Valid `D3D11_SAMPLER_DESC` and out pointer.
        unsafe {
            self.res
                .device
                .CreateSamplerState(&desc, Some(&raw mut samp_opt))
                .context("CreateSamplerState")?;
        }
        let sampler = samp_opt.ok_or_else(|| anyhow!("CreateSamplerState returned None"))?;
        self.res.samplers.insert(options, sampler.clone());
        Ok(sampler)
    }

    fn upload_geometry_and_constants(
        &mut self,
        target_w: u32,
        target_h: u32,
        pixels_per_point: f32,
    ) -> Result<()> {
        let constants = ShaderConstants {
            screen_size_points: [
                target_w as f32 / pixels_per_point,
                target_h as f32 / pixels_per_point,
            ],
            _pad: [0.0; 2],
        };
        // SAFETY: `cbuffer` is a `D3D11_USAGE_DYNAMIC` 16-byte constant buffer; `Map(WRITE_DISCARD)`
        // returns writable memory valid until `Unmap`.
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.res
                .context
                .Map(
                    &self.res.cbuffer,
                    0,
                    D3D11_MAP_WRITE_DISCARD,
                    0,
                    Some(&raw mut mapped),
                )
                .context("Map cbuffer")?;
            copy_nonoverlapping(
                (&raw const constants).cast::<u8>(),
                mapped.pData.cast::<u8>(),
                size_of::<ShaderConstants>(),
            );
            self.res.context.Unmap(&self.res.cbuffer, 0);
        }

        if self.res.staging_verts.is_empty() || self.res.staging_indices.is_empty() {
            return Ok(());
        }

        let need_verts = self.res.staging_verts.len();
        if self.res.vb.is_none() || need_verts > self.res.vb_capacity_verts {
            let cap = need_verts.max(MIN_VERTEX_CAPACITY).next_power_of_two();
            self.res.vb = Some(create_dynamic_buffer(
                &self.res.device,
                cap * size_of::<Vertex>(),
                D3D11_BIND_VERTEX_BUFFER.0 as u32,
            )?);
            self.res.vb_capacity_verts = cap;
        }

        let need_indices = self.res.staging_indices.len();
        if self.res.ib.is_none() || need_indices > self.res.ib_capacity_indices {
            let cap = need_indices.max(MIN_INDEX_CAPACITY).next_power_of_two();
            self.res.ib = Some(create_dynamic_buffer(
                &self.res.device,
                cap * size_of::<u32>(),
                D3D11_BIND_INDEX_BUFFER.0 as u32,
            )?);
            self.res.ib_capacity_indices = cap;
        }

        if let Some(vb) = &self.res.vb {
            // SAFETY: `vb` has capacity >= `need_verts * size_of::<Vertex>()` and `WRITE_DISCARD` maps it.
            unsafe {
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                self.res
                    .context
                    .Map(vb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&raw mut mapped))
                    .context("Map vertex buffer")?;
                copy_nonoverlapping(
                    self.res.staging_verts.as_ptr().cast::<u8>(),
                    mapped.pData.cast::<u8>(),
                    need_verts * size_of::<Vertex>(),
                );
                self.res.context.Unmap(vb, 0);
            }
        }

        if let Some(ib) = &self.res.ib {
            // SAFETY: `ib` has capacity >= `need_indices * size_of::<u32>()` and `WRITE_DISCARD` maps it.
            unsafe {
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                self.res
                    .context
                    .Map(ib, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&raw mut mapped))
                    .context("Map index buffer")?;
                copy_nonoverlapping(
                    self.res.staging_indices.as_ptr().cast::<u8>(),
                    mapped.pData.cast::<u8>(),
                    need_indices * size_of::<u32>(),
                );
                self.res.context.Unmap(ib, 0);
            }
        }

        Ok(())
    }

    fn record_draw_commands(
        &self,
        rtv: &ID3D11RenderTargetView,
        textures: &WindowTextures,
        target_w: u32,
        target_h: u32,
        clear: &[f32; 4],
        clear_quads: &[(RECT, u32, i32)],
    ) {
        let ctx = &self.res.context;
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: target_w as f32,
            Height: target_h as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };

        // SAFETY: All D3D11 pipeline objects belong to `self.res.device` and match vertex/shader layout.
        unsafe {
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.ClearRenderTargetView(rtv, clear);

            if self.res.draw_cmds.is_empty() {
                return;
            }

            let Some(vb) = &self.res.vb else {
                return;
            };
            let Some(ib) = &self.res.ib else {
                return;
            };

            let stride = size_of::<Vertex>() as u32;
            let offset = 0u32;
            ctx.IASetInputLayout(&self.res.input_layout);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.IASetVertexBuffers(0, 1, Some(&Some(vb.clone())), Some(&stride), Some(&offset));
            ctx.IASetIndexBuffer(ib, DXGI_FORMAT_R32_UINT, 0);

            ctx.RSSetViewports(Some(&[viewport]));
            ctx.RSSetState(&self.res.rasterizer);
            ctx.OMSetDepthStencilState(&self.res.depth_stencil, 0);
            ctx.OMSetBlendState(&self.res.blend_premul, None, 0xFFFF_FFFF);

            ctx.VSSetShader(&self.res.vs, None);
            ctx.VSSetConstantBuffers(0, Some(&[Some(self.res.cbuffer.clone())]));
            ctx.PSSetShader(&self.res.ps, None);

            let mut clear_idx = 0usize;
            for cmd in &self.res.draw_cmds {
                match cmd {
                    DrawCmd::Mesh {
                        clip,
                        tex_id,
                        index_count,
                        start_index,
                        base_vertex,
                    } => {
                        let Some(gpu_tex) = textures.map.get(tex_id) else {
                            continue;
                        };
                        let sampler = self.res.samplers.get(&gpu_tex.options).cloned();
                        ctx.RSSetScissorRects(Some(&[*clip]));
                        ctx.PSSetShaderResources(0, Some(&[Some(gpu_tex.srv.clone())]));
                        if let Some(samp) = sampler {
                            ctx.PSSetSamplers(0, Some(&[Some(samp)]));
                        }
                        ctx.DrawIndexed(*index_count, *start_index, *base_vertex);
                    }
                    DrawCmd::ClearRect { .. } => {
                        if let Some((clip, start_index, base_vertex)) = clear_quads.get(clear_idx) {
                            clear_idx += 1;
                            if let Some(white_tex) = textures.map.get(&TextureId::default()) {
                                let sampler = self.res.samplers.get(&white_tex.options).cloned();
                                ctx.OMSetBlendState(&self.res.blend_overwrite, None, 0xFFFF_FFFF);
                                ctx.RSSetScissorRects(Some(&[*clip]));
                                ctx.PSSetShaderResources(0, Some(&[Some(white_tex.srv.clone())]));
                                if let Some(samp) = sampler {
                                    ctx.PSSetSamplers(0, Some(&[Some(samp)]));
                                }
                                ctx.DrawIndexed(6, *start_index, *base_vertex);
                                ctx.OMSetBlendState(&self.res.blend_premul, None, 0xFFFF_FFFF);
                            }
                        }
                    }
                }
            }

            // Unbind SRV/RTV so swap chain backbuffer has zero lingering pipeline references.
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(None, None);
        }
    }

    fn check_and_mark_device_lost(&mut self) -> bool {
        // SAFETY: Valid `ID3D11Device`.
        let hr = unsafe { self.res.device.GetDeviceRemovedReason() };
        if hr.is_err() {
            self.device_lost = true;
            return true;
        }
        false
    }
}

pub(crate) fn is_device_lost_hresult(hr: HRESULT) -> bool {
    hr == DXGI_ERROR_DEVICE_REMOVED
        || hr == DXGI_ERROR_DEVICE_RESET
        || hr == DXGI_ERROR_DEVICE_HUNG
        || hr == DXGI_ERROR_DRIVER_INTERNAL_ERROR
}

fn create_device_resources() -> Result<DeviceResources> {
    let feature_levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_0];
    let mut device_opt: Option<ID3D11Device> = None;
    let mut context_opt: Option<ID3D11DeviceContext> = None;
    let mut active_fl = D3D_FEATURE_LEVEL(0);

    let mut is_warp = false;
    // SAFETY: Standard D3D11 device creation with hardware first, falling back to WARP software rasterizer.
    let mut create_hw = |flags| unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            flags,
            Some(&feature_levels),
            D3D11_SDK_VERSION,
            Some(&raw mut device_opt),
            Some(&raw mut active_fl),
            Some(&raw mut context_opt),
        )
    };
    let video_support = create_hw(
        D3D11_CREATE_DEVICE_BGRA_SUPPORT
            | windows::Win32::Graphics::Direct3D11::D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
    )
    .is_ok();
    if !video_support && create_hw(D3D11_CREATE_DEVICE_BGRA_SUPPORT).is_err() {
        is_warp = true;
        device_opt = None;
        context_opt = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&raw mut device_opt),
                Some(&raw mut active_fl),
                Some(&raw mut context_opt),
            )
        }
        .context("D3D11CreateDevice (HARDWARE and WARP both failed)")?;
    }

    let device = device_opt.ok_or_else(|| anyhow!("D3D11CreateDevice returned None device"))?;
    let context = context_opt.ok_or_else(|| anyhow!("D3D11CreateDevice returned None context"))?;
    let video_capable = video_support
        && context
            .cast::<windows::Win32::Graphics::Direct3D10::ID3D10Multithread>()
            .is_ok_and(|guard| unsafe {
                let _ = guard.SetMultithreadProtected(true);
                guard.GetMultithreadProtected().as_bool()
            });
    let max_texture_side = if active_fl.0 >= D3D_FEATURE_LEVEL_11_0.0 {
        16_384
    } else {
        8_192
    };

    let dxgi_device: IDXGIDevice = device.cast().context("cast IDXGIDevice")?;
    // SAFETY: Standard DXGI factory creation and DirectComposition device bound to `dxgi_device`.
    let dxgi_factory: IDXGIFactory2 = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }
        .context("CreateDXGIFactory2")?;
    let dcomp_device: IDCompositionDevice =
        unsafe { DCompositionCreateDevice(&dxgi_device) }.context("DCompositionCreateDevice")?;

    let vs_blob = compile_hlsl("vs_main", s!("vs_main"), s!("vs_4_0"))?;
    let ps_blob = compile_hlsl("ps_main", s!("ps_main"), s!("ps_4_0"))?;
    let vs_bytes = blob_bytes(&vs_blob);
    let ps_bytes = blob_bytes(&ps_blob);

    let mut vs_opt: Option<ID3D11VertexShader> = None;
    let mut ps_opt: Option<ID3D11PixelShader> = None;
    let mut layout_opt: Option<ID3D11InputLayout> = None;
    let input_elems = [
        D3D11_INPUT_ELEMENT_DESC {
            SemanticName: s!("POSITION"),
            SemanticIndex: 0,
            Format: DXGI_FORMAT_R32G32_FLOAT,
            InputSlot: 0,
            AlignedByteOffset: offset_of!(Vertex, pos) as u32,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            InstanceDataStepRate: 0,
        },
        D3D11_INPUT_ELEMENT_DESC {
            SemanticName: s!("TEXCOORD"),
            SemanticIndex: 0,
            Format: DXGI_FORMAT_R32G32_FLOAT,
            InputSlot: 0,
            AlignedByteOffset: offset_of!(Vertex, uv) as u32,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            InstanceDataStepRate: 0,
        },
        D3D11_INPUT_ELEMENT_DESC {
            SemanticName: s!("COLOR"),
            SemanticIndex: 0,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            InputSlot: 0,
            AlignedByteOffset: offset_of!(Vertex, color) as u32,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            InstanceDataStepRate: 0,
        },
    ];

    // SAFETY: Compiled DXBC shader blobs and matching `Vertex` layout descriptors.
    unsafe {
        device
            .CreateVertexShader(vs_bytes, None, Some(&raw mut vs_opt))
            .context("CreateVertexShader")?;
        device
            .CreatePixelShader(ps_bytes, None, Some(&raw mut ps_opt))
            .context("CreatePixelShader")?;
        device
            .CreateInputLayout(&input_elems, vs_bytes, Some(&raw mut layout_opt))
            .context("CreateInputLayout")?;
    }
    let vs = vs_opt.ok_or_else(|| anyhow!("CreateVertexShader returned None"))?;
    let ps = ps_opt.ok_or_else(|| anyhow!("CreatePixelShader returned None"))?;
    let input_layout = layout_opt.ok_or_else(|| anyhow!("CreateInputLayout returned None"))?;

    let cbuffer = create_dynamic_buffer(
        &device,
        size_of::<ShaderConstants>(),
        D3D11_BIND_CONSTANT_BUFFER.0 as u32,
    )?;

    let blend_premul = create_blend_state(&device, true)?;
    let blend_overwrite = create_blend_state(&device, false)?;

    let rast_desc = D3D11_RASTERIZER_DESC {
        FillMode: D3D11_FILL_SOLID,
        CullMode: D3D11_CULL_NONE,
        FrontCounterClockwise: false.into(),
        DepthBias: 0,
        DepthBiasClamp: 0.0,
        SlopeScaledDepthBias: 0.0,
        DepthClipEnable: false.into(),
        ScissorEnable: true.into(),
        MultisampleEnable: false.into(),
        AntialiasedLineEnable: false.into(),
    };
    let mut rast_opt: Option<ID3D11RasterizerState> = None;
    // SAFETY: Valid `D3D11_RASTERIZER_DESC`.
    unsafe {
        device
            .CreateRasterizerState(&rast_desc, Some(&raw mut rast_opt))
            .context("CreateRasterizerState")?;
    }
    let rasterizer = rast_opt.ok_or_else(|| anyhow!("CreateRasterizerState returned None"))?;

    let ds_desc = D3D11_DEPTH_STENCIL_DESC {
        DepthEnable: false.into(),
        StencilEnable: false.into(),
        ..Default::default()
    };
    let mut ds_opt: Option<ID3D11DepthStencilState> = None;
    // SAFETY: Valid `D3D11_DEPTH_STENCIL_DESC`.
    unsafe {
        device
            .CreateDepthStencilState(&ds_desc, Some(&raw mut ds_opt))
            .context("CreateDepthStencilState")?;
    }
    let depth_stencil = ds_opt.ok_or_else(|| anyhow!("CreateDepthStencilState returned None"))?;

    Ok(DeviceResources {
        device,
        context,
        dxgi_factory,
        dcomp_device,
        max_texture_side,
        is_warp,
        video_capable,
        vs,
        ps,
        input_layout,
        cbuffer,
        blend_premul,
        blend_overwrite,
        rasterizer,
        depth_stencil,
        samplers: HashMap::new(),
        vb: None,
        vb_capacity_verts: 0,
        ib: None,
        ib_capacity_indices: 0,
        staging_verts: Vec::with_capacity(MIN_VERTEX_CAPACITY),
        staging_indices: Vec::with_capacity(MIN_INDEX_CAPACITY),
        draw_cmds: Vec::with_capacity(64),
    })
}

fn compile_hlsl(label: &str, entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: `HLSL_SOURCE` is static UTF-8 source; `entry` and `target` are static null-terminated strings.
    let res = unsafe {
        D3DCompile(
            HLSL_SOURCE.as_ptr().cast(),
            HLSL_SOURCE.len(),
            s!("egui_d3d11.hlsl"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &raw mut code,
            Some(&raw mut errors),
        )
    };
    if let Err(err) = res {
        let msg = errors
            .map(|b| String::from_utf8_lossy(blob_bytes(&b)).into_owned())
            .unwrap_or_default();
        return Err(anyhow!("D3DCompile({label}) failed ({err}): {msg}"));
    }
    code.ok_or_else(|| anyhow!("D3DCompile({label}) returned empty bytecode"))
}

fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: Valid `ID3DBlob` guarantees `GetBufferPointer` is readable for `GetBufferSize` bytes.
    unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    }
}

fn create_dynamic_buffer(
    device: &ID3D11Device,
    byte_width: usize,
    bind_flags: u32,
) -> Result<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: u32::try_from(byte_width).context("buffer byte width overflow")?,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: bind_flags,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut buf_opt: Option<ID3D11Buffer> = None;
    // SAFETY: Valid `D3D11_BUFFER_DESC` for dynamic buffer allocation.
    unsafe {
        device
            .CreateBuffer(&desc, None, Some(&raw mut buf_opt))
            .context("CreateBuffer")?;
    }
    buf_opt.ok_or_else(|| anyhow!("CreateBuffer returned None"))
}

fn create_blend_state(device: &ID3D11Device, blend_enable: bool) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC {
        AlphaToCoverageEnable: false.into(),
        IndependentBlendEnable: false.into(),
        RenderTarget: [D3D11_RENDER_TARGET_BLEND_DESC::default(); 8],
    };
    desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: blend_enable.into(),
        SrcBlend: D3D11_BLEND_ONE,
        DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOp: D3D11_BLEND_OP_ADD,
        SrcBlendAlpha: D3D11_BLEND_ONE,
        DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOpAlpha: D3D11_BLEND_OP_ADD,
        RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    let mut state_opt: Option<ID3D11BlendState> = None;
    // SAFETY: Valid `D3D11_BLEND_DESC`.
    unsafe {
        device
            .CreateBlendState(&desc, Some(&raw mut state_opt))
            .context("CreateBlendState")?;
    }
    state_opt.ok_or_else(|| anyhow!("CreateBlendState returned None"))
}

fn d3d_filter(options: TextureOptions) -> D3D11_FILTER {
    match (options.magnification, options.minification) {
        (TextureFilter::Nearest, TextureFilter::Nearest) => D3D11_FILTER_MIN_MAG_MIP_POINT,
        (TextureFilter::Linear, TextureFilter::Nearest) => {
            D3D11_FILTER_MIN_POINT_MAG_LINEAR_MIP_POINT
        }
        (TextureFilter::Nearest, TextureFilter::Linear) => D3D11_FILTER_MIN_LINEAR_MAG_MIP_POINT,
        (TextureFilter::Linear, TextureFilter::Linear) => D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    }
}

fn d3d_address_mode(wrap: TextureWrapMode) -> D3D11_TEXTURE_ADDRESS_MODE {
    match wrap {
        TextureWrapMode::ClampToEdge => D3D11_TEXTURE_ADDRESS_CLAMP,
        TextureWrapMode::Repeat => D3D11_TEXTURE_ADDRESS_WRAP,
        TextureWrapMode::MirroredRepeat => D3D11_TEXTURE_ADDRESS_MIRROR,
    }
}

fn clip_to_scissor(clip: egui::Rect, ppp: f32, target_w: u32, target_h: u32) -> Option<RECT> {
    let w = target_w as i32;
    let h = target_h as i32;
    let left = (clip.min.x * ppp).floor() as i32;
    let top = (clip.min.y * ppp).floor() as i32;
    let right = (clip.max.x * ppp).ceil() as i32;
    let bottom = (clip.max.y * ppp).ceil() as i32;

    let left = left.clamp(0, w);
    let top = top.clamp(0, h);
    let right = right.clamp(left, w);
    let bottom = bottom.clamp(top, h);
    (right > left && bottom > top).then_some(RECT {
        left,
        top,
        right,
        bottom,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use egui::epaint::ImageDelta;
    use egui::{Color32, ColorImage, Pos2, Rect};

    use super::*;

    #[test]
    fn renderer_compiles_uploads_renders_and_recreates() {
        let mut renderer = Renderer::new().expect("Renderer::new");
        assert!(!renderer.device_lost());
        assert!(renderer.max_texture_side() >= 8192);

        // Allocate white texture at TextureId::default() (Managed(0)), then test partial update.
        let mut win_textures = WindowTextures::default();
        let mut delta = TexturesDelta::default();
        delta
            .set
            .entry(TextureId::default())
            .or_default()
            .push(ImageDelta::full(
                ColorImage::filled([8, 8], Color32::WHITE),
                TextureOptions::LINEAR,
            ));
        renderer
            .update_textures(&mut win_textures, &delta)
            .expect("full upload");
        delta.clear();
        assert_eq!(win_textures.len(), 1);

        // A secondary window allocating a smaller Managed(0) atlas must not clobber win_textures.
        let mut popup_textures = WindowTextures::default();
        let mut popup_delta = TexturesDelta::default();
        popup_delta
            .set
            .entry(TextureId::default())
            .or_default()
            .push(ImageDelta::full(
                ColorImage::filled([2, 2], Color32::WHITE),
                TextureOptions::LINEAR,
            ));
        renderer
            .update_textures(&mut popup_textures, &popup_delta)
            .expect("popup full upload");
        popup_delta.clear();
        assert_eq!(popup_textures.len(), 1);

        let mut partial = TexturesDelta::default();
        partial
            .set
            .entry(TextureId::default())
            .or_default()
            .push(ImageDelta::partial(
                [4, 4],
                ColorImage::filled([2, 2], Color32::from_rgb(200, 100, 50)),
                TextureOptions::NEAREST,
            ));
        renderer
            .update_textures(&mut win_textures, &partial)
            .expect("partial upload isolated from popup_textures");
        partial.clear();
        drop(popup_textures);

        // Render a solid quad into an offscreen BGRA8 texture and read it back.
        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: 32,
            Height: 32,
            MipLevels: 1,
            ArraySize: 1,
            Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: windows::Win32::Graphics::Direct3D11::D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut rt_tex: Option<ID3D11Texture2D> = None;
        let mut rtv_opt: Option<ID3D11RenderTargetView> = None;
        unsafe {
            renderer
                .device()
                .CreateTexture2D(&tex_desc, None, Some(&raw mut rt_tex))
                .expect("CreateTexture2D RT");
            renderer
                .device()
                .CreateRenderTargetView(rt_tex.as_ref().expect("rt"), None, Some(&raw mut rtv_opt))
                .expect("CreateRenderTargetView");
        }
        let rtv = rtv_opt.expect("rtv");

        let mesh = egui::Mesh {
            vertices: vec![
                Vertex {
                    pos: Pos2::new(4.0, 4.0),
                    uv: Pos2::new(0.1, 0.1),
                    color: Color32::from_rgba_unmultiplied(40, 120, 220, 255),
                },
                Vertex {
                    pos: Pos2::new(28.0, 4.0),
                    uv: Pos2::new(0.1, 0.1),
                    color: Color32::from_rgba_unmultiplied(40, 120, 220, 255),
                },
                Vertex {
                    pos: Pos2::new(28.0, 28.0),
                    uv: Pos2::new(0.1, 0.1),
                    color: Color32::from_rgba_unmultiplied(40, 120, 220, 255),
                },
                Vertex {
                    pos: Pos2::new(4.0, 28.0),
                    uv: Pos2::new(0.1, 0.1),
                    color: Color32::from_rgba_unmultiplied(40, 120, 220, 255),
                },
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            ..Default::default()
        };
        let prim = ClippedPrimitive {
            clip_rect: Rect::from_min_max(Pos2::ZERO, Pos2::new(32.0, 32.0)),
            primitive: Primitive::Mesh(mesh),
        };
        renderer
            .render_to_rtv(
                &rtv,
                &win_textures,
                (32, 32),
                &[prim],
                1.0,
                [0.0, 0.0, 0.0, 0.0],
            )
            .expect("render_to_rtv");

        // Verify staging readback sees drawn color at center pixel (16, 16) and transparent at (0, 0).
        let read_tex = crate::surface::copy_texture_rgba(
            renderer.device(),
            renderer.context(),
            rt_tex.as_ref().expect("rt"),
            32,
            32,
        )
        .expect("readback");
        let corner = &read_tex[0..4];
        assert_eq!(corner, &[0, 0, 0, 0]);
        let center_off = (16 * 32 + 16) * 4;
        assert_eq!(&read_tex[center_off..center_off + 4], &[40, 120, 220, 255]);

        // Verify free & device-lost recreation.
        win_textures.free(&[TextureId::default()]);
        assert!(win_textures.is_empty());

        renderer.mark_device_lost();
        assert!(renderer.device_lost());
        drop(rtv);
        drop(rt_tex);
        renderer.recreate().expect("recreate after device lost");
        assert!(!renderer.device_lost());
        win_textures.clear();
        assert_eq!(win_textures.len(), 0);
        let _ = PathBuf::new();
    }
}
