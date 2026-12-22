//! Draws [`gpui::BackdropBlur`]: between two passes of a frame, what has been
//! drawn under one is copied and blurred, then drawn back as the next begins.

use bytemuck::{Pod, Zeroable};
use gpui::BackdropBlur;

/// Blurs past this many in one frame are skipped.
pub(crate) const MAX_BACKDROP_BLURS: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    bounds: [f32; 4],
    mask: [f32; 4],
    radii: [f32; 4],
    region: [f32; 4],
    extra: [f32; 4],
}

/// The textures of one blur, kept while its size stays the same.
struct Slot {
    size: (u32, u32),
    params: wgpu::Buffer,
    copy: wgpu::Texture,
    copy_group: wgpu::BindGroup,
    small: wgpu::TextureView,
    small_group: wgpu::BindGroup,
    spare: wgpu::TextureView,
    spare_group: wgpu::BindGroup,
}

pub(crate) struct Backdrop {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    down: wgpu::RenderPipeline,
    horizontal: wgpu::RenderPipeline,
    vertical: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    slots: Vec<Option<Slot>>,
}

impl Backdrop {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("backdrop_shaders"),
            source: wgpu::ShaderSource::Wgsl(include_str!("backdrop.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("backdrop_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("backdrop_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |vertex: &str,
                        fragment: &str,
                        blend: Option<wgpu::BlendState>,
                        depth_stencil: Option<wgpu::DepthStencilState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            format,
            down: pipeline("vs_full", "fs_down", None, None),
            horizontal: pipeline("vs_full", "fs_horizontal", None, None),
            vertical: pipeline("vs_full", "fs_vertical", None, None),
            // Drawn inside the frame's passes, which have a depth buffer.
            composite: pipeline(
                "vs_composite",
                "fs_composite",
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
            ),
            layout,
            slots: Vec::new(),
        }
    }

    /// Frees the textures of blurs that are no longer on screen.
    pub(crate) fn retain(&mut self, count: usize) {
        self.slots.resize_with(count, || None);
    }

    /// Copies what `frame` holds around `blur` and blurs it, outside a pass.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        sampler: &wgpu::Sampler,
        frame: &wgpu::Texture,
        blur: &BackdropBlur,
        index: usize,
    ) {
        let bounds = blur.bounds;
        let (x, y) = (bounds.origin.x.0, bounds.origin.y.0);
        let (width, height) = (bounds.size.width.0, bounds.size.height.0);
        let radius = blur.blur_radius.0;
        let left = (x - radius).floor().max(0.0) as u32;
        let top = (y - radius).floor().max(0.0) as u32;
        let right = ((x + width + radius).ceil().max(0.0) as u32).min(frame.width());
        let bottom = ((y + height + radius).ceil().max(0.0) as u32).min(frame.height());
        if right <= left || bottom <= top || frame.format() != self.format {
            self.slots[index] = None;
            return;
        }
        let size = (right - left, bottom - top);
        if self.slots[index].as_ref().is_none_or(|slot| slot.size != size) {
            self.slots[index] = Some(self.slot(device, sampler, size));
        }
        let Some(slot) = &self.slots[index] else {
            return;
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
                frame.width() as f32,
                frame.height() as f32,
                blur.opacity,
                radius / 4.0,
            ],
        };
        queue.write_buffer(&slot.params, 0, bytemuck::bytes_of(&params));
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: frame,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: left,
                    y: top,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            slot.copy.as_image_copy(),
            slot.copy.size(),
        );
        for (pipeline, from, to) in [
            (&self.down, &slot.copy_group, &slot.small),
            (&self.horizontal, &slot.small_group, &slot.spare),
            (&self.vertical, &slot.spare_group, &slot.small),
        ] {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("backdrop_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: to,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, from, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Draws the blur prepared at `index` into a pass of the frame.
    pub(crate) fn composite(&self, index: usize, pass: &mut wgpu::RenderPass<'_>) {
        let Some(Some(slot)) = self.slots.get(index) else {
            return;
        };
        pass.set_pipeline(&self.composite);
        pass.set_bind_group(0, &slot.small_group, &[]);
        pass.draw(0..4, 0..1);
    }

    fn slot(&self, device: &wgpu::Device, sampler: &wgpu::Sampler, size: (u32, u32)) -> Slot {
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("backdrop_params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture = |(width, height): (u32, u32), usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("backdrop_texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let group = |view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("backdrop_group"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        let view = |texture: &wgpu::Texture| {
            texture.create_view(&wgpu::TextureViewDescriptor::default())
        };
        let quarter = (size.0.div_ceil(4), size.1.div_ceil(4));
        let copy = texture(size, wgpu::TextureUsages::COPY_DST);
        let small = view(&texture(quarter, wgpu::TextureUsages::RENDER_ATTACHMENT));
        let spare = view(&texture(quarter, wgpu::TextureUsages::RENDER_ATTACHMENT));
        Slot {
            size,
            copy_group: group(&view(&copy)),
            small_group: group(&small),
            spare_group: group(&spare),
            copy,
            small,
            spare,
            params,
        }
    }
}
