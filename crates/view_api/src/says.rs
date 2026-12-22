//! What an element says of itself to the person's screen reader and to an agent of the control API alike.

use rune::El;

/// Rune tells the screen reader that an element is selected or checked and does not tell a reader of the elements of a
/// frame (`rune::ElementInfo`): a view says both here, so that `window.elements` gives them (RS-4,
/// docs/decisions/0165). An element has one mark: it is selected, checked or private.
pub trait Says {
    /// The item of a list, of a tree, of a table or of tabs is the selected one or not (`El::a11y_selected`).
    #[must_use]
    fn says_selected(self, selected: bool) -> Self;

    /// The check box or the button that stays pressed is on or not (`El::checked`).
    #[must_use]
    fn says_checked(self, checked: bool) -> Self;
}

pub const SELECTED: &str = "webcyclone-selected";
pub const CHECKED: &str = "webcyclone-checked";
pub const UNCHECKED: &str = "webcyclone-unchecked";

impl Says for El {
    fn says_selected(self, selected: bool) -> Self {
        let element = self.a11y_selected(selected);
        if selected {
            element.test_id(SELECTED)
        } else {
            element
        }
    }

    fn says_checked(self, checked: bool) -> Self {
        self.checked(checked)
            .test_id(if checked { CHECKED } else { UNCHECKED })
    }
}
