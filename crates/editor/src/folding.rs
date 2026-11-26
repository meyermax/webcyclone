//! Which regions the actions of folding fold and unfold (ED-4). The regions are the fold candidates that the
//! highlighter reads from the syntax tree of the editor; a region of lines `start..=end` keeps both of them
//! visible and hides the ones between.

use gpui_kit::component::input::FoldRange;

fn contains(region: &FoldRange, line: usize) -> bool {
    region.start_line <= line && line <= region.end_line
}

fn is_inside(inner: &FoldRange, outer: &FoldRange) -> bool {
    inner != outer && outer.start_line <= inner.start_line && inner.end_line <= outer.end_line
}

fn is_folded(folded: &[FoldRange], region: &FoldRange) -> bool {
    folded
        .iter()
        .any(|folded| folded.start_line == region.start_line)
}

/// The innermost region around `line` that is not folded: Collapse folds it. Pressed again, the one
/// around that.
pub(crate) fn to_fold(
    candidates: &[FoldRange],
    folded: &[FoldRange],
    line: usize,
) -> Option<usize> {
    let around = candidates.iter().filter(|region| contains(region, line));
    let open = around.filter(|region| !is_folded(folded, region));
    open.min_by_key(|region| region.end_line - region.start_line)
        .map(|region| region.start_line)
}

/// The folded region that starts on `line`, or else the outermost folded one around it, the one that is seen:
/// Expand unfolds it.
pub(crate) fn to_unfold(folded: &[FoldRange], line: usize) -> Option<usize> {
    if let Some(region) = folded.iter().find(|region| region.start_line == line) {
        return Some(region.start_line);
    }
    let around = folded.iter().filter(|region| contains(region, line));
    around
        .max_by_key(|region| region.end_line - region.start_line)
        .map(|region| region.start_line)
}

/// Collapse Recursively: the region Collapse would fold, and every region inside it.
pub(crate) fn to_fold_recursively(
    candidates: &[FoldRange],
    folded: &[FoldRange],
    line: usize,
) -> Vec<usize> {
    let Some(start) = to_fold(candidates, folded, line) else {
        return Vec::new();
    };
    with_inner(candidates, start)
}

/// Expand Recursively: the region Expand would unfold, and every folded region inside it.
pub(crate) fn to_unfold_recursively(folded: &[FoldRange], line: usize) -> Vec<usize> {
    let Some(start) = to_unfold(folded, line) else {
        return Vec::new();
    };
    with_inner(folded, start)
}

fn with_inner(regions: &[FoldRange], start: usize) -> Vec<usize> {
    let Some(outer) = regions.iter().find(|region| region.start_line == start) else {
        return Vec::new();
    };
    let inner = regions.iter().filter(|region| is_inside(region, outer));
    let mut lines: Vec<_> = inner.map(|region| region.start_line).collect();
    lines.push(start);
    lines.sort_unstable();
    lines.dedup();
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(start_line: usize, end_line: usize) -> FoldRange {
        FoldRange::new(start_line, end_line)
    }

    /// A function `a` with a function `b` in it, which has an `if`; another `if` in `a`; a class `c` and a
    /// class `d`.
    fn candidates() -> Vec<FoldRange> {
        vec![
            region(0, 10),
            region(2, 6),
            region(3, 5),
            region(7, 9),
            region(11, 15),
            region(16, 20),
        ]
    }

    /// ED-4: Collapse takes the innermost open region, then the one around it.
    #[test]
    fn ed4_collapse_folds_from_the_inside_out() {
        let candidates = candidates();
        assert_eq!(to_fold(&candidates, &[], 4), Some(3));
        assert_eq!(to_fold(&candidates, &[region(3, 5)], 3), Some(2));
        assert_eq!(
            to_fold(&candidates, &[region(3, 5), region(2, 6)], 2),
            Some(0)
        );
        assert_eq!(to_fold(&candidates, &[], 21), None);
    }

    /// ED-4: Expand takes the folded region of the line, or the one around it.
    #[test]
    fn ed4_expand_unfolds_the_region_of_the_line() {
        let folded = [region(2, 6), region(3, 5), region(16, 20)];
        assert_eq!(to_unfold(&folded, 2), Some(2));
        assert_eq!(to_unfold(&folded, 6), Some(2));
        assert_eq!(to_unfold(&folded, 17), Some(16));
        assert_eq!(to_unfold(&folded, 4), Some(2), "the outer one is seen");
        assert_eq!(to_unfold(&folded, 0), None);
    }

    /// ED-4: the recursive ones take the regions inside too, and only them.
    #[test]
    fn ed4_recursive_folding_takes_the_regions_inside() {
        let candidates = candidates();
        let folded = [region(2, 6), region(3, 5), region(16, 20)];
        assert_eq!(to_fold_recursively(&candidates, &folded, 2), [0, 2, 3, 7]);
        assert_eq!(to_unfold_recursively(&folded, 2), [2, 3]);
        assert_eq!(to_unfold_recursively(&folded, 0), [0usize; 0]);
        assert_eq!(to_fold_recursively(&candidates, &[], 12), [11]);
    }
}
