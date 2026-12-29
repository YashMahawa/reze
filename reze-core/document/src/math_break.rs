//! Where a long formula may break onto the next line: the one rule for every
//! Reze app (Linux, Windows, macOS, Android, iOS).
//!
//! In running text a formula breaks after a top-level relation (`=`, `<`,
//! `\le`, …) or binary operator (`+`, `-`, `\cdot`, …), as TeX does. Each
//! piece is typeset on its own and carries its operator's space, so pieces
//! stand together, with nothing but a chance to break between them, exactly as
//! wide as the whole.
//! In a table's cell a formula stays whole. A display formula is broken by the
//! typesetter itself, to a width given by [`wrapped_tex`].

use std::ops::Range;

const RELATIONS: &[&str] = &[
    "le", "leq", "ge", "geq", "ne", "neq", "approx", "equiv", "sim", "simeq", "cong", "propto",
    "to", "rightarrow", "Rightarrow", "leftarrow", "Leftarrow", "leftrightarrow",
    "Leftrightarrow", "iff", "implies", "mapsto", "lt", "gt", "ll", "gg", "in", "notin",
    "subset", "subseteq", "supset", "supseteq",
    "longrightarrow", "Longrightarrow", "longleftarrow", "Longleftarrow", "longleftrightarrow",
    "Longleftrightarrow", "longmapsto",
];
const BINARIES: &[&str] = &["cdot", "times", "pm", "mp", "div", "ast", "circ", "oplus", "otimes", "cup", "cap"];
const STYLES: &[&str] = &["\\displaystyle", "\\textstyle"];

/// The pieces of `tex`, each valid on its own; one piece when there is no
/// top-level break or the formula is too short to be worth breaking.
pub fn pieces(tex: &str) -> Vec<String> {
    parts(tex).into_iter().map(|(piece, _)| piece).collect()
}

/// [`pieces`] with the bytes of `tex` each stands for, together covering it all.
pub fn parts(tex: &str) -> Vec<(String, Range<usize>)> {
    let whole = || vec![(tex.to_owned(), 0..tex.len())];
    // Rows and columns keep together.
    if tex.len() > 8192 || tex.contains('&') || tex.contains("\\\\") {
        return whole();
    }
    let trimmed = tex.trim();
    let (style, body) = STYLES
        .iter()
        .find_map(|style| trimmed.strip_prefix(style).map(|rest| (*style, rest)))
        .unwrap_or(("", trimmed));
    // A space keeps `\displaystyle` apart from a following letter.
    let style = if style.is_empty() { String::new() } else { format!("{style} ") };
    if body.chars().count() < 24 {
        return whole();
    }
    let bytes = body.as_bytes();
    let mut breaks = Vec::new();
    let mut depth = 0i32;
    // Whether the previous top-level token can be a left operand.
    let mut operand = false;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        match byte {
            b'\\' => {
                let start = index + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end].is_ascii_alphabetic() {
                    end += 1;
                }
                if end == start {
                    // `\{`, `\,`, `\|` …: one escaped character.
                    index = (start + 1).min(bytes.len());
                    operand = true;
                    continue;
                }
                let name = &body[start..end];
                match name {
                    "left" | "begin" => depth += 1,
                    "right" | "end" => depth -= 1,
                    _ => {}
                }
                index = end;
                if depth == 0 && RELATIONS.contains(&name) {
                    breaks.push(index);
                    operand = false;
                } else if depth == 0 && BINARIES.contains(&name) && operand {
                    breaks.push(index);
                    operand = false;
                } else if name == "right" || name == "end" {
                    // Skip the delimiter or environment name that follows.
                    operand = true;
                } else {
                    operand = !matches!(name, "left" | "begin" | "quad" | "qquad");
                }
                continue;
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                operand = true;
            }
            b'^' | b'_' => {
                // A one-token script is never a break point.
                index += 1;
                while index < bytes.len() && bytes[index] == b' ' {
                    index += 1;
                }
                if index < bytes.len() && bytes[index] != b'{' && bytes[index] != b'\\' {
                    index += 1;
                }
                operand = true;
                continue;
            }
            b'=' | b'<' | b'>' if depth == 0 => {
                breaks.push(index + 1);
                operand = false;
            }
            b'+' | b'-' if depth == 0 && operand => {
                breaks.push(index + 1);
                operand = false;
            }
            b' ' | b'\t' | b'\n' => {}
            // Brackets group like braces: KaTeX may break inside them, but
            // the Qt reader's tables keep `(V_GS - V_t)` together.
            b'(' | b'[' => {
                depth += 1;
                operand = false;
            }
            b')' | b']' => {
                depth -= 1;
                operand = true;
            }
            b',' => operand = false,
            _ => operand = true,
        }
        index += 1;
    }
    if depth != 0 || breaks.is_empty() {
        return whole();
    }
    let offset = body.as_ptr() as usize - tex.as_ptr() as usize;
    let mut parts: Vec<(String, Range<usize>)> = Vec::new();
    let mut from = 0;
    for at in breaks {
        if at >= body.len() || body[at..].trim().is_empty() {
            break;
        }
        let piece = body[from..at].trim();
        if piece.is_empty() {
            continue;
        }
        // An empty operand gives the operator its space once its own has
        // moved to the next piece.
        let next = at + body[at..].len() - body[at..].trim_start().len();
        parts.push((format!("{style}{piece}\\mathord{{}}"), offset + from..offset + next));
        from = next;
    }
    parts.push((format!("{style}{}", body[from..].trim()), offset + from..tex.len()));
    if parts.len() < 2 {
        return whole();
    }
    parts[0].1.start = 0;
    parts
}

/// Letters that may name a function, so brackets after them are its argument.
const LETTERS: &[&str] = &[
    "alpha", "beta", "gamma", "delta", "epsilon", "varepsilon", "zeta", "eta", "theta", "kappa", "lambda", "mu", "nu", "xi",
    "pi", "rho", "sigma", "tau", "phi", "varphi", "chi", "psi", "omega", "Gamma", "Delta", "Theta", "Lambda", "Xi", "Pi",
    "Sigma", "Phi", "Psi", "Omega", "ell",
];
/// The longest bracketed part kept on one line.
const TOGETHER: usize = 40;

/// `tex` with short bracketed parts such as `[n - 1]` made one letter to the
/// typesetter, which would otherwise break a line inside them.
fn together(tex: &str) -> String {
    if tex.contains("\\begin") || tex.contains('&') || tex.contains("\\\\") {
        return tex.to_owned();
    }
    let bytes = tex.as_bytes();
    let mut groups: Vec<Range<usize>> = Vec::new();
    // Where each open bracket stands, and whether it may be kept together.
    let mut open: Vec<(usize, bool)> = Vec::new();
    let (mut braces, mut index, mut plain) = (0i32, 0, true);
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => {
                let start = index + 1;
                index = start + bytes[start..].iter().take_while(|byte| byte.is_ascii_alphabetic()).count();
                if index == start {
                    index = (start + 1).min(bytes.len());
                    plain = true;
                } else {
                    plain = LETTERS.contains(&&tex[start..index]);
                }
                continue;
            }
            b'{' => braces += 1,
            b'}' => {
                braces -= 1;
                plain = true;
            }
            b'(' | b'[' if braces == 0 => {
                open.push((index, plain));
                plain = true;
            }
            b')' | b']' if braces == 0 => {
                match open.pop() {
                    Some((from, true)) if plain && open.is_empty() && index - from <= TOGETHER => groups.push(from..index + 1),
                    Some(_) => {}
                    None => return tex.to_owned(),
                }
                plain = true;
            }
            b' ' | b'\t' | b'\n' => {}
            _ => plain = true,
        }
        index += 1;
    }
    let mut out = String::with_capacity(tex.len() + groups.len() * 10);
    let mut from = 0;
    for group in groups {
        // Nothing to break in `f(x)`.
        if !tex[group.clone()].contains(['+', '-', '=', '<', '>', '\\']) || !open.is_empty() {
            continue;
        }
        out += &tex[from..group.start];
        out += "\\mathord{";
        out += &tex[group.clone()];
        out.push('}');
        from = group.end;
    }
    out + &tex[from..]
}

/// Marks a display formula to be broken onto lines `wrap` engine points
/// wide ("Break long equations onto lines"); kept in its TeX so caches key
/// it apart from the unbroken one.
const WRAP_MARK: char = '\u{1}';

pub fn wrapped_tex(tex: &str, wrap: f64) -> String {
    format!("{WRAP_MARK}{}{WRAP_MARK}{}", wrap.round() as i64, together(tex))
}

/// The width and plain TeX of a formula marked by [`wrapped_tex`].
pub fn wrap_of(tex: &str) -> Option<(f64, &str)> {
    let rest = tex.strip_prefix(WRAP_MARK)?;
    let (width, tex) = rest.split_once(WRAP_MARK)?;
    Some((width.parse().ok()?, tex))
}

#[cfg(test)]
mod tests {
    use super::{parts, pieces, together, wrap_of, wrapped_tex};

    #[test]
    fn parts_cover_their_source() {
        let tex = r"\displaystyle I_D = k_n'\dfrac{W}{L} V_{OV} V_{DS} + \lambda V_{DS}";
        let parts = parts(tex);
        assert_eq!(parts.len(), 3);
        assert_eq!((parts[0].1.start, parts[2].1.end), (0, tex.len()));
        assert!(parts.windows(2).all(|pair| pair[0].1.end == pair[1].1.start));
        assert_eq!(&tex[parts[2].1.clone()], r"\lambda V_{DS}");
    }

    #[test]
    fn short_brackets_keep_together() {
        assert_eq!(together(r"y[n - 1] + f(x)"), r"y\mathord{[n - 1]} + f(x)");
        assert_eq!(together(r"H(e^{j\omega}) = \omega(n + 1)"), r"H\mathord{(e^{j\omega})} = \omega\mathord{(n + 1)}");
        // Sized brackets, a root's index and a function's argument stay as they are.
        for tex in [r"\left(a + b\right)", r"\big(a + b\big)", r"\sqrt[n-1]{x}", r"\sin(a + b)", "[0, a + 1"] {
            assert_eq!(together(tex), tex);
        }
    }

    #[test]
    fn a_wrapped_formula_gives_back_its_width_and_source() {
        assert_eq!(wrap_of(&wrapped_tex("a = b", 210.4)), Some((210.0, "a = b")));
        assert_eq!(wrap_of("a = b"), None);
    }

    #[test]
    fn long_arrows_break_and_rows_do_not() {
        assert_eq!(pieces(r"\text{periodic signal} \Longrightarrow \text{series}").len(), 2);
        assert_eq!(pieces(r"\begin{matrix} a = b & c = d \\ e = f & g = h \end{matrix}").len(), 1);
    }

    #[test]
    fn breaks_after_relations_and_binary_operators() {
        assert_eq!(
            pieces(r"I_D = \dfrac{1}{2}k_n'\dfrac{W}{L}(V_{GS} - V_t)^2 = \dfrac{1}{2}k_n'\dfrac{W}{L}V_{OV}^2"),
            vec![
                r"I_D =\mathord{}".to_owned(),
                r"\dfrac{1}{2}k_n'\dfrac{W}{L}(V_{GS} - V_t)^2 =\mathord{}".to_owned(),
                r"\dfrac{1}{2}k_n'\dfrac{W}{L}V_{OV}^2".to_owned(),
            ]
        );
    }

    #[test]
    fn keeps_groups_scripts_and_unary_signs_whole() {
        let tex = r"I_D = k_n'\dfrac{W}{L}\left(V_{OV} V_{DS} - \dfrac{1}{2}V_{DS}^2\right)";
        assert_eq!(pieces(tex), vec![r"I_D =\mathord{}".to_owned(), r"k_n'\dfrac{W}{L}\left(V_{OV} V_{DS} - \dfrac{1}{2}V_{DS}^2\right)".to_owned()]);
        assert_eq!(pieces(r"x = -5 + e^{-t} + y_-"), vec![r"x = -5 + e^{-t} + y_-".to_owned()]);
        assert_eq!(pieces(r"\displaystyle\frac{1}{2\pi}\int_{-\infty}^{\infty} |X(j\omega)|^2\,d\omega = E_x + E_y")[1], r"\displaystyle E_x +\mathord{}");
    }

    #[test]
    fn short_or_unbalanced_formulas_stay_whole() {
        assert_eq!(pieces("a = b"), vec!["a = b".to_owned()]);
        assert_eq!(pieces(r"\left( a = b + c + d + e + f + g"), vec![r"\left( a = b + c + d + e + f + g".to_owned()]);
    }
}
