use std::{fmt, io::Cursor, sync::Arc};

use anyhow::{Result, ensure};
use image::{ImageReader, RgbaImage};

pub(crate) struct DocumentImage {
    pub encoded: Vec<u8>,
    pub pixels: RgbaImage,
}

impl DocumentImage {
    pub fn decode(encoded: Vec<u8>) -> Result<Self> {
        let pixels = ImageReader::new(Cursor::new(&encoded))
            .with_guessed_format()?
            .decode()?
            .into_rgba8();
        ensure!(pixels.width() > 0 && pixels.height() > 0, "empty image");
        Ok(Self { encoded, pixels })
    }
}

impl fmt::Debug for DocumentImage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("DocumentImage")
            .field(&self.pixels.dimensions())
            .finish()
    }
}

#[derive(Debug)]
pub(crate) struct PlacedImage {
    pub asset: Arc<DocumentImage>,
    pub width: f32,
}

impl PlacedImage {
    pub fn new(asset: DocumentImage) -> Self {
        Self {
            width: (asset.pixels.width() as f32).min(100.0),
            asset: Arc::new(asset),
        }
    }

    pub fn resize(&mut self, delta: f32) -> bool {
        let width = (self.width * 1.25_f32.powf(delta / 2.0)).clamp(1.0, 4096.0);
        let changed = width != self.width;
        self.width = width;
        changed
    }
}
