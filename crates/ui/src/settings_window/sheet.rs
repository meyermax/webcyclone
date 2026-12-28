//! The sheet of all the keys (U59, UI-139, docs/decisions/0191): a page for the browser, which prints it or saves it as a PDF.
//! The keys are the ones in force, by the menus as on the page Keymap.

use rust_i18n::t;

use super::keymap_page::{self, KeymapRow};
use crate::palettes::keys::label;

const STYLE: &str = "\
body { font: 11px -apple-system, system-ui, sans-serif; margin: 24px; }
h1 { font-size: 18px; }
main { columns: 3 220px; column-gap: 24px; }
section { margin-bottom: 12px; }
h2 { font-size: 12px; margin: 0 0 4px; break-after: avoid; }
div { display: flex; justify-content: space-between; gap: 12px; padding: 1px 0; break-inside: avoid; }
kbd { font: inherit; white-space: nowrap; color: #555; text-align: right; }
";

/// The page; only the actions that have keys are on it, each once.
pub(super) fn page(rows: &[KeymapRow]) -> String {
    let mut shown: Vec<usize> = (0..rows.len())
        .filter(|at| rows[*at].keys.is_some())
        .collect();
    keymap_page::by_sections(rows, &mut shown);
    let mut lines: Vec<(&str, &str, &str, Vec<String>)> = Vec::new();
    for at in shown {
        let row = &rows[at];
        let Some(keys) = row.keys.as_ref().map(label) else {
            continue;
        };
        match lines.last_mut() {
            Some((_, command, _, all)) if *command == row.command => {
                if !all.contains(&keys) {
                    all.push(keys);
                }
            }
            _ => lines.push((&row.section, &row.command, &row.title, vec![keys])),
        }
    }
    let mut sections = String::new();
    for section in lines.chunk_by(|one, other| one.0 == other.0) {
        let lines = section.iter().map(|(_, _, title, keys)| {
            let keys = escaped(&keys.join(", "));
            format!(
                "<div><span>{}</span><kbd>{keys}</kbd></div>\n",
                escaped(title)
            )
        });
        let lines: String = lines.collect();
        let title = escaped(section[0].0);
        sections += &format!("<section>\n<h2>{title}</h2>\n{lines}</section>\n");
    }
    let title = escaped(&t!("settings_window.keymap.sheet"));
    format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{title}</title>\n<style>\n{STYLE}</style>\n\
         </head>\n<body>\n<h1>{title}</h1>\n<main>\n{sections}</main>\n</body>\n</html>\n"
    )
}

/// A text of a plugin or of the person cannot say anything to the browser.
fn escaped(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-139: a title with signs of HTML is a text.
    #[test]
    fn u59_ui139_a_title_says_nothing_to_the_browser() {
        assert_eq!(escaped("<b> & \"c\""), "&lt;b&gt; &amp; &quot;c&quot;");
    }

    /// UI-139: a menu is where the first of its actions is, also when the row of another one comes before; keys that an
    /// action has in two places are said once.
    #[test]
    fn u59_ui139_the_sheet_goes_by_the_menus() {
        let rows = [
            KeymapRow::of("File", 9, "a.close", "cmd-w"),
            KeymapRow::of("Edit", 5, "b.copy", "cmd-c"),
            KeymapRow::of("File", 1, "c.open", "cmd-o"),
            KeymapRow::of("File", 1, "c.open", "cmd-o"),
            KeymapRow::of("File", 1, "c.open", "cmd-p"),
        ];
        let page = page(&rows);
        let at = |menu: &str| page.find(&format!("<h2>{menu}</h2>")).expect("the menu");
        assert!(at("File") < at("Edit"), "{page}");
        let open = label(rows[2].keys.as_ref().unwrap());
        assert_eq!(page.matches(&open).count(), 1, "{page}");
    }
}
