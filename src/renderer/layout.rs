use std::collections::{HashMap, hash_map::Entry};

use crate::font::{
    grammar::{Glyph, TrueTypeFontFile},
    mesh::{GlyphVertex, mesh},
    outline,
    shaper::TrueTypeFontShaper,
};
use anyhow::Result;
use winit::window::Window;

pub struct Viewport {
    pub width: f32,
    pub height: f32,
}

impl Viewport {
    pub fn new(w: &Window) -> Self {
        let win_size = w.inner_size();
        let logical = win_size.to_logical::<f32>(w.scale_factor());

        Self {
            width: logical.width,
            height: logical.height,
        }
    }
}

const PADDING: f32 = 16.0;

pub(crate) struct TextLine<'a> {
    text: &'a str,
    baseline_y: f32,
}

pub(crate) fn layout_plain_text<'a>(
    text: &'a str,
    font: &TrueTypeFontFile<'_>,
    font_size: f32,
) -> Vec<TextLine<'a>> {
    let line_height = font_size * 1.4;

    let scale = font_size / f32::from(font.head_table.units_per_em);
    let ascent = f32::from(font.hhea_table.ascent) * scale;
    let descent = -f32::from(font.hhea_table.descent) * scale;
    let first_baseline = PADDING + ascent + (line_height - ascent - descent) / 2.0;

    text.split('\n')
        .enumerate()
        .map(|(index, text)| TextLine {
            text,
            baseline_y: first_baseline + index as f32 * line_height,
        })
        .collect()
}

pub(crate) type GlyphMeshCache = HashMap<u16, Vec<GlyphVertex>>;

pub(crate) fn mesh_layout(
    lines: &[TextLine<'_>],
    font: &TrueTypeFontFile<'_>,
    viewport: &Viewport,
    glyph_meshes: &mut GlyphMeshCache,
    font_size: f32,
) -> Result<Vec<GlyphVertex>> {
    let mut vertices = Vec::new();

    if viewport.width <= 0.0 || viewport.height <= 0.0 {
        return Ok(vertices);
    }

    let shaper = TrueTypeFontShaper::from(font);

    let scale = font_size / f32::from(font.head_table.units_per_em);
    let font_y_min = f32::from(font.head_table.y_min);
    let font_y_max = f32::from(font.head_table.y_max);

    for line in lines {
        let top = line.baseline_y - font_y_max * scale;
        let bottom = line.baseline_y - font_y_min * scale;
        if bottom <= 0.0 || top >= viewport.height {
            continue;
        }

        let mut pen_x = PADDING;

        for ch in line.text.chars() {
            let glyph = shaper.shape_char(ch);
            // Glyph zero is the font's missing-glyph symbol.
            let mesh_id = match font.glyph_table.glyphs[usize::from(glyph.glyph_id)] {
                Glyph::Compound(_) => 0,
                _ => glyph.glyph_id,
            };
            let glyph_vertices = match glyph_meshes.entry(mesh_id) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(mesh(&outline(font, mesh_id)?)?),
            };

            for mut vertex in glyph_vertices.iter().copied() {
                let [x, y] = vertex.position;
                let text_x = pen_x + x * scale;
                let text_y = line.baseline_y - y * scale;

                vertex.position = [
                    2.0 * text_x / viewport.width - 1.0,
                    1.0 - 2.0 * text_y / viewport.height,
                ];
                vertices.push(vertex);
            }

            pen_x += f32::from(glyph.advance_width) * scale;
        }
    }

    Ok(vertices)
}
