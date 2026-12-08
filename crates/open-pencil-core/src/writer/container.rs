//! `.fig` container handling: locating the canvas, splitting its chunks, and rebuilding it.

use std::io::Write;

use open_pencil_fig::Schema;
use rawzip::{CompressionMethod, DataDescriptorOutput, ZipArchive, ZipArchiveWriter};

use crate::contract::CoreError;

const CANVAS_MAGICS: [&[u8; 8]; 3] = [b"fig-kiwi", b"fig-jam.", b"fig-deck"];
const BLANK_MAGIC: &[u8; 8] = b"fig-kiwi";
const BLANK_VERSION: u32 = 101;
/// Upper bound for a decompressed canvas entry read from an archive.
const MAX_CANVAS_BYTES: u64 = 256 * 1024 * 1024;
const CANVAS_ENTRY: &str = "canvas.fig";

fn archive_err() -> CoreError {
    CoreError::Fig(open_pencil_fig::Error::Archive)
}

fn truncated() -> CoreError {
    CoreError::Fig(open_pencil_fig::Error::Truncated)
}

/// Where the canvas lives inside the file.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Layout {
    Bare,
    Zip { canvas_name: String },
}

/// A decoded `.fig` file: its schema, its Kiwi message, and what is needed to rebuild it.
pub(super) struct FigFile {
    pub(super) schema: Schema,
    pub(super) message: Vec<u8>,
    layout: Layout,
    magic: [u8; 8],
    version: u32,
    raw_schema_chunk: Vec<u8>,
    trailing: Vec<u8>,
}

fn read_u32(bytes: &[u8], at: usize) -> Result<u32, CoreError> {
    let end = at.checked_add(4).ok_or_else(truncated)?;
    let slice = bytes.get(at..end).ok_or_else(truncated)?;
    let mut raw = [0u8; 4];
    raw.copy_from_slice(slice);
    Ok(u32::from_le_bytes(raw))
}

fn is_bare_canvas(bytes: &[u8]) -> bool {
    bytes
        .get(..8)
        .is_some_and(|head| CANVAS_MAGICS.iter().any(|magic| magic.as_slice() == head))
}

fn is_likely_asset(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".json")
}

/// Returns the container layout and the undecoded canvas bytes of a file.
fn extract_canvas(file: &[u8]) -> Result<(Layout, Vec<u8>), CoreError> {
    if is_bare_canvas(file) {
        return Ok((Layout::Bare, file.to_vec()));
    }
    let archive =
        ZipArchive::from_slice(file).map_err(|_| CoreError::Fig(open_pencil_fig::Error::NotFig))?;

    struct Entry {
        name: String,
        size: u64,
        method: CompressionMethod,
        wayfinder: rawzip::ZipArchiveEntryWayfinder,
    }

    let mut entries = Vec::new();
    for entry in archive.entries() {
        let entry = entry.map_err(|_| archive_err())?;
        if entry.file_path().is_dir() {
            continue;
        }
        let normalized = entry
            .file_path()
            .try_normalize()
            .map_err(|_| archive_err())?;
        entries.push(Entry {
            name: normalized.as_str().to_owned(),
            size: entry.uncompressed_size_hint(),
            method: entry.compression_method(),
            wayfinder: entry.wayfinder(),
        });
    }

    let chosen = entries
        .iter()
        .find(|entry| entry.name == CANVAS_ENTRY)
        .or_else(|| entries.iter().find(|entry| entry.name == "canvas"))
        .or_else(|| {
            entries
                .iter()
                .filter(|entry| !is_likely_asset(&entry.name))
                .max_by_key(|entry| entry.size)
        })
        .ok_or(CoreError::Fig(open_pencil_fig::Error::NoCanvas))?;

    if chosen.size > MAX_CANVAS_BYTES {
        return Err(CoreError::Fig(open_pencil_fig::Error::TooLarge));
    }
    let raw = archive
        .get_entry(chosen.wayfinder)
        .map_err(|_| archive_err())?
        .data();
    let decoded = match chosen.method {
        CompressionMethod::STORE => raw.to_vec(),
        CompressionMethod::DEFLATE => {
            let limit = usize::try_from(chosen.size)
                .map_err(|_| CoreError::Fig(open_pencil_fig::Error::TooLarge))?;
            miniz_oxide::inflate::decompress_to_vec_with_limit(raw, limit)
                .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Decompress))?
        }
        _ => return Err(archive_err()),
    };
    Ok((
        Layout::Zip {
            canvas_name: chosen.name.clone(),
        },
        decoded,
    ))
}

impl FigFile {
    /// Decodes a `.fig` file (zipped or bare) into its schema, message, and container parts.
    pub(super) fn parse(file: &[u8]) -> Result<Self, CoreError> {
        let canvas = open_pencil_fig::container::read_canvas(file)?;
        let schema = Schema::parse(&canvas.schema)
            .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Schema("a valid schema")))?;

        let (layout, raw) = extract_canvas(file)?;
        if !is_bare_canvas(&raw) {
            return Err(CoreError::Fig(open_pencil_fig::Error::NotFig));
        }
        let mut magic = [0u8; 8];
        magic.copy_from_slice(&raw[..8]);
        let version = read_u32(&raw, 8)?;
        let schema_len = read_u32(&raw, 12)? as usize;
        let schema_end = 16usize
            .checked_add(schema_len)
            .filter(|&end| end <= raw.len())
            .ok_or_else(truncated)?;
        let message_len = read_u32(&raw, schema_end)? as usize;
        let message_end = (schema_end + 4)
            .checked_add(message_len)
            .filter(|&end| end <= raw.len())
            .ok_or_else(truncated)?;
        Ok(Self {
            schema,
            message: canvas.message,
            layout,
            magic,
            version,
            raw_schema_chunk: raw[16..schema_end].to_vec(),
            trailing: raw[message_end..].to_vec(),
        })
    }

    /// Re-encodes the file with a replacement Kiwi message, keeping every other archive entry.
    pub(super) fn rebuild(&self, original: &[u8], message: &[u8]) -> Result<Vec<u8>, CoreError> {
        let canvas = build_canvas(
            &self.magic,
            self.version,
            &self.raw_schema_chunk,
            message,
            &self.trailing,
        )?;
        match &self.layout {
            Layout::Bare => Ok(canvas),
            Layout::Zip { canvas_name } => repackage_zip(original, canvas_name, &canvas),
        }
    }
}

fn build_canvas(
    magic: &[u8; 8],
    version: u32,
    raw_schema_chunk: &[u8],
    message: &[u8],
    trailing: &[u8],
) -> Result<Vec<u8>, CoreError> {
    let deflated = miniz_oxide::deflate::compress_to_vec(message, 6);
    let schema_len = u32::try_from(raw_schema_chunk.len())
        .map_err(|_| CoreError::InvalidPatch("schema chunk exceeds 4 GiB".to_owned()))?;
    let message_len = u32::try_from(deflated.len())
        .map_err(|_| CoreError::InvalidPatch("message chunk exceeds 4 GiB".to_owned()))?;
    let mut out =
        Vec::with_capacity(16 + raw_schema_chunk.len() + 4 + deflated.len() + trailing.len());
    out.extend_from_slice(magic);
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&schema_len.to_le_bytes());
    out.extend_from_slice(raw_schema_chunk);
    out.extend_from_slice(&message_len.to_le_bytes());
    out.extend_from_slice(&deflated);
    out.extend_from_slice(trailing);
    Ok(out)
}

fn write_stored(
    writer: &mut ZipArchiveWriter<&mut Vec<u8>>,
    name: &str,
    data: &[u8],
) -> Result<(), CoreError> {
    let (mut file_writer, config) = writer
        .new_file(name)
        .compression_method(CompressionMethod::STORE)
        .start()
        .map_err(|_| archive_err())?;
    let mut data_writer = config.wrap(&mut file_writer);
    data_writer.write_all(data)?;
    let (_, descriptor) = data_writer.finish().map_err(|_| archive_err())?;
    file_writer.finish(descriptor).map_err(|_| archive_err())?;
    Ok(())
}

fn repackage_zip(original: &[u8], canvas_name: &str, canvas: &[u8]) -> Result<Vec<u8>, CoreError> {
    let source = ZipArchive::from_slice(original).map_err(|_| archive_err())?;
    let mut out = Vec::with_capacity(original.len());
    let mut writer = ZipArchiveWriter::new(&mut out);
    for entry in source.entries() {
        let entry = entry.map_err(|_| archive_err())?;
        let normalized = entry
            .file_path()
            .try_normalize()
            .map_err(|_| archive_err())?;
        let name = normalized.as_str();
        if entry.file_path().is_dir() {
            writer.new_dir(name).create().map_err(|_| archive_err())?;
            continue;
        }
        if name == canvas_name {
            write_stored(&mut writer, name, canvas)?;
            continue;
        }
        let raw = source
            .get_entry(entry.wayfinder())
            .map_err(|_| archive_err())?
            .data();
        let (mut file_writer, _config) = writer
            .new_file(name)
            .compression_method(entry.compression_method())
            .start()
            .map_err(|_| archive_err())?;
        file_writer.write_all(raw)?;
        file_writer
            .finish(DataDescriptorOutput::new(
                entry.crc32(),
                entry.uncompressed_size_hint(),
            ))
            .map_err(|_| archive_err())?;
    }
    writer.finish().map_err(|_| archive_err())?;
    Ok(out)
}

/// Builds a brand-new `.fig` archive from a raw-deflate schema chunk and a Kiwi message.
pub(super) fn new_archive(raw_schema_chunk: &[u8], message: &[u8]) -> Result<Vec<u8>, CoreError> {
    let canvas = build_canvas(BLANK_MAGIC, BLANK_VERSION, raw_schema_chunk, message, &[])?;
    let mut out = Vec::with_capacity(canvas.len() + 256);
    let mut writer = ZipArchiveWriter::new(&mut out);
    write_stored(&mut writer, CANVAS_ENTRY, &canvas)?;
    writer.finish().map_err(|_| archive_err())?;
    Ok(out)
}
