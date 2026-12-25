//! What the command `webcyclone` of a terminal asks (U20, docs/decisions/0190): not of an agent. The handlers only leave
//! word with the set of the windows, which does it later: nothing here runs as a part of what an agent does.

use webcyclone_control_api::{
    Handlers,
    person::{OpenPath, OpenPaths, OpenPathsAnswer},
};
use webcyclone_core::api::text::Position;
use webcyclone_ui::{State, projects};

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.main::<OpenPaths>(|cx, _, input| {
        let paths = input.paths.into_iter();
        let paths = paths.map(|it| (place_of(&it), it.path));
        let paths = paths.map(|(place, path)| (path.into(), place));
        projects::open_from_outside(cx, paths.collect());
        Ok(OpenPathsAnswer {})
    });
}

/// Where the caret goes: a person counts lines and columns from one.
fn place_of(path: &OpenPath) -> Option<Position> {
    let from_zero = |number: u32| number.saturating_sub(1);
    let column = path.column.map_or(0, from_zero);
    path.line.map(|line| Position::new(from_zero(line), column))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U20: lines and columns are counted from one, as compilers print them; without a line the caret stays.
    #[test]
    fn u20_the_place_is_counted_from_one() {
        let place = |line, column| {
            let path = String::new();
            place_of(&OpenPath { path, line, column })
        };
        assert_eq!(place(Some(12), Some(3)), Some(Position::new(11, 2)));
        assert_eq!(place(Some(12), None), Some(Position::new(11, 0)));
        assert_eq!(place(Some(0), Some(0)), Some(Position::new(0, 0)));
        assert_eq!(place(None, Some(3)), None);
    }
}
