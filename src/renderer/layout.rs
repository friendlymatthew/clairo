use std::collections::{HashMap, hash_map::Entry};

use crate::font::{
    Segment,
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
    top: f32,
    bottom: f32,
    cursor_column: Option<usize>,
}

pub(crate) fn layout_plain_text<'a>(
    text: &'a str,
    font: &TrueTypeFontFile<'_>,
    font_size: f32,
    cursor: usize,
    cache: &mut GlyphMeshCache,
) -> Result<Vec<TextLine<'a>>> {
    let scale = font_size / f32::from(font.head_table.units_per_em);
    let shaper = TrueTypeFontShaper::from(font);
    let mut line_start = 0;
    let mut top = PADDING;

    text.split('\n')
        .map(|text| {
            let mut bounds: Option<(f32, f32)> = None;
            for ch in text.chars() {
                let id = drawable_glyph(font, shaper.shape_char(ch).glyph_id);
                let glyph_bounds = match cache.bounds.entry(id) {
                    Entry::Occupied(entry) => *entry.get(),
                    Entry::Vacant(entry) => *entry.insert(outline_y_bounds(font, id)?),
                };
                if let Some((min_y, max_y)) = glyph_bounds {
                    bounds = Some(bounds.map_or((min_y, max_y), |(min, max)| {
                        (min.min(min_y), max.max(max_y))
                    }));
                }
            }
            let (min_y, max_y) = bounds.unwrap_or((
                f32::from(font.hhea_table.descent),
                f32::from(font.hhea_table.ascent),
            ));
            let baseline_y = top + max_y * scale;
            let bottom = baseline_y - min_y * scale;
            let line_end = line_start + text.len();
            let cursor_column = (line_start..=line_end)
                .contains(&cursor)
                .then(|| cursor - line_start);
            let line = TextLine {
                text,
                baseline_y,
                top,
                bottom,
                cursor_column,
            };
            top = bottom + LINE_GAP;
            line_start = line_end + 1;
            Ok(line)
        })
        .collect()
}

fn drawable_glyph(font: &TrueTypeFontFile<'_>, id: u16) -> u16 {
    match font.glyph_table.glyphs[usize::from(id)] {
        Glyph::Compound(_) => 0,
        _ => id,
    }
}

fn outline_y_bounds(font: &TrueTypeFontFile<'_>, id: u16) -> Result<Option<(f32, f32)>> {
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    let mut include = |y: f32| {
        min = min.min(y);
        max = max.max(y);
    };
    for segment in outline(font, id)?.into_iter().flatten() {
        include(segment.start().y);
        include(segment.end().y);
        if let Segment::QuadraticBezier { p0, p1, p2 } = segment {
            // A quadratic can reach its vertical extreme between its endpoints.
            let denominator = p0.y - 2.0 * p1.y + p2.y;
            let t = (p0.y - p1.y) / denominator;
            if t > 0.0 && t < 1.0 {
                let u = 1.0 - t;
                include(u * u * p0.y + 2.0 * u * t * p1.y + t * t * p2.y);
            }
        }
    }
    Ok((min < max).then_some((min, max)))
}

#[derive(Default)]
pub(crate) struct GlyphMeshCache {
    bounds: HashMap<u16, Option<(f32, f32)>>,
    meshes: HashMap<u16, Vec<GlyphVertex>>,
}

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

    for line in lines {
        if line.bottom <= 0.0 || line.top >= viewport.height {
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

            let top = line.top;
            let bottom = line.bottom;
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
            let mesh_id = drawable_glyph(font, glyph.glyph_id);
            let glyph_vertices = match glyph_meshes.meshes.entry(mesh_id) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::TrueTypeFontParser;

    #[test]
    fn visible_gap_stays_fixed_at_different_font_sizes() -> Result<()> {
        let font = TrueTypeFontParser::new(include_bytes!("../font/Lato-Regular.ttf")).parse()?;
        let shaper = TrueTypeFontShaper::from(&font);
        let (first_min, _) = outline_y_bounds(&font, shaper.shape_char('g').glyph_id)?.unwrap();
        let (_, second_max) = outline_y_bounds(&font, shaper.shape_char('x').glyph_id)?.unwrap();
        let mut cache = GlyphMeshCache::default();

        for size in [18.0, 72.0] {
            let scale = size / f32::from(font.head_table.units_per_em);
            let lines = layout_plain_text("g\nx", &font, size, 0, &mut cache)?;
            let first_ink_bottom = lines[0].baseline_y - first_min * scale;
            let second_ink_top = lines[1].baseline_y - second_max * scale;
            assert!((second_ink_top - first_ink_bottom - LINE_GAP).abs() < 0.001);
        }
        Ok(())
    }
}
