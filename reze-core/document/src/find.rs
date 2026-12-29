//! Finding text that was copied from a note and pasted back. Copy writes
//! formulas with their `$` delimiters and the find field has one line, while
//! the text searched may break its lines elsewhere or carry Markdown marks.

/// `term` as a regular expression where any run of white space matches any
/// other, formula delimiters are optional and marks may sit between
/// characters; every word and symbol must still be there. `None` when there
/// is nothing but delimiters to look for. It is plain syntax that the Rust,
/// Java and ICU engines read alike.
pub fn pasted(term: &str) -> Option<String> {
    // Before the first character, between two, and after the last: only the
    // middle one may take white space on both sides.
    const OPENING: &str = r"(?:(?:\$|\\[\[\]()])\s*)*";
    const CLOSING: &str = r"(?:\s*(?:\$|\\[\[\]()]))*";
    const TRAILING: &str = r"\s*";
    const GAP: &str = r"(?:[\s*_~`>#|]|[-+•◦▪] |[0-9]{1,9}[.)] )+";
    const MARKS: &str = r"[*_~`]*";
    #[derive(PartialEq)]
    enum Last {
        Start,
        Char,
        Gap,
        Delimiter,
    }
    let mut pattern = String::new();
    let mut last = Last::Start;
    let mut words = false;
    let mut chars = term.trim().chars().peekable();
    while let Some(c) = chars.next() {
        let bracket = c == '\\' && chars.peek().is_some_and(|next| "[]()".contains(*next));
        if c == '$' || bracket {
            if bracket {
                chars.next();
            }
            if last != Last::Delimiter {
                // It swallows the white space around it.
                if last == Last::Gap {
                    pattern.truncate(pattern.len() - GAP.len());
                }
                if last == Last::Start {
                    pattern.push_str(OPENING);
                } else {
                    pattern.push_str(CLOSING);
                    pattern.push_str(TRAILING);
                }
                last = Last::Delimiter;
            }
        } else if c.is_whitespace() || "•◦▪".contains(c) {
            if matches!(last, Last::Char) {
                pattern.push_str(GAP);
                last = Last::Gap;
            }
        } else {
            if last == Last::Char {
                pattern.push_str(MARKS);
            }
            pattern.push_str(&regex::escape(c.encode_utf8(&mut [0; 4])));
            last = Last::Char;
            words = true;
        }
    }
    if last == Last::Delimiter && pattern.ends_with(TRAILING) && words {
        pattern.truncate(pattern.len() - TRAILING.len());
    }
    words.then_some(pattern)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delimiters_spaces_and_marks_are_loose_but_words_are_not() {
        let finds = |term: &str, text: &str| regex::Regex::new(&pasted(term).unwrap()).unwrap().is_match(text);
        assert!(finds("the $x^2$ term", "the x^2 term"));
        assert!(finds("one two", "one\n**two**"));
        assert!(finds("• item", "item"));
        assert!(!finds("one two", "one three"));
        assert_eq!(pasted("$ $"), None);
    }
}
