use std::{sync::Arc, time::Instant};

use anyhow::{Context, Result, bail};
use winit::{dpi::PhysicalSize, window::Window};

use crate::{
    editor::EditorView,
    font::{TrueTypeFontParser, grammar::TrueTypeFontFile},
};

use super::{
    layout::{
        EditorLayout, GlyphMeshCache, Viewport, append_status_bar, layout_plain_text, mesh_layout,
    },
    text::TextRenderer,
};

pub struct Renderer {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    font: TrueTypeFontFile<'static>,
    text: TextRenderer,
    glyph_meshes: GlyphMeshCache,
}

impl Renderer {
    pub async fn new(window: Arc<Window>) -> Result<Self> {
        let started = Instant::now();
        let instance = wgpu::Instance::default();
        let surface = instance.create_surface(window.clone())?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .context("could not find a GPU adapter for the window")?;

        let (device, queue) = adapter.request_device(&Default::default()).await?;

        let size = window.inner_size();

        let config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .context("window has no supported GPU surface configuration")?;

        surface.configure(&device, &config);
        eprintln!("gpu initialization took {:?}", started.elapsed());

        let started = Instant::now();
        let font = TrueTypeFontParser::new(include_bytes!("../font/Lato-Regular.ttf"))
            .parse()
            .context("could not parse Lato")?;

        // let font = TrueTypeFontParser::new(include_bytes!("../font/Englebert-Regular.ttf"))
        //     .parse()
        //     .unwrap();

        eprintln!("font parsing took {:?}", started.elapsed());

        let started = Instant::now();

        let format_features = adapter.get_texture_format_features(config.format).flags;
        let samples = if format_features.sample_count_supported(4)
            && format_features.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE)
        {
            4
        } else {
            1
        };

        let text = TextRenderer::new(&device, config.format, samples)?;
        eprintln!("Text renderer setup took {:?}", started.elapsed());

        Ok(Self {
            window,
            surface,
            device,
            queue,
            config,
            font,
            text,
            glyph_meshes: GlyphMeshCache::default(),
        })
    }

    fn update(
        &mut self,
        view: EditorView<'_>,
        layout: &EditorLayout,
        size: PhysicalSize<u32>,
        scale_factor: f64,
    ) -> Result<()> {
        let viewport = Viewport::new(size, scale_factor);

        let lines = layout_plain_text(
            view.text,
            &self.font,
            view.font_size,
            Some(view.cursor),
            &mut self.glyph_meshes,
        )?;

        let mut vertices = mesh_layout(
            &lines,
            &self.font,
            &viewport,
            &mut self.glyph_meshes,
            view.font_size,
        )?;

        let document_vertex_count = vertices.len();

        append_status_bar(
            &mut vertices,
            view.status_text,
            view.status_is_error,
            &self.font,
            &viewport,
            &layout.status_bar,
            scale_factor,
            &mut self.glyph_meshes,
        )?;

        self.text
            .update_vertices(&self.device, &vertices, document_vertex_count)
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return;
        }

        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
    }

    pub fn render(&mut self, editor_view: EditorView<'_>, text_dirty: bool) -> Result<()> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }

        let size = PhysicalSize::new(self.config.width, self.config.height);
        let scale_factor = self.window.scale_factor();
        let layout = EditorLayout::new(size, scale_factor);

        if text_dirty {
            self.update(editor_view, &layout, size, scale_factor)?;
        }

        use wgpu::CurrentSurfaceTexture as Frame;
        let frame = match self.surface.get_current_texture() {
            Frame::Success(frame) | Frame::Suboptimal(frame) => frame,
            Frame::Lost => bail!("GPU surface was lost"),
            Frame::Validation => bail!("GPU surface validation failed"),
            _ => return Ok(()),
        };

        let view = frame.texture.create_view(&Default::default());

        let mut encoder = self.device.create_command_encoder(&Default::default());

        self.text.render(&self.device, &mut encoder, &view, &layout);

        self.queue.submit([encoder.finish()]);
        self.window.pre_present_notify();
        self.queue.present(frame);

        Ok(())
    }
}
