//! Undo and redo. Only the newest state is kept whole; each older one is its
//! difference from the next newer, so a long note costs one copy and its
//! edits, not a copy a step. Differences are between stored states, so text
//! changed without a step (input method preedit, Save As renaming pictures)
//! cannot spoil them.

use std::collections::VecDeque;
use std::ops::Range;

/// The most steps, and the most bytes, one note keeps. The newest step is
/// kept even when it alone is larger.
const STEPS: usize = 400;
const BYTES: usize = 32 * 1024 * 1024;

/// A state as the change from the next newer one: its first `head` and last
/// `tail` bytes, with `middle` between them.
struct Older {
    head: usize,
    tail: usize,
    middle: String,
    selection: Range<usize>,
}

impl Older {
    fn of(old: &str, newer: &str, selection: Range<usize>) -> Self {
        let (a, b) = (old.as_bytes(), newer.as_bytes());
        let mut head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        while !old.is_char_boundary(head) {
            head -= 1;
        }
        let most = a.len().min(b.len()) - head;
        let mut tail = a.iter().rev().zip(b.iter().rev()).take(most).take_while(|(x, y)| x == y).count();
        while !old.is_char_boundary(a.len() - tail) {
            tail -= 1;
        }
        Self { head, tail, middle: old[head..a.len() - tail].to_owned(), selection }
    }

    fn restore(&self, newer: &str) -> String {
        [&newer[..self.head], &self.middle, &newer[newer.len() - self.tail..]].concat()
    }

    fn bytes(&self) -> usize {
        self.middle.len() + std::mem::size_of::<Self>()
    }
}

#[derive(Default)]
pub(super) struct History {
    newest: Option<(String, Range<usize>)>,
    older: VecDeque<Older>,
    older_bytes: usize,
}

impl History {
    pub fn push(&mut self, text: String, selection: Range<usize>) {
        if let Some((previous, chosen)) = self.newest.take() {
            let older = Older::of(&previous, &text, chosen);
            self.older_bytes += older.bytes();
            self.older.push_back(older);
        }
        self.newest = Some((text, selection));
        let newest = self.newest.as_ref().map_or(0, |(text, _)| text.len());
        while !self.older.is_empty() && (self.older.len() >= STEPS || newest + self.older_bytes > BYTES) {
            if let Some(oldest) = self.older.pop_front() {
                self.older_bytes -= oldest.bytes();
            }
        }
    }

    pub fn pop(&mut self) -> Option<(String, Range<usize>)> {
        let (text, selection) = self.newest.take()?;
        if let Some(older) = self.older.pop_back() {
            self.older_bytes -= older.bytes();
            self.newest = Some((older.restore(&text), older.selection));
        }
        Some((text, selection))
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    #[cfg(test)]
    fn bytes(&self) -> usize {
        self.newest.as_ref().map_or(0, |(text, _)| text.len()) + self.older_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Edits all over a note, among multi-byte letters, then every step back.
    #[test]
    fn every_state_comes_back() {
        let pieces = ["a", "é", "è", "汉", "🙂", "\n", "", "word "];
        let mut seed = 7u64;
        let mut roll = |upto: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % upto.max(1)
        };
        let mut history = History::default();
        let mut text = String::from("héllo 汉字 🙂\n");
        let mut states = Vec::new();
        for step in 0..300 {
            history.push(text.clone(), step..step);
            states.push(text.clone());
            let edges: Vec<usize> = text.char_indices().map(|(at, _)| at).chain([text.len()]).collect();
            let from = roll(edges.len());
            let to = (from + roll(4)).min(edges.len() - 1);
            text.replace_range(edges[from]..edges[to], pieces[roll(pieces.len())]);
        }
        for (step, state) in states.iter().enumerate().rev() {
            assert_eq!(history.pop(), Some((state.clone(), step..step)));
        }
        assert_eq!(history.pop(), None);
    }

    #[test]
    fn a_long_note_keeps_one_copy_and_its_edits() {
        let mut history = History::default();
        let mut text = "line of a long note\n".repeat(12_000);
        for _ in 0..500 {
            history.push(text.clone(), 0..0);
            text.insert(120_000, 'x');
        }
        assert_eq!(history.older.len() + 1, STEPS);
        assert!(history.bytes() < text.len() + 100_000, "{}", history.bytes());
    }

    #[test]
    fn large_steps_stay_within_the_limit_and_the_newest_is_kept() {
        let mut history = History::default();
        for letter in ['a', 'b', 'c', 'd', 'e', 'f'] {
            history.push(letter.to_string().repeat(10 << 20), 0..0);
        }
        assert!(history.bytes() <= BYTES);
        assert_eq!(history.older.len(), 2);
        history.push("z".repeat(40 << 20), 0..0);
        assert_eq!(history.pop().map(|(text, _)| text.len()), Some(40 << 20));
        assert_eq!(history.pop(), None);
    }
}
