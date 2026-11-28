use std::collections::{HashMap, hash_map::Entry};

use crate::font::{
    grammar::{Glyph, TrueTypeFontFile},
    mesh::{GlyphVertex, mesh},
    outline,
    shaper::TrueTypeFontShaper,
};
use anyhow::Result;
use winit::window::Window;

use super::text::TextVertex;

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

    fn clip_position(&self, x: f32, y: f32) -> [f32; 2] {
        [2.0 * x / self.width - 1.0, 1.0 - 2.0 * y / self.height]
    }
}

const PADDING: f32 = 16.0;
const LINE_GAP: f32 = 4.0;

pub(crate) struct TextLine<'a> {
    text: &'a str,
    baseline_y: f32,
    cursor_column: Option<usize>,
}

pub(crate) fn layout_plain_text<'a>(
    text: &'a str,
    font: &TrueTypeFontFile<'_>,
    font_size: f32,
    cursor: usize,
) -> Vec<TextLine<'a>> {
    let scale = font_size / f32::from(font.head_table.units_per_em);
    let ascent = f32::from(font.hhea_table.ascent) * scale;
    let descent = -f32::from(font.hhea_table.descent) * scale;
    let line_height = ascent + descent + LINE_GAP;
    let first_baseline = PADDING + ascent + LINE_GAP / 2.0;

    let mut line_start = 0;
    text.split('\n')
        .enumerate()
        .map(|(index, text)| {
            let line_end = line_start + text.len();
            let cursor_column = (line_start..=line_end)
                .contains(&cursor)
                .then(|| cursor - line_start);

            line_start = line_end + 1;

            TextLine {
                text,
                baseline_y: first_baseline + index as f32 * line_height,
                cursor_column,
            }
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
) -> Result<Vec<TextVertex>> {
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

        if let Some(column) = line.cursor_column {
            let space_width = f32::from(shaper.shape_char(' ').advance_width) * scale;

            let cursor_x = line.text[..column].chars().fold(PADDING, |x, ch| {
                x + f32::from(shaper.shape_char(ch).advance_width) * scale
            });

            let width = line.text[column..]
                .chars()
                .next()
                .map_or(2.0 * space_width, |ch| {
                    (f32::from(shaper.shape_char(ch).advance_width) * scale).max(space_width)
                });

            let top = line.baseline_y - f32::from(font.hhea_table.ascent) * scale;
            let bottom = line.baseline_y - f32::from(font.hhea_table.descent) * scale;
            let top_left = viewport.clip_position(cursor_x, top);
            let top_right = viewport.clip_position(cursor_x + width, top);
            let bottom_left = viewport.clip_position(cursor_x, bottom);
            let bottom_right = viewport.clip_position(cursor_x + width, bottom);

            vertices.extend(
                [
                    top_left,
                    bottom_left,
                    top_right,
                    top_right,
                    bottom_left,
                    bottom_right,
                ]
                .map(|position| TextVertex {
                    position,
                    uv: [0.0, 0.0],
                    side: 0.0,
                    ink: 0.0,
                }),
            );
        }

        let mut pen_x = PADDING;

        for (column, ch) in line.text.char_indices() {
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

            let ink = f32::from(line.cursor_column == Some(column));

            for vertex in glyph_vertices {
                let [x, y] = vertex.position;
                let text_x = pen_x + x * scale;
                let text_y = line.baseline_y - y * scale;

                vertices.push(TextVertex {
                    position: viewport.clip_position(text_x, text_y),
                    uv: vertex.uv,
                    side: vertex.side,
                    ink,
                });
            }

            pen_x += f32::from(glyph.advance_width) * scale;
        }
    }

    Ok(vertices)
}
