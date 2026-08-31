use font_kit::source::SystemSource;
use serde::Serialize;
use std::sync::OnceLock;

#[derive(Serialize, Clone)]
pub struct FontFamily {
    family: String,
    styles: Vec<String>,
}

static FONT_CACHE: OnceLock<Vec<FontFamily>> = OnceLock::new();

fn enumerate_system_fonts() -> Vec<FontFamily> {
    let source = SystemSource::new();
    let mut families: Vec<FontFamily> = Vec::new();

    if let Ok(family_names) = source.all_families() {
        for name in &family_names {
            if let Ok(handle) = source.select_family_by_name(name) {
                let styles: Vec<String> = handle
                    .fonts()
                    .iter()
                    .filter_map(|f| {
                        f.load().ok().map(|font| {
                            let props = font.properties();
                            let mut style = match props.weight.0 as i32 {
                                0..=150 => "Thin",
                                151..=250 => "ExtraLight",
                                251..=350 => "Light",
                                351..=450 => "Regular",
                                451..=550 => "Medium",
                                551..=650 => "SemiBold",
                                651..=750 => "Bold",
                                751..=850 => "ExtraBold",
                                _ => "Black",
                            }
                            .to_string();
                            if props.style == font_kit::properties::Style::Italic {
                                style.push_str(" Italic");
                            }
                            style
                        })
                    })
                    .collect();

                if !styles.is_empty() {
                    families.push(FontFamily {
                        family: name.clone(),
                        styles,
                    });
                }
            }
        }
    }

    families.sort_by(|a, b| a.family.cmp(&b.family));
    families
}

#[tauri::command]
pub async fn list_system_fonts() -> Vec<FontFamily> {
    if let Some(cached) = FONT_CACHE.get() {
        return cached.clone();
    }

    let families = tauri::async_runtime::spawn_blocking(enumerate_system_fonts)
        .await
        .unwrap_or_default();
    let _ = FONT_CACHE.set(families.clone());
    families
}

fn load_system_font_blocking(family: String, style: String) -> Result<Vec<u8>, String> {
    let source = SystemSource::new();
    let (family_handles, requires_alias_match) = match source.select_family_by_name(&family) {
        Ok(family_handle) => (family_handle.fonts().to_vec(), false),
        Err(_) => (source.all_fonts().unwrap_or_default(), true),
    };

    let is_italic = style.contains("Italic");
    let weight_str = style.replace(" Italic", "");
    let weight = match weight_str.as_str() {
        "Thin" => font_kit::properties::Weight::THIN,
        "ExtraLight" => font_kit::properties::Weight::EXTRA_LIGHT,
        "Light" => font_kit::properties::Weight::LIGHT,
        "Regular" | "" => font_kit::properties::Weight::NORMAL,
        "Medium" => font_kit::properties::Weight::MEDIUM,
        "SemiBold" => font_kit::properties::Weight::SEMIBOLD,
        "Bold" => font_kit::properties::Weight::BOLD,
        "ExtraBold" => font_kit::properties::Weight::EXTRA_BOLD,
        "Black" => font_kit::properties::Weight::BLACK,
        _ => font_kit::properties::Weight::NORMAL,
    };
    let style_prop = if is_italic {
        font_kit::properties::Style::Italic
    } else {
        font_kit::properties::Style::Normal
    };

    for handle in &family_handles {
        if let Ok(font) = handle.load() {
            if requires_alias_match
                && !font_name_matches(
                    &font.family_name(),
                    &font.full_name(),
                    font.postscript_name().as_deref(),
                    &family,
                )
            {
                continue;
            }
            let props = font.properties();
            let w_diff = (props.weight.0 - weight.0).abs();
            if w_diff < 50.0 && props.style == style_prop {
                if let Some(data) = font.copy_font_data() {
                    return Ok((*data).clone());
                }
            }
        }
    }

    Err(format!("Font face not found: {family} {style}"))
}

fn font_name_matches(
    canonical_family: &str,
    full_name: &str,
    postscript_name: Option<&str>,
    requested_family: &str,
) -> bool {
    if canonical_family.eq_ignore_ascii_case(requested_family)
        || full_name.eq_ignore_ascii_case(requested_family)
    {
        return true;
    }

    if let Some(suffix) = full_name.get(requested_family.len()..) {
        let has_requested_prefix = full_name
            .get(..requested_family.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(requested_family));
        let has_name_boundary = suffix
            .chars()
            .next()
            .is_some_and(|character| matches!(character, ' ' | '-' | '_'));
        if has_requested_prefix && has_name_boundary {
            return true;
        }
    }

    let requested = compact_font_name(requested_family);
    postscript_name
        .map(compact_font_name)
        .is_some_and(|name| name == requested || name.starts_with(&requested))
}

fn compact_font_name(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[tauri::command]
pub async fn load_system_font(
    family: String,
    style: String,
) -> Result<tauri::ipc::Response, String> {
    let data =
        tauri::async_runtime::spawn_blocking(move || load_system_font_blocking(family, style))
            .await
            .map_err(|e| format!("Font load task failed: {e}"))??;
    Ok(tauri::ipc::Response::new(data))
}

#[cfg(test)]
mod tests {
    use super::font_name_matches;

    #[test]
    fn matches_legacy_width_family_names_hidden_by_directwrite() {
        assert!(font_name_matches(
            "Arial",
            "Arial Narrow Bold",
            Some("ArialNarrow-Bold"),
            "Arial Narrow",
        ));
    }

    #[test]
    fn rejects_unrelated_family_prefixes() {
        assert!(!font_name_matches(
            "Arial Rounded MT",
            "Arial Rounded MT Bold",
            Some("ArialRoundedMTBold"),
            "Arial Narrow",
        ));
    }
}
