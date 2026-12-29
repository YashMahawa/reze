import UIKit

/// How a note is set: the reading settings and what drawing it needs.
struct ReadStyle {
    var size: CGFloat = 15
    var lineHeight: CGFloat = 1.65
    var font = "Manrope"
    var palette: Palette
    /// Pixels to a point.
    var display: CGFloat = 3
    var imageMode = "auto"
    var svgMode = "auto"
    var breakEquations = false
    /// The tallest a picture is drawn, in points.
    var pictureMaxHeight: CGFloat = .infinity
    /// Drawings are sized to the text round them; not in the presenter.
    var sizeByLabels = true
    /// On a step card, not on the page.
    var onCard = false
    /// The ground pictures stand on.
    var paper: Colour
    var ink: Colour
    /// What the reader folded, turned to or opened, by name.
    var folds: [String: Int] = [:]
    var repeats: [Int: Int] = [:]
    /// The names of the note's `<details>` sections, in order.
    var sections: [String] = []
    var canTick = false
    /// Python cells answer to Run, and what they gave, by their fold's name.
    var canRun = false
    var cells: [String: PythonCell] = [:]
    var plotsThemed = true
    /// Opens a picture by the target the note gives it.
    var asset: (String) -> Asset? = { _ in nil }

    init(palette: Palette) { self.palette = palette; paper = palette.surface; ink = palette.text }

    func inked(_ ink: Colour) -> ReadStyle { var s = self; s.ink = ink; return s }
}

/// A picture file a note links to.
struct Asset {
    var url: URL?
    var data: () -> Data?
    var isSvg: Bool
    var key: String
}

/// Words with their look: runs become one attributed string, formulas standing in it.
extension ReadStyle {
    /// A table's cell keeps formulas whole and its code unpainted.
    func text(_ source: [ReadRun], size: CGFloat, weight: Int = 400, inCell: Bool = false, room: CGFloat = .infinity) -> (NSAttributedString, slot: CGFloat) {
        let out = NSMutableAttributedString()
        let scale = Formulas.scale(size, display), inkHex = ink.hex
        let runs = inCell ? source : Self.breakable(source, scale, inkHex)
        let base = Fonts.font(font, size, weight: weight)
        var tallest: CGFloat = 0
        for (index, run) in runs.enumerated() {
            if run.kind == "math" {
                let formula = Formulas.formula(run.text, display: false, scale: scale, ink: inkHex)
                Formulas.prepare([formula])
                let copy = run.link ?? "$\(run.text)$"
                if let pixels = formula.pixels {
                    let whole = pixels.width / display
                    // Last resort only: one piece wider than the whole column.
                    let k = !inCell && whole > room ? room / whole : 1
                    let slot = MathSlot(formula: formula, size: CGSize(width: whole * k, height: pixels.height / display * k), ascent: pixels.baseline / display * k)
                    let above = slot.ascent - 0.34 * size, below = slot.size.height - slot.ascent + 0.34 * size
                    tallest = max(tallest, 2 * (max(above, below) + 0.08 * size))
                    out.append(Self.standing(slot, base, [.copied: copy, .foregroundColor: ink.ui]))
                    continue
                }
                out.append(NSAttributedString(string: run.text, attributes: [.font: Fonts.font("serif", size, weight: weight, italic: true), .foregroundColor: ink.ui, .copied: copy]))
                continue
            }
            let code = run.kind == "code"
            var own = size
            if run.lowered || run.raised { own *= 0.75 }
            var look: [NSAttributedString.Key: Any] = [
                .font: Fonts.font(code ? "mono" : font, own, weight: run.bold ? max(700, weight) : weight, italic: run.italic),
                .foregroundColor: ink.ui,
            ]
            if code, !inCell {
                look[.wash] = palette.codeBg.ui
                if run.target == nil { look[.foregroundColor] = palette.codeText.ui }
            } else if run.highlighted {
                look[.wash] = Colour(0xf6c945).alpha(palette.dark ? 0.32 : 0.48).ui
            }
            if let target = run.target {
                look[.foregroundColor] = palette.link.ui
                look[.target] = target
                look[.ruled] = palette.link.ui
            }
            if run.struck { look[.struck] = look[.foregroundColor] }
            if run.lowered { look[NSAttributedString.Key(kCTBaselineOffsetAttributeName as String)] = -size * 0.2 }
            if run.raised { look[NSAttributedString.Key(kCTBaselineOffsetAttributeName as String)] = size * 0.35 }
            var words = run.text
            // Long code in a cell may break after its punctuation.
            if inCell, code { words = words.replacingOccurrences(of: "([_./(\\[,])", with: "$1\u{200b}", options: .regularExpression) }
            out.append(NSAttributedString(string: words, attributes: look))
            let place = NSRange(location: out.length - (words as NSString).length, length: (words as NSString).length)
            if code, !inCell { Wash.room(out, place) } else if run.highlighted {
                // Marked words of several styles are one mark.
                func marked(_ at: Int) -> Bool { runs.indices.contains(at) && runs[at].highlighted && runs[at].kind != "code" }
                Wash.room(out, place, before: !marked(index - 1), after: !marked(index + 1))
            }
        }
        return (out, tallest)
    }

    /// One character that takes `slot`'s room.
    static func standing(_ slot: MathSlot, _ font: CTFont, _ look: [NSAttributedString.Key: Any]) -> NSAttributedString {
        var calls = CTRunDelegateCallbacks(version: kCTRunDelegateVersion1, dealloc: { Unmanaged<MathSlot>.fromOpaque($0).release() },
                                           getAscent: { Unmanaged<MathSlot>.fromOpaque($0).takeUnretainedValue().ascent },
                                           getDescent: { let s = Unmanaged<MathSlot>.fromOpaque($0).takeUnretainedValue(); return s.size.height - s.ascent },
                                           getWidth: { Unmanaged<MathSlot>.fromOpaque($0).takeUnretainedValue().size.width })
        let delegate = CTRunDelegateCreate(&calls, Unmanaged.passRetained(slot).toOpaque())
        var look = look
        look[.font] = font
        look[.math] = slot
        look[NSAttributedString.Key(kCTRunDelegateAttributeName as String)] = delegate
        return NSAttributedString(string: "\u{fffc}", attributes: look)
    }

    /// Long inline formulas become pieces the line may break between; the first
    /// piece copies as the whole formula's source.
    private static func breakable(_ runs: [ReadRun], _ scale: CGFloat, _ ink: String) -> [ReadRun] {
        guard runs.contains(where: { $0.kind == "math" && $0.text.utf16.count >= 24 }) else { return runs }
        return runs.flatMap { run -> [ReadRun] in
            let parts = run.kind == "math" ? Formulas.pieces(run.text, scale: scale, ink: ink).map(\.tex) : []
            guard parts.count > 1 else { return [run] }
            return parts.enumerated().flatMap { index, part -> [ReadRun] in
                var piece = run
                piece.text = part
                piece.link = index == 0 ? "$\(run.text)$" : "\u{200b}"
                // Only a chance to break: the operator carries its own space.
                return index == 0 ? [piece] : [ReadRun(text: "\u{200b}", kind: "text", marks: run.marks), piece]
            }
        }
    }

    /// Every formula in `items`, so a batch of rows is typeset together.
    func formulas(_ items: [ReadItem]) -> [Formula] {
        let hex = ink.hex
        var out: [Formula] = []
        for item in items {
            var inTable = false
            if case .table = item { inTable = true }
            for block in item.blocks {
                let own = block.kind == "heading" ? Spacing.headingSize(block.level, size) : inTable ? size * 0.94 : size
                let ink = block.kind == "heading" ? (palette.heading ?? self.ink).hex : hex
                for run in inTable ? block.runs : Self.breakable(block.runs, Formulas.scale(own, display), ink) {
                    if run.kind == "math" { out.append(Formulas.formula(run.text, display: false, scale: Formulas.scale(own, display), ink: ink)) }
                    if run.kind == "displayMath" { out.append(Formulas.formula(run.text, display: true, scale: Formulas.scale(size, display), ink: hex)) }
                }
            }
        }
        return out
    }
}
