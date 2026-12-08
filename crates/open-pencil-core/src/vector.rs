use std::fmt::Write as _;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use kurbo::{BezPath, PathEl};

use crate::contract::{BooleanOpKind, BooleanPathResult, CoreError, NodeBounds};

/// Maximum accepted SVG path-data length in bytes.
const MAX_PATH_BYTES: usize = 1 << 20;
/// Maximum accepted number of path elements per operand.
const MAX_PATH_ELEMENTS: usize = 50_000;
/// Maximum number of flattened points accepted per operand.
const MAX_FLATTENED_POINTS: usize = 200_000;
/// Maximum absolute coordinate magnitude accepted (keeps the overlay engine well-conditioned).
const MAX_COORDINATE: f64 = 1.0e7;
/// Curve flattening tolerance in path units.
const FLATTEN_TOLERANCE: f64 = 0.05;
/// Scale used to round output coordinates to four decimals.
const OUTPUT_PRECISION: f64 = 1.0e4;

type Contour = Vec<[f64; 2]>;

/// Executes a pure-Rust 2D boolean operation over SVG path strings via `kurbo` + `i_overlay`.
///
/// Both operands are parsed with [`BezPath::from_svg`], flattened deterministically with a fixed
/// tolerance, and filled with the SVG default non-zero rule. Open subpaths are implicitly closed.
/// An operation that yields no area (for example a disjoint intersection) returns an empty
/// `svg_path`, zero subpaths, and no bounds.
///
/// # Errors
///
/// Returns [`CoreError::InvalidPatch`] when a path is malformed, empty, has no fillable area,
/// contains non-finite or oversized coordinates, or exceeds the segment budget.
pub fn boolean_svg_paths(
    op: BooleanOpKind,
    lhs_svg_path: &str,
    rhs_svg_path: &str,
) -> Result<BooleanPathResult, CoreError> {
    let lhs = path_to_contours("lhs", lhs_svg_path)?;
    let rhs = path_to_contours("rhs", rhs_svg_path)?;

    let rule = match op {
        BooleanOpKind::Union => OverlayRule::Union,
        BooleanOpKind::Subtract => OverlayRule::Difference,
        BooleanOpKind::Intersect => OverlayRule::Intersect,
        BooleanOpKind::Exclude => OverlayRule::Xor,
    };

    let shapes: Vec<Vec<Contour>> = lhs.overlay(&rhs, rule, FillRule::NonZero);

    let mut svg_path = String::new();
    let mut subpath_count = 0usize;
    let mut bounds_acc: Option<(f64, f64, f64, f64)> = None;
    for shape in &shapes {
        for contour in shape {
            if contour.len() < 3 {
                continue;
            }
            if subpath_count > 0 {
                svg_path.push(' ');
            }
            for (idx, point) in contour.iter().enumerate() {
                let x = quantize(point[0]);
                let y = quantize(point[1]);
                let cmd = if idx == 0 { 'M' } else { 'L' };
                let sep = if idx == 0 { "" } else { " " };
                let _ = write!(svg_path, "{sep}{cmd}{x} {y}");
                bounds_acc = Some(match bounds_acc {
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                    None => (x, y, x, y),
                });
            }
            svg_path.push_str(" Z");
            subpath_count += 1;
        }
    }

    let bounds = bounds_acc.map(|(x0, y0, x1, y1)| NodeBounds {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    });

    Ok(BooleanPathResult {
        operation: op,
        svg_path,
        subpath_count,
        bounds,
    })
}

/// Rounds to a fixed decimal precision and normalizes negative zero.
fn quantize(value: f64) -> f64 {
    let rounded = (value * OUTPUT_PRECISION).round() / OUTPUT_PRECISION;
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn invalid(side: &str, reason: &str) -> CoreError {
    CoreError::InvalidPatch(format!("invalid {side} SVG path: {reason}"))
}

fn path_to_contours(side: &str, svg: &str) -> Result<Vec<Contour>, CoreError> {
    if svg.trim().is_empty() {
        return Err(invalid(side, "path is empty"));
    }
    if svg.len() > MAX_PATH_BYTES {
        return Err(invalid(side, "path data is too large"));
    }
    let path = BezPath::from_svg(svg).map_err(|err| invalid(side, &err.to_string()))?;
    let elements = path.elements();
    if elements.len() > MAX_PATH_ELEMENTS {
        return Err(invalid(side, "path has too many segments"));
    }
    for element in elements {
        let ok = match element {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => point_is_bounded(p.x, p.y),
            PathEl::QuadTo(a, b) => point_is_bounded(a.x, a.y) && point_is_bounded(b.x, b.y),
            PathEl::CurveTo(a, b, c) => {
                point_is_bounded(a.x, a.y)
                    && point_is_bounded(b.x, b.y)
                    && point_is_bounded(c.x, c.y)
            }
            PathEl::ClosePath => true,
        };
        if !ok {
            return Err(invalid(side, "coordinates must be finite and bounded"));
        }
    }

    let mut contours: Vec<Contour> = Vec::new();
    let mut current: Contour = Vec::new();
    let mut total_points = 0usize;
    let mut overflow = false;
    kurbo::flatten(path.iter(), FLATTEN_TOLERANCE, |el| {
        if overflow {
            return;
        }
        match el {
            PathEl::MoveTo(p) => {
                finish_contour(&mut contours, &mut current);
                current.push([p.x, p.y]);
                total_points += 1;
            }
            PathEl::LineTo(p) => {
                current.push([p.x, p.y]);
                total_points += 1;
            }
            PathEl::ClosePath => finish_contour(&mut contours, &mut current),
            PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
        }
        if total_points > MAX_FLATTENED_POINTS {
            overflow = true;
        }
    });
    finish_contour(&mut contours, &mut current);

    if overflow {
        return Err(invalid(side, "path flattens to too many points"));
    }
    if contours.is_empty() {
        return Err(invalid(side, "path has no fillable area"));
    }
    Ok(contours)
}

fn point_is_bounded(x: f64, y: f64) -> bool {
    x.is_finite() && y.is_finite() && x.abs() <= MAX_COORDINATE && y.abs() <= MAX_COORDINATE
}

/// Moves `current` into `contours` when it forms a polygon with at least three distinct points.
fn finish_contour(contours: &mut Vec<Contour>, current: &mut Contour) {
    let mut points: Contour = Vec::with_capacity(current.len());
    for point in current.drain(..) {
        if points.last() != Some(&point) {
            points.push(point);
        }
    }
    while points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    if points.len() >= 3 {
        contours.push(points);
    }
}

#[cfg(test)]
mod tests {
    use kurbo::Shape as _;

    use super::*;

    const SQUARE_A: &str = "M0 0 L4 0 L4 4 L0 4 Z";
    const SQUARE_B: &str = "M2 2 L6 2 L6 6 L2 6 Z";

    fn run(op: BooleanOpKind, lhs: &str, rhs: &str) -> BooleanPathResult {
        match boolean_svg_paths(op, lhs, rhs) {
            Ok(result) => result,
            Err(err) => panic!("unexpected error: {err:?}"),
        }
    }

    fn area_of(result: &BooleanPathResult) -> f64 {
        let path = match BezPath::from_svg(&result.svg_path) {
            Ok(path) => path,
            Err(err) => panic!("result path must reparse: {err:?}"),
        };
        path.area().abs()
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1.0e-6,
            "expected {expected}, got {actual}"
        );
    }

    fn assert_bounds(result: &BooleanPathResult, x: f64, y: f64, w: f64, h: f64) {
        let Some(bounds) = &result.bounds else {
            panic!("bounds expected");
        };
        assert_close(bounds.x, x);
        assert_close(bounds.y, y);
        assert_close(bounds.width, w);
        assert_close(bounds.height, h);
    }

    #[test]
    fn union_merges_overlapping_squares() {
        let result = run(BooleanOpKind::Union, SQUARE_A, SQUARE_B);
        assert_eq!(result.operation, BooleanOpKind::Union);
        assert_eq!(result.subpath_count, 1);
        assert_bounds(&result, 0.0, 0.0, 6.0, 6.0);
        assert_close(area_of(&result), 28.0);
    }

    #[test]
    fn subtract_removes_overlap_from_lhs() {
        let result = run(BooleanOpKind::Subtract, SQUARE_A, SQUARE_B);
        assert_eq!(result.subpath_count, 1);
        assert_bounds(&result, 0.0, 0.0, 4.0, 4.0);
        assert_close(area_of(&result), 12.0);
    }

    #[test]
    fn intersect_keeps_only_overlap() {
        let result = run(BooleanOpKind::Intersect, SQUARE_A, SQUARE_B);
        assert_eq!(result.subpath_count, 1);
        assert_bounds(&result, 2.0, 2.0, 2.0, 2.0);
        assert_close(area_of(&result), 4.0);
    }

    #[test]
    fn exclude_removes_overlap_from_both() {
        let result = run(BooleanOpKind::Exclude, SQUARE_A, SQUARE_B);
        assert!(result.subpath_count >= 1);
        assert_bounds(&result, 0.0, 0.0, 6.0, 6.0);
        assert_close(area_of(&result), 24.0);
    }

    #[test]
    fn subtract_inner_square_produces_hole_subpath() {
        let result = run(
            BooleanOpKind::Subtract,
            "M0 0 H10 V10 H0 Z",
            "M3 3 H7 V7 H3 Z",
        );
        assert_eq!(result.subpath_count, 2);
        assert_close(area_of(&result), 84.0);
    }

    #[test]
    fn disjoint_intersection_is_empty_but_ok() {
        let result = run(
            BooleanOpKind::Intersect,
            SQUARE_A,
            "M10 10 L12 10 L12 12 L10 12 Z",
        );
        assert!(result.svg_path.is_empty());
        assert_eq!(result.subpath_count, 0);
        assert!(result.bounds.is_none());
    }

    #[test]
    fn curves_are_flattened_deterministically() {
        let circle = "M0 5 C0 2.2386 2.2386 0 5 0 C7.7614 0 10 2.2386 10 5 \
                      C10 7.7614 7.7614 10 5 10 C2.2386 10 0 7.7614 0 5 Z";
        let first = run(BooleanOpKind::Union, circle, "M20 0 H30 V10 H20 Z");
        let second = run(BooleanOpKind::Union, circle, "M20 0 H30 V10 H20 Z");
        assert_eq!(first, second);
        assert_eq!(first.subpath_count, 2);
        assert_bounds(&first, 0.0, 0.0, 30.0, 10.0);
        let circle_area = std::f64::consts::PI * 25.0;
        assert!((area_of(&first) - (circle_area + 100.0)).abs() < 1.0);
    }

    #[test]
    fn open_subpaths_are_implicitly_closed() {
        let result = run(BooleanOpKind::Union, "M0 0 L4 0 L4 4 L0 4", SQUARE_B);
        assert_close(area_of(&result), 28.0);
    }

    #[test]
    fn rejects_malformed_and_unbounded_paths() {
        for bad in ["", "   ", "not a path", "M0 0 L", "M0 0 L1e300 5 L5 5 Z"] {
            assert!(
                matches!(
                    boolean_svg_paths(BooleanOpKind::Union, bad, SQUARE_A),
                    Err(CoreError::InvalidPatch(_))
                ),
                "lhs {bad:?} must be rejected"
            );
            assert!(
                matches!(
                    boolean_svg_paths(BooleanOpKind::Union, SQUARE_A, bad),
                    Err(CoreError::InvalidPatch(_))
                ),
                "rhs {bad:?} must be rejected"
            );
        }
    }

    #[test]
    fn rejects_degenerate_paths_without_area() {
        for bad in ["M0 0", "M0 0 L5 5", "M1 1 L1 1 L1 1 Z"] {
            assert!(matches!(
                boolean_svg_paths(BooleanOpKind::Union, bad, SQUARE_A),
                Err(CoreError::InvalidPatch(_))
            ));
        }
    }

    #[test]
    fn rejects_oversized_path_data() {
        let huge = format!("M0 0 {}Z", "L1 1 ".repeat(MAX_PATH_ELEMENTS + 1));
        assert!(matches!(
            boolean_svg_paths(BooleanOpKind::Union, &huge, SQUARE_A),
            Err(CoreError::InvalidPatch(_))
        ));
    }
}
