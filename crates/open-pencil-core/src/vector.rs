use i_overlay::core::fill_rule::FillRule;
use kurbo::BezPath;

use crate::contract::{BooleanOpKind, BooleanPathResult, CoreError};

/// Executes a pure-Rust 2D boolean operation over SVG path strings via `kurbo` + `i_overlay`.
pub fn boolean_svg_paths(
    op: BooleanOpKind,
    lhs_svg_path: &str,
    rhs_svg_path: &str,
) -> Result<BooleanPathResult, CoreError> {
    let _ = (op, lhs_svg_path, rhs_svg_path);
    let _rule = FillRule::NonZero;
    let _empty = BezPath::new();
    Err(CoreError::NotImplemented("vector::boolean_svg_paths"))
}
