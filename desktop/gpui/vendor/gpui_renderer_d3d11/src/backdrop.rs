//! Draws [`gpui::BackdropBlur`]: between two parts of a frame, what has been
//! drawn under one is copied and blurred, then drawn back as the next begins.
//! The same as gpui_renderer_wgpu's `backdrop.rs`.

use std::slice;

use anyhow::{Context, Result};
use gpui::BackdropBlur;
use windows::Win32::Graphics::{
    Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP},
    Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC,
        D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BOX,
        D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_ALWAYS, D3D11_DEPTH_STENCIL_DESC,
        D3D11_DEPTH_WRITE_MASK_ZERO, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT,
        ID3D11BlendState, ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device,
        ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState,
        ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    },
    Dxgi::Common::DXGI_SAMPLE_DESC,
};

use crate::directx_renderer::{
    RENDER_TARGET_FORMAT, create_constant_buffer, create_fragment_shader, create_vertex_shader,
    update_buffer,
};

/// Blurs past this many in one frame are skipped.
pub(crate) const MAX_BACKDROP_BLURS: usize = 8;

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    bounds: [f32; 4],
    mask: [f32; 4],
    radii: [f32; 4],
    region: [f32; 4],
    extra: [f32; 4],
}

struct Target {
    view: Option<ID3D11ShaderResourceView>,
    target: Option<ID3D11RenderTargetView>,
}

/// The textures of one blur, kept while its size stays the same.
struct Slot {
    size: (u32, u32),
    params: Option<ID3D11Buffer>,
    copy: ID3D11Texture2D,
    copy_view: Option<ID3D11ShaderResourceView>,
    small: Target,
    spare: Target,
}

pub(crate) struct Backdrop {
    full: ID3D11VertexShader,
    down: ID3D11PixelShader,
    horizontal: ID3D11PixelShader,
    vertical: ID3D11PixelShader,
    composite_vertex: ID3D11VertexShader,
    composite_fragment: ID3D11PixelShader,
    premultiplied: ID3D11BlendState,
    no_depth: ID3D11DepthStencilState,
    slots: Vec<Option<Slot>>,
}

macro_rules! compiled {
    ($name:literal) => {{
        let bytes: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".cso"));
        anyhow::ensure!(!bytes.is_empty(), "built without compiled shaders; see build.rs");
        bytes
    }};
}

impl Backdrop {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Self> {
        let mut blend = D3D11_BLEND_DESC::default();
        blend.RenderTarget[0].BlendEnable = true.into();
        blend.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
        blend.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
        blend.RenderTarget[0].SrcBlend = D3D11_BLEND_ONE;
        blend.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
        blend.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
        blend.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
        blend.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
        let depth = D3D11_DEPTH_STENCIL_DESC {
            DepthEnable: false.into(),
            DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ZERO,
            DepthFunc: D3D11_COMPARISON_ALWAYS,
            ..Default::default()
        };
        let mut premultiplied = None;
        let mut no_depth = None;
        unsafe {
            device.CreateBlendState(&blend, Some(&mut premultiplied))?;
            device.CreateDepthStencilState(&depth, Some(&mut no_depth))?;
        }
        Ok(Self {
            full: create_vertex_shader(device, compiled!("backdrop_full_vs"))?,
            down: create_fragment_shader(device, compiled!("backdrop_down_ps"))?,
            horizontal: create_fragment_shader(device, compiled!("backdrop_horizontal_ps"))?,
            vertical: create_fragment_shader(device, compiled!("backdrop_vertical_ps"))?,
            composite_vertex: create_vertex_shader(device, compiled!("backdrop_composite_vs"))?,
            composite_fragment: create_fragment_shader(device, compiled!("backdrop_composite_ps"))?,
            premultiplied: premultiplied.context("creating the backdrop blend state")?,
            no_depth: no_depth.context("creating the backdrop depth state")?,
            slots: Vec::new(),
        })
    }

    /// Frees the textures of blurs that are no longer on screen.
    pub(crate) fn retain(&mut self, count: usize) {
        self.slots.resize_with(count, || None);
    }

    /// Copies what `frame` (of `frame_size`) holds around `blur` and blurs
    /// it. Leaves another render target and viewport set.
    pub(crate) fn prepare(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        sampler: &Option<ID3D11SamplerState>,
        frame: &ID3D11Texture2D,
        frame_size: (u32, u32),
        blur: &BackdropBlur,
        index: usize,
    ) -> Result<()> {
        let bounds = blur.bounds;
        let (x, y) = (bounds.origin.x.0, bounds.origin.y.0);
        let (width, height) = (bounds.size.width.0, bounds.size.height.0);
        let radius = blur.blur_radius.0;
        let left = (x - radius).floor().max(0.0) as u32;
        let top = (y - radius).floor().max(0.0) as u32;
        let right = ((x + width + radius).ceil().max(0.0) as u32).min(frame_size.0);
        let bottom = ((y + height + radius).ceil().max(0.0) as u32).min(frame_size.1);
        if right <= left || bottom <= top {
            self.slots[index] = None;
            return Ok(());
        }
        let size = (right - left, bottom - top);
        if self.slots[index].as_ref().is_none_or(|slot| slot.size != size) {
            self.slots[index] = None;
            self.slots[index] = Some(Slot::new(device, size)?);
        }
        let Some(slot) = &self.slots[index] else {
            return Ok(());
        };
        let mask = blur.content_mask.bounds;
        let radii = blur.corner_radii;
        let params = Params {
            bounds: [x, y, width, height],
            mask: [
                mask.origin.x.0,
                mask.origin.y.0,
                mask.size.width.0,
                mask.size.height.0,
            ],
            radii: [
                radii.top_left.0,
                radii.top_right.0,
                radii.bottom_right.0,
                radii.bottom_left.0,
            ],
            region: [left as f32, top as f32, size.0 as f32, size.1 as f32],
            extra: [
                frame_size.0 as f32,
                frame_size.1 as f32,
                blur.opacity,
                radius / 4.0,
            ],
        };
        let buffer = slot.params.as_ref().context("backdrop params missing")?;
        update_buffer(context, buffer, &[params])?;
        let small = quarter(size);
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: small.0 as f32,
            Height: small.1 as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        let from = D3D11_BOX { left, top, front: 0, right, bottom, back: 1 };
        unsafe {
            // The frame is not read while it is the render target.
            context.OMSetRenderTargets(None, None);
            context.CopySubresourceRegion(&slot.copy, 0, 0, 0, 0, frame, 0, Some(&from));
            context.RSSetViewports(Some(slice::from_ref(&viewport)));
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.full, None);
            context.PSSetConstantBuffers(2, Some(slice::from_ref(&slot.params)));
            context.PSSetSamplers(0, Some(slice::from_ref(sampler)));
            context.OMSetBlendState(None, None, 0xFFFFFFFF);
            context.OMSetDepthStencilState(&self.no_depth, 0);
            for (shader, source, target) in [
                (&self.down, &slot.copy_view, &slot.small.target),
                (&self.horizontal, &slot.small.view, &slot.spare.target),
                (&self.vertical, &slot.spare.view, &slot.small.target),
            ] {
                // A texture is never bound for reading and drawing at once.
                context.PSSetShaderResources(0, Some(&[None]));
                context.OMSetRenderTargets(Some(slice::from_ref(target)), None);
                context.PSSetShaderResources(0, Some(slice::from_ref(source)));
                context.PSSetShader(shader, None);
                context.Draw(3, 0);
            }
            context.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }

    /// Draws the blur prepared at `index` into the frame, which is the
    /// render target again, with its own viewport.
    pub(crate) fn composite(
        &self,
        index: usize,
        context: &ID3D11DeviceContext,
        sampler: &Option<ID3D11SamplerState>,
    ) {
        let Some(Some(slot)) = self.slots.get(index) else {
            return;
        };
        unsafe {
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetShader(&self.composite_vertex, None);
            context.PSSetShader(&self.composite_fragment, None);
            context.VSSetConstantBuffers(2, Some(slice::from_ref(&slot.params)));
            context.PSSetConstantBuffers(2, Some(slice::from_ref(&slot.params)));
            context.PSSetSamplers(0, Some(slice::from_ref(sampler)));
            context.PSSetShaderResources(0, Some(slice::from_ref(&slot.small.view)));
            context.OMSetBlendState(&self.premultiplied, None, 0xFFFFFFFF);
            context.OMSetDepthStencilState(&self.no_depth, 0);
            context.Draw(4, 0);
            context.PSSetShaderResources(0, Some(&[None]));
        }
    }
}

fn quarter(size: (u32, u32)) -> (u32, u32) {
    (size.0.div_ceil(4), size.1.div_ceil(4))
}

impl Slot {
    fn new(device: &ID3D11Device, size: (u32, u32)) -> Result<Self> {
        let (copy, copy_view) = texture(device, size, false)?;
        let target = || -> Result<Target> {
            let (texture, view) = texture(device, quarter(size), true)?;
            let mut target = None;
            unsafe { device.CreateRenderTargetView(&texture, None, Some(&mut target))? };
            Ok(Target { view, target })
        };
        Ok(Self {
            size,
            params: create_constant_buffer::<Params>(device)?,
            copy,
            copy_view,
            small: target()?,
            spare: target()?,
        })
    }
}

fn texture(
    device: &ID3D11Device,
    (width, height): (u32, u32),
    drawn: bool,
) -> Result<(ID3D11Texture2D, Option<ID3D11ShaderResourceView>)> {
    let target = if drawn { D3D11_BIND_RENDER_TARGET.0 } else { 0 };
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: RENDER_TARGET_FORMAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | target) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut texture = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture))? };
    let texture = texture.context("creating a backdrop texture")?;
    let mut view = None;
    unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut view))? };
    Ok((texture, view))
}
