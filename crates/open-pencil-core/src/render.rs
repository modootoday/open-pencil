use crate::contract::{CoreError, PageTree};

const MAX_RENDER_DIM: u32 = 4096;

/// Renders a deterministic structural wireframe SVG representation of a [`PageTree`].
#[must_use]
pub fn build_page_wireframe_svg(tree: &PageTree) -> String {
    let row_height = 28usize;
    let margin = 16usize;
    let height = (margin * 2 + tree.nodes.len().max(1) * row_height).min(MAX_RENDER_DIM as usize);
    let width = 640usize;

    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">\n  <rect x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\" fill=\"#0f172a\"/>\n"
    );

    for (idx, node) in tree.nodes.iter().enumerate() {
        let x = margin + node.depth.min(10) * 20;
        let y = margin + idx * row_height;
        if y + 22 > height {
            break;
        }
        let bar_w = width.saturating_sub(x + margin).max(40);
        let fill = match node.kind.as_str() {
            "CANVAS" => "#1e293b",
            "FRAME" | "SECTION" => "#1d4ed8",
            "COMPONENT" | "SYMBOL" | "INSTANCE" => "#7c3aed",
            "TEXT" => "#0f766e",
            _ => "#334155",
        };
        let stroke = "#94a3b8";
        let _ = std::fmt::Write::write_fmt(
            &mut out,
            format_args!(
                "  <rect x=\"{x}\" y=\"{y}\" width=\"{bar_w}\" height=\"20\" rx=\"4\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1\"/>\n"
            ),
        );
    }

    out.push_str("</svg>");
    out
}

/// Rasterizes an SVG string to PNG bytes using pure-Rust `resvg` + `tiny-skia`.
pub fn render_svg_to_png(svg: &str, scale: f32) -> Result<Vec<u8>, CoreError> {
    if !scale.is_finite() || !(0.1..=8.0).contains(&scale) {
        return Err(CoreError::InvalidPatch(format!(
            "render scale must be within 0.1..=8.0, got {scale}"
        )));
    }
    let opts = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_str(svg, &opts, &resolvers)
        .map_err(|err| CoreError::InvalidPatch(format!("invalid SVG: {err}")))?;

    let size = tree.size();
    let width = ((size.width() * scale).ceil() as u32).clamp(1, MAX_RENDER_DIM);
    let height = ((size.height() * scale).ceil() as u32).clamp(1, MAX_RENDER_DIM);

    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| CoreError::InvalidPatch("failed to allocate PNG pixel buffer".to_owned()))?;

    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    pixmap
        .encode_png()
        .map_err(|err| CoreError::InvalidPatch(format!("PNG encode error: {err}")))
}

#[cfg(test)]
mod tests {
    use crate::contract::NodeSummary;

    use super::*;

    #[test]
    fn renders_wireframe_svg_to_valid_png_bytes() {
        let tree = PageTree {
            page_index: 0,
            page_name: "Page 1".to_owned(),
            nodes: vec![
                NodeSummary {
                    id: "0:1".to_owned(),
                    name: "Page 1".to_owned(),
                    kind: "CANVAS".to_owned(),
                    depth: 0,
                    child_count: 1,
                },
                NodeSummary {
                    id: "1:2".to_owned(),
                    name: "Card".to_owned(),
                    kind: "FRAME".to_owned(),
                    depth: 1,
                    child_count: 0,
                },
            ],
        };
        let svg = build_page_wireframe_svg(&tree);
        let png = render_svg_to_png(&svg, 1.0).expect("render png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.len() > 64);
    }
}
