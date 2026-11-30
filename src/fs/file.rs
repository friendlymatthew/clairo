use std::fs::File;

use anyhow::{Result, anyhow};

use crate::editor::EditorView;

pub fn write(path: &str, view: EditorView<'_>) -> Result<()> {
    // todo: what sort of metadata do i need to encode?
    // font, font size, date of time etc...
    // probably need to create a File struct...

    let mut f = File::create(path)?;

    std::fs::write(path, view.text.as_bytes())?;

    Ok(())
}

pub fn read(path: &str) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| anyhow!("failed to read {e:?}"))
}
