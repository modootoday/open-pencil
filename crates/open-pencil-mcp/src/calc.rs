use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::tools::ToolDispatchError;

/// Executes deterministic design math calculations for the `fig_calc` tool.
pub(crate) fn evaluate_calc(args: &Map<String, Value>) -> Result<Value, ToolDispatchError> {
    let operation = args
        .get("operation")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolDispatchError::InvalidParams("missing string argument `operation`".to_owned())
        })?;

    match operation {
        "contrast_ratio" => calc_contrast_ratio(args),
        "spacing_check" => calc_spacing_check(args),
        "px_to_rem" => calc_px_to_rem(args),
        "rem_to_px" => calc_rem_to_px(args),
        "aspect_ratio" => calc_aspect_ratio(args),
        other => Err(ToolDispatchError::InvalidParams(format!(
            "unsupported calc operation `{other}` (expected contrast_ratio, spacing_check, px_to_rem, rem_to_px, or aspect_ratio)"
        ))),
    }
}

fn calc_contrast_ratio(args: &Map<String, Value>) -> Result<Value, ToolDispatchError> {
    let fg_raw = required_color_arg(args, "foreground", "fg")?;
    let bg_raw = required_color_arg(args, "background", "bg")?;
    let (fg_norm, fg_rgb) = parse_hex_rgb(&fg_raw)?;
    let (bg_norm, bg_rgb) = parse_hex_rgb(&bg_raw)?;

    let lum_fg = relative_luminance(fg_rgb[0], fg_rgb[1], fg_rgb[2]);
    let lum_bg = relative_luminance(bg_rgb[0], bg_rgb[1], bg_rgb[2]);
    let (lighter, darker) = if lum_fg >= lum_bg {
        (lum_fg, lum_bg)
    } else {
        (lum_bg, lum_fg)
    };
    let ratio = (lighter + 0.05) / (darker + 0.05);
    let level = if ratio >= 7.0 {
        "AAA"
    } else if ratio >= 4.5 {
        "AA"
    } else if ratio >= 3.0 {
        "AA Large"
    } else {
        "FAIL"
    };

    Ok(json!({
        "operation": "contrast_ratio",
        "foreground": fg_norm,
        "background": bg_norm,
        "foreground_luminance": lum_fg,
        "background_luminance": lum_bg,
        "ratio": ratio,
        "aa_normal": ratio >= 4.5,
        "aa_large": ratio >= 3.0,
        "aa_ui": ratio >= 3.0,
        "aaa_normal": ratio >= 7.0,
        "aaa_large": ratio >= 4.5,
        "level": level,
    }))
}

#[derive(Serialize)]
struct SpacingItem {
    value: f64,
    base: f64,
    aligned: bool,
    nearest: f64,
    delta: f64,
    multiplier: f64,
}

fn calc_spacing_check(args: &Map<String, Value>) -> Result<Value, ToolDispatchError> {
    let base = optional_positive_f64(args, "base")?.unwrap_or(8.0);
    let has_single = args.get("value").is_some_and(|v| !v.is_null());
    let has_many = args.get("values").is_some_and(|v| !v.is_null());

    if has_many {
        let arr = args
            .get("values")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                ToolDispatchError::InvalidParams(
                    "argument `values` must be an array of numbers".to_owned(),
                )
            })?;
        if arr.is_empty() {
            return Err(ToolDispatchError::InvalidParams(
                "argument `values` must not be empty".to_owned(),
            ));
        }
        let mut items = Vec::with_capacity(arr.len());
        for entry in arr {
            let v = entry.as_f64().filter(|n| n.is_finite()).ok_or_else(|| {
                ToolDispatchError::InvalidParams(
                    "argument `values` entries must be finite numbers".to_owned(),
                )
            })?;
            items.push(build_spacing_item(v, base));
        }
        let all_aligned = items.iter().all(|item| item.aligned);
        return Ok(json!({
            "operation": "spacing_check",
            "base": base,
            "all_aligned": all_aligned,
            "items": items,
        }));
    }

    if has_single {
        let value = required_finite_f64(args, "value")?;
        let item = build_spacing_item(value, base);
        return Ok(json!({
            "operation": "spacing_check",
            "value": item.value,
            "base": item.base,
            "aligned": item.aligned,
            "nearest": item.nearest,
            "delta": item.delta,
            "multiplier": item.multiplier,
        }));
    }

    Err(ToolDispatchError::InvalidParams(
        "spacing_check requires numeric `value` or `values`".to_owned(),
    ))
}

fn build_spacing_item(value: f64, base: f64) -> SpacingItem {
    let multiplier = value / base;
    let nearest = multiplier.round() * base;
    let delta = nearest - value;
    let aligned = delta.abs() <= 1e-6;
    SpacingItem {
        value,
        base,
        aligned,
        nearest,
        delta,
        multiplier,
    }
}

fn calc_px_to_rem(args: &Map<String, Value>) -> Result<Value, ToolDispatchError> {
    let value = required_finite_f64(args, "value")?;
    let base_font_size = resolve_base_font_size(args)?;
    let rem = value / base_font_size;
    Ok(json!({
        "operation": "px_to_rem",
        "px": value,
        "rem": rem,
        "base_font_size": base_font_size,
        "css": format!("{}rem", format_clean_number(rem)),
    }))
}

fn calc_rem_to_px(args: &Map<String, Value>) -> Result<Value, ToolDispatchError> {
    let value = required_finite_f64(args, "value")?;
    let base_font_size = resolve_base_font_size(args)?;
    let px = value * base_font_size;
    Ok(json!({
        "operation": "rem_to_px",
        "rem": value,
        "px": px,
        "base_font_size": base_font_size,
        "css": format!("{}px", format_clean_number(px)),
    }))
}

fn calc_aspect_ratio(args: &Map<String, Value>) -> Result<Value, ToolDispatchError> {
    let width = required_positive_f64(args, "width")?;
    let height = required_positive_f64(args, "height")?;
    let decimal = width / height;
    let orientation = if (width - height).abs() < 1e-9 {
        "square"
    } else if width > height {
        "landscape"
    } else {
        "portrait"
    };

    let (ratio_width, ratio_height, simplified) = simplify_ratio(width, height).map_or_else(
        || {
            (
                None,
                None,
                format!(
                    "{}:1",
                    format_clean_number((decimal * 1000.0).round() / 1000.0)
                ),
            )
        },
        |(rw, rh)| (Some(rw), Some(rh), format!("{rw}:{rh}")),
    );

    let mut out = json!({
        "operation": "aspect_ratio",
        "width": width,
        "height": height,
        "decimal": decimal,
        "simplified": simplified,
        "ratio_width": ratio_width,
        "ratio_height": ratio_height,
        "orientation": orientation,
    });

    if let Some(target_w) = optional_positive_f64(args, "target_width")?
        && let Some(obj) = out.as_object_mut()
    {
        obj.insert("target_width".to_owned(), json!(target_w));
        obj.insert("computed_height".to_owned(), json!(target_w / decimal));
    }
    if let Some(target_h) = optional_positive_f64(args, "target_height")?
        && let Some(obj) = out.as_object_mut()
    {
        obj.insert("target_height".to_owned(), json!(target_h));
        obj.insert("computed_width".to_owned(), json!(target_h * decimal));
    }

    Ok(out)
}

fn simplify_ratio(width: f64, height: f64) -> Option<(u64, u64)> {
    // Scale by 1000 when finite decimals have at most 3 fractional digits so 1.5:1 -> 3:2.
    let w_scaled = width * 1000.0;
    let h_scaled = height * 1000.0;
    if w_scaled > 1e15 || h_scaled > 1e15 {
        return None;
    }
    let w_round = w_scaled.round();
    let h_round = h_scaled.round();
    if (w_scaled - w_round).abs() > 1e-6 || (h_scaled - h_round).abs() > 1e-6 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "values are verified positive and bounded below 1e15 before integer conversion"
    )]
    let (wi, hi) = (w_round as u64, h_round as u64);
    if wi == 0 || hi == 0 {
        return None;
    }
    let divisor = gcd(wi, hi);
    Some((wi / divisor, hi / divisor))
}

const fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

fn resolve_base_font_size(args: &Map<String, Value>) -> Result<f64, ToolDispatchError> {
    if let Some(size) = optional_positive_f64(args, "base_font_size")? {
        return Ok(size);
    }
    if let Some(size) = optional_positive_f64(args, "base")? {
        return Ok(size);
    }
    Ok(16.0)
}

fn required_color_arg(
    args: &Map<String, Value>,
    primary: &str,
    alias: &str,
) -> Result<String, ToolDispatchError> {
    let raw = match args.get(primary).or_else(|| args.get(alias)) {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_owned(),
        Some(Value::String(_)) => {
            return Err(ToolDispatchError::InvalidParams(format!(
                "argument `{primary}` must not be empty"
            )));
        }
        Some(_) => {
            return Err(ToolDispatchError::InvalidParams(format!(
                "argument `{primary}` must be a #RRGGBB hex string"
            )));
        }
        None => {
            return Err(ToolDispatchError::InvalidParams(format!(
                "missing string argument `{primary}`"
            )));
        }
    };
    Ok(raw)
}

fn parse_hex_rgb(raw: &str) -> Result<(String, [u8; 3]), ToolDispatchError> {
    let hex = raw.strip_prefix('#').unwrap_or(raw);
    if hex.len() != 6 || !hex.is_ascii() {
        return Err(ToolDispatchError::InvalidParams(format!(
            "invalid hex color `{raw}` (expected #RRGGBB)"
        )));
    }
    let r = u8::from_str_radix(&hex[0..2], 16)
        .map_err(|_| ToolDispatchError::InvalidParams(format!("invalid hex color `{raw}`")))?;
    let g = u8::from_str_radix(&hex[2..4], 16)
        .map_err(|_| ToolDispatchError::InvalidParams(format!("invalid hex color `{raw}`")))?;
    let b = u8::from_str_radix(&hex[4..6], 16)
        .map_err(|_| ToolDispatchError::InvalidParams(format!("invalid hex color `{raw}`")))?;
    let normalized = format!("#{r:02x}{g:02x}{b:02x}");
    Ok((normalized, [r, g, b]))
}

fn srgb_channel_to_linear(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(r: u8, g: u8, b: u8) -> f64 {
    0.2126 * srgb_channel_to_linear(r)
        + 0.7152 * srgb_channel_to_linear(g)
        + 0.0722 * srgb_channel_to_linear(b)
}

fn required_finite_f64(args: &Map<String, Value>, key: &str) -> Result<f64, ToolDispatchError> {
    let val = args.get(key).ok_or_else(|| {
        ToolDispatchError::InvalidParams(format!("missing numeric argument `{key}`"))
    })?;
    val.as_f64().filter(|n| n.is_finite()).ok_or_else(|| {
        ToolDispatchError::InvalidParams(format!("argument `{key}` must be a finite number"))
    })
}

fn required_positive_f64(args: &Map<String, Value>, key: &str) -> Result<f64, ToolDispatchError> {
    let val = required_finite_f64(args, key)?;
    if val <= 0.0 {
        return Err(ToolDispatchError::InvalidParams(format!(
            "argument `{key}` must be greater than 0"
        )));
    }
    Ok(val)
}

fn optional_positive_f64(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<f64>, ToolDispatchError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(num)) => {
            let val = num
                .as_f64()
                .filter(|n| n.is_finite() && *n > 0.0)
                .ok_or_else(|| {
                    ToolDispatchError::InvalidParams(format!(
                        "argument `{key}` must be a finite number greater than 0"
                    ))
                })?;
            Ok(Some(val))
        }
        Some(_) => Err(ToolDispatchError::InvalidParams(format!(
            "argument `{key}` must be a finite number greater than 0"
        ))),
    }
}

fn format_clean_number(num: f64) -> String {
    if (num - num.round()).abs() < 1e-9 && num.abs() < 1e15 {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "integer-valued float bounded below 1e15 fits in i64"
        )]
        return format!("{}", num.round() as i64);
    }
    let s = format!("{num:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}
