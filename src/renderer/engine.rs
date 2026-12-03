use std::{sync::Arc, time::Instant};

use anyhow::{Context, Result, bail};
use winit::{dpi::PhysicalSize, window::Window};

use crate::{
    editor::EditorView,
    font::{TrueTypeFontParser, grammar::TrueTypeFontFile, shaper::TrueTypeFontShaper},
};

use super::{
    image::ImageRenderer,
    layout::{
        DisplayLine, EditorLayout, GlyphMeshCache, Viewport, append_status_bar,
        display_cursor_destination, layout_plain_text, mesh_layout, scroll_offset, visible_lines,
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
    images: ImageRenderer,
    glyph_meshes: GlyphMeshCache,
    lines: Vec<DisplayLine>,
    scroll_y: f32,
    scroll_delta: f32,
    reveal_cursor: bool,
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
        let font = TrueTypeFontParser::new(include_bytes!("../font/times.ttf"))
            .parse()
            .context("could not parse font")?;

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
        let images = ImageRenderer::new(&device, config.format);

        eprintln!("Text renderer setup took {:?}", started.elapsed());

        Ok(Self {
            window,
            surface,
            device,
            queue,
            config,
            font,
            text,
            images,
            glyph_meshes: GlyphMeshCache::default(),
            lines: Vec::new(),
            scroll_y: 0.0,
            scroll_delta: 0.0,
            reveal_cursor: false,
        })
    }

    pub(crate) fn display_cursor_destination(
        &self,
        view: EditorView<'_>,
        row_delta: isize,
        preferred_x: Option<f32>,
    ) -> Option<(usize, f32)> {
        let viewport = Viewport::new(self.window.inner_size(), self.window.scale_factor());
        let shaper = TrueTypeFontShaper::from(&self.font);
        let scale = view.font_size / f32::from(self.font.head_table.units_per_em);
        display_cursor_destination(
            view.text,
            view.cursor,
            viewport.width,
            row_delta,
            preferred_x,
            |ch| f32::from(shaper.shape_char(ch).advance_width) * scale,
            |offset| view.images.contains_key(&offset),
        )
    }

    pub(crate) fn image_drop_offset(&self, view: EditorView<'_>, y: Option<f32>) -> usize {
        let Some(y) = y.filter(|_| !self.lines.is_empty()) else {
            return view.text[..view.cursor]
                .rfind('\n')
                .map_or(0, |offset| offset + 1);
        };

        let y = y + self.scroll_y;
        let index = self.lines.partition_point(|line| line.bottom <= y);

        let Some(line) = self.lines.get(index) else {
            return view.text.len();
        };

        let offset = line.byte_range.start;

        if y < (line.top + line.bottom) / 2.0 {
            view.text[..offset]
                .rfind('\n')
                .map_or(0, |offset| offset + 1)
        } else {
            view.text[offset..]
                .find('\n')
                .map_or(view.text.len(), |end| offset + end + 1)
        }
    }

    pub(crate) fn image_at(&self, x: f32, y: f32) -> Option<usize> {
        let size = self.window.inner_size();
        let scale = self.window.scale_factor();
        let layout = EditorLayout::new(size, scale);

        if y < 0.0 || f64::from(y) * scale >= f64::from(layout.editor.height) {
            return None;
        }

        let y = y + self.scroll_y;
        let index = self.lines.partition_point(|line| line.bottom <= y);
        let line = self.lines.get(index)?;
        let [left, right] = line.image_edges()?;

        (line.top <= y && (left..=right).contains(&x)).then_some(line.byte_range.start)
    }

    pub fn scroll_by(&mut self, delta: f32) {
        self.scroll_delta += delta;
        self.reveal_cursor = false;
    }

    pub fn reveal_cursor(&mut self) {
        self.reveal_cursor = true;
    }

    fn update(
        &mut self,
        view: EditorView<'_>,
        layout: &EditorLayout,
        size: PhysicalSize<u32>,
        scale_factor: f64,
        text_dirty: bool,
    ) -> Result<()> {
        let viewport = Viewport::new(size, scale_factor);

        if text_dirty || self.lines.is_empty() {
            self.lines = layout_plain_text(
                view.text,
                &self.font,
                view.font_size,
                Some(viewport.width),
                Some(view.cursor),
                &mut self.glyph_meshes,
                |offset| {
                    view.images.get(&offset).map(|image| {
                        let (width, height) = image.asset.pixels.dimensions();
                        (width, height, image.width)
                    })
                },
            )?;
        }

        let editor_height = Viewport::new(
            PhysicalSize::new(layout.editor.width, layout.editor.height),
            scale_factor,
        )
        .height;

        self.scroll_y = scroll_offset(
            &self.lines,
            self.scroll_y + std::mem::take(&mut self.scroll_delta),
            editor_height,
            std::mem::take(&mut self.reveal_cursor),
        );

        let visible = visible_lines(&self.lines, self.scroll_y, editor_height);
        self.images.update(
            &self.device,
            &self.queue,
            &view,
            visible,
            &viewport,
            self.scroll_y,
        );
        let mut vertices = mesh_layout(
            view.text,
            visible,
            &self.font,
            &viewport,
            &mut self.glyph_meshes,
            view.font_size,
            self.scroll_y,
        )?;

        let document_vertex_count = vertices.len();

        append_status_bar(
            &mut vertices,
            view.status_text,
            view.status_state,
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

        if text_dirty || self.scroll_delta != 0.0 || self.reveal_cursor || self.lines.is_empty() {
            self.update(editor_view, &layout, size, scale_factor, text_dirty)?;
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
        self.images.render(&mut encoder, &view, &layout.editor);

        self.queue.submit([encoder.finish()]);
        self.window.pre_present_notify();
        self.queue.present(frame);

        Ok(())
    }
}
