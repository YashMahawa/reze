//! RichEdit offsets count UTF-16 units, including one unit per paragraph break.
//! Index logical lines so moving the caret doesn't have to copy the note.
#[derive(Default)]
pub struct Positions {
    starts: Vec<usize>,
    pairs: Vec<usize>,
}

impl Positions {
    pub fn new(text: &str) -> Self {
        let mut index = Self::default();
        let mut offset = 0;
        for ch in text.chars() {
            offset += ch.len_utf16();
            if ch == '\n' {
                index.starts.push(offset);
            } else if ch.len_utf16() == 2 {
                index.pairs.push(offset);
            }
        }
        index
    }

    pub fn at(&self, caret: usize) -> (usize, usize) {
        let line = self.starts.partition_point(|&start| start <= caret);
        let start = if line == 0 { 0 } else { self.starts[line - 1] };
        let extra = self.pairs.partition_point(|&end| end <= caret)
            - self.pairs.partition_point(|&end| end <= start);
        (line + 1, caret - start - extra + 1)
    }
}

#[test]
fn counts_logical_lines_and_unicode_characters_from_one() {
    let index = Positions::new("😀\n\n日😀\t\n");
    assert_eq!(index.at(0), (1, 1));
    assert_eq!(index.at(2), (1, 2));
    assert_eq!(index.at(3), (2, 1));
    assert_eq!(index.at(8), (3, 4));
    assert_eq!(index.at(9), (4, 1));
}
