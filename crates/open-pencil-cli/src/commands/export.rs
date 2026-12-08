use std::path::Path;

use open_pencil_core::{DocumentEngine, SafeRoot};
use open_pencil_lua::PluginHostApi;
use serde_json::{Value, json};

use crate::commands::{b64, doc_ops};
use crate::format::{self, ExportArtifactReport};
use crate::{Cli, CliError, rel_path_for_lua};

/// Keys a `pptx` plugin result may use to carry the base64-encoded ZIP payload.
const PPTX_PAYLOAD_KEYS: &[&str] = &["zip_base64", "data", "base64", "output_base64", "output"];

/// Executes `export`, routing `pdf` to the core engine, `pptx` to the Lua `pptx` plugin, and
/// every other format to the Lua `export` plugin.
pub(crate) fn execute_export<D: DocumentEngine, P: PluginHostApi>(
    cli: &Cli,
    engine: &D,
    plugins: &P,
    file: &Path,
    format_name: &str,
    page: usize,
    output: Option<&Path>,
) -> Result<String, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    let input_path = safe_root.resolve(file)?;
    let output_path = output.map(|out| safe_root.resolve(out)).transpose()?;

    match format_name.to_ascii_lowercase().as_str() {
        "pdf" => export_pdf(cli, engine, &input_path, page, output_path.as_deref()),
        "pptx" => export_pptx(
            cli,
            plugins,
            &safe_root,
            &input_path,
            page,
            output_path.as_deref(),
        ),
        _ => export_via_plugin(
            cli,
            plugins,
            &safe_root,
            &input_path,
            format_name,
            page,
            output_path.as_deref(),
        ),
    }
}

#[cfg(feature = "pdf")]
fn export_pdf<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    input_path: &Path,
    page: usize,
    output_path: Option<&Path>,
) -> Result<String, CliError> {
    let pdf = engine.export_pdf_bytes(input_path, page, 1.0)?;
    if !pdf.starts_with(b"%PDF-") {
        return Err(CliError::Tool(
            "PDF exporter returned bytes without a %PDF- header".to_owned(),
        ));
    }
    if let Some(out) = output_path {
        doc_ops::write_bytes_creating_parents(out, &pdf)?;
    }
    let report = ExportArtifactReport {
        format: "pdf".to_owned(),
        input_path: input_path.display().to_string(),
        output_path: output_path.map(|out| out.display().to_string()),
        page_index: page,
        bytes: pdf.len(),
        mime_type: "application/pdf".to_owned(),
        written: output_path.is_some(),
    };
    format::render_output(cli.json, &report, format::format_export_artifact)
}

#[cfg(not(feature = "pdf"))]
fn export_pdf<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    input_path: &Path,
    page: usize,
    output_path: Option<&Path>,
) -> Result<String, CliError> {
    let _ = (cli, engine, input_path, page, output_path);
    Err(CliError::InvalidArgument(
        "`--format pdf` requires building openpencil with the `pdf` cargo feature".to_owned(),
    ))
}

fn export_pptx<P: PluginHostApi>(
    cli: &Cli,
    plugins: &P,
    safe_root: &SafeRoot,
    input_path: &Path,
    page: usize,
    output_path: Option<&Path>,
) -> Result<String, CliError> {
    let payload = json!({
        "file": rel_path_for_lua(safe_root, input_path),
        "page": page,
    });
    let raw = plugins.run_command("pptx", "export", payload)?;
    let encoded = PPTX_PAYLOAD_KEYS
        .iter()
        .find_map(|key| raw.get(*key).and_then(Value::as_str))
        .ok_or_else(|| {
            CliError::Tool(
                "pptx plugin result did not contain a base64 ZIP payload (`zip_base64`)".to_owned(),
            )
        })?;
    let zip = b64::decode(encoded)?;
    if !zip.starts_with(b"PK\x03\x04") {
        return Err(CliError::Tool(
            "pptx plugin payload is not a ZIP archive".to_owned(),
        ));
    }
    if let Some(out) = output_path {
        doc_ops::write_bytes_creating_parents(out, &zip)?;
    }
    let report = ExportArtifactReport {
        format: "pptx".to_owned(),
        input_path: input_path.display().to_string(),
        output_path: output_path.map(|out| out.display().to_string()),
        page_index: page,
        bytes: zip.len(),
        mime_type: "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            .to_owned(),
        written: output_path.is_some(),
    };
    format::render_output(cli.json, &report, format::format_export_artifact)
}

fn export_via_plugin<P: PluginHostApi>(
    cli: &Cli,
    plugins: &P,
    safe_root: &SafeRoot,
    input_path: &Path,
    format_name: &str,
    page: usize,
    output_path: Option<&Path>,
) -> Result<String, CliError> {
    let payload = json!({
        "file": rel_path_for_lua(safe_root, input_path),
        "format": format_name,
        "page": page,
    });
    let raw = plugins.run_command("export", "outline", payload)?;

    if let Some(out) = output_path {
        let text = raw.get("output").and_then(Value::as_str).ok_or_else(|| {
            CliError::Tool(format!(
                "export plugin returned no text output for format `{format_name}`"
            ))
        })?;
        doc_ops::write_bytes_creating_parents(out, text.as_bytes())?;
        let report = ExportArtifactReport {
            format: format_name.to_owned(),
            input_path: input_path.display().to_string(),
            output_path: Some(out.display().to_string()),
            page_index: page,
            bytes: text.len(),
            mime_type: "text/plain".to_owned(),
            written: true,
        };
        return format::render_output(cli.json, &report, format::format_export_artifact);
    }

    if cli.json {
        format::format_json_value(&raw)
    } else {
        format::format_plugin_output(&raw)
    }
}
