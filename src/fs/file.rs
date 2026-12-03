use std::{borrow::Cow, collections::BTreeMap, io::Read, path::Path};

use age::secrecy::SecretString;
use anyhow::{Result, anyhow, ensure};

use crate::editor::{
    EditorView,
    image::{DocumentImage, PlacedImage},
};

const MAGIC: &[u8] = b"CLAIR0";

pub struct Document {
    pub font_size: f32,
    pub text: String,
    pub images: BTreeMap<usize, PlacedImage>,
}

pub fn write<'a>(path: &'a str, view: EditorView<'_>) -> Result<Cow<'a, str>> {
    ensure!(
        Path::new(path).file_name().is_some(),
        "missing document filename"
    );

    let path = if Path::new(path)
        .extension()
        .is_some_and(|ext| ext == "clairo")
    {
        Cow::Borrowed(path)
    } else {
        Cow::Owned(format!("{path}.clairo"))
    };

    let secret = view.secret;

    let mut bs = encode(view)?;

    if let Some(secret) = secret {
        let passphrase = SecretString::new(secret.into());
        let recipient = age::scrypt::Recipient::new(passphrase.clone());

        bs = age::encrypt(&recipient, &bs)?;
    }

    std::fs::write(path.as_ref(), bs)?;

    Ok(path)
}

fn encode(view: EditorView<'_>) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();

    bytes.extend_from_slice(MAGIC);
    bytes.extend(view.font_size.to_le_bytes());
    bytes.extend(u64::try_from(view.text.len())?.to_le_bytes());
    bytes.extend_from_slice(view.text.as_bytes());

    for (offset, image) in view.images {
        bytes.extend(u64::try_from(*offset)?.to_le_bytes());
        bytes.extend(image.width.to_le_bytes());
        bytes.extend(u64::try_from(image.asset.encoded.len())?.to_le_bytes());
        bytes.extend_from_slice(&image.asset.encoded);
    }

    Ok(bytes)
}

pub fn read(path: &str, secret: Option<String>) -> Result<Document> {
    let bs = if let Some(secret) = secret.as_deref() {
        let passphrase = SecretString::from(secret.to_owned());
        let identity = age::scrypt::Identity::new(passphrase);

        age::decrypt(&identity, &std::fs::read(path)?)?
    } else {
        std::fs::read(path)?
    };

    decode(&bs)
}

fn decode(mut remaining: &[u8]) -> Result<Document> {
    ensure!(
        read_array::<6>(&mut remaining)? == MAGIC,
        "invalid Clairo document"
    );

    let font_size = f32::from_le_bytes(read_array(&mut remaining)?);
    let text_length = read_length(&mut remaining)?;
    let text = std::str::from_utf8(read_section(&mut remaining, text_length)?)?.to_owned();
    let mut images = BTreeMap::new();

    while !remaining.is_empty() {
        let offset = read_length(&mut remaining)?;
        let width = f32::from_le_bytes(read_array(&mut remaining)?);

        ensure!((1.0..=4096.0).contains(&width), "invalid image width");

        let length = read_length(&mut remaining)?;
        let data = read_section(&mut remaining, length)?;

        ensure!(
            (offset == 0 || text.as_bytes().get(offset - 1) == Some(&b'\n'))
                && text
                    .get(offset..)
                    .is_some_and(|line| line.starts_with("\u{fffc}\n"))
                && !images.contains_key(&offset),
            "invalid image position"
        );

        let mut image = PlacedImage::new(DocumentImage::decode(data.to_vec())?);
        image.width = width;

        images.insert(offset, image);
    }

    Ok(Document {
        font_size,
        text,
        images,
    })
}

fn read_section<'a>(remaining: &mut &'a [u8], length: usize) -> Result<&'a [u8]> {
    let (section, rest) = remaining
        .split_at_checked(length)
        .ok_or_else(|| anyhow::anyhow!("truncated Clairo document"))?;

    *remaining = rest;
    Ok(section)
}

fn read_array<const N: usize>(remaining: &mut &[u8]) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    remaining.read_exact(&mut bytes)?;

    Ok(bytes)
}

fn read_length(remaining: &mut &[u8]) -> Result<usize> {
    Ok(usize::try_from(u64::from_le_bytes(read_array(remaining)?))?)
}
