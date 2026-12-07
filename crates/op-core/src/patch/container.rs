use std::io::Write;

use rawzip::{CompressionMethod, DataDescriptorOutput, ZipArchive, ZipArchiveWriter};

use crate::contract::CoreError;

const CANVAS_MAGICS: [&[u8; 8]; 3] = [b"fig-kiwi", b"fig-jam.", b"fig-deck"];

#[derive(Debug, Clone)]
pub(crate) struct CanvasContainer {
    pub(crate) header_magic: [u8; 8],
    pub(crate) version: u32,
    pub(crate) raw_schema_chunk: Vec<u8>,
    pub(crate) trailing_bytes: Vec<u8>,
}

pub(crate) enum FigContainer<'a> {
    Bare,
    Zip {
        canvas_name: String,
        archive_bytes: &'a [u8],
    },
}

pub(crate) fn is_bare_canvas(bytes: &[u8]) -> bool {
    bytes
        .get(..8)
        .is_some_and(|head| CANVAS_MAGICS.iter().any(|magic| *magic == head))
}

pub(crate) fn inspect_canvas_chunks(canvas_bytes: &[u8]) -> Result<CanvasContainer, CoreError> {
    if !is_bare_canvas(canvas_bytes) {
        return Err(CoreError::Fig(open_pencil_fig::Error::NotFig));
    }
    let mut header_magic = [0u8; 8];
    header_magic.copy_from_slice(&canvas_bytes[..8]);

    let version_bytes = canvas_bytes
        .get(8..12)
        .ok_or(CoreError::Fig(open_pencil_fig::Error::Truncated))?;
    let version = u32::from_le_bytes([
        version_bytes[0],
        version_bytes[1],
        version_bytes[2],
        version_bytes[3],
    ]);

    let schema_len_bytes = canvas_bytes
        .get(12..16)
        .ok_or(CoreError::Fig(open_pencil_fig::Error::Truncated))?;
    let schema_len = u32::from_le_bytes([
        schema_len_bytes[0],
        schema_len_bytes[1],
        schema_len_bytes[2],
        schema_len_bytes[3],
    ]) as usize;

    let schema_end = 16usize
        .checked_add(schema_len)
        .filter(|&end| end <= canvas_bytes.len())
        .ok_or(CoreError::Fig(open_pencil_fig::Error::Truncated))?;
    let raw_schema_chunk = canvas_bytes[16..schema_end].to_vec();

    let msg_len_bytes = canvas_bytes
        .get(schema_end..schema_end + 4)
        .ok_or(CoreError::Fig(open_pencil_fig::Error::Truncated))?;
    let msg_len = u32::from_le_bytes([
        msg_len_bytes[0],
        msg_len_bytes[1],
        msg_len_bytes[2],
        msg_len_bytes[3],
    ]) as usize;

    let msg_end = (schema_end + 4)
        .checked_add(msg_len)
        .filter(|&end| end <= canvas_bytes.len())
        .ok_or(CoreError::Fig(open_pencil_fig::Error::Truncated))?;

    let trailing_bytes = canvas_bytes[msg_end..].to_vec();

    Ok(CanvasContainer {
        header_magic,
        version,
        raw_schema_chunk,
        trailing_bytes,
    })
}

pub(crate) fn extract_canvas_bytes(
    file_bytes: &[u8],
) -> Result<(FigContainer<'_>, Vec<u8>), CoreError> {
    if is_bare_canvas(file_bytes) {
        return Ok((FigContainer::Bare, file_bytes.to_vec()));
    }

    let archive = ZipArchive::from_slice(file_bytes)
        .map_err(|_| CoreError::Fig(open_pencil_fig::Error::NotFig))?;

    struct EntryInfo {
        name: String,
        size: u64,
        method: CompressionMethod,
        wayfinder: rawzip::ZipArchiveEntryWayfinder,
    }

    let mut entries = Vec::new();
    for entry_res in archive.entries() {
        let entry = entry_res.map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
        if entry.file_path().is_dir() {
            continue;
        }
        let normalized = entry
            .file_path()
            .try_normalize()
            .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
        entries.push(EntryInfo {
            name: normalized.as_str().to_owned(),
            size: entry.uncompressed_size_hint(),
            method: entry.compression_method(),
            wayfinder: entry.wayfinder(),
        });
    }

    let chosen = entries
        .iter()
        .find(|entry| entry.name == "canvas.fig")
        .or_else(|| entries.iter().find(|entry| entry.name == "canvas"))
        .or_else(|| {
            entries
                .iter()
                .filter(|entry| !is_likely_asset(&entry.name))
                .max_by_key(|entry| entry.size)
        })
        .ok_or(CoreError::Fig(open_pencil_fig::Error::NoCanvas))?;

    let raw = archive
        .get_entry(chosen.wayfinder)
        .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?
        .data();

    let decoded = match chosen.method {
        CompressionMethod::STORE => raw.to_vec(),
        CompressionMethod::DEFLATE => {
            let limit = usize::try_from(chosen.size)
                .map_err(|_| CoreError::Fig(open_pencil_fig::Error::TooLarge))?;
            miniz_oxide::inflate::decompress_to_vec_with_limit(raw, limit)
                .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Decompress))?
        }
        _ => return Err(CoreError::Fig(open_pencil_fig::Error::Archive)),
    };

    Ok((
        FigContainer::Zip {
            canvas_name: chosen.name.clone(),
            archive_bytes: file_bytes,
        },
        decoded,
    ))
}

fn is_likely_asset(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".json")
}

pub(crate) fn rebuild_canvas_bytes(
    meta: &CanvasContainer,
    patched_message: &[u8],
) -> Result<Vec<u8>, CoreError> {
    let deflated_msg = miniz_oxide::deflate::compress_to_vec(patched_message, 6);
    let schema_len = u32::try_from(meta.raw_schema_chunk.len())
        .map_err(|_| CoreError::InvalidPatch("schema chunk exceeds 4 GiB".to_owned()))?;
    let msg_len = u32::try_from(deflated_msg.len()).map_err(|_| {
        CoreError::InvalidPatch("compressed message chunk exceeds 4 GiB".to_owned())
    })?;

    let mut out = Vec::with_capacity(
        16 + meta.raw_schema_chunk.len() + 4 + deflated_msg.len() + meta.trailing_bytes.len(),
    );
    out.extend_from_slice(&meta.header_magic);
    out.extend_from_slice(&meta.version.to_le_bytes());
    out.extend_from_slice(&schema_len.to_le_bytes());
    out.extend_from_slice(&meta.raw_schema_chunk);
    out.extend_from_slice(&msg_len.to_le_bytes());
    out.extend_from_slice(&deflated_msg);
    out.extend_from_slice(&meta.trailing_bytes);
    Ok(out)
}

pub(crate) fn repackage_container(
    container: &FigContainer<'_>,
    rebuilt_canvas: &[u8],
) -> Result<Vec<u8>, CoreError> {
    match container {
        FigContainer::Bare => Ok(rebuilt_canvas.to_vec()),
        FigContainer::Zip {
            canvas_name,
            archive_bytes,
        } => {
            let src = ZipArchive::from_slice(archive_bytes)
                .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
            let mut out = Vec::with_capacity(archive_bytes.len());
            let mut dst = ZipArchiveWriter::new(&mut out);

            for entry_res in src.entries() {
                let entry =
                    entry_res.map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
                let normalized = entry
                    .file_path()
                    .try_normalize()
                    .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
                let name = normalized.as_str();

                if entry.file_path().is_dir() {
                    dst.new_dir(name)
                        .create()
                        .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
                    continue;
                }

                if name == canvas_name {
                    let (mut file_writer, cfg) = dst
                        .new_file(name)
                        .compression_method(CompressionMethod::STORE)
                        .start()
                        .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
                    let mut data_writer = cfg.wrap(&mut file_writer);
                    data_writer.write_all(rebuilt_canvas)?;
                    let (_, desc) = data_writer
                        .finish()
                        .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
                    file_writer
                        .finish(desc)
                        .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
                } else {
                    let raw_entry = src
                        .get_entry(entry.wayfinder())
                        .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
                    let raw_data = raw_entry.data();
                    let method = entry.compression_method();
                    let crc = entry.crc32();
                    let uncompressed = entry.uncompressed_size_hint();

                    let (mut file_writer, _cfg) = dst
                        .new_file(name)
                        .compression_method(method)
                        .start()
                        .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
                    file_writer.write_all(raw_data)?;
                    file_writer
                        .finish(DataDescriptorOutput::new(crc, uncompressed))
                        .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
                }
            }

            dst.finish()
                .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Archive))?;
            Ok(out)
        }
    }
}
