use anyhow::{Result, ensure};

use crate::editor::EditorView;

const MAGIC: &[u8; 6] = b"CLAIRO";

pub fn write(path: &str, view: EditorView<'_>) -> Result<()> {
    // todo: what sort of metadata do i need to encode?
    // font, font size, date of time etc...
    // probably need to create a File struct...

    let mut w = Vec::new();

    w.extend_from_slice(MAGIC);
    w.extend(view.font_size.to_le_bytes());
    w.extend_from_slice(view.text.as_bytes());

    std::fs::write(path, w)?;

    Ok(())
}

pub fn read(path: &str) -> Result<(f32, String)> {
    let bs = std::fs::read(path)?;

    let mut cursor = 0;

    ensure!(&bs[cursor..cursor + MAGIC.len()] == b"CLAIRO");
    cursor += MAGIC.len();

    let font_size = f32::from_le_bytes(bs[cursor..cursor + 4].try_into()?);
    cursor += 4;

    let text = String::from_utf8(bs[cursor..].to_vec())?;

    Ok((font_size, text))
}
