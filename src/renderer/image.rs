use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

use wgpu::util::DeviceExt;

use crate::editor::{EditorView, image::DocumentImage};

use super::layout::{DisplayLine, LayoutRect, Viewport};

pub(super) struct ImageRenderer {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    textures: HashMap<*const DocumentImage, (Weak<DocumentImage>, wgpu::BindGroup)>,
    draws: Vec<(*const DocumentImage, wgpu::Buffer)>,
}

impl ImageRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("image.wgsl"));

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("document images"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_image"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<[f32; 5]>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_image"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Self {
            pipeline,
            sampler,
            textures: HashMap::new(),
            draws: Vec::new(),
        }
    }

    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &EditorView<'_>,
        lines: &[DisplayLine],
        viewport: &Viewport,
        scroll_y: f32,
    ) {
        self.draws.clear();
        self.textures
            .retain(|_, (image, _)| image.strong_count() > 0);

        for line in lines {
            let Some([left, right]) = line.image_edges() else {
                continue;
            };

            let image = &view.images[&line.byte_range.start].asset;
            let key = Arc::as_ptr(image);

            self.textures.entry(key).or_insert_with(|| {
                let bind_group = upload_image(device, queue, &self.pipeline, &self.sampler, image);
                (Arc::downgrade(image), bind_group)
            });

            let top = line.top - scroll_y;
            let bottom = line.bottom - scroll_y;
            let selected = f32::from(line.cursor_column.is_some());
            let vertices = [
                (left, top, 0.0, 0.0),
                (left, bottom, 0.0, 1.0),
                (right, top, 1.0, 0.0),
                (right, top, 1.0, 0.0),
                (left, bottom, 0.0, 1.0),
                (right, bottom, 1.0, 1.0),
            ]
            .map(|(x, y, u, v)| {
                let [x, y] = viewport.clip_position(x, y);
                [x, y, u, v, selected]
            });

            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("image quad"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });

            self.draws.push((key, buffer));
        }
    }

    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        bounds: &LayoutRect,
    ) {
        if self.draws.is_empty() || bounds.width == 0 || bounds.height == 0 {
            return;
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("page images"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });

        pass.set_pipeline(&self.pipeline);
        pass.set_scissor_rect(bounds.x, bounds.y, bounds.width, bounds.height);

        for (key, vertices) in &self.draws {
            pass.set_bind_group(0, &self.textures[key].1, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.draw(0..6, 0..1);
        }
    }
}

fn upload_image(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &wgpu::RenderPipeline,
    sampler: &wgpu::Sampler,
    image: &DocumentImage,
) -> wgpu::BindGroup {
    let limit = device.limits().max_texture_dimension_2d;
    let (width, height) = image.pixels.dimensions();

    let resized;
    let pixels = if width.max(height) > limit {
        let scale = f64::from(limit) / f64::from(width.max(height));
        resized = image::imageops::resize(
            &image.pixels,
            (f64::from(width) * scale).round().max(1.0) as u32,
            (f64::from(height) * scale).round().max(1.0) as u32,
            image::imageops::FilterType::Triangle,
        );
        &resized
    } else {
        &image.pixels
    };

    let size = wgpu::Extent3d {
        width: pixels.width(),
        height: pixels.height(),
        depth_or_array_layers: 1,
    };

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("image pixels"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    queue.write_texture(
        texture.as_image_copy(),
        pixels.as_raw(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * size.width),
            rows_per_image: Some(size.height),
        },
        size,
    );

    let view = texture.create_view(&Default::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("image texture and sampler"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}
