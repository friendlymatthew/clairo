use super::layout::EditorLayout;

use anyhow::Result;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct TextVertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    pub side: f32,
    pub font_color: [f32; 3],
}

pub struct TextRenderer {
    pipeline: wgpu::RenderPipeline,
    vertices: Option<wgpu::Buffer>,
    vertex_count: u32,
    document_vertex_count: u32,
    samples: u32,
    msaa_target: Option<wgpu::Texture>,
}

impl TextRenderer {
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        samples: u32,
    ) -> Result<Self> {
        let shader = device.create_shader_module(wgpu::include_wgsl!("text.wgsl"));

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glyph geometry"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_curve"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<TextVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Float32x3],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_curve"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: samples,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });

        Ok(Self {
            pipeline,
            vertices: None,
            vertex_count: 0,
            document_vertex_count: 0,
            samples,
            msaa_target: None,
        })
    }

    pub fn update_vertices(
        &mut self,
        device: &wgpu::Device,
        vertices: &[TextVertex],
        document_vertex_count: usize,
    ) -> Result<()> {
        let vertex_count = vertices.len().try_into()?;

        self.vertices = (!vertices.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("glyph triangles"),
                contents: bytemuck::cast_slice(vertices),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });

        self.vertex_count = vertex_count;
        self.document_vertex_count = document_vertex_count.try_into()?;

        Ok(())
    }

    pub(super) fn render(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        layout: &EditorLayout,
    ) {
        let surface = view.texture();
        let size = surface.size();
        let format = surface.format();

        if self.samples > 1
            && self
                .msaa_target
                .as_ref()
                .is_none_or(|target| target.size() != size || target.format() != format)
        {
            self.msaa_target = Some(device.create_texture(&wgpu::TextureDescriptor {
                label: Some("text MSAA target"),
                size,
                mip_level_count: 1,
                sample_count: self.samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            }));
        }

        let msaa_view = self
            .msaa_target
            .as_ref()
            .map(|target| target.create_view(&Default::default()));

        let (attachment, resolve_target, store) = match &msaa_view {
            Some(msaa) => (msaa, Some(view), wgpu::StoreOp::Discard),
            None => (view, None, wgpu::StoreOp::Store),
        };

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("page text"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: attachment,
                depth_slice: None,
                resolve_target,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                    store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_pipeline(&self.pipeline);

        if let Some(vertices) = &self.vertices {
            pass.set_vertex_buffer(0, vertices.slice(..));

            let regions = [
                (&layout.editor, 0..self.document_vertex_count),
                (
                    &layout.status_bar,
                    self.document_vertex_count..self.vertex_count,
                ),
            ];

            for (bounds, vertices) in regions {
                if bounds.width > 0 && bounds.height > 0 && !vertices.is_empty() {
                    pass.set_scissor_rect(bounds.x, bounds.y, bounds.width, bounds.height);
                    pass.draw(vertices, 0..1);
                }
            }
        }
    }
}
