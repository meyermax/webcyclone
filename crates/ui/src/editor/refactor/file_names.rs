//! The name of a file that follows the name of what it declares (N46, NV-140, docs/decisions/0187): `cart.service.ts` has
//! `CartService`, `CartService.ts` too. The file keeps the way its name is written in.

/// The words of a name: `cart`, `service` of `CartService`; `html`, `parser` of `HTMLParser`.
fn words(name: &str) -> Vec<String> {
    let letters: Vec<char> = name.chars().collect();
    let mut words: Vec<String> = Vec::new();
    let mut is_open = false;
    for (at, letter) in letters.iter().copied().enumerate() {
        if !letter.is_alphanumeric() {
            is_open = false;
            continue;
        }
        let before = at.checked_sub(1).map(|at| letters[at]);
        let ends_capitals = before.is_some_and(char::is_uppercase)
            && letters.get(at + 1).is_some_and(|next| next.is_lowercase());
        let begins = letter.is_uppercase()
            && (before.is_some_and(|before| !before.is_uppercase()) || ends_capitals);
        if begins || !is_open {
            words.push(String::new());
            is_open = true;
        }
        if let Some(word) = words.last_mut() {
            word.extend(letter.to_lowercase());
        }
    }
    words
}

/// How the name of a file is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Manner {
    /// As the class: `CartService`.
    AsItIs,
    /// `cartService`.
    Camel,
    /// `cart-service`.
    Kebab,
    /// `cart_service`.
    Snake,
    /// `cart.service`: so many words are behind the `.`.
    Dotted(usize),
}

impl Manner {
    fn written(self, name: &str) -> Option<String> {
        let words = words(name);
        Some(match self {
            Self::AsItIs => name.to_owned(),
            Self::Camel => {
                let mut letters = name.chars();
                let first: String = letters.next()?.to_lowercase().collect();
                first + letters.as_str()
            }
            Self::Kebab => words.join("-"),
            Self::Snake => words.join("_"),
            Self::Dotted(behind) => {
                let before = words
                    .len()
                    .checked_sub(behind)
                    .filter(|before| *before > 0)?;
                format!(
                    "{}.{}",
                    words[..before].join("-"),
                    words[before..].join("-")
                )
            }
        })
    }
}

/// The way the name of the file `file` is written in, when it is the one of `name`.
fn manner(file: &str, name: &str) -> Option<Manner> {
    let (stem, _) = file.rsplit_once('.')?;
    let dotted = (1..words(name).len()).map(Manner::Dotted);
    let manners = [Manner::AsItIs, Manner::Camel, Manner::Kebab, Manner::Snake];
    let mut manners = manners.into_iter().chain(dotted);
    manners.find(|manner| manner.written(name).as_deref() == Some(stem))
}

/// Whether the file has the name of what it declares.
pub fn has_the_name(file: &str, name: &str) -> bool {
    manner(file, name).is_some()
}

/// The name that the file `file`, without its directory, gets when what it declares is not `old` any more but `new`;
/// `None`: the file has not the name of it.
pub fn follows(file: &str, old: &str, new: &str) -> Option<String> {
    let (stem, end) = file.rsplit_once('.')?;
    let after = manner(file, old)?.written(new)?;
    // A disk that does not tell the capitals apart has the file already.
    (!after.eq_ignore_ascii_case(stem)).then(|| format!("{after}.{end}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n46_the_words_of_a_name() {
        assert_eq!(words("CartService"), ["cart", "service"]);
        assert_eq!(words("HTMLParser2"), ["html", "parser2"]);
        assert_eq!(words("user_id"), ["user", "id"]);
        assert_eq!(words("$a"), ["a"]);
    }

    #[test]
    fn n46_nv140_the_file_keeps_the_way_its_name_is_written_in() {
        for (file, expected) in [
            ("cart.service.ts", "wish-list.service.ts"),
            ("CartService.ts", "WishListService.ts"),
            ("cartService.js", "wishListService.js"),
            ("cart-service.ts", "wish-list-service.ts"),
            ("cart_service.ts", "wish_list_service.ts"),
        ] {
            let after = follows(file, "CartService", "WishListService");
            assert_eq!(after.as_deref(), Some(expected), "{file}");
        }
        assert_eq!(
            follows("cart.service.ts", "CartService", "CartStore").as_deref(),
            Some("cart.store.ts")
        );
        for file in ["cart.ts", "services.ts", "cart.service.spec.ts", "index.ts"] {
            assert_eq!(follows(file, "CartService", "WishService"), None, "{file}");
        }
        assert_eq!(
            follows("cart.ts", "cart", "Cart"),
            None,
            "the same on many disks"
        );
        assert_eq!(follows("cart.service.ts", "CartService", "Cart"), None);
    }
}
