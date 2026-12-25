//! What the person changed in the places of the tool windows, as a table of a file (U1, U2, docs/decisions/0188): for the
//! set of projects and for a layout with a name.
//!
//! ```toml
//! layout = { version = 1, order = [{ location = "left", half = "second", windows = ["navigation.structure"] }], second = [{ location = "left", open = true, front = "navigation.structure" }], share = { left = 0.6 } }
//! ```
//!
//! It has a version of its own: the version of the file stays, so a build that knows nothing of it still reads the file.
//! Another version, or something that is not such a table, gives the places as the plugins want them; an entry of a wrong
//! kind is left out.

use toml::{Table, Value};
use webcyclone_core::api::tool_windows::Dock;

use super::{Arrangement, Half, HalfState, PlaceState, SIDES, Slot};

/// The version this build writes and reads.
const VERSION: i64 = 1;

pub(crate) fn location(dock: Dock) -> &'static str {
    match dock {
        Dock::Left => "left",
        Dock::Right => "right",
        Dock::Bottom => "bottom",
    }
}

pub(crate) fn dock(location: &str) -> Option<Dock> {
    match location {
        "left" => Some(Dock::Left),
        "right" => Some(Dock::Right),
        "bottom" => Some(Dock::Bottom),
        _ => None,
    }
}

fn dock_of(table: &Table) -> Option<Dock> {
    dock(table.get("location")?.as_str()?)
}

/// A finite number, written as an integer or not; not beyond what a window could measure.
fn number(value: &Value) -> Option<f32> {
    let number = match value {
        Value::Float(number) => *number,
        Value::Integer(number) => *number as f64,
        _ => return None,
    };
    (number.is_finite() && number.abs() <= 1e6).then_some(number as f32)
}

/// The first half of a side: what the versions before the halves wrote too.
pub(crate) fn place(table: &Table) -> Option<PlaceState> {
    Some(PlaceState {
        location: dock_of(table)?,
        is_open: table.get("open")?.as_bool()?,
        size: table.get("size").and_then(number).unwrap_or(0.),
        front: table
            .get("front")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

pub(crate) fn place_table(place: &PlaceState) -> Table {
    let mut table = Table::new();
    let location = location(place.location);
    table.insert("location".into(), Value::String(location.into()));
    table.insert("open".into(), Value::Boolean(place.is_open));
    table.insert("size".into(), Value::Float(place.size.into()));
    if let Some(front) = &place.front {
        table.insert("front".into(), Value::String(front.clone()));
    }
    table
}

/// The arrangement a value of the file says; the one of the plugins when it says none.
pub(crate) fn read(value: Option<&Value>) -> Arrangement {
    let table = value.and_then(Value::as_table);
    let Some(table) =
        table.filter(|it| it.get("version").and_then(Value::as_integer) == Some(VERSION))
    else {
        return Arrangement::default();
    };
    let list = |key: &str| {
        let list = table.get(key).and_then(Value::as_array).map(Vec::as_slice);
        list.unwrap_or_default().iter().filter_map(Value::as_table)
    };
    let order = |table: &Table| {
        let half = match table.get("half")?.as_str()? {
            "first" => Half::First,
            "second" => Half::Second,
            _ => return None,
        };
        let windows = table.get("windows")?.as_array()?.iter();
        let windows = windows.filter_map(Value::as_str).map(str::to_owned);
        Some((Slot::new(dock_of(table)?, half), windows.collect()))
    };
    let second = |table: &Table| {
        Some(HalfState {
            slot: Slot::second(dock_of(table)?),
            is_open: table.get("open")?.as_bool()?,
            front: table
                .get("front")
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    };
    let shares = table.get("share").and_then(Value::as_table);
    let share = |dock: Dock| {
        let share = shares?.get(location(dock))?.as_float()?;
        Some((dock, share as f32))
    };
    Arrangement {
        orders: list("order").filter_map(order).collect(),
        seconds: list("second").filter_map(second).collect(),
        shares: SIDES.into_iter().filter_map(share).collect(),
    }
}

/// The value for the file; `None`: the person changed nothing.
pub(crate) fn written(arrangement: &Arrangement) -> Option<Value> {
    if *arrangement == Arrangement::default() {
        return None;
    }
    let text = |text: &str| Value::String(text.to_owned());
    let orders = arrangement.orders.iter().map(|(slot, windows)| {
        let half = match slot.half {
            Half::First => "first",
            Half::Second => "second",
        };
        let windows = windows.iter().map(|id| text(id)).collect();
        Value::Table(Table::from_iter([
            ("location".to_owned(), text(location(slot.dock))),
            ("half".to_owned(), text(half)),
            ("windows".to_owned(), Value::Array(windows)),
        ]))
    });
    let seconds = arrangement.seconds.iter().map(|state| {
        let mut table = Table::from_iter([
            ("location".to_owned(), text(location(state.slot.dock))),
            ("open".to_owned(), Value::Boolean(state.is_open)),
        ]);
        if let Some(front) = &state.front {
            table.insert("front".to_owned(), text(front));
        }
        Value::Table(table)
    });
    let shares = arrangement.shares.iter();
    let shares = shares.map(|(dock, share)| {
        let share = Value::Float(f64::from(*share));
        (location(*dock).to_owned(), share)
    });
    Some(Value::Table(Table::from_iter([
        ("version".to_owned(), Value::Integer(VERSION)),
        ("order".to_owned(), Value::Array(orders.collect())),
        ("second".to_owned(), Value::Array(seconds.collect())),
        ("share".to_owned(), Value::Table(shares.collect())),
    ])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrangement() -> Arrangement {
        Arrangement {
            orders: vec![
                (Slot::second(Dock::Left), vec!["structure".into()]),
                (
                    Slot::first(Dock::Right),
                    vec!["notes".into(), "todo".into()],
                ),
            ],
            seconds: vec![HalfState {
                slot: Slot::second(Dock::Left),
                is_open: true,
                front: Some("structure".into()),
            }],
            shares: vec![(Dock::Left, 0.625)],
        }
    }

    /// U1, U2: what is written is read back, and nothing is written where the person changed nothing.
    #[test]
    fn u1_u2_an_arrangement_is_read_as_it_was_written() {
        let value = written(&arrangement()).expect("a value");
        assert_eq!(read(Some(&value)), arrangement());
        assert_eq!(written(&Arrangement::default()), None);
    }

    /// U1: another version, another kind of value and nothing at all give the places of the plugins; a broken entry does
    /// not take the others with it.
    #[test]
    fn u1_a_broken_arrangement_hinders_nothing() {
        let table = |text: &str| Value::Table(text.parse::<Table>().expect("TOML"));
        for text in ["", "version = 2\nshare = { left = 0.6 }", "version = \"1\""] {
            assert_eq!(read(Some(&table(text))), Arrangement::default(), "{text}");
        }
        assert_eq!(read(Some(&Value::Integer(1))), Arrangement::default());
        assert_eq!(read(None), Arrangement::default());
        let half_broken = table(
            r#"
            version = 1
            order = [
                { location = "top", half = "first", windows = ["a"] },
                { location = "left", half = "third", windows = ["b"] },
                { location = "left", half = "second", windows = ["structure", 7] },
                5,
            ]
            second = [{ location = "left" }, { location = "left", open = true }]
            share = { left = "much", right = 0.25 }
            "#,
        );
        let expected = Arrangement {
            orders: vec![(Slot::second(Dock::Left), vec!["structure".into()])],
            seconds: vec![HalfState {
                slot: Slot::second(Dock::Left),
                is_open: true,
                front: None,
            }],
            shares: vec![(Dock::Right, 0.25)],
        };
        assert_eq!(read(Some(&half_broken)), expected);
    }
}
