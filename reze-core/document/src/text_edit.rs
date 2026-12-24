//! One undo step as the smallest change between two texts, in UTF-16
//! units (the editors' own positions): where it starts, what it removed
//! and what it inserted. A history of these costs only the changed text,
//! not a copy of the note per step, and undoing one can put the caret
//! back where the edit was.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    /// Start of the change, in UTF-16 units.
    pub at: usize,
    pub removed: String,
    pub inserted: String,
}

impl TextEdit {
    /// The change that turns `before` into `after`, or `None` if equal.
    pub fn between(before: &str, after: &str) -> Option<Self> {
        if before == after {
            return None;
        }
        let a: Vec<u16> = before.encode_utf16().collect();
        let b: Vec<u16> = after.encode_utf16().collect();
        let mut prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        // Never split a surrogate pair.
        if prefix > 0 && is_high(a[prefix - 1]) {
            prefix -= 1;
        }
        let limit = a.len().min(b.len()) - prefix;
        let mut suffix = a.iter().rev().zip(b.iter().rev()).take(limit).take_while(|(x, y)| x == y).count();
        if suffix > 0 && is_low(a[a.len() - suffix]) {
            suffix -= 1;
        }
        Some(Self {
            at: prefix,
            removed: String::from_utf16_lossy(&a[prefix..a.len() - suffix]),
            inserted: String::from_utf16_lossy(&b[prefix..b.len() - suffix]),
        })
    }

    pub fn removed_len(&self) -> usize {
        self.removed.encode_utf16().count()
    }

    pub fn inserted_len(&self) -> usize {
        self.inserted.encode_utf16().count()
    }

    /// `after` back to `before`.
    pub fn undo(&self, after: &str) -> String {
        splice(after, self.at, self.inserted_len(), &self.removed)
    }

    /// `before` on to `after`.
    pub fn redo(&self, before: &str) -> String {
        splice(before, self.at, self.removed_len(), &self.inserted)
    }
}

fn is_high(unit: u16) -> bool {
    (0xD800..0xDC00).contains(&unit)
}

fn is_low(unit: u16) -> bool {
    (0xDC00..0xE000).contains(&unit)
}

fn splice(text: &str, at: usize, len: usize, with: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let at = at.min(units.len());
    let end = (at + len).min(units.len());
    let mut out = Vec::with_capacity(units.len() - (end - at) + with.len());
    out.extend_from_slice(&units[..at]);
    out.extend(with.encode_utf16());
    out.extend_from_slice(&units[end..]);
    String::from_utf16_lossy(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(before: &str, after: &str) {
        let edit = TextEdit::between(before, after).unwrap();
        assert_eq!(edit.undo(after), before);
        assert_eq!(edit.redo(before), after);
    }

    #[test]
    fn smallest_change() {
        let edit = TextEdit::between("# Title\nhello world\n", "# Title\nhello brave world\n").unwrap();
        assert_eq!(edit, TextEdit { at: 14, removed: String::new(), inserted: "brave ".into() });
    }

    #[test]
    fn equal_texts_make_no_step() {
        assert!(TextEdit::between("same", "same").is_none());
    }

    #[test]
    fn round_trips() {
        round_trip("", "typed");
        round_trip("deleted", "");
        round_trip("aaaa", "aaaaa");
        round_trip("a\nb\nc", "a\nc");
        round_trip("x 😀 y", "x 😁 y");
        round_trip("😀😀", "😀");
        round_trip("$x^2$ and $y$", "$x^3$ and $z$");
    }

    #[test]
    fn positions_are_utf16() {
        let edit = TextEdit::between("😀a", "😀b").unwrap();
        assert_eq!(edit.at, 2);
    }
}
