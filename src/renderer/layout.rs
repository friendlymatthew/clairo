use std::{
    collections::{HashMap, hash_map::Entry},
    ops::Range,
};

use crate::{
    editor::StatusState,
    font::{
        Segment,
        grammar::{Glyph, TrueTypeFontFile},
        mesh::{GlyphVertex, mesh},
        outline,
        shaper::TrueTypeFontShaper,
    },
};
use anyhow::Result;
use winit::dpi::PhysicalSize;

use super::text::TextVertex;

pub struct Viewport {
    pub width: f32,
    pub height: f32,
}

impl Viewport {
    pub fn new(size: PhysicalSize<u32>, scale_factor: f64) -> Self {
        let logical = size.to_logical::<f32>(scale_factor);

        Self {
            width: logical.width,
            height: logical.height,
        }
    }

    pub(super) fn clip_position(&self, x: f32, y: f32) -> [f32; 2] {
        [2.0 * x / self.width - 1.0, 1.0 - 2.0 * y / self.height]
    }
}

// (x, y) are top left coordinates
#[derive(Debug)]
pub struct LayoutRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug)]
pub struct EditorLayout {
    pub editor: LayoutRect,
    pub status_bar: LayoutRect,
}

impl DisplayLine {
    pub(super) fn image_edges(&self) -> Option<[f32; 2]> {
        let width = self.image_width.filter(|&width| width > 0.0)?;
        Some([PADDING, PADDING + width])
    }
}

impl EditorLayout {
    const STATUS_BAR_HEIGHT: f32 = 28.0;

    pub fn new(size: PhysicalSize<u32>, scale_factor: f64) -> Self {
        let status_bar_height =
            ((f64::from(Self::STATUS_BAR_HEIGHT) * scale_factor).round() as u32).min(size.height);

        let editor_height = size.height - status_bar_height;

        Self {
            editor: LayoutRect {
                x: 0,
                y: 0,
                width: size.width,
                height: editor_height,
            },
            status_bar: LayoutRect {
                x: 0,
                y: editor_height,
                width: size.width,
                height: status_bar_height,
            },
        }
    }
}

pub(super) const PADDING: f32 = 16.0;
const LINE_GAP: f32 = 4.0;

pub struct DisplayLine {
    logical_line_index: usize,
    pub(super) byte_range: Range<usize>,
    baseline_y: f32,
    pub(super) top: f32,
    pub(super) bottom: f32,
    pub(super) cursor_column: Option<usize>,
    image_width: Option<f32>,
}

pub fn scroll_offset(lines: &[DisplayLine], offset: f32, height: f32, reveal_cursor: bool) -> f32 {
    let max_offset = lines
        .last()
        .map_or(0.0, |line| (line.bottom + PADDING - height).max(0.0));

    let offset = offset.clamp(0.0, max_offset);

    if reveal_cursor
        && height > 0.0
        && let Some(line) = lines.iter().find(|line| line.cursor_column.is_some())
    {
        let first = (line.bottom - height).min(line.top);
        let last = line.top;

        return offset.clamp(first, last).clamp(0.0, max_offset);
    }

    offset
}

pub(super) fn visible_lines(lines: &[DisplayLine], top: f32, height: f32) -> &[DisplayLine] {
    let first = lines.partition_point(|line| line.bottom <= top);
    let remaining = &lines[first..];

    &remaining[..remaining.partition_point(|line| line.top < top + height)]
}

pub fn layout_plain_text(
    text: &str,
    font: &TrueTypeFontFile<'_>,
    font_size: f32,
    wrap_width: Option<f32>,
    cursor: Option<usize>,
    cache: &mut GlyphMeshCache,
    image_size: impl Fn(usize) -> Option<(u32, u32, f32)>,
) -> Result<Vec<DisplayLine>> {
    let scale = font_size / f32::from(font.head_table.units_per_em);
    let shaper = TrueTypeFontShaper::from(font);
    let mut top = PADDING;
    let mut lines = Vec::new();

    for (logical_line_index, byte_range) in display_line_ranges(
        text,
        wrap_width,
        |ch| f32::from(shaper.shape_char(ch).advance_width) * scale,
        |offset| image_size(offset).is_some(),
    ) {
        if let Some((width, height, requested_width)) = image_size(byte_range.start) {
            let available = wrap_width.unwrap_or(f32::INFINITY) - 2.0 * PADDING;
            let display_width = available.max(0.0).min(requested_width);
            let factor = display_width / width as f32;
            let bottom = top + height as f32 * factor;
            lines.push(DisplayLine {
                logical_line_index,
                byte_range,
                baseline_y: top,
                top,
                bottom,
                cursor_column: None,
                image_width: Some(display_width),
            });
            top = bottom + LINE_GAP;
            continue;
        }

        let mut bounds = None::<(f32, f32)>;

        for ch in text[byte_range.clone()]
            .chars()
            .filter(|&ch| ch != '\u{fffc}')
        {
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

        lines.push(DisplayLine {
            logical_line_index,
            byte_range,
            baseline_y,
            top,
            bottom,
            cursor_column: None,
            image_width: None,
        });

        top = bottom + LINE_GAP;
    }

    if let Some(cursor) = cursor
        && let Some(index) = lines
            .partition_point(|line| line.byte_range.start <= cursor)
            .checked_sub(1)
    {
        let line = &lines[index];
        let ends_logical_line = lines
            .get(index + 1)
            .is_none_or(|next| next.logical_line_index != line.logical_line_index);

        if line.byte_range.contains(&cursor) || (cursor == line.byte_range.end && ends_logical_line)
        {
            lines[index].cursor_column = Some(cursor - line.byte_range.start);
        }
    }

    Ok(lines)
}

fn display_line_ranges(
    text: &str,
    wrap_width: Option<f32>,
    advance: impl Fn(char) -> f32,
    is_image: impl Fn(usize) -> bool,
) -> Vec<(usize, Range<usize>)> {
    let wrap_width = wrap_width.map(|width| (width - 2.0 * PADDING).max(0.0));
    let mut rows = Vec::new();
    let mut logical_line_start = 0;

    for (logical_line_index, logical_line) in text.split('\n').enumerate() {
        let mut row_start = logical_line_start;
        let logical_line_end = logical_line_start + logical_line.len();
        let mut width = 0.0;
        if let Some(wrap_width) = wrap_width.filter(|_| !is_image(logical_line_start)) {
            for (offset, ch) in logical_line.char_indices() {
                let byte_offset = logical_line_start + offset;
                let advance = advance(ch);
                if byte_offset > row_start && width + advance > wrap_width {
                    rows.push((logical_line_index, row_start..byte_offset));
                    row_start = byte_offset;
                    width = 0.0;
                }
                width += advance;
            }
        }

        rows.push((logical_line_index, row_start..logical_line_end));

        logical_line_start = logical_line_end + 1;
    }
    rows
}

pub(super) fn display_cursor_destination(
    text: &str,
    cursor: usize,
    viewport_width: f32,
    row_delta: isize,
    preferred_x: Option<f32>,
    advance: impl Fn(char) -> f32,
    is_image: impl Fn(usize) -> bool,
) -> Option<(usize, f32)> {
    let rows = display_line_ranges(text, Some(viewport_width), &advance, is_image);
    let current = rows
        .partition_point(|(_, range)| range.start <= cursor)
        .checked_sub(1)?;
    let (_, source) = &rows[current];
    let (_, target) = rows.get(current.checked_add_signed(row_delta)?)?;
    let x = preferred_x.unwrap_or_else(|| text[source.start..cursor].chars().map(&advance).sum());

    let mut pen_x = 0.0;
    let mut best = target.start;
    let mut best_distance = x.abs();
    for (offset, ch) in text[target.clone()].char_indices() {
        let distance = (pen_x - x).abs();
        if distance < best_distance {
            best = target.start + offset;
            best_distance = distance;
        }
        pen_x += advance(ch);
    }
    Some((best, x))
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
pub struct GlyphMeshCache {
    bounds: HashMap<u16, Option<(f32, f32)>>,
    meshes: HashMap<u16, Vec<GlyphVertex>>,
}

#[allow(clippy::too_many_arguments)]
pub fn append_status_bar(
    vertices: &mut Vec<TextVertex>,
    text: &str,
    state: StatusState,
    font: &TrueTypeFontFile<'_>,
    viewport: &Viewport,
    bounds: &LayoutRect,
    scale_factor: f64,
    cache: &mut GlyphMeshCache,
) -> Result<()> {
    const FONT_SIZE: f32 = 18.0;

    if bounds.width == 0 || bounds.height == 0 {
        return Ok(());
    }

    let logical = |pixels| (f64::from(pixels) / scale_factor) as f32;

    let top = logical(bounds.y);
    let bottom = logical(bounds.y + bounds.height);

    vertices.extend(rectangle(
        viewport,
        [logical(bounds.x), top],
        [logical(bounds.x + bounds.width), bottom],
        [0.025; 3],
    ));

    if let Some(text) = text.lines().next() {
        let mut lines = layout_plain_text(text, font, FONT_SIZE, None, None, cache, |_| None)?;

        let line = &mut lines[0];

        let offset = (top + bottom) / 2.0 - (line.top + line.bottom) / 2.0;

        line.top += offset;
        line.bottom += offset;
        line.baseline_y += offset;

        let label_start = vertices.len();

        vertices.extend(mesh_layout(
            text, &lines, font, viewport, cache, FONT_SIZE, 0.0,
        )?);

        let font_color = match state {
            StatusState::Normal => [0.90; 3],
            StatusState::Success => [0.10, 1.0, 0.10],
            StatusState::Error => [1.0, 0.10, 0.10],
        };

        for vertex in &mut vertices[label_start..] {
            vertex.font_color = font_color;
        }
    }

    Ok(())
}

// like a div!
fn rectangle(
    viewport: &Viewport,
    [left, top]: [f32; 2],
    [right, bottom]: [f32; 2],
    font_color: [f32; 3],
) -> [TextVertex; 6] {
    [
        [left, top],
        [left, bottom],
        [right, top],
        [right, top],
        [left, bottom],
        [right, bottom],
    ]
    .map(|[x, y]| TextVertex {
        position: viewport.clip_position(x, y),
        uv: [0.0, 0.0],
        side: 0.0,
        font_color,
    })
}

pub fn mesh_layout(
    text: &str,
    lines: &[DisplayLine],
    font: &TrueTypeFontFile<'_>,
    viewport: &Viewport,
    glyph_meshes: &mut GlyphMeshCache,
    font_size: f32,
    scroll_y: f32,
) -> Result<Vec<TextVertex>> {
    let mut vertices = Vec::new();

    if viewport.width <= 0.0 || viewport.height <= 0.0 {
        return Ok(vertices);
    }

    let shaper = TrueTypeFontShaper::from(font);

    let scale = font_size / f32::from(font.head_table.units_per_em);

    for line in lines {
        if line.bottom <= scroll_y || line.top >= scroll_y + viewport.height {
            continue;
        }

        let text = &text[line.byte_range.clone()];
        if let Some(column) = line.cursor_column {
            let space_width = f32::from(shaper.shape_char(' ').advance_width) * scale;

            let cursor_x = text[..column].chars().fold(PADDING, |x, ch| {
                x + f32::from(shaper.shape_char(ch).advance_width) * scale
            });

            let width = text[column..]
                .chars()
                .next()
                .map_or(2.0 * space_width, |ch| {
                    (f32::from(shaper.shape_char(ch).advance_width) * scale).max(space_width)
                });

            vertices.extend(rectangle(
                viewport,
                [cursor_x, line.top - scroll_y],
                [cursor_x + width, line.bottom - scroll_y],
                [0.0; 3],
            ));
        }

        let mut pen_x = PADDING;

        for (column, ch) in text.char_indices() {
            if ch == '\u{fffc}' {
                continue;
            }

            let glyph = shaper.shape_char(ch);
            let mesh_id = drawable_glyph(font, glyph.glyph_id);
            let glyph_vertices = match glyph_meshes.meshes.entry(mesh_id) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(mesh(&outline(font, mesh_id)?)?),
            };

            let font_color = [f32::from(line.cursor_column == Some(column)); 3];

            for vertex in glyph_vertices {
                let [x, y] = vertex.position;
                let text_x = pen_x + x * scale;
                let text_y = line.baseline_y - scroll_y - y * scale;

                vertices.push(TextVertex {
                    position: viewport.clip_position(text_x, text_y),
                    uv: vertex.uv,
                    side: vertex.side,
                    font_color,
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
            let lines =
                layout_plain_text("g\nx", &font, size, None, Some(0), &mut cache, |_| None)?;
            let first_ink_bottom = lines[0].baseline_y - first_min * scale;
            let second_ink_top = lines[1].baseline_y - second_max * scale;
            assert!((second_ink_top - first_ink_bottom - LINE_GAP).abs() < 0.001);
        }
        Ok(())
    }
}
