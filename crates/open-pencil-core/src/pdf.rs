use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
use resvg::tiny_skia::Pixmap;

use crate::contract::CoreError;
use crate::pixel_diff::{build_page_svg, rasterize_svg, validate_scale};
use open_pencil_fig::Document;

const CATALOG_ID: Ref = Ref::new(1);
const PAGES_ID: Ref = Ref::new(2);
const PAGE_ID: Ref = Ref::new(3);
const CONTENT_ID: Ref = Ref::new(4);
const IMAGE_ID: Ref = Ref::new(5);
const MASK_ID: Ref = Ref::new(6);
const IMAGE_NAME: Name<'static> = Name(b"Im0");
const DEFLATE_LEVEL: u8 = 6;

/// Exports a `.fig` page as a deterministic pure-Rust PDF byte buffer via `pdf-writer`.
///
/// The page is rendered to a raster at `scale` and embedded as a single RGB image with an
/// optional soft alpha mask on a one-page PDF 1.4 document. The `/MediaBox` equals the unscaled
/// page size in points, so `scale` only controls raster resolution.
///
/// # Errors
///
/// Returns [`CoreError::InvalidPatch`] for a scale outside `0.1..=8.0` or when the page cannot
/// be rasterized, and [`CoreError::InvalidPage`] for an unknown page.
pub fn export_page_pdf_bytes(
    doc: &Document,
    page_index: usize,
    scale: f32,
) -> Result<Vec<u8>, CoreError> {
    validate_scale(scale)?;
    let page = build_page_svg(doc, page_index)?;
    let pixmap = rasterize_svg(&page.svg, scale)?;
    Ok(encode_pdf(&pixmap, page.width, page.height))
}

/// Encodes a raster into a single-page PDF whose media box is `page_width` x `page_height`.
fn encode_pdf(pixmap: &Pixmap, page_width: u32, page_height: u32) -> Vec<u8> {
    let pixel_count = pixmap.pixels().len();
    let mut rgb = Vec::with_capacity(pixel_count * 3);
    let mut alpha = Vec::with_capacity(pixel_count);
    let mut has_alpha = false;
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        rgb.extend_from_slice(&[color.red(), color.green(), color.blue()]);
        alpha.push(color.alpha());
        has_alpha |= color.alpha() != u8::MAX;
    }
    let rgb_z = compress_to_vec_zlib(&rgb, DEFLATE_LEVEL);
    let alpha_z = compress_to_vec_zlib(&alpha, DEFLATE_LEVEL);

    // Pixel dimensions are bounded by the 4096 raster limit, so these casts are exact.
    let width_pt = page_width as f32;
    let height_pt = page_height as f32;
    let image_width = i32::try_from(pixmap.width()).unwrap_or(i32::MAX);
    let image_height = i32::try_from(pixmap.height()).unwrap_or(i32::MAX);

    let mut pdf = Pdf::new();
    pdf.set_version(1, 4);
    pdf.catalog(CATALOG_ID).pages(PAGES_ID);
    pdf.pages(PAGES_ID).kids([PAGE_ID]).count(1);

    let mut page = pdf.page(PAGE_ID);
    page.media_box(Rect::new(0.0, 0.0, width_pt, height_pt))
        .parent(PAGES_ID)
        .contents(CONTENT_ID);
    page.resources().x_objects().pair(IMAGE_NAME, IMAGE_ID);
    page.finish();

    let mut content = Content::new();
    content
        .save_state()
        .transform([width_pt, 0.0, 0.0, height_pt, 0.0, 0.0])
        .x_object(IMAGE_NAME)
        .restore_state();
    pdf.stream(CONTENT_ID, &content.finish());

    let mut image = pdf.image_xobject(IMAGE_ID, &rgb_z);
    image.filter(Filter::FlateDecode);
    image.width(image_width);
    image.height(image_height);
    image.color_space().device_rgb();
    image.bits_per_component(8);
    if has_alpha {
        image.s_mask(MASK_ID);
    }
    image.finish();

    if has_alpha {
        let mut mask = pdf.image_xobject(MASK_ID, &alpha_z);
        mask.filter(Filter::FlateDecode);
        mask.width(image_width);
        mask.height(image_height);
        mask.color_space().device_gray();
        mask.bits_per_component(8);
        mask.finish();
    }

    pdf.finish()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const OPAQUE_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\">\
        <rect width=\"40\" height=\"20\" fill=\"#102030\"/></svg>";
    const TRANSPARENT_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\">\
        <rect x=\"4\" y=\"4\" width=\"10\" height=\"10\" fill=\"#ff0000\"/></svg>";

    fn pdf_for(svg: &str, scale: f32, page_w: u32, page_h: u32) -> Vec<u8> {
        let pixmap = match rasterize_svg(svg, scale) {
            Ok(pixmap) => pixmap,
            Err(err) => panic!("rasterize failed: {err:?}"),
        };
        encode_pdf(&pixmap, page_w, page_h)
    }

    fn as_text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn assert_valid_envelope(bytes: &[u8]) {
        assert!(bytes.starts_with(b"%PDF-1.4"), "missing PDF 1.4 header");
        let text = as_text(bytes);
        let trimmed = text.trim_end();
        assert!(trimmed.ends_with("%%EOF"), "missing EOF marker");
        assert!(text.contains("/Type /Catalog"));
        assert!(text.contains("/Type /Pages"));
        assert!(text.contains("/Count 1"));
        assert!(text.contains("/Subtype /Image"));

        let before_eof = trimmed.trim_end_matches("%%EOF").trim_end();
        let offset_text = before_eof
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or_default();
        let offset: usize = match offset_text.parse() {
            Ok(offset) => offset,
            Err(err) => panic!("startxref offset {offset_text:?}: {err}"),
        };
        assert!(
            bytes[offset..].starts_with(b"xref"),
            "startxref must point at the xref table"
        );
    }

    #[test]
    fn writes_valid_single_page_pdf_with_exact_media_box() {
        let bytes = pdf_for(OPAQUE_SVG, 1.0, 40, 20);
        assert_valid_envelope(&bytes);
        assert!(as_text(&bytes).contains("/MediaBox [0 0 40 20]"));
    }

    #[test]
    fn opaque_raster_has_no_soft_mask() {
        let bytes = pdf_for(OPAQUE_SVG, 1.0, 40, 20);
        assert!(!as_text(&bytes).contains("/SMask"));
    }

    #[test]
    fn transparent_raster_embeds_alpha_soft_mask() {
        let bytes = pdf_for(TRANSPARENT_SVG, 1.0, 40, 20);
        assert_valid_envelope(&bytes);
        let text = as_text(&bytes);
        assert!(text.contains("/SMask"));
        assert!(text.contains("/DeviceGray"));
        assert!(text.contains("/DeviceRGB"));
    }

    #[test]
    fn scale_changes_raster_resolution_but_not_media_box() {
        let one = as_text(&pdf_for(OPAQUE_SVG, 1.0, 40, 20));
        let two = as_text(&pdf_for(OPAQUE_SVG, 2.0, 40, 20));
        assert!(one.contains("/Width 40") && one.contains("/Height 20"));
        assert!(two.contains("/Width 80") && two.contains("/Height 40"));
        assert!(one.contains("/MediaBox [0 0 40 20]"));
        assert!(two.contains("/MediaBox [0 0 40 20]"));
    }

    #[test]
    fn output_is_deterministic() {
        assert_eq!(
            pdf_for(TRANSPARENT_SVG, 1.5, 40, 20),
            pdf_for(TRANSPARENT_SVG, 1.5, 40, 20)
        );
    }

    fn fixture_doc(name: &str) -> Document {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../verify/fixtures")
            .join(name);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) => panic!("read fixture {}: {err}", path.display()),
        };
        match Document::open(&bytes) {
            Ok(doc) => doc,
            Err(err) => panic!("open fixture {}: {err:?}", path.display()),
        }
    }

    #[test]
    fn exports_real_fixture_page() {
        let doc = fixture_doc("circle-text.fig");
        let bytes = match export_page_pdf_bytes(&doc, 0, 1.0) {
            Ok(bytes) => bytes,
            Err(err) => panic!("export failed: {err:?}"),
        };
        assert_valid_envelope(&bytes);
        assert!(as_text(&bytes).contains("/MediaBox [0 0 "));
    }

    #[test]
    fn rejects_bad_scale_and_unknown_page() {
        let doc = fixture_doc("circle-text.fig");
        for bad in [0.0_f32, 0.05, 8.5, f32::NAN, f32::INFINITY, -2.0] {
            assert!(matches!(
                export_page_pdf_bytes(&doc, 0, bad),
                Err(CoreError::InvalidPatch(_))
            ));
        }
        assert!(matches!(
            export_page_pdf_bytes(&doc, 999, 1.0),
            Err(CoreError::InvalidPage { index: 999, .. })
        ));
        assert!(export_page_pdf_bytes(&doc, 0, 0.1).is_ok());
        assert!(export_page_pdf_bytes(&doc, 0, 8.0).is_ok());
    }
}
