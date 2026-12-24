//! Which regions the commands of folding fold and unfold (ED-4, E35), by the rules of `main`
//! (`crates/editor/src/folding.rs` there): Collapse takes the innermost open region around the caret, pressed again the
//! one around that; Expand takes the one that is seen. A region is meant by its index among the ones of the text.

use super::regions::Region;

/// The regions of a text and whether each is folded, as the commands look at them.
#[derive(Clone, Copy)]
pub struct Choice<'a> {
    pub regions: &'a [Region],
    pub is_folded: &'a dyn Fn(&Region) -> bool,
}

fn contains(region: &Region, line: usize) -> bool {
    (region.first..=region.last).contains(&line)
}

fn is_inside(inner: &Region, outer: &Region) -> bool {
    outer.hidden.start <= inner.hidden.start && inner.hidden.end <= outer.hidden.end
}

/// How much a region has: its lines, and its bytes for two that begin and end on the same lines.
fn size(region: &Region) -> (usize, usize) {
    (region.last - region.first, region.hidden.len())
}

impl Choice<'_> {
    fn around(&self, line: usize, folded: bool) -> impl Iterator<Item = (usize, &Region)> {
        let regions = self.regions.iter().enumerate();
        regions
            .filter(move |(_, region)| contains(region, line) && (self.is_folded)(region) == folded)
    }

    /// Collapse: the innermost region around a line that is not folded.
    pub fn to_fold(&self, line: usize) -> Option<usize> {
        let around = self.around(line, false);
        around
            .min_by_key(|(_, region)| size(region))
            .map(|(at, _)| at)
    }

    /// Expand: the folded region that begins on a line, or else the outermost folded one around it, the one that is
    /// seen.
    pub fn to_unfold(&self, line: usize) -> Option<usize> {
        let begins = self
            .around(line, true)
            .filter(|(_, region)| region.first == line);
        let seen = begins.max_by_key(|(_, region)| size(region));
        seen.or_else(|| {
            let around = self.around(line, true);
            around.max_by_key(|(_, region)| size(region))
        })
        .map(|(at, _)| at)
    }

    /// A region and every one inside of it.
    fn with_inner(&self, outer: usize) -> Vec<usize> {
        let regions = self.regions.iter().enumerate();
        let inner = regions.filter(|(_, region)| is_inside(region, &self.regions[outer]));
        inner.map(|(at, _)| at).collect()
    }

    /// Collapse Recursively: the region Collapse would fold, and every one inside of it.
    pub fn to_fold_recursively(&self, line: usize) -> Vec<usize> {
        self.to_fold(line)
            .map_or_else(Vec::new, |outer| self.with_inner(outer))
    }

    /// Expand Recursively: the region Expand would unfold, and every one inside of it.
    pub fn to_unfold_recursively(&self, line: usize) -> Vec<usize> {
        self.to_unfold(line)
            .map_or_else(Vec::new, |outer| self.with_inner(outer))
    }

    /// The region the arrow of a line stands for: the widest that begins there.
    pub fn of_the_arrow(&self, line: usize) -> Option<usize> {
        // In the order of their starts.
        let from = self.regions.partition_point(|region| region.first < line);
        let begin = self.regions[from..].iter().enumerate();
        let begin = begin.take_while(|(_, region)| region.first == line);
        let widest = begin.max_by_key(|(_, region)| size(region));
        widest.map(|(at, _)| from + at)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::regions::Kind, *};

    fn region(first: usize, last: usize) -> Region {
        Region {
            kind: Kind::Block,
            hidden: first * 10 + 5..last * 10,
            first,
            last,
        }
    }

    /// A function `a` with a function `b` in it, which has an `if`; another `if` in `a`; a class `c` and a class `d`.
    fn regions() -> Vec<Region> {
        [(0, 10), (2, 6), (3, 5), (7, 9), (11, 15), (16, 20)]
            .map(|(first, last)| region(first, last))
            .into()
    }

    /// The first lines of what `choose` gives while the regions that begin on `folded` are folded.
    fn lines(folded: &[usize], choose: impl Fn(&Choice) -> Vec<usize>) -> Vec<usize> {
        let regions = regions();
        let is_folded = |region: &Region| folded.contains(&region.first);
        let choice = Choice {
            regions: &regions,
            is_folded: &is_folded,
        };
        let chosen = choose(&choice);
        chosen.into_iter().map(|at| regions[at].first).collect()
    }

    fn one(folded: &[usize], choose: impl Fn(&Choice) -> Option<usize>) -> Option<usize> {
        lines(folded, |choice| choose(choice).into_iter().collect())
            .first()
            .copied()
    }

    /// ED-4: Collapse takes the innermost open region, then the one around it.
    #[test]
    fn e35_ed4_collapse_folds_from_the_inside_out() {
        assert_eq!(one(&[], |c| c.to_fold(4)), Some(3));
        assert_eq!(one(&[3], |c| c.to_fold(3)), Some(2));
        assert_eq!(one(&[3, 2], |c| c.to_fold(2)), Some(0));
        assert_eq!(one(&[], |c| c.to_fold(21)), None);
    }

    /// ED-4: Expand takes the folded region of the line, or the one around it that is seen.
    #[test]
    fn e35_ed4_expand_unfolds_the_region_of_the_line() {
        let folded = [2, 3, 16];
        assert_eq!(one(&folded, |c| c.to_unfold(2)), Some(2));
        assert_eq!(one(&folded, |c| c.to_unfold(6)), Some(2));
        assert_eq!(one(&folded, |c| c.to_unfold(17)), Some(16));
        assert_eq!(
            one(&folded, |c| c.to_unfold(4)),
            Some(2),
            "the outer one is seen"
        );
        assert_eq!(one(&folded, |c| c.to_unfold(0)), None);
    }

    /// ED-4: the recursive ones take the regions inside too, and only them.
    #[test]
    fn e35_ed4_recursive_folding_takes_the_regions_inside() {
        let folded = [2, 3, 16];
        assert_eq!(lines(&folded, |c| c.to_fold_recursively(2)), [0, 2, 3, 7]);
        assert_eq!(lines(&folded, |c| c.to_unfold_recursively(2)), [2, 3]);
        assert_eq!(lines(&folded, |c| c.to_unfold_recursively(0)), [0usize; 0]);
        assert_eq!(lines(&[], |c| c.to_fold_recursively(12)), [11]);
    }

    /// E35: the arrow of a line folds the widest region that begins there; the other lines have none.
    #[test]
    fn e35_the_arrow_of_a_line_is_for_the_widest_region() {
        let mut regions = regions();
        regions.insert(
            1,
            Region {
                hidden: 2..3,
                ..region(0, 1)
            },
        );
        regions.sort_by_key(|region| region.hidden.start);
        let choice = Choice {
            regions: &regions,
            is_folded: &|_| false,
        };
        let of = |line| {
            choice
                .of_the_arrow(line)
                .map(|at| (regions[at].first, regions[at].last))
        };
        assert_eq!(of(0), Some((0, 10)));
        assert_eq!(of(7), Some((7, 9)));
        assert_eq!(of(1), None);
        assert_eq!(of(20), None);
    }
}
