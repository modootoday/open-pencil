use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};
use std::path::Path;

use rawzip::{CompressionMethod, ZipArchive, ZipArchiveEntryWayfinder, ZipSliceArchive};
use serde_json::Value;

use crate::contract::{
    CoreError, NodeBounds, SketchColorSummary, SketchDocumentSummary, SketchLayerSummary,
    SketchPageSummary, SketchTextStyleSummary,
};
use crate::patch::RgbaColor;
use crate::safe_root::SafeRoot;

const MAX_ARCHIVE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 512;
const MAX_ENTRY_DECOMPRESSED_BYTES: usize = 4 * 1024 * 1024;
const MAX_TOTAL_DECOMPRESSED_BYTES: usize = 16 * 1024 * 1024;
const MAX_LAYER_DEPTH: usize = 128;

fn validate_raw_zip_entry_path(raw: &[u8]) -> Result<(), CoreError> {
    let raw_str = std::str::from_utf8(raw).map_err(|_| invalid_data("non-UTF-8 ZIP entry path"))?;
    if raw_str.is_empty()
        || raw_str.starts_with('/')
        || raw_str.starts_with('\\')
        || raw_str.contains('\\')
        || raw_str.contains(':')
        || raw_str.contains('\0')
        || raw_str.contains("..")
        || raw_str.split(['/', '\\']).any(|seg| seg == "..")
    {
        return Err(invalid_data(format!("unsafe ZIP entry path `{raw_str}`")));
    }
    Ok(())
}

fn invalid_data(msg: impl Into<String>) -> CoreError {
    CoreError::Io(Error::new(ErrorKind::InvalidData, msg.into()))
}

/// Inspects a `.sketch` ZIP+JSON file confined within `safe_root`.
pub fn inspect_sketch_file(
    safe_root: &SafeRoot,
    path: &Path,
) -> Result<SketchDocumentSummary, CoreError> {
    let resolved = safe_root.resolve(path)?;
    let meta = std::fs::metadata(&resolved)?;
    if !meta.is_file() {
        return Err(CoreError::Io(Error::new(
            ErrorKind::InvalidInput,
            format!("not a regular file: {}", path.display()),
        )));
    }
    if meta.len() > MAX_ARCHIVE_BYTES {
        return Err(invalid_data(format!(
            "sketch archive exceeds 32 MiB limit ({} bytes): {}",
            meta.len(),
            path.display()
        )));
    }

    let bytes = std::fs::read(&resolved)?;
    inspect_sketch_bytes(&path.display().to_string(), &bytes)
}

/// Inspects in-memory `.sketch` ZIP+JSON bytes with strict decompression bomb limits.
pub fn inspect_sketch_bytes(
    display_path: &str,
    bytes: &[u8],
) -> Result<SketchDocumentSummary, CoreError> {
    if bytes.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err(invalid_data(format!(
            "sketch archive exceeds 32 MiB limit ({} bytes)",
            bytes.len()
        )));
    }

    let archive =
        ZipArchive::from_slice(bytes).map_err(|_| invalid_data("invalid .sketch ZIP archive"))?;

    let mut entry_count = 0usize;
    let mut total_decompressed = 0usize;
    let mut meta_json: Option<Value> = None;
    let mut document_json: Option<Value> = None;
    let mut pages_map: BTreeMap<String, Value> = BTreeMap::new();

    for entry_res in archive.entries() {
        entry_count += 1;
        if entry_count > MAX_ZIP_ENTRIES {
            return Err(invalid_data(format!(
                "sketch archive exceeds maximum entry limit of {MAX_ZIP_ENTRIES}"
            )));
        }

        let entry = entry_res.map_err(|_| invalid_data("malformed ZIP entry header"))?;
        validate_raw_zip_entry_path(entry.file_path().as_bytes())?;
        let normalized = entry
            .file_path()
            .try_normalize()
            .map_err(|_| invalid_data("invalid ZIP entry path"))?;
        let name = normalized.as_str();
        if name.starts_with('/') || name.starts_with('\\') || name.contains("..") {
            return Err(invalid_data(format!("unsafe ZIP entry path `{name}`")));
        }

        if entry.file_path().is_dir() {
            continue;
        }

        let method = entry.compression_method();
        let hint = entry.uncompressed_size_hint();
        let wayfinder = entry.wayfinder();

        if name == "meta.json" {
            meta_json = Some(decode_zip_json_entry(
                &archive,
                method,
                hint,
                wayfinder,
                name,
                &mut total_decompressed,
            )?);
        } else if name == "document.json" {
            document_json = Some(decode_zip_json_entry(
                &archive,
                method,
                hint,
                wayfinder,
                name,
                &mut total_decompressed,
            )?);
        } else if name.starts_with("pages/") && name.ends_with(".json") {
            let page_val = decode_zip_json_entry(
                &archive,
                method,
                hint,
                wayfinder,
                name,
                &mut total_decompressed,
            )?;
            pages_map.insert(name.to_owned(), page_val);
        }
    }

    if meta_json.is_none() && document_json.is_none() && pages_map.is_empty() {
        return Err(invalid_data(
            "archive is not a valid .sketch document (missing meta.json, document.json, and pages)",
        ));
    }

    let app_version = meta_json.as_ref().and_then(extract_app_version);
    let text_styles = document_json
        .as_ref()
        .map(extract_text_styles)
        .unwrap_or_default();
    let colors = document_json
        .as_ref()
        .map(extract_colors)
        .unwrap_or_default();

    let ordered_pages = order_pages(document_json.as_ref(), pages_map);
    let mut pages = Vec::with_capacity(ordered_pages.len());
    let mut symbol_count = 0usize;

    for (entry_name, page_val) in ordered_pages {
        let fallback_id = entry_name
            .strip_prefix("pages/")
            .and_then(|s| s.strip_suffix(".json"))
            .unwrap_or(&entry_name);
        let id = page_val
            .get("do_objectID")
            .and_then(Value::as_str)
            .unwrap_or(fallback_id)
            .to_owned();
        let name = page_val
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();

        let mut layers = Vec::new();
        if let Some(raw_layers) = page_val.get("layers").and_then(Value::as_array) {
            collect_layers(raw_layers, 0, &mut layers, &mut symbol_count)?;
        }

        pages.push(SketchPageSummary {
            id,
            name,
            layer_count: layers.len(),
            layers,
        });
    }

    Ok(SketchDocumentSummary {
        path: display_path.to_owned(),
        app_version,
        page_count: pages.len(),
        symbol_count,
        pages,
        text_styles,
        colors,
    })
}

fn decode_zip_json_entry(
    archive: &ZipSliceArchive<&[u8]>,
    method: CompressionMethod,
    hint: u64,
    wayfinder: ZipArchiveEntryWayfinder,
    name: &str,
    total_decompressed: &mut usize,
) -> Result<Value, CoreError> {
    let remaining_total = MAX_TOTAL_DECOMPRESSED_BYTES.saturating_sub(*total_decompressed);
    let max_for_entry = MAX_ENTRY_DECOMPRESSED_BYTES.min(remaining_total);

    if hint > max_for_entry as u64 {
        return Err(invalid_data(format!(
            "zip entry `{name}` exceeds decompressed size limit ({hint} > {max_for_entry} bytes)"
        )));
    }

    let raw = archive
        .get_entry(wayfinder)
        .map_err(|_| invalid_data(format!("failed to read zip entry `{name}`")))?
        .data();

    let decoded = match method {
        CompressionMethod::STORE => {
            if raw.len() > max_for_entry {
                return Err(invalid_data(format!(
                    "stored zip entry `{name}` exceeds size limit ({} > {max_for_entry} bytes)",
                    raw.len()
                )));
            }
            raw.to_vec()
        }
        CompressionMethod::DEFLATE => {
            miniz_oxide::inflate::decompress_to_vec_with_limit(raw, max_for_entry).map_err(|_| {
                invalid_data(format!(
                    "deflated zip entry `{name}` failed decompression or exceeded {max_for_entry} byte limit"
                ))
            })?
        }
        other => {
            return Err(invalid_data(format!(
                "unsupported compression method {other:?} for `{name}`"
            )));
        }
    };

    *total_decompressed = total_decompressed
        .checked_add(decoded.len())
        .filter(|&sum| sum <= MAX_TOTAL_DECOMPRESSED_BYTES)
        .ok_or_else(|| invalid_data("sketch archive exceeds 16 MiB total decompressed limit"))?;

    serde_json::from_slice(&decoded)
        .map_err(|err| invalid_data(format!("invalid JSON in `{name}`: {err}")))
}

fn extract_app_version(meta: &Value) -> Option<String> {
    match meta.get("appVersion") {
        Some(Value::String(ver)) => Some(ver.clone()),
        Some(Value::Number(ver)) => Some(ver.to_string()),
        _ => None,
    }
}

fn extract_text_styles(doc: &Value) -> Vec<SketchTextStyleSummary> {
    let Some(objects) = doc
        .pointer("/layerTextStyles/objects")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    objects
        .iter()
        .map(|obj| {
            let id = obj
                .get("do_objectID")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let attrs = obj
                .pointer(
                    "/value/textStyle/encodedAttributes/MSAttributedStringFontAttribute/attributes",
                )
                .or_else(|| {
                    obj.pointer(
                        "/value/textStyle/encodedAttributes/MSAttributedStringFontAttribute/fontDescriptor/attributes",
                    )
                });
            let font_family = attrs
                .and_then(|a| a.get("name"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let font_size = attrs
                .and_then(|a| a.get("size"))
                .and_then(Value::as_f64);

            SketchTextStyleSummary {
                id,
                name,
                font_family,
                font_size,
            }
        })
        .collect()
}

fn extract_colors(doc: &Value) -> Vec<SketchColorSummary> {
    let mut colors = Vec::new();

    if let Some(assets) = doc.pointer("/assets/colorAssets").and_then(Value::as_array) {
        for (idx, item) in assets.iter().enumerate() {
            if let Some(color) = item.get("color").and_then(parse_sketch_color) {
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("color-{idx}"), ToOwned::to_owned);
                colors.push(SketchColorSummary { name, color });
            }
        }
    }

    if let Some(swatches) = doc
        .pointer("/sharedSwatches/objects")
        .and_then(Value::as_array)
    {
        for (idx, item) in swatches.iter().enumerate() {
            let color_val = item.get("value").or_else(|| item.get("color"));
            if let Some(color) = color_val.and_then(parse_sketch_color) {
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("swatch-{idx}"), ToOwned::to_owned);
                colors.push(SketchColorSummary { name, color });
            }
        }
    }

    if let Some(raw_colors) = doc.pointer("/assets/colors").and_then(Value::as_array) {
        for (idx, item) in raw_colors.iter().enumerate() {
            if let Some(color) = parse_sketch_color(item) {
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("asset-color-{idx}"), ToOwned::to_owned);
                colors.push(SketchColorSummary { name, color });
            }
        }
    }

    colors
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "RgbaColor stores normalized f32 channel values matching PatchOp"
)]
fn parse_sketch_color(val: &Value) -> Option<RgbaColor> {
    let r = val.get("red").and_then(Value::as_f64)? as f32;
    let g = val.get("green").and_then(Value::as_f64)? as f32;
    let b = val.get("blue").and_then(Value::as_f64)? as f32;
    let a = val.get("alpha").and_then(Value::as_f64).unwrap_or(1.0) as f32;
    if !(r.is_finite() && g.is_finite() && b.is_finite() && a.is_finite()) {
        return None;
    }
    Some(RgbaColor { r, g, b, a })
}

fn order_pages(
    doc_json: Option<&Value>,
    mut pages_map: BTreeMap<String, Value>,
) -> Vec<(String, Value)> {
    let mut ordered = Vec::new();
    if let Some(refs) = doc_json
        .and_then(|doc| doc.get("pages"))
        .and_then(Value::as_array)
    {
        for entry in refs {
            let Some(raw_ref) = entry.get("_ref").and_then(Value::as_str) else {
                continue;
            };
            let key = if raw_ref.ends_with(".json") {
                raw_ref.to_owned()
            } else {
                format!("{raw_ref}.json")
            };
            if let Some(page_val) = pages_map.remove(&key) {
                ordered.push((key, page_val));
            }
        }
    }
    ordered.extend(pages_map);
    ordered
}

fn collect_layers(
    raw_layers: &[Value],
    depth: usize,
    out: &mut Vec<SketchLayerSummary>,
    symbol_count: &mut usize,
) -> Result<(), CoreError> {
    if depth > MAX_LAYER_DEPTH {
        return Err(invalid_data(format!(
            "sketch layer nesting exceeds maximum depth of {MAX_LAYER_DEPTH}"
        )));
    }

    for layer in raw_layers {
        let id = layer
            .get("do_objectID")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let name = layer
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let kind = layer
            .get("_class")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        let bounds = layer.get("frame").and_then(parse_frame_bounds);
        let is_symbol_master = kind == "symbolMaster";
        if is_symbol_master {
            *symbol_count += 1;
        }

        out.push(SketchLayerSummary {
            id,
            name,
            kind,
            depth,
            bounds,
            is_symbol_master,
        });

        if let Some(children) = layer.get("layers").and_then(Value::as_array) {
            collect_layers(children, depth + 1, out, symbol_count)?;
        }
    }

    Ok(())
}

fn parse_frame_bounds(frame: &Value) -> Option<NodeBounds> {
    let x = frame.get("x").and_then(Value::as_f64)?;
    let y = frame.get("y").and_then(Value::as_f64)?;
    let width = frame.get("width").and_then(Value::as_f64)?;
    let height = frame.get("height").and_then(Value::as_f64)?;
    Some(NodeBounds {
        x,
        y,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::PathBuf;

    use rawzip::{CompressionMethod, DataDescriptorOutput, ZipArchiveWriter};

    use super::*;
    use crate::contract::DocumentEngine;
    use crate::fig_engine::FigDocumentEngine;

    fn must<T, E: std::fmt::Debug>(res: Result<T, E>) -> T {
        match res {
            Ok(val) => val,
            Err(err) => panic!("unexpected error: {err:?}"),
        }
    }

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("open-pencil-core-sketch-{label}"));
            let _ = std::fs::remove_dir_all(&path);
            must(std::fs::create_dir_all(&path));
            Self { path }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    fn build_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut writer = ZipArchiveWriter::new(&mut out);
        for &(name, data, deflate) in entries {
            if deflate {
                let compressed = miniz_oxide::deflate::compress_to_vec(data, 6);
                let (mut file_writer, _cfg) = must(
                    writer
                        .new_file(name)
                        .compression_method(CompressionMethod::DEFLATE)
                        .start(),
                );
                must(file_writer.write_all(&compressed));
                must(file_writer.finish(DataDescriptorOutput::new(crc32(data), data.len() as u64)));
            } else {
                let (mut file_writer, cfg) = must(
                    writer
                        .new_file(name)
                        .compression_method(CompressionMethod::STORE)
                        .start(),
                );
                let mut data_writer = cfg.wrap(&mut file_writer);
                must(data_writer.write_all(data));
                let (_, desc) = must(data_writer.finish());
                must(file_writer.finish(desc));
            }
        }
        must(writer.finish());
        out
    }

    #[test]
    fn inspects_minimal_sketch_archive_and_enforces_safe_root() {
        let meta = br#"{"appVersion":"99.1","version":136}"#;
        let doc = br#"{
            "do_objectID":"doc-1",
            "pages":[{"_class":"MSJSONFileReference","_ref":"pages/page-1"}],
            "layerTextStyles":{
                "objects":[{
                    "do_objectID":"ts-1",
                    "name":"Heading/H1",
                    "value":{"textStyle":{"encodedAttributes":{
                        "MSAttributedStringFontAttribute":{"attributes":{"name":"Inter-Bold","size":24.0}}
                    }}}
                }]
            },
            "assets":{
                "colorAssets":[{
                    "name":"brand/primary",
                    "color":{"red":0.25,"green":0.5,"blue":0.75,"alpha":1.0}
                }]
            }
        }"#;
        let page1 = br#"{
            "do_objectID":"page-1",
            "name":"Components",
            "_class":"page",
            "layers":[
                {
                    "do_objectID":"sym-1",
                    "name":"Button/Primary",
                    "_class":"symbolMaster",
                    "frame":{"x":10.0,"y":20.0,"width":120.0,"height":44.0},
                    "layers":[
                        {
                            "do_objectID":"txt-1",
                            "name":"Label",
                            "_class":"text",
                            "frame":{"x":16.0,"y":12.0,"width":88.0,"height":20.0}
                        }
                    ]
                },
                {
                    "do_objectID":"art-1",
                    "name":"Home",
                    "_class":"artboard",
                    "frame":{"x":200.0,"y":0.0,"width":390.0,"height":844.0}
                }
            ]
        }"#;

        let sketch_bytes = build_zip(&[
            ("meta.json", meta, true),
            ("document.json", doc, true),
            ("pages/page-1.json", page1, true),
        ]);

        let temp = TempDirGuard::new("valid-and-escape");
        let ws = temp.path.join("ws");
        let outside = temp.path.join("outside");
        must(std::fs::create_dir_all(&ws));
        must(std::fs::create_dir_all(&outside));
        must(std::fs::write(ws.join("minimal.sketch"), &sketch_bytes));
        must(std::fs::write(outside.join("secret.sketch"), &sketch_bytes));

        let engine = FigDocumentEngine::new(must(SafeRoot::new(&ws)));
        let report = must(engine.sketch_inspect(Path::new("minimal.sketch")));

        assert_eq!(report.path, "minimal.sketch");
        assert_eq!(report.app_version.as_deref(), Some("99.1"));
        assert_eq!(report.page_count, 1);
        assert_eq!(report.symbol_count, 1);
        assert_eq!(report.text_styles.len(), 1);
        assert_eq!(report.text_styles[0].name, "Heading/H1");
        assert_eq!(
            report.text_styles[0].font_family.as_deref(),
            Some("Inter-Bold")
        );
        assert_eq!(report.text_styles[0].font_size, Some(24.0));
        assert_eq!(report.colors.len(), 1);
        assert_eq!(report.colors[0].name, "brand/primary");
        assert!((report.colors[0].color.r - 0.25).abs() < 1e-6);

        let page = &report.pages[0];
        assert_eq!(page.id, "page-1");
        assert_eq!(page.name, "Components");
        assert_eq!(page.layer_count, 3);
        assert!(page.layers[0].is_symbol_master);
        assert_eq!(page.layers[0].depth, 0);
        assert!(!page.layers[1].is_symbol_master);
        assert_eq!(page.layers[1].depth, 1);
        assert_eq!(
            page.layers[2].bounds,
            Some(NodeBounds {
                x: 200.0,
                y: 0.0,
                width: 390.0,
                height: 844.0,
            })
        );

        let escape_err = engine
            .sketch_inspect(Path::new("../outside/secret.sketch"))
            .unwrap_err();
        assert!(matches!(escape_err, CoreError::PathOutsideRoot(_)));
    }

    #[test]
    fn rejects_decompression_bombs_and_excessive_entries() {
        // 1. Entry exceeding 4 MiB decompressed limit.
        let huge_payload = vec![b' '; MAX_ENTRY_DECOMPRESSED_BYTES + 64];
        let huge_zip = build_zip(&[
            ("meta.json", br#"{"appVersion":"99"}"#, false),
            ("pages/huge.json", &huge_payload, true),
        ]);
        let err = inspect_sketch_bytes("huge.sketch", &huge_zip).unwrap_err();
        assert!(matches!(err, CoreError::Io(_)));

        // 2. Forged ZIP header lying about uncompressed size (real stream > 4 MiB).
        let compressed_huge = miniz_oxide::deflate::compress_to_vec(&huge_payload, 9);
        let mut forged_zip = Vec::new();
        {
            let mut writer = ZipArchiveWriter::new(&mut forged_zip);
            let (mut fw, _cfg) = must(
                writer
                    .new_file("pages/forged.json")
                    .compression_method(CompressionMethod::DEFLATE)
                    .start(),
            );
            must(fw.write_all(&compressed_huge));
            must(fw.finish(DataDescriptorOutput::new(crc32(&huge_payload), 128)));
            must(writer.finish());
        }
        let forged_err = inspect_sketch_bytes("forged.sketch", &forged_zip).unwrap_err();
        assert!(matches!(forged_err, CoreError::Io(_)));

        // 3. Total decompressed size exceeding 16 MiB across multiple valid <4 MiB entries.
        let chunk = vec![b'a'; 3 * 1024 * 1024];
        let mut many_pages = Vec::new();
        for i in 0..6 {
            let mut page = Vec::from(br#"{"do_objectID":"p","name":"P","layers":[],"pad":""#);
            page.extend_from_slice(&chunk);
            page.extend_from_slice(br#""}"#);
            many_pages.push((format!("pages/p{i}.json"), page));
        }
        let refs: Vec<(&str, &[u8], bool)> = many_pages
            .iter()
            .map(|(name, buf)| (name.as_str(), buf.as_slice(), true))
            .collect();
        let total_bomb = build_zip(&refs);
        let total_err = inspect_sketch_bytes("total-bomb.sketch", &total_bomb).unwrap_err();
        assert!(matches!(total_err, CoreError::Io(_)));

        // 4. More than 512 ZIP entries.
        let mut too_many = Vec::new();
        for i in 0..=MAX_ZIP_ENTRIES {
            too_many.push((format!("assets/e{i}.txt"), b"x".as_slice()));
        }
        let too_many_refs: Vec<(&str, &[u8], bool)> = too_many
            .iter()
            .map(|(name, buf)| (name.as_str(), *buf, false))
            .collect();
        let count_bomb = build_zip(&too_many_refs);
        let count_err = inspect_sketch_bytes("count-bomb.sketch", &count_bomb).unwrap_err();
        assert!(matches!(count_err, CoreError::Io(_)));
    }

    #[test]
    fn rejects_unsafe_raw_zip_entry_paths_before_normalization() {
        for bad_path in [
            "../meta.json",
            "/meta.json",
            "pages/../meta.json",
            "\\meta.json",
            "pages\\sub.json",
            "C:/meta.json",
            "foo\0bar.json",
        ] {
            let placeholder = "a".repeat(bad_path.len());
            let mut zip = build_zip(&[(&placeholder, br#"{"appVersion":"99.1"}"#, false)]);
            let needle = placeholder.as_bytes();
            let replacement = bad_path.as_bytes();
            let mut replaced = 0usize;
            for i in 0..=zip.len().saturating_sub(needle.len()) {
                if &zip[i..i + needle.len()] == needle {
                    zip[i..i + needle.len()].copy_from_slice(replacement);
                    replaced += 1;
                }
            }
            assert!(
                replaced >= 2,
                "expected local+central headers patched for `{bad_path}`"
            );
            let err = inspect_sketch_bytes("malicious.sketch", &zip)
                .expect_err("unsafe raw ZIP entry path must be rejected");
            assert!(
                matches!(err, CoreError::Io(_)),
                "unexpected error for `{bad_path}`: {err}"
            );
        }
    }
}
