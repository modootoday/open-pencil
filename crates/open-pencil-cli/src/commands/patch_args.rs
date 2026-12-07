use open_pencil_core::{CoreError, PatchOp, RgbaColor};

use crate::CliError;

/// Inputs collected from CLI flags for `Command::Patch`.
pub(crate) struct PatchFlagInputs<'a> {
    pub(crate) renames: &'a [String],
    pub(crate) set_texts: &'a [String],
    pub(crate) set_visibles: &'a [String],
    pub(crate) set_opacities: &'a [String],
    pub(crate) set_fills: &'a [String],
    pub(crate) set_bounds: &'a [String],
    pub(crate) set_radii: &'a [String],
    pub(crate) set_strokes: &'a [String],
    pub(crate) set_layouts: &'a [String],
    pub(crate) set_text_styles: &'a [String],
    pub(crate) set_var_bools: &'a [String],
    pub(crate) ops_json: Option<&'a str>,
}

fn split_kv_arg(raw: &str, flag: &str) -> Result<(String, String), CliError> {
    let Some((id, value)) = raw.split_once('=') else {
        return Err(CliError::Core(CoreError::InvalidPatch(format!(
            "invalid {flag} value `{raw}` (expected NODE_ID=VALUE)"
        ))));
    };
    if id.trim().is_empty() {
        return Err(CliError::Core(CoreError::InvalidPatch(format!(
            "empty node id in {flag} `{raw}`"
        ))));
    }
    Ok((id.trim().to_owned(), value.to_owned()))
}

fn parse_finite_f32(raw: &str, flag: &str) -> Result<f32, CliError> {
    let value = raw.trim().parse::<f32>().map_err(|_| {
        CliError::Core(CoreError::InvalidPatch(format!(
            "invalid float `{raw}` for {flag}"
        )))
    })?;
    if !value.is_finite() {
        return Err(CliError::Core(CoreError::InvalidPatch(format!(
            "non-finite float `{raw}` for {flag}"
        ))));
    }
    Ok(value)
}

fn parse_bool_value(raw: &str, flag: &str) -> Result<bool, CliError> {
    raw.trim().parse::<bool>().map_err(|_| {
        CliError::Core(CoreError::InvalidPatch(format!(
            "invalid boolean `{raw}` for {flag}"
        )))
    })
}

fn parse_optional_f32_slots(
    raw: &str,
    expected_max: usize,
    flag: &str,
) -> Result<Vec<Option<f32>>, CliError> {
    let parts: Vec<&str> = raw.split(',').collect();
    if parts.is_empty() || parts.len() > expected_max {
        return Err(CliError::Core(CoreError::InvalidPatch(format!(
            "invalid value `{raw}` for {flag} (expected 1..={expected_max} comma-separated fields)"
        ))));
    }
    let mut out = Vec::with_capacity(expected_max);
    for part in parts {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            out.push(None);
        } else {
            out.push(Some(parse_finite_f32(trimmed, flag)?));
        }
    }
    out.resize(expected_max, None);
    Ok(out)
}

fn parse_kv_f32_pairs(
    val: &str,
    flag: &str,
    mut apply: impl FnMut(&str, f32) -> Result<(), CliError>,
) -> Result<(), CliError> {
    for part in val.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((key, raw_num)) = trimmed.split_once('=') else {
            return Err(CliError::Core(CoreError::InvalidPatch(format!(
                "invalid key=value pair `{trimmed}` for {flag}"
            ))));
        };
        let parsed = parse_finite_f32(raw_num, flag)?;
        apply(&key.trim().to_ascii_lowercase(), parsed)?;
    }
    Ok(())
}

fn parse_bounds_op(node_id: String, val: &str) -> Result<PatchOp, CliError> {
    let flag = "--set-bounds";
    let (mut x, mut y, mut width, mut height) = (None, None, None, None);
    if val.contains('=') {
        parse_kv_f32_pairs(val, flag, |key, parsed| {
            match key {
                "x" => x = Some(parsed),
                "y" => y = Some(parsed),
                "w" | "width" => width = Some(parsed),
                "h" | "height" => height = Some(parsed),
                other => {
                    return Err(CliError::Core(CoreError::InvalidPatch(format!(
                        "unknown bounds field `{other}` in {flag} (expected x, y, w/width, h/height)"
                    ))));
                }
            }
            Ok(())
        })?;
    } else {
        let slots = parse_optional_f32_slots(val, 4, flag)?;
        (x, y, width, height) = (slots[0], slots[1], slots[2], slots[3]);
    }

    if x.is_none() && y.is_none() && width.is_none() && height.is_none() {
        return Err(CliError::Core(CoreError::InvalidPatch(format!(
            "{flag} requires at least one bound component (x, y, w, h)"
        ))));
    }

    Ok(PatchOp::SetBounds {
        node_id,
        x,
        y,
        width,
        height,
    })
}

fn parse_stroke_op(node_id: String, val: &str) -> Result<PatchOp, CliError> {
    let flag = "--set-stroke";
    let (hex_part, weight) = match val.split_once(':') {
        Some((hex, weight_raw)) => {
            if weight_raw.trim().is_empty() {
                return Err(CliError::Core(CoreError::InvalidPatch(format!(
                    "empty stroke weight in {flag} `{val}`"
                ))));
            }
            (hex.trim(), Some(parse_finite_f32(weight_raw, flag)?))
        }
        None => (val.trim(), None),
    };
    let color = RgbaColor::from_hex(hex_part)?;
    Ok(PatchOp::SetStroke {
        node_id,
        color,
        weight,
    })
}

fn parse_layout_op(node_id: String, val: &str) -> Result<PatchOp, CliError> {
    let flag = "--set-layout";
    let (mut gap, mut pt, mut pr, mut pb, mut pl) = (None, None, None, None, None);
    if val.contains('=') {
        parse_kv_f32_pairs(val, flag, |key, parsed| {
            match key {
                "gap" | "spacing" | "item_spacing" => gap = Some(parsed),
                "pt" | "padding_top" => pt = Some(parsed),
                "pr" | "padding_right" => pr = Some(parsed),
                "pb" | "padding_bottom" => pb = Some(parsed),
                "pl" | "padding_left" => pl = Some(parsed),
                other => {
                    return Err(CliError::Core(CoreError::InvalidPatch(format!(
                        "unknown layout field `{other}` in {flag} (expected gap, pt, pr, pb, pl)"
                    ))));
                }
            }
            Ok(())
        })?;
    } else {
        let slots = parse_optional_f32_slots(val, 5, flag)?;
        (gap, pt, pr, pb, pl) = (slots[0], slots[1], slots[2], slots[3], slots[4]);
    }

    if gap.is_none() && pt.is_none() && pr.is_none() && pb.is_none() && pl.is_none() {
        return Err(CliError::Core(CoreError::InvalidPatch(format!(
            "{flag} requires at least one layout field (gap, pt, pr, pb, pl)"
        ))));
    }

    Ok(PatchOp::SetAutoLayout {
        node_id,
        item_spacing: gap,
        padding_top: pt,
        padding_right: pr,
        padding_bottom: pb,
        padding_left: pl,
    })
}

fn parse_text_style_op(node_id: String, val: &str) -> Result<PatchOp, CliError> {
    let flag = "--set-text-style";
    let (mut size, mut lh, mut ls) = (None, None, None);
    if val.contains('=') {
        parse_kv_f32_pairs(val, flag, |key, parsed| {
            match key {
                "size" | "font_size" => size = Some(parsed),
                "lh" | "line_height" => lh = Some(parsed),
                "ls" | "letter_spacing" => ls = Some(parsed),
                other => {
                    return Err(CliError::Core(CoreError::InvalidPatch(format!(
                        "unknown text style field `{other}` in {flag} (expected size, lh, ls)"
                    ))));
                }
            }
            Ok(())
        })?;
    } else {
        let slots = parse_optional_f32_slots(val, 3, flag)?;
        (size, lh, ls) = (slots[0], slots[1], slots[2]);
    }

    if size.is_none() && lh.is_none() && ls.is_none() {
        return Err(CliError::Core(CoreError::InvalidPatch(format!(
            "{flag} requires at least one text style field (size, lh, ls)"
        ))));
    }

    Ok(PatchOp::SetTextStyle {
        node_id,
        font_size: size,
        line_height: lh,
        letter_spacing: ls,
    })
}

/// Parses CLI `--rename`, `--set-*`, and `--ops-json` inputs into `PatchOp` operations.
pub(crate) fn build_patch_ops(inputs: &PatchFlagInputs<'_>) -> Result<Vec<PatchOp>, CliError> {
    let mut ops = Vec::new();
    for raw in inputs.renames {
        let (node_id, name) = split_kv_arg(raw, "--rename")?;
        ops.push(PatchOp::RenameNode { node_id, name });
    }
    for raw in inputs.set_texts {
        let (node_id, characters) = split_kv_arg(raw, "--set-text")?;
        ops.push(PatchOp::SetText {
            node_id,
            characters,
        });
    }
    for raw in inputs.set_visibles {
        let (node_id, val) = split_kv_arg(raw, "--set-visible")?;
        let visible = parse_bool_value(&val, "--set-visible")?;
        ops.push(PatchOp::SetVisible { node_id, visible });
    }
    for raw in inputs.set_opacities {
        let (node_id, val) = split_kv_arg(raw, "--set-opacity")?;
        let opacity = parse_finite_f32(&val, "--set-opacity")?;
        ops.push(PatchOp::SetOpacity { node_id, opacity });
    }
    for raw in inputs.set_fills {
        let (node_id, val) = split_kv_arg(raw, "--set-fill")?;
        let color = RgbaColor::from_hex(&val)?;
        ops.push(PatchOp::SetSolidFill { node_id, color });
    }
    for raw in inputs.set_bounds {
        let (node_id, val) = split_kv_arg(raw, "--set-bounds")?;
        ops.push(parse_bounds_op(node_id, &val)?);
    }
    for raw in inputs.set_radii {
        let (node_id, val) = split_kv_arg(raw, "--set-radius")?;
        let radius = parse_finite_f32(&val, "--set-radius")?;
        ops.push(PatchOp::SetCornerRadius { node_id, radius });
    }
    for raw in inputs.set_strokes {
        let (node_id, val) = split_kv_arg(raw, "--set-stroke")?;
        ops.push(parse_stroke_op(node_id, &val)?);
    }
    for raw in inputs.set_layouts {
        let (node_id, val) = split_kv_arg(raw, "--set-layout")?;
        ops.push(parse_layout_op(node_id, &val)?);
    }
    for raw in inputs.set_text_styles {
        let (node_id, val) = split_kv_arg(raw, "--set-text-style")?;
        ops.push(parse_text_style_op(node_id, &val)?);
    }
    for raw in inputs.set_var_bools {
        let (node_id, val) = split_kv_arg(raw, "--set-var-bool")?;
        let value = parse_bool_value(&val, "--set-var-bool")?;
        ops.push(PatchOp::SetVariableBoolean { node_id, value });
    }
    if let Some(raw_json) = inputs.ops_json {
        let parsed: Vec<PatchOp> = serde_json::from_str(raw_json)?;
        ops.extend(parsed);
    }
    if ops.is_empty() {
        return Err(CliError::Core(CoreError::InvalidPatch(
            "no patch operations provided (pass --rename, --set-text, --set-visible, --set-opacity, --set-fill, --set-bounds, --set-radius, --set-stroke, --set-layout, --set-text-style, --set-var-bool, or --ops-json)".to_owned(),
        )));
    }
    Ok(ops)
}
