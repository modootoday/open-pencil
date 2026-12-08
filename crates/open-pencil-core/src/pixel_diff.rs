use std::fmt::Write as _;
use std::path::Path;

use base64::Engine as _;
use resvg::tiny_skia::{Pixmap, PremultipliedColorU8, Transform};

use crate::contract::{CoreError, NodeDetail, PaintSummary, PixelDiffReport};
use crate::semantic::extract_page_details;
use open_pencil_fig::Document;

/// Largest raster edge (in pixels) produced for a page.
pub(crate) const MAX_RASTER_DIM: u32 = 4096;
/// Smallest accepted render scale.
pub(crate) const MIN_SCALE: f32 = 0.1;
/// Largest accepted render scale.
pub(crate) const MAX_SCALE: f32 = 8.0;
/// A pixel mismatches when any channel differs by more than this amount.
const CHANNEL_TOLERANCE: u8 = 2;

/// Visual SVG of one page together with its unscaled pixel size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PageSvg {
    pub svg: String,
    pub width: u32,
    pub height: u32,
}

/// Validates that a render scale is finite and within the supported range.
pub(crate) fn validate_scale(scale: f32) -> Result<(), CoreError> {
    if !scale.is_finite() || !(MIN_SCALE..=MAX_SCALE).contains(&scale) {
        return Err(CoreError::InvalidPatch(format!(
            "render scale must be within {MIN_SCALE}..={MAX_SCALE}, got {scale}"
        )));
    }
    Ok(())
}

/// Builds a deterministic visual SVG for a page from its expanded node details.
pub(crate) fn build_page_svg(doc: &Document, page_index: usize) -> Result<PageSvg, CoreError> {
    let details = extract_page_details(doc, page_index, None)?;
    Ok(svg_from_details(&details))
}

struct Ancestor {
    depth: usize,
    x: f64,
    y: f64,
    opacity: f64,
    hidden: bool,
}

fn finite_or_zero(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

fn channel_byte(value: f32) -> u8 {
    let clamped = if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (clamped * 255.0).round() as u8
}

fn solid_paint(paints: &[PaintSummary]) -> Option<(String, f64)> {
    let paint = paints
        .iter()
        .find(|p| p.visible && p.kind == "SOLID" && p.color.is_some())?;
    let color = paint.color.as_ref()?;
    let hex = format!(
        "#{:02x}{:02x}{:02x}",
        channel_byte(color.r),
        channel_byte(color.g),
        channel_byte(color.b)
    );
    let opacity =
        finite_or_zero(paint.opacity).clamp(0.0, 1.0) * f64::from(color.a).clamp(0.0, 1.0);
    Some((hex, opacity))
}

/// Builds the page SVG from already expanded node details.
///
/// Solid fills and strokes of visible frames, shapes and ellipses are drawn at absolute
/// positions. Text nodes are skipped because glyph rasterization needs fonts.
pub(crate) fn svg_from_details(details: &[NodeDetail]) -> PageSvg {
    let mut body = String::new();
    let mut stack: Vec<Ancestor> = Vec::new();
    let mut max_right = 1.0_f64;
    let mut max_bottom = 1.0_f64;

    for detail in details {
        while stack.last().is_some_and(|top| top.depth >= detail.depth) {
            stack.pop();
        }
        let (parent_x, parent_y, parent_opacity, parent_hidden) = stack
            .last()
            .map_or((0.0, 0.0, 1.0, false), |p| (p.x, p.y, p.opacity, p.hidden));
        let (local_x, local_y) = detail
            .bounds
            .as_ref()
            .map_or((0.0, 0.0), |b| (finite_or_zero(b.x), finite_or_zero(b.y)));
        let abs_x = parent_x + local_x;
        let abs_y = parent_y + local_y;
        let opacity = parent_opacity * finite_or_zero(detail.opacity).clamp(0.0, 1.0);
        let hidden = parent_hidden || !detail.visible;
        stack.push(Ancestor {
            depth: detail.depth,
            x: abs_x,
            y: abs_y,
            opacity,
            hidden,
        });

        if hidden || detail.kind == "CANVAS" || detail.kind == "TEXT" {
            continue;
        }
        let Some(bounds) = &detail.bounds else {
            continue;
        };
        let width = finite_or_zero(bounds.width).max(0.0);
        let height = finite_or_zero(bounds.height).max(0.0);
        let fill = solid_paint(&detail.fills);
        let stroke = solid_paint(&detail.strokes);
        if fill.is_none() && stroke.is_none() {
            continue;
        }

        let mut attrs = String::new();
        match &fill {
            Some((hex, alpha)) => {
                let _ = write!(
                    attrs,
                    " fill=\"{hex}\" fill-opacity=\"{:.3}\"",
                    alpha * opacity
                );
            }
            None => attrs.push_str(" fill=\"none\""),
        }
        if let Some((hex, alpha)) = &stroke {
            let weight = detail
                .stroke_weight
                .filter(|w| w.is_finite() && *w > 0.0)
                .unwrap_or(1.0);
            let _ = write!(
                attrs,
                " stroke=\"{hex}\" stroke-opacity=\"{:.3}\" stroke-width=\"{weight:.3}\"",
                alpha * opacity
            );
        }

        if detail.kind == "ELLIPSE" {
            let _ = writeln!(
                body,
                "  <ellipse cx=\"{:.3}\" cy=\"{:.3}\" rx=\"{:.3}\" ry=\"{:.3}\"{attrs}/>",
                abs_x + width / 2.0,
                abs_y + height / 2.0,
                width / 2.0,
                height / 2.0
            );
        } else {
            let radius = detail
                .corner_radius
                .filter(|r| r.is_finite() && *r > 0.0)
                .unwrap_or(0.0);
            let _ = writeln!(
                body,
                "  <rect x=\"{abs_x:.3}\" y=\"{abs_y:.3}\" width=\"{width:.3}\" height=\"{height:.3}\" rx=\"{radius:.3}\"{attrs}/>"
            );
        }
        max_right = max_right.max(abs_x + width);
        max_bottom = max_bottom.max(abs_y + height);
    }

    let clamp_dim = |v: f64| -> u32 {
        let ceiled = v.ceil().clamp(1.0, f64::from(MAX_RASTER_DIM));
        ceiled as u32
    };
    let width = clamp_dim(max_right);
    let height = clamp_dim(max_bottom);
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">\n{body}</svg>"
    );
    PageSvg { svg, width, height }
}

/// Rasterizes an SVG string into an RGBA pixmap using pure-Rust `resvg` + `tiny-skia`.
pub(crate) fn rasterize_svg(svg: &str, scale: f32) -> Result<Pixmap, CoreError> {
    validate_scale(scale)?;
    let opts = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_str(svg, &opts, &resolvers)
        .map_err(|err| CoreError::InvalidPatch(format!("invalid SVG: {err}")))?;
    let size = tree.size();
    let width = ((size.width() * scale).ceil() as u32).clamp(1, MAX_RASTER_DIM);
    let height = ((size.height() * scale).ceil() as u32).clamp(1, MAX_RASTER_DIM);
    let mut pixmap = Pixmap::new(width, height)
        .ok_or_else(|| CoreError::InvalidPatch("failed to allocate pixel buffer".to_owned()))?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

/// Outcome of comparing two pixmaps.
struct PixmapDiff {
    width: u32,
    height: u32,
    total_pixels: u64,
    mismatch_pixels: u64,
    diff_png: Option<Vec<u8>>,
}

fn pixel_at(pixmap: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    if x >= pixmap.width() || y >= pixmap.height() {
        return [0; 4];
    }
    let idx = (y as usize * pixmap.width() as usize + x as usize) * 4;
    let data = pixmap.data();
    [data[idx], data[idx + 1], data[idx + 2], data[idx + 3]]
}

/// Compares two pixmaps over the union of their extents; missing area counts as transparent.
fn diff_pixmaps(
    before: &Pixmap,
    after: &Pixmap,
    include_png: bool,
) -> Result<PixmapDiff, CoreError> {
    let width = before.width().max(after.width());
    let height = before.height().max(after.height());
    let mut diff_canvas = if include_png {
        Some(Pixmap::new(width, height).ok_or_else(|| {
            CoreError::InvalidPatch("failed to allocate diff pixel buffer".to_owned())
        })?)
    } else {
        None
    };

    let mut mismatch_pixels = 0u64;
    for y in 0..height {
        for x in 0..width {
            let lhs = pixel_at(before, x, y);
            let rhs = pixel_at(after, x, y);
            let max_delta = lhs
                .iter()
                .zip(&rhs)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            let mismatched = max_delta > CHANNEL_TOLERANCE;
            if mismatched {
                mismatch_pixels += 1;
            }
            if let Some(canvas) = diff_canvas.as_mut() {
                let pixel = if mismatched {
                    PremultipliedColorU8::from_rgba(255, 0, 0, 255)
                } else {
                    // Dim the unchanged "after" pixel so highlights stand out (still premultiplied).
                    PremultipliedColorU8::from_rgba(rhs[0] / 4, rhs[1] / 4, rhs[2] / 4, rhs[3] / 4)
                };
                let slot = (y as usize * width as usize) + x as usize;
                if let (Some(pixel), Some(target)) = (pixel, canvas.pixels_mut().get_mut(slot)) {
                    *target = pixel;
                }
            }
        }
    }

    let diff_png = match diff_canvas {
        Some(canvas) => Some(
            canvas
                .encode_png()
                .map_err(|err| CoreError::InvalidPatch(format!("PNG encode error: {err}")))?,
        ),
        None => None,
    };

    Ok(PixmapDiff {
        width,
        height,
        total_pixels: u64::from(width) * u64::from(height),
        mismatch_pixels,
        diff_png,
    })
}

fn build_report(before_label: String, after_label: String, diff: PixmapDiff) -> PixelDiffReport {
    let mismatch_ratio = if diff.total_pixels == 0 {
        0.0
    } else {
        diff.mismatch_pixels as f64 / diff.total_pixels as f64
    };
    PixelDiffReport {
        before: before_label,
        after: after_label,
        width: diff.width,
        height: diff.height,
        total_pixels: diff.total_pixels,
        mismatch_pixels: diff.mismatch_pixels,
        mismatch_ratio,
        diff_png_base64: diff
            .diff_png
            .map(|png| base64::engine::general_purpose::STANDARD.encode(png)),
    }
}

/// Compares rendered RGBA pixels between two `.fig` documents and optionally emits a diff PNG.
///
/// Both pages are rendered at `scale` and compared channel by channel; a pixel mismatches when
/// any channel differs by more than two levels. When the rasters differ in size the union of
/// both extents is compared and missing area counts as transparent. With `include_diff_png`,
/// mismatching pixels are highlighted in red over a dimmed copy of the "after" render and
/// returned as base64-encoded PNG.
///
/// # Errors
///
/// Returns [`CoreError::InvalidPatch`] for a scale outside `0.1..=8.0`,
/// [`CoreError::InvalidPage`] for an unknown page, and [`CoreError::InvalidPatch`] when the
/// pixel buffers cannot be created.
pub fn diff_rendered_pages(
    before_path: &Path,
    after_path: &Path,
    before_doc: &Document,
    after_doc: &Document,
    page_index: usize,
    scale: f32,
    include_diff_png: bool,
) -> Result<PixelDiffReport, CoreError> {
    validate_scale(scale)?;
    let before_svg = build_page_svg(before_doc, page_index)?;
    let after_svg = build_page_svg(after_doc, page_index)?;
    let before_pixmap = rasterize_svg(&before_svg.svg, scale)?;
    let after_pixmap = rasterize_svg(&after_svg.svg, scale)?;
    let diff = diff_pixmaps(&before_pixmap, &after_pixmap, include_diff_png)?;
    Ok(build_report(
        before_path.display().to_string(),
        after_path.display().to_string(),
        diff,
    ))
}

#[cfg(test)]
mod tests {
    use crate::contract::NodeBounds;
    use crate::patch::{PatchOp, RgbaColor, patch_fig_bytes};

    use super::*;

    const RED_RECT: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\">\
        <rect x=\"2\" y=\"2\" width=\"10\" height=\"10\" fill=\"#ff0000\"/></svg>";
    const SHIFTED_RECT: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\">\
        <rect x=\"6\" y=\"2\" width=\"10\" height=\"10\" fill=\"#ff0000\"/></svg>";

    fn raster(svg: &str, scale: f32) -> Pixmap {
        match rasterize_svg(svg, scale) {
            Ok(pixmap) => pixmap,
            Err(err) => panic!("rasterize failed: {err:?}"),
        }
    }

    fn diff(before: &Pixmap, after: &Pixmap, png: bool) -> PixmapDiff {
        match diff_pixmaps(before, after, png) {
            Ok(diff) => diff,
            Err(err) => panic!("diff failed: {err:?}"),
        }
    }

    fn rect_detail(
        id: &str,
        depth: usize,
        bounds: (f64, f64, f64, f64),
        hex: [f32; 3],
    ) -> NodeDetail {
        NodeDetail {
            id: id.to_owned(),
            name: id.to_owned(),
            kind: "FRAME".to_owned(),
            depth,
            child_count: 0,
            visible: true,
            opacity: 1.0,
            bounds: Some(NodeBounds {
                x: bounds.0,
                y: bounds.1,
                width: bounds.2,
                height: bounds.3,
            }),
            corner_radius: None,
            fills: vec![PaintSummary {
                kind: "SOLID".to_owned(),
                visible: true,
                opacity: 1.0,
                color: Some(RgbaColor {
                    r: hex[0],
                    g: hex[1],
                    b: hex[2],
                    a: 1.0,
                }),
            }],
            strokes: Vec::new(),
            stroke_weight: None,
            effect_count: 0,
            text: None,
            layout: None,
            bound_variables: Vec::new(),
        }
    }

    #[test]
    fn identical_renders_have_zero_mismatch() {
        let a = raster(RED_RECT, 1.0);
        let b = raster(RED_RECT, 1.0);
        let result = diff(&a, &b, true);
        assert_eq!(result.mismatch_pixels, 0);
        assert_eq!(result.total_pixels, 40 * 20);
        assert!(result.diff_png.is_some());
    }

    #[test]
    fn shifted_render_reports_mismatch_and_red_diff_png() {
        let a = raster(RED_RECT, 1.0);
        let b = raster(SHIFTED_RECT, 1.0);
        let result = diff(&a, &b, true);
        // Two 4x10 strips changed: one uncovered, one newly covered.
        assert_eq!(result.mismatch_pixels, 80);
        let Some(png) = result.diff_png else {
            panic!("diff png expected");
        };
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = match Pixmap::decode_png(&png) {
            Ok(pixmap) => pixmap,
            Err(err) => panic!("decode diff png: {err}"),
        };
        assert_eq!((decoded.width(), decoded.height()), (40, 20));
        let red = decoded
            .pixels()
            .iter()
            .filter(|p| p.red() == 255 && p.green() == 0 && p.blue() == 0 && p.alpha() == 255)
            .count();
        assert_eq!(red, 80);
    }

    #[test]
    fn diff_png_is_omitted_unless_requested() {
        let a = raster(RED_RECT, 1.0);
        let b = raster(SHIFTED_RECT, 1.0);
        assert!(diff(&a, &b, false).diff_png.is_none());
    }

    #[test]
    fn different_sizes_compare_over_union_extent() {
        let small = raster(RED_RECT, 1.0);
        let large = raster(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"50\" height=\"30\">\
             <rect x=\"2\" y=\"2\" width=\"10\" height=\"10\" fill=\"#ff0000\"/></svg>",
            1.0,
        );
        let result = diff(&small, &large, false);
        assert_eq!((result.width, result.height), (50, 30));
        assert_eq!(result.total_pixels, 1500);
        assert_eq!(result.mismatch_pixels, 0);
    }

    #[test]
    fn scale_changes_raster_size_and_is_validated() {
        let doubled = raster(RED_RECT, 2.0);
        assert_eq!((doubled.width(), doubled.height()), (80, 40));
        for bad in [0.0_f32, 0.05, 8.5, f32::NAN, f32::INFINITY, -1.0] {
            assert!(matches!(
                rasterize_svg(RED_RECT, bad),
                Err(CoreError::InvalidPatch(_))
            ));
        }
    }

    #[test]
    fn svg_from_details_positions_children_absolutely() {
        let details = vec![
            rect_detail("0:1", 0, (0.0, 0.0, 0.0, 0.0), [0.0, 0.0, 0.0]),
            rect_detail("1:1", 1, (10.0, 20.0, 100.0, 50.0), [1.0, 0.0, 0.0]),
            rect_detail("1:2", 2, (5.0, 5.0, 20.0, 10.0), [0.0, 1.0, 0.0]),
        ];
        let page = svg_from_details(&details);
        assert_eq!((page.width, page.height), (110, 70));
        assert!(
            page.svg
                .contains("x=\"10.000\" y=\"20.000\" width=\"100.000\"")
        );
        assert!(
            page.svg
                .contains("x=\"15.000\" y=\"25.000\" width=\"20.000\"")
        );
        assert!(page.svg.contains("fill=\"#00ff00\""));
        let pixmap = raster(&page.svg, 1.0);
        let inner = pixel_at(&pixmap, 20, 28);
        assert_eq!(inner, [0, 255, 0, 255]);
    }

    #[test]
    fn hidden_nodes_and_their_descendants_are_not_drawn() {
        let mut hidden = rect_detail("1:1", 1, (0.0, 0.0, 30.0, 30.0), [1.0, 0.0, 0.0]);
        hidden.visible = false;
        let child = rect_detail("1:2", 2, (0.0, 0.0, 10.0, 10.0), [0.0, 1.0, 0.0]);
        let page = svg_from_details(&[hidden, child]);
        assert!(!page.svg.contains("<rect"));
        assert_eq!((page.width, page.height), (1, 1));
    }

    fn fixture_bytes(name: &str) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../verify/fixtures")
            .join(name);
        match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) => panic!("read fixture {}: {err}", path.display()),
        }
    }

    fn open(bytes: &[u8]) -> Document {
        match Document::open(bytes) {
            Ok(doc) => doc,
            Err(err) => panic!("open document: {err:?}"),
        }
    }

    #[test]
    fn same_document_has_zero_mismatch() {
        let bytes = fixture_bytes("circle-text.fig");
        let doc = open(&bytes);
        let report = match diff_rendered_pages(
            Path::new("a.fig"),
            Path::new("b.fig"),
            &doc,
            &doc,
            0,
            1.0,
            true,
        ) {
            Ok(report) => report,
            Err(err) => panic!("diff failed: {err:?}"),
        };
        assert_eq!(report.before, "a.fig");
        assert_eq!(report.after, "b.fig");
        assert_eq!(report.mismatch_pixels, 0);
        assert!(report.mismatch_ratio.abs() < f64::EPSILON);
        assert_eq!(
            report.total_pixels,
            u64::from(report.width) * u64::from(report.height)
        );
        assert!(report.diff_png_base64.is_some());
    }

    #[test]
    fn patched_fill_color_produces_mismatch_with_decodable_diff_png() {
        let bytes = fixture_bytes("circle-text.fig");
        let before = open(&bytes);
        let details = match extract_page_details(&before, 0, None) {
            Ok(details) => details,
            Err(err) => panic!("details failed: {err:?}"),
        };
        let Some(target) = details.iter().find(|d| {
            d.visible
                && d.kind != "TEXT"
                && d.kind != "CANVAS"
                && d.bounds
                    .as_ref()
                    .is_some_and(|b| b.width > 0.0 && b.height > 0.0)
                && !d.fills.is_empty()
        }) else {
            panic!("fixture must contain a filled node");
        };
        let op = PatchOp::SetSolidFill {
            node_id: target.id.clone(),
            color: RgbaColor {
                r: 0.0,
                g: 1.0,
                b: 0.0,
                a: 1.0,
            },
        };
        let (patched, _) = match patch_fig_bytes(&bytes, &[op]) {
            Ok(result) => result,
            Err(err) => panic!("patch failed: {err:?}"),
        };
        let after = open(&patched);
        let report = match diff_rendered_pages(
            Path::new("before.fig"),
            Path::new("after.fig"),
            &before,
            &after,
            0,
            1.0,
            true,
        ) {
            Ok(report) => report,
            Err(err) => panic!("diff failed: {err:?}"),
        };
        assert!(report.mismatch_pixels > 0);
        assert!(report.mismatch_ratio > 0.0 && report.mismatch_ratio <= 1.0);
        let Some(encoded) = &report.diff_png_base64 else {
            panic!("diff png expected");
        };
        let png = match base64::engine::general_purpose::STANDARD.decode(encoded) {
            Ok(png) => png,
            Err(err) => panic!("base64 decode: {err}"),
        };
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn rejects_bad_scale_and_unknown_page() {
        let bytes = fixture_bytes("circle-text.fig");
        let doc = open(&bytes);
        let run = |page: usize, scale: f32| {
            diff_rendered_pages(
                Path::new("a"),
                Path::new("b"),
                &doc,
                &doc,
                page,
                scale,
                false,
            )
        };
        assert!(matches!(run(0, 0.0), Err(CoreError::InvalidPatch(_))));
        assert!(matches!(run(0, 9.0), Err(CoreError::InvalidPatch(_))));
        assert!(matches!(
            run(999, 1.0),
            Err(CoreError::InvalidPage { index: 999, .. })
        ));
    }
}
