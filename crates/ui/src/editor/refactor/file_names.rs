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

/// The name of the file `file` when it is called after `name`, written in the way of its name now; `None`: it has the name
/// already.
pub fn called_after(file: &str, name: &str) -> Option<String> {
    let (stem, end) = file.rsplit_once('.')?;
    let begins_small = stem.starts_with(char::is_lowercase);
    let last_word = stem.rsplit_once('.').map(|(_, last)| last);
    let last_is_there =
        last_word.is_some_and(|last| words(name).last().is_some_and(|word| word == last));
    let manner = match stem {
        _ if last_is_there => Manner::Dotted(1),
        _ if stem.contains('-') => Manner::Kebab,
        _ if stem.contains('_') => Manner::Snake,
        _ if begins_small && stem.contains(char::is_uppercase) => Manner::Camel,
        _ => Manner::AsItIs,
    };
    let after = manner.written(name)?;
    let is_other = !has_the_name(file, name) && !after.eq_ignore_ascii_case(stem);
    is_other.then(|| format!("{after}.{end}"))
}

/// The new name of what the file `from` declares as `name`, when the file is called `to`; `None`: the file has not the
/// name of it, or the new one cannot be a name.
pub fn declared_in(from: &str, to: &str, name: &str) -> Option<String> {
    let manner = manner(from, name)?;
    let (stem, _) = to.rsplit_once('.')?;
    let is_big = name.starts_with(char::is_uppercase);
    let as_the_name = |word: &str, is_first: bool| {
        let mut letters = word.chars();
        let first = letters.next();
        let first = first.map(|first| match is_first && !is_big {
            true => first.to_lowercase().to_string(),
            false => first.to_uppercase().to_string(),
        });
        first.unwrap_or_default() + letters.as_str()
    };
    let new = match manner {
        // The capitals in the middle stay: `HTMLView`.
        Manner::AsItIs | Manner::Camel => as_the_name(stem, true),
        Manner::Kebab | Manner::Snake | Manner::Dotted(_) => {
            let words = words(stem);
            let words = words.iter().enumerate();
            words.map(|(at, word)| as_the_name(word, at == 0)).collect()
        }
    };
    let is_of_a_name = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
    let is_a_name = !new.starts_with(|letter: char| letter.is_numeric())
        && !new.is_empty()
        && new.chars().all(is_of_a_name);
    (is_a_name && new != name).then_some(new)
}

/// The ends of the names of scripts.
const SCRIPTS: [&str; 9] = [
    ".d.ts", ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs",
];

/// Whether a file is called as a script: a name without an end is none.
pub fn is_a_script(name: &str) -> bool {
    let mut stems = SCRIPTS.iter().filter_map(|end| name.strip_suffix(end));
    stems.any(|stem| !stem.is_empty())
}

/// A name for what a file, or a module, gives when it has none: `userCard` for `user-card.ts`, `UserCard` for
/// `UserCard.tsx`, the one of the directory for an `index`.
pub fn name_in(path: &str) -> String {
    let stem_of = |name| {
        let stem = SCRIPTS.iter().find_map(|end| str::strip_suffix(name, end));
        stem.unwrap_or(name)
    };
    let is_letter = |letter: char| letter.is_alphanumeric();
    let mut stems = path.split('/').rev().map(stem_of);
    let stem = stems.find(|stem| *stem != "index" && stem.contains(is_letter));
    let words = stem.unwrap_or_default().split(|letter| !is_letter(letter));
    let mut name = String::new();
    for word in words {
        let mut letters = word.chars();
        match letters.next() {
            Some(first) if !name.is_empty() => name.extend(first.to_uppercase()),
            first => name.extend(first),
        }
        name.push_str(letters.as_str());
    }
    match name.chars().next() {
        None => "value".to_owned(),
        Some(first) if first.is_numeric() => format!("_{name}"),
        Some(_) => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n48_the_name_of_what_a_file_gives() {
        for (path, expected) in [
            ("src/user-card.ts", "userCard"),
            ("UserCard.tsx", "UserCard"),
            ("src/cart/index.ts", "cart"),
            ("../cart.service", "cartService"),
            ("@scope/lib", "lib"),
            ("2fa.js", "_2fa"),
            ("index.ts", "value"),
        ] {
            assert_eq!(name_in(path), expected);
        }
    }

    #[test]
    fn n46_the_words_of_a_name() {
        assert_eq!(words("CartService"), ["cart", "service"]);
        assert_eq!(words("HTMLParser2"), ["html", "parser2"]);
        assert_eq!(words("user_id"), ["user", "id"]);
        assert_eq!(words("$a"), ["a"]);
    }

    #[test]
    fn n45_nv140_the_file_is_called_after_the_class() {
        for (file, name, expected) in [
            ("utils.ts", "CartService", Some("CartService.ts")),
            ("old-name.ts", "CartService", Some("cart-service.ts")),
            ("old_name.ts", "CartService", Some("cart_service.ts")),
            ("oldName.ts", "CartService", Some("cartService.ts")),
            ("old.service.ts", "CartService", Some("cart.service.ts")),
            ("cart.service.ts", "CartService", None),
            ("cart-service.ts", "CartService", None),
            ("cart.ts", "Cart", None),
        ] {
            let after = called_after(file, name);
            assert_eq!(after.as_deref(), expected, "{file} {name}");
        }
    }

    #[test]
    fn n50_nv151_the_class_follows_the_file() {
        for (from, to, name, expected) in [
            (
                "cart.service.ts",
                "wish-list.service.ts",
                "CartService",
                Some("WishListService"),
            ),
            ("cart-service.ts", "wish.ts", "CartService", Some("Wish")),
            ("CartView.tsx", "HTMLView.tsx", "CartView", Some("HTMLView")),
            ("cart.ts", "wish.ts", "Cart", Some("Wish")),
            ("cart.ts", "wish.ts", "cart", Some("wish")),
            ("cart.ts", "wish.ts", "Store", None),
            ("cart.ts", "2.ts", "Cart", None),
            ("Cart.ts", "wish list.ts", "Cart", None),
        ] {
            assert_eq!(declared_in(from, to, name).as_deref(), expected, "{to}");
        }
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
