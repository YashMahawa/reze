//! Matplotlib figures in the reader's theme, for every app.
//!
//! A Python cell draws with [`DEFAULTS`]: Matplotlib's own default colours,
//! each one step off so that the figure's SVG says which of them the cell
//! left alone. [`paint`] then puts the theme's colours (or Matplotlib's real
//! ones) in their place. Colours the cell set itself, and anything Matplotlib
//! computed (a colour map, a shaded surface), stay as they are, and a new
//! theme needs no new run.

/// A theme's colours for a figure.
pub struct Ink {
    /// The card the figure lies on.
    pub paper: [u8; 3],
    pub text: [u8; 3],
    /// Axes and ticks.
    pub axis: [u8; 3],
    /// Grid lines and the legend's border.
    pub line: [u8; 3],
    /// The colour cycle.
    pub cycle: Vec<[u8; 3]>,
}

/// `matplotlibrc` lines. Colours are written without `#`, a comment there.
pub const DEFAULTS: &str = "\
figure.facecolor: fefffe
figure.edgecolor: fefffe
axes.facecolor: fefffe
text.color: 010000
axes.labelcolor: 010000
axes.edgecolor: 000001
xtick.color: 000001
ytick.color: 000001
grid.color: b0b0b1
legend.edgecolor: cccccd
patch.edgecolor: 010000
hatch.color: 010000
boxplot.boxprops.color: 010000
boxplot.whiskerprops.color: 010000
boxplot.capprops.color: 010000
boxplot.flierprops.color: 010000
boxplot.flierprops.markeredgecolor: 010000
axes.prop_cycle: cycler('color', ['1f77b5', 'ff7f0f', '2ca02d', 'd62729', '9467be', '8c564c', 'e377c3', '7f7f80', 'bcbd23', '17bed0'])
";

/// The cycle's marks in [`DEFAULTS`] with Matplotlib's own colours.
const CYCLE: [(u32, u32); 10] = [
    (0x1f77b5, 0x1f77b4),
    (0xff7f0f, 0xff7f0e),
    (0x2ca02d, 0x2ca02c),
    (0xd62729, 0xd62728),
    (0x9467be, 0x9467bd),
    (0x8c564c, 0x8c564b),
    (0xe377c3, 0xe377c2),
    (0x7f7f80, 0x7f7f7f),
    (0xbcbd23, 0xbcbd22),
    (0x17bed0, 0x17becf),
];

fn colour(mark: u32, ink: Option<&Ink>) -> Option<u32> {
    let pack = |[r, g, b]: [u8; 3]| u32::from_be_bytes([0, r, g, b]);
    let (own, themed) = match mark {
        0xfefffe => (0xffffff, ink.map(|ink| ink.paper)),
        0x010000 => (0x000000, ink.map(|ink| ink.text)),
        0x000001 => (0x000000, ink.map(|ink| ink.axis)),
        0xb0b0b1 => (0xb0b0b0, ink.map(|ink| ink.line)),
        0xcccccd => (0xcccccc, ink.map(|ink| ink.line)),
        _ => {
            let at = CYCLE.iter().position(|(each, _)| *each == mark)?;
            (CYCLE[at].1, ink.and_then(|ink| ink.cycle.get(at % ink.cycle.len().max(1)).copied()))
        }
    };
    Some(themed.map_or(own, pack))
}

/// A figure drawn with [`DEFAULTS`] in a theme's colours, or in
/// Matplotlib's own without one.
pub fn paint(svg: &str, ink: Option<&Ink>) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(at) = rest.find('#') {
        let (before, tail) = rest.split_at(at + 1);
        out.push_str(before);
        rest = tail;
        let Some(hex) = tail.get(..6).filter(|hex| hex.bytes().all(|byte| byte.is_ascii_hexdigit())) else { continue };
        if tail.as_bytes().get(6).is_some_and(u8::is_ascii_alphanumeric) {
            continue;
        }
        if let Some(found) = u32::from_str_radix(hex, 16).ok().and_then(|mark| colour(mark, ink)) {
            out.push_str(&format!("{found:06x}"));
            rest = &tail[6..];
        }
    }
    out.push_str(rest);
    out
}

/// The colour cycle: `first`, then each time the one of `others` least like
/// those already taken.
pub fn cycle(first: [u8; 3], others: &[[u8; 3]]) -> Vec<[u8; 3]> {
    let apart = |a: &[u8; 3], b: &[u8; 3]| a.iter().zip(b).map(|(a, b)| (i32::from(*a) - i32::from(*b)).pow(2)).sum::<i32>();
    let (mut taken, mut left) = (vec![first], others.to_vec());
    while !left.is_empty() {
        let mut best = (0, -1);
        for (at, each) in left.iter().enumerate() {
            let near = taken.iter().map(|one| apart(one, each)).min().unwrap_or(0);
            if near > best.1 {
                best = (at, near);
            }
        }
        taken.push(left.remove(best.0));
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_colours_the_cell_left_alone_follow_the_theme() {
        let svg = "<svg><path style=\"fill: #fefffe\"/><path style=\"stroke: #1f77b5; stroke-width: 1\"/><path stroke=\"#ff7f0f\"/>\
                   <path fill=\"#1f77b4\"/><path fill=\"#ff0000\"/><use xlink:href=\"#m010000a\"/><g style=\"fill:#010000\">é#</g></svg>";
        let ink = Ink { paper: [1, 2, 3], text: [250, 250, 250], axis: [9, 9, 9], line: [8, 8, 8], cycle: vec![[16, 32, 48], [17, 17, 17]] };
        let themed = paint(svg, Some(&ink));
        assert_eq!(themed, svg.replace("#fefffe", "#010203").replace("#1f77b5", "#102030").replace("#ff7f0f", "#111111").replace("#010000\"", "#fafafa\""));
        let own = paint(svg, None);
        assert_eq!(own, svg.replace("#fefffe", "#ffffff").replace("#1f77b5", "#1f77b4").replace("#ff7f0f", "#ff7f0e").replace("#010000\"", "#000000\""));
    }

    #[test]
    fn every_default_is_a_mark_paint_knows() {
        for line in DEFAULTS.lines() {
            let (_, value) = line.split_once(": ").unwrap();
            for hex in value.split(|c: char| !c.is_ascii_hexdigit()).filter(|hex| hex.len() == 6) {
                assert!(colour(u32::from_str_radix(hex, 16).unwrap(), None).is_some(), "{line}");
            }
        }
        assert_eq!(DEFAULTS.lines().last().unwrap().matches('\'').count() / 2, CYCLE.len() + 1);
    }

    #[test]
    fn neighbours_in_the_cycle_differ() {
        assert_eq!(cycle([0, 0, 0], &[[10, 0, 0], [255, 255, 255], [0, 200, 0]]), [[0, 0, 0], [255, 255, 255], [0, 200, 0], [10, 0, 0]]);
    }
}
