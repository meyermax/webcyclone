//! The fonts the program carries (UI-17, UI-15, docs/decisions/0141, 0142): Inter for the interface and JetBrains Mono
//! NL for the code, under the SIL Open Font License (`assets/fonts`, the texts of the licenses beside them). Rune is
//! given them in place of its own Inter, so a headless picture and the window have the same letters.

/// The files, for `AppSpec::fonts`.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-Regular.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-Italic.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-Bold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-BoldItalic.ttf"),
];

/// The family of the interface and the one of the code.
pub const FAMILIES: (&str, &str) = ("Inter", "JetBrains Mono NL");
