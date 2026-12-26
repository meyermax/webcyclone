//! The encodings with one byte for a letter (U57, UI-171, docs/decisions/0192): the lower half of each is ASCII, the upper
//! one is a table of 128 letters. A byte without a letter is the control sign with its number, as the browsers read it, so
//! every byte has a letter of its own and a file is written back as it was.

/// An encoding of one byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OneByte {
    Windows1251,
    Windows1252,
    Windows1250,
    Koi8R,
    Koi8U,
    Ibm866,
    Iso8859_1,
    Iso8859_2,
    Iso8859_5,
    Iso8859_15,
}

/// A letter that an encoding has no byte for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoSuchLetter {
    pub letter: char,
    /// Its place in the text, in bytes.
    pub at: usize,
}

impl OneByte {
    pub const ALL: [Self; 10] = [
        Self::Windows1251,
        Self::Windows1252,
        Self::Windows1250,
        Self::Koi8R,
        Self::Koi8U,
        Self::Ibm866,
        Self::Iso8859_1,
        Self::Iso8859_2,
        Self::Iso8859_5,
        Self::Iso8859_15,
    ];

    /// The name of the standard, as the reference and the browsers write it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Windows1251 => "windows-1251",
            Self::Windows1252 => "windows-1252",
            Self::Windows1250 => "windows-1250",
            Self::Koi8R => "KOI8-R",
            Self::Koi8U => "KOI8-U",
            Self::Ibm866 => "IBM866",
            Self::Iso8859_1 => "ISO-8859-1",
            Self::Iso8859_2 => "ISO-8859-2",
            Self::Iso8859_5 => "ISO-8859-5",
            Self::Iso8859_15 => "ISO-8859-15",
        }
    }

    /// The letters of the bytes from 128 on.
    fn upper(self) -> &'static str {
        match self {
            Self::Windows1251 => {
                "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{98}™љ›њќћџ\
                 \u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕї\
                 АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ\
                 абвгдежзийклмнопрстуфхцчшщъыьэюя"
            }
            Self::Windows1252 => {
                "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ\
                 \u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿\
                 ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞß\
                 àáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ"
            }
            Self::Windows1250 => {
                "€\u{81}‚\u{83}„…†‡\u{88}‰Š‹ŚŤŽŹ\u{90}‘’“”•–—\u{98}™š›śťžź\
                 \u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľż\
                 ŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢß\
                 ŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙"
            }
            Self::Koi8R => {
                "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥\u{a0}⌡°²·÷\
                 ═║╒ё╓╔╕╖╗╘╙╚╛╜╝╞╟╠╡Ё╢╣╤╥╦╧╨╩╪╫╬©\
                 юабцдефгхийклмнопярстужвьызшэщчъ\
                 ЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ"
            }
            Self::Koi8U => {
                "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥\u{a0}⌡°²·÷\
                 ═║╒ёє╔ії╗╘╙╚╛ґ╝╞╟╠╡ЁЄ╣ІЇ╦╧╨╩╪Ґ╬©\
                 юабцдефгхийклмнопярстужвьызшэщчъ\
                 ЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ"
            }
            Self::Ibm866 => {
                "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ\
                 абвгдежзийклмноп░▒▓│┤╡╢╖╕╣║╗╝╜╛┐\
                 └┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀\
                 рстуфхцчшщъыьэюяЁёЄєЇїЎў°∙·√№¤■\u{a0}"
            }
            Self::Iso8859_1 => {
                "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\
                 \u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿\
                 ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞß\
                 àáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ"
            }
            Self::Iso8859_2 => {
                "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\
                 \u{a0}Ą˘Ł¤ĽŚ§¨ŠŞŤŹ\u{ad}ŽŻ°ą˛ł´ľśˇ¸šşťź˝žż\
                 ŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢß\
                 ŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙"
            }
            Self::Iso8859_5 => {
                "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\
                 \u{a0}ЁЂЃЄЅІЇЈЉЊЋЌ\u{ad}ЎЏАБВГДЕЖЗИЙКЛМНОП\
                 РСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмноп\
                 рстуфхцчшщъыьэюя№ёђѓєѕіїјљњћќ§ўџ"
            }
            Self::Iso8859_15 => {
                "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\
                 \u{a0}¡¢£€¥Š§š©ª«¬\u{ad}®¯°±²³Žµ¶·ž¹º»ŒœŸ¿\
                 ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞß\
                 àáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ"
            }
        }
    }

    pub fn decode(self, bytes: &[u8]) -> String {
        let upper: Vec<char> = self.upper().chars().collect();
        let letters = bytes.iter().map(|&byte| match byte.checked_sub(128) {
            Some(at) => upper[usize::from(at)],
            None => char::from(byte),
        });
        letters.collect()
    }

    /// The bytes of a text; the first letter that has none is the error: nothing is written in its place.
    pub fn encode(self, text: &str) -> Result<Vec<u8>, NoSuchLetter> {
        let upper: std::collections::HashMap<char, u8> =
            self.upper().chars().zip(128..=255).collect();
        let bytes = text.char_indices().map(|(at, letter)| match letter {
            letter if letter.is_ascii() => Ok(letter as u8),
            letter => upper
                .get(&letter)
                .copied()
                .ok_or(NoSuchLetter { letter, at }),
        });
        bytes.collect()
    }

    /// The first letter of a text that has no byte.
    pub fn check(self, text: &str) -> Result<(), NoSuchLetter> {
        self.encode(text).map(drop)
    }
}
