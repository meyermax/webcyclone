//! Where a line of one side is on the other (G18, docs/decisions/0198), for the two texts to scroll together: the lines
//! that both have stand beside each other, the ones of a change go by as fast as the other side needs.

use std::ops::Range;

use webcyclone_core::line_changes::Group;

/// Which side a place is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}

/// The place on the other side of a place on `side`, both in lines from the start of the text.
pub fn across(groups: &[Group], side: Side, at: f32) -> f32 {
    let sides = |group: &Group| -> (Range<usize>, Range<usize>) {
        match side {
            Side::Old => (group.old.clone(), group.new.clone()),
            Side::New => (group.new.clone(), group.old.clone()),
        }
    };
    let next = groups.partition_point(|group| sides(group).0.end as f32 <= at);
    if let Some(group) = groups.get(next) {
        let (here, there) = sides(group);
        if at >= here.start as f32 {
            let share = (at - here.start as f32) / here.len() as f32;
            return there.start as f32 + share * there.len() as f32;
        }
    }
    match next.checked_sub(1) {
        Some(last) => {
            let (here, there) = sides(&groups[last]);
            at - here.end as f32 + there.end as f32
        }
        None => at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-136: a line that both sides have is found, a place in a change goes as far through it as on this side, and one
    /// way back is the other one.
    #[test]
    fn g18_gt136_a_place_on_the_other_side() {
        // Two lines came after the first one; four became one; two went.
        let group = |old, new| Group { old, new };
        let groups = [group(1..1, 1..3), group(3..7, 5..6), group(9..11, 8..8)];
        let old = |at: f32| across(&groups, Side::New, at);
        let new = |at: f32| across(&groups, Side::Old, at);
        assert_eq!([old(0.), old(0.5)], [0., 0.5]);
        assert_eq!([old(1.), old(2.), old(3.), old(4.)], [1., 1., 1., 2.]);
        assert_eq!([old(5.), old(5.5), old(6.)], [3., 5., 7.]);
        assert_eq!([old(7.5), old(8.), old(10.)], [8.5, 11., 13.]);
        assert_eq!([new(0.), new(1.), new(2.)], [0., 3., 4.]);
        assert_eq!([new(3.), new(5.), new(7.)], [5., 5.5, 6.]);
        assert_eq!([new(9.), new(10.), new(11.), new(12.)], [8., 8., 8., 9.]);
        assert_eq!(across(&[], Side::New, 7.25), 7.25);
    }
}
