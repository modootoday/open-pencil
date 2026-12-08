use std::collections::HashSet;
use std::io::Write;

use base64::Engine as _;
use miniz_oxide::deflate::compress_to_vec;
use rawzip::{CompressionMethod, DataDescriptorOutput, ZipArchiveWriter};
use serde::{Deserialize, Serialize};

use crate::contract::PluginError;

const MAX_ZIP_ENTRIES: usize = 256;
const MAX_ENTRY_UNCOMPRESSED_BYTES: usize = 4 * 1024 * 1024;
const MAX_TOTAL_UNCOMPRESSED_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_VM_ZIP_BUNDLE_CUMULATIVE_BYTES: usize = 32 * 1024 * 1024;

/// Single file entry accepted by `openpencil.zip_bundle`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZipBundleEntry {
    pub path: String,
    pub content: String,
    #[serde(default)]
    pub base64: bool,
}

fn validate_entry_path(path: &str) -> Result<(), PluginError> {
    if path.is_empty()
        || path.starts_with('/')
        || path.starts_with('\\')
        || path.contains('\\')
        || path.contains(':')
        || path.contains('\0')
        || path
            .split('/')
            .any(|seg| seg == ".." || seg == "." || seg.is_empty())
    {
        return Err(PluginError::SandboxViolation(format!(
            "invalid zip entry path `{path}`"
        )));
    }
    Ok(())
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// Builds an in-memory deterministic ZIP archive and returns its base64-encoded bytes.
pub fn build_zip_bundle_base64(entries: &[ZipBundleEntry]) -> Result<String, PluginError> {
    if entries.len() > MAX_ZIP_ENTRIES {
        return Err(PluginError::SandboxViolation(format!(
            "zip entry count {} exceeds limit {MAX_ZIP_ENTRIES}",
            entries.len()
        )));
    }

    let mut out = Vec::new();
    let mut total_uncompressed: usize = 0;
    let mut seen_paths = HashSet::with_capacity(entries.len());
    {
        let mut archive = ZipArchiveWriter::new(&mut out);
        for entry in entries {
            validate_entry_path(&entry.path)?;
            if !seen_paths.insert(entry.path.as_str()) {
                return Err(PluginError::SandboxViolation(format!(
                    "duplicate zip entry path `{}`",
                    entry.path
                )));
            }
            let raw_bytes = if entry.base64 {
                base64::engine::general_purpose::STANDARD
                    .decode(&entry.content)
                    .map_err(|err| {
                        PluginError::InvalidManifest(format!("invalid base64 zip entry: {err}"))
                    })?
            } else {
                entry.content.as_bytes().to_vec()
            };

            if raw_bytes.len() > MAX_ENTRY_UNCOMPRESSED_BYTES {
                return Err(PluginError::SandboxViolation(format!(
                    "zip entry `{}` size {} exceeds limit {MAX_ENTRY_UNCOMPRESSED_BYTES}",
                    entry.path,
                    raw_bytes.len()
                )));
            }
            total_uncompressed =
                total_uncompressed
                    .checked_add(raw_bytes.len())
                    .ok_or_else(|| {
                        PluginError::SandboxViolation("zip total size overflow".to_owned())
                    })?;
            if total_uncompressed > MAX_TOTAL_UNCOMPRESSED_BYTES {
                return Err(PluginError::SandboxViolation(format!(
                    "zip total uncompressed size {total_uncompressed} exceeds limit {MAX_TOTAL_UNCOMPRESSED_BYTES}"
                )));
            }

            let compressed = compress_to_vec(&raw_bytes, 6);
            let (mut file, _cfg) = archive
                .new_file(&entry.path)
                .compression_method(CompressionMethod::DEFLATE)
                .start()
                .map_err(|err| PluginError::Io(std::io::Error::other(err.to_string())))?;
            file.write_all(&compressed).map_err(PluginError::Io)?;
            file.finish(DataDescriptorOutput::new(
                crc32(&raw_bytes),
                raw_bytes.len() as u64,
            ))
            .map_err(|err| PluginError::Io(std::io::Error::other(err.to_string())))?;
        }
        archive
            .finish()
            .map_err(|err| PluginError::Io(std::io::Error::other(err.to_string())))?;
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(&out))
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use rawzip::ZipArchive;

    use super::*;

    #[test]
    fn round_trips_deflated_entries_through_rawzip() {
        let encoded = build_zip_bundle_base64(&[ZipBundleEntry {
            path: "ppt/presentation.xml".to_owned(),
            content: "<p:presentation/>".to_owned(),
            base64: false,
        }])
        .unwrap();
        let zip_bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap();
        let archive = ZipArchive::from_slice(&zip_bytes).unwrap();
        let mut found = None;
        for entry_res in archive.entries() {
            let entry = entry_res.unwrap();
            if entry.file_path().as_ref() == b"ppt/presentation.xml" {
                let wayfinder = entry.wayfinder();
                let mut buf = Vec::new();
                let reader = archive.get_entry(wayfinder).unwrap();
                let inflated = miniz_oxide::inflate::decompress_to_vec(reader.data()).unwrap();
                std::io::Cursor::new(inflated)
                    .read_to_end(&mut buf)
                    .unwrap();
                found = Some(String::from_utf8(buf).unwrap());
            }
        }
        assert_eq!(found.as_deref(), Some("<p:presentation/>"));
    }

    #[test]
    fn rejects_traversal_and_oversized_entries() {
        let traversal = build_zip_bundle_base64(&[ZipBundleEntry {
            path: "../escape.txt".to_owned(),
            content: "bad".to_owned(),
            base64: false,
        }]);
        assert!(matches!(traversal, Err(PluginError::SandboxViolation(_))));

        let too_big = build_zip_bundle_base64(&[ZipBundleEntry {
            path: "big.bin".to_owned(),
            content: "x".repeat(MAX_ENTRY_UNCOMPRESSED_BYTES + 1),
            base64: false,
        }]);
        assert!(matches!(too_big, Err(PluginError::SandboxViolation(_))));

        let dup = build_zip_bundle_base64(&[
            ZipBundleEntry {
                path: "ppt/presentation.xml".to_owned(),
                content: "<a/>".to_owned(),
                base64: false,
            },
            ZipBundleEntry {
                path: "ppt/presentation.xml".to_owned(),
                content: "<b/>".to_owned(),
                base64: false,
            },
        ]);
        assert!(matches!(dup, Err(PluginError::SandboxViolation(_))));
    }
}
