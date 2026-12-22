//! Draws [`gpui::BackdropBlur`] as the wgpu renderer's `backdrop.rs` does:
//! between two passes of a frame, what has been drawn under one is copied and
//! blurred, then drawn back as the next begins.

use anyhow::{Context as _, Result};
use gpui::BackdropBlur;
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandEncoder, MTLDevice,
    MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat, MTLPrimitiveType,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderPipelineDescriptor,
    MTLRenderPipelineState, MTLSize, MTLStorageMode, MTLStoreAction, MTLTexture,
    MTLTextureDescriptor, MTLTextureUsage,
};
use std::{mem, ptr};

/// Blurs past this many in one frame are skipped.
pub(crate) const MAX_BACKDROP_BLURS: usize = 8;

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    bounds: [f32; 4],
    mask: [f32; 4],
    radii: [f32; 4],
    region: [f32; 4],
    extra: [f32; 4],
}

/// The textures of one blur, kept while its size stays the same.
struct Slot {
    size: (usize, usize),
    params: Params,
    copy: Texture,
    small: Texture,
    spare: Texture,
}

pub(crate) struct Backdrop {
    down: Pipeline,
    horizontal: Pipeline,
    vertical: Pipeline,
    composite: Pipeline,
    slots: Vec<Option<Slot>>,
}

impl Backdrop {
    pub(crate) fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        library: &ProtocolObject<dyn MTLLibrary>,
    ) -> Result<Self> {
        let pipeline = |vertex: &str, fragment: &str, composite: bool| -> Result<Pipeline> {
            let function = |name: &str| {
                library
                    .newFunctionWithName(&NSString::from_str(name))
                    .with_context(|| format!("locating shader function {name}"))
            };
            let descriptor = MTLRenderPipelineDescriptor::new();
            descriptor.setLabel(Some(&NSString::from_str(fragment)));
            descriptor.setVertexFunction(Some(function(vertex)?.as_ref()));
            descriptor.setFragmentFunction(Some(function(fragment)?.as_ref()));
            // SAFETY: Index zero is within the pipeline's color attachment array.
            let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
            color.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            if composite {
                // Premultiplied alpha, drawn inside the frame's passes, which
                // have a depth buffer.
                color.setBlendingEnabled(true);
                color.setSourceRGBBlendFactor(MTLBlendFactor::One);
                color.setSourceAlphaBlendFactor(MTLBlendFactor::One);
                color.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
                color.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
                descriptor.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            }
            device
                .newRenderPipelineStateWithDescriptor_error(&descriptor)
                .with_context(|| format!("creating {fragment} render pipeline"))
        };
        Ok(Self {
            down: pipeline("backdrop_full_vertex", "backdrop_down_fragment", false)?,
            horizontal: pipeline("backdrop_full_vertex", "backdrop_horizontal_fragment", false)?,
            vertical: pipeline("backdrop_full_vertex", "backdrop_vertical_fragment", false)?,
            composite: pipeline(
                "backdrop_composite_vertex",
                "backdrop_composite_fragment",
                true,
            )?,
            slots: Vec::new(),
        })
    }

    /// Frees the textures of blurs that are no longer on screen.
    pub(crate) fn retain(&mut self, count: usize) {
        self.slots.resize_with(count, || None);
    }

    /// Copies what `frame` holds around `blur` and blurs it, between passes.
    pub(crate) fn prepare(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        frame: &ProtocolObject<dyn MTLTexture>,
        blur: &BackdropBlur,
        index: usize,
    ) -> Result<()> {
        let bounds = blur.bounds;
        let (x, y) = (bounds.origin.x.0, bounds.origin.y.0);
        let (width, height) = (bounds.size.width.0, bounds.size.height.0);
        let radius = blur.blur_radius.0;
        let left = (x - radius).floor().max(0.0) as usize;
        let top = (y - radius).floor().max(0.0) as usize;
        let right = ((x + width + radius).ceil().max(0.0) as usize).min(frame.width());
        let bottom = ((y + height + radius).ceil().max(0.0) as usize).min(frame.height());
        if right <= left || bottom <= top {
            self.slots[index] = None;
            return Ok(());
        }
        let size = (right - left, bottom - top);
        if self.slots[index].as_ref().is_none_or(|slot| slot.size != size) {
            self.slots[index] = Some(Self::slot(device, size)?);
        }
        let Some(slot) = &mut self.slots[index] else {
            return Ok(());
        };
        let mask = blur.content_mask.bounds;
        let radii = blur.corner_radii;
        slot.params = Params {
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
                frame.width() as f32,
                frame.height() as f32,
                blur.opacity,
                radius / 4.0,
            ],
        };

        let blit = command_buffer
            .blitCommandEncoder()
            .context("creating backdrop blit encoder")?;
        // SAFETY: The region lies within the frame and is the size of `copy`,
        // and both textures are BGRA8 with one slice and level.
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                frame,
                0,
                0,
                MTLOrigin { x: left, y: top, z: 0 },
                MTLSize {
                    width: size.0,
                    height: size.1,
                    depth: 1,
                },
                &slot.copy,
                0,
                0,
                MTLOrigin { x: 0, y: 0, z: 0 },
            );
        }
        blit.endEncoding();

        for (pipeline, from, to) in [
            (&self.down, &slot.copy, &slot.small),
            (&self.horizontal, &slot.small, &slot.spare),
            (&self.vertical, &slot.spare, &slot.small),
        ] {
            let pass = MTLRenderPassDescriptor::new();
            // SAFETY: Index zero is within the render pass's color attachment array.
            let color = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
            color.setTexture(Some(to));
            // The triangle covers all of it.
            color.setLoadAction(MTLLoadAction::DontCare);
            color.setStoreAction(MTLStoreAction::Store);
            let encoder = command_buffer
                .renderCommandEncoderWithDescriptor(&pass)
                .context("creating backdrop render encoder")?;
            encoder.setRenderPipelineState(pipeline);
            // SAFETY: Metal copies the params, which match the shader's layout,
            // and the slots are the ones the shaders declare.
            unsafe {
                encoder.setFragmentBytes_length_atIndex(
                    ptr::NonNull::from(&slot.params).cast(),
                    mem::size_of::<Params>(),
                    0,
                );
                encoder.setFragmentTexture_atIndex(Some(from), 0);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            }
            encoder.endEncoding();
        }
        Ok(())
    }

    /// Draws the blur prepared at `index` into a pass of the frame.
    pub(crate) fn composite(
        &self,
        index: usize,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    ) {
        let Some(Some(slot)) = self.slots.get(index) else {
            return;
        };
        encoder.setRenderPipelineState(&self.composite);
        // SAFETY: Metal copies the params, which match the shaders' layout, and
        // the slots are the ones the shaders declare.
        unsafe {
            encoder.setVertexBytes_length_atIndex(
                ptr::NonNull::from(&slot.params).cast(),
                mem::size_of::<Params>(),
                0,
            );
            encoder.setFragmentBytes_length_atIndex(
                ptr::NonNull::from(&slot.params).cast(),
                mem::size_of::<Params>(),
                0,
            );
            encoder.setFragmentTexture_atIndex(Some(&slot.small), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
        }
    }

    fn slot(device: &ProtocolObject<dyn MTLDevice>, size: (usize, usize)) -> Result<Slot> {
        let texture = |(width, height): (usize, usize), usage: MTLTextureUsage| {
            let descriptor = MTLTextureDescriptor::new();
            // SAFETY: The size is positive and no larger than the frame's.
            unsafe {
                descriptor.setWidth(width);
                descriptor.setHeight(height);
            }
            descriptor.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            descriptor.setUsage(usage | MTLTextureUsage::ShaderRead);
            descriptor.setStorageMode(MTLStorageMode::Private);
            device
                .newTextureWithDescriptor(&descriptor)
                .context("allocating backdrop texture")
        };
        let quarter = (size.0.div_ceil(4), size.1.div_ceil(4));
        Ok(Slot {
            size,
            params: Params {
                bounds: [0.0; 4],
                mask: [0.0; 4],
                radii: [0.0; 4],
                region: [0.0; 4],
                extra: [0.0; 4],
            },
            copy: texture(size, MTLTextureUsage::empty())?,
            small: texture(quarter, MTLTextureUsage::RenderTarget)?,
            spare: texture(quarter, MTLTextureUsage::RenderTarget)?,
        })
    }
}
