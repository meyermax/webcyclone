//! The size of what a module in Rust answers the host, counted by the host as the engine of JavaScript counts what it
//! gives (`limits.response-bytes`, `call.too-big`, PL-16; docs/decisions/0126): a string by its bytes of UTF-8, a list
//! of bytes by its length, any other list a few bytes per item and what its items count, the rest by what is inside
//! it. The engine counts before it copies the value out of JavaScript; the host gets the value of a module copied out
//! of its memory by wasmtime and counts it before it goes further, so what the plugin may hold is bounded by the
//! memory of its instance, and what reaches the core by the limit.
//!
//! The records, variants and enums of the contract implement it in `generated.rs`.

/// What a value counts against `limits.response-bytes`.
pub(crate) trait Size {
    /// Its bytes as the engine counts them.
    fn size(&self) -> u64;

    /// What one item counts in a list besides its own size: 8, as the engine counts each item of an array; a byte of
    /// a list of bytes is 1, as a byte of a `Uint8Array`, and has no size of its own.
    fn item() -> u64 {
        8
    }
}

macro_rules! nothing {
    ($($type:ty),*) => {
        $(
            impl Size for $type {
                fn size(&self) -> u64 {
                    0
                }
            }
        )*
    };
}

nothing!(bool, u16, u32, u64, i8, i16, i32, i64, f32, f64, char, ());

impl Size for u8 {
    fn size(&self) -> u64 {
        0
    }

    fn item() -> u64 {
        1
    }
}

impl Size for String {
    fn size(&self) -> u64 {
        self.len() as u64
    }
}

impl<T: Size> Size for Vec<T> {
    fn size(&self) -> u64 {
        let items = (self.len() as u64).saturating_mul(T::item());
        self.iter()
            .fold(items, |size, item| size.saturating_add(item.size()))
    }
}

impl<T: Size> Size for Option<T> {
    fn size(&self) -> u64 {
        self.as_ref().map_or(0, Size::size)
    }
}

impl<T: Size, E: Size> Size for Result<T, E> {
    fn size(&self) -> u64 {
        match self {
            Ok(value) => value.size(),
            Err(error) => error.size(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PL-16 (docs/decisions/0126): the host counts what a module answers as the engine counts what JavaScript answers.
    #[test]
    fn pl16_a_value_counts_as_the_engine_counts_it() {
        assert_eq!("ab".to_owned().size(), 2);
        assert_eq!("ж".to_owned().size(), 2, "bytes of UTF-8");
        assert_eq!(vec![1u8, 2, 3].size(), 3, "a list of bytes by its length");
        assert_eq!(
            vec!["ab".to_owned(), String::new()].size(),
            8 + 2 + 8,
            "a few bytes per item and the items"
        );
        assert_eq!(Some("abc".to_owned()).size(), 3);
        assert_eq!(None::<String>.size(), 0);
        assert_eq!(7u32.size(), 0);
        assert_eq!(vec![vec![0u8; 4]; 2].size(), 2 * 8 + 2 * 4);
    }
}
