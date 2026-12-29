import CoreText
import UIKit

extension NSAttributedString.Key {
    /// A formula standing in the text, a `MathSlot`.
    static let math = NSAttributedString.Key("reze.math")
    /// What copying this character gives instead of it.
    static let copied = NSAttributedString.Key("reze.copied")
    static let target = NSAttributedString.Key("reze.target")
    static let wash = NSAttributedString.Key("reze.wash")
    static let struck = NSAttributedString.Key("reze.struck")
    static let ruled = NSAttributedString.Key("reze.ruled")
    static let shift = NSAttributedString.Key("reze.shift")
}

/// A formula's place in a line, in points.
final class MathSlot {
    let formula: Formula
    let size: CGSize
    let ascent: CGFloat
    init(formula: Formula, size: CGSize, ascent: CGFloat) { (self.formula, self.size, self.ascent) = (formula, size, ascent) }
}

/// Laid-out text: lines of equal least height with the glyphs centred in them.
/// A line holding a tall formula grows by itself, the others keep their height. Made on any thread, then only read.
final class TextBlock {
    struct Line {
        let line: CTLine
        let range: NSRange
        let x: CGFloat, top: CGFloat, height: CGFloat, baseline: CGFloat, width: CGFloat
    }

    let text: NSAttributedString
    private(set) var lines: [Line] = []
    private(set) var size: CGSize = .zero
    let color: Colour

    /// `align`: "start", "center" or "end". `font` sets the lines' own metrics.
    /// `gap` is the least room between a tall formula and the lines beside it.
    init(_ text: NSAttributedString, width: CGFloat, font: CTFont, lineHeight: CGFloat, color: Colour, align: String = "start", gap: CGFloat = 0) {
        self.text = text
        self.color = color
        let typesetter = CTTypesetterCreateWithAttributedString(text)
        let ascent = CTFontGetAscent(font), descent = CTFontGetDescent(font)
        var start = 0, top: CGFloat = 0, widest: CGFloat = 0
        let string = text.string as NSString, length = text.length
        while start < length {
            let count = width.isFinite ? max(CTTypesetterSuggestLineBreak(typesetter, start, Double(width) + 0.5), 1)
                : { let r = string.range(of: "\n", range: NSRange(location: start, length: length - start)); return r.location == NSNotFound ? length - start : r.location + 1 - start }()
            let line = CTTypesetterCreateLine(typesetter, CFRange(location: start, length: count))
            var up: CGFloat = 0, down: CGFloat = 0
            let drawn = CGFloat(CTLineGetTypographicBounds(line, &up, &down, nil))
            let used = drawn - CGFloat(CTLineGetTrailingWhitespaceWidth(line))
            // Glyphs of another script's font may stand taller than the text's own.
            let high = max(ascent, up), low = max(descent, down)
            let height = max(lineHeight, high + low + (up > ascent || down > descent ? gap : 0))
            let spare = min(gap, height - high - low) / 2
            var baseline = top + (height - ascent - descent) / 2 + ascent
            baseline = min(max(baseline, top + high + spare), top + height - low - spare)
            let paragraph = string.paragraphRange(for: NSRange(location: start, length: 0))
            let flush: CGFloat = align == "center" ? 0.5 : (align == "end") != Self.rightToLeft(string, paragraph) ? 1 : 0
            let x = width.isFinite ? max((width - used) * flush, 0) : 0
            lines.append(Line(line: line, range: NSRange(location: start, length: count), x: x, top: top, height: height, baseline: baseline, width: used))
            widest = max(widest, used)
            top += height
            start += count
        }
        if lines.isEmpty { top = max(lineHeight, ascent + descent) }
        size = CGSize(width: width.isFinite ? width : ceil(widest), height: top)
    }

    private static func rightToLeft(_ text: NSString, _ range: NSRange) -> Bool {
        for at in range.location..<min(NSMaxRange(range), range.location + 200) {
            switch text.character(at: at) {
            case 0x590...0x8ff, 0xfb1d...0xfdff, 0xfe70...0xfeff: return true
            case 0x41...0x5a, 0x61...0x7a, 0xc0...0x24f, 0x370...0x52f, 0x900...0xdff, 0x3040...0x9fff, 0xac00...0xd7a3: return false
            default: continue
            }
        }
        return false
    }

    /// The width of its longest line if nothing broke, and of its longest unbreakable piece.
    static func measures(_ text: NSAttributedString) -> (word: CGFloat, line: CGFloat) {
        guard text.length > 0 else { return (0, 0) }
        let typesetter = CTTypesetterCreateWithAttributedString(text)
        func width(_ start: Int, _ length: Int) -> CGFloat {
            let line = CTTypesetterCreateLine(typesetter, CFRange(location: start, length: length))
            return CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil) - CTLineGetTrailingWhitespaceWidth(line))
        }
        var word: CGFloat = 0, line: CGFloat = 0
        let string = text.string as NSString
        string.enumerateSubstrings(in: NSRange(location: 0, length: string.length), options: [.byLines, .substringNotRequired]) { _, range, _, _ in
            line = max(line, width(range.location, range.length))
        }
        let breaks = CFStringTokenizerCreate(nil, string, CFRange(location: 0, length: string.length), kCFStringTokenizerUnitLineBreak, nil)
        while CFStringTokenizerAdvanceToNextToken(breaks) != [] {
            let range = CFStringTokenizerGetCurrentTokenRange(breaks)
            word = max(word, width(range.location, range.length))
        }
        return (ceil(word), ceil(line))
    }

    // MARK: Places

    func line(at y: CGFloat) -> Int {
        lines.firstIndex { y < $0.top + $0.height } ?? max(lines.count - 1, 0)
    }

    /// The character boundary nearest `point`.
    func index(at point: CGPoint) -> Int {
        guard !lines.isEmpty else { return 0 }
        let line = lines[line(at: point.y)]
        let at = CTLineGetStringIndexForPosition(line.line, CGPoint(x: point.x - line.x, y: 0))
        guard at != kCFNotFound else { return line.range.location }
        // Past a line's end is before its line break, not on the next line.
        let last = NSMaxRange(line.range)
        if at >= last, last > line.range.location, (text.string as NSString).character(at: last - 1) == 10 { return last - 1 }
        return min(at, last)
    }

    func caret(_ index: Int) -> CGRect {
        guard let line = lines.last(where: { $0.range.location <= index }) ?? lines.first else { return CGRect(x: 0, y: 0, width: 2, height: size.height) }
        let x = CTLineGetOffsetForStringIndex(line.line, index, nil)
        return CGRect(x: line.x + CGFloat(x) - 1, y: line.top, width: 2, height: line.height)
    }

    /// One rectangle for each line's part of `range` (one for each run of it where directions mix).
    func rects(_ range: NSRange, full: Bool = true) -> [CGRect] {
        var out: [CGRect] = []
        for line in lines {
            guard let part = line.range.intersection(range), part.length > 0 else { continue }
            var boxes: [CGRect] = []
            for run in CTLineGetGlyphRuns(line.line) as! [CTRun] {
                let r = CTRunGetStringRange(run)
                guard let own = NSRange(location: r.location, length: r.length).intersection(part), own.length > 0 else { continue }
                let a = CGFloat(CTLineGetOffsetForStringIndex(line.line, own.location, nil))
                let rtl = CTRunGetStatus(run).contains(.rightToLeft)
                var b = CGFloat(CTLineGetOffsetForStringIndex(line.line, NSMaxRange(own), nil))
                if NSMaxRange(own) == r.location + r.length || (a == b) {
                    let width = CGFloat(CTRunGetTypographicBounds(run, CFRange(location: 0, length: 0), nil, nil, nil))
                    let first = CTRunGetGlyphCount(run) > 0 ? { var p = CGPoint.zero; CTRunGetPositions(run, CFRange(location: 0, length: 1), &p); return p.x }() : a
                    b = rtl ? first : first + width
                }
                let up = CTFontGetAscent(attribute(.font, own.location) as! CTFont? ?? Fonts.font("", 15))
                let down = CTFontGetDescent(attribute(.font, own.location) as! CTFont? ?? Fonts.font("", 15))
                let box = CGRect(x: line.x + min(a, b), y: full ? line.top : line.baseline - up, width: abs(b - a), height: full ? line.height : up + down)
                if let last = boxes.last, abs(last.maxX - box.minX) < 1, last.minY == box.minY, last.height == box.height { boxes[boxes.count - 1] = last.union(box) }
                else { boxes.append(box) }
            }
            out += boxes
        }
        return out
    }

    func attribute(_ key: NSAttributedString.Key, _ index: Int) -> Any? {
        index >= 0 && index < text.length ? text.attribute(key, at: index, effectiveRange: nil) : nil
    }

    /// The link under `point`, if any, with a little room around it.
    func link(at point: CGPoint) -> String? {
        guard let line = lines.first(where: { point.y >= $0.top && point.y < $0.top + $0.height }), point.x >= line.x - 6, point.x <= line.x + line.width + 6 else { return nil }
        let at = CTLineGetStringIndexForPosition(line.line, CGPoint(x: point.x - line.x, y: 0))
        return (attribute(.target, at) ?? attribute(.target, at - 1)) as? String
    }

    /// Where the link under a point stands, on its line.
    func linkBox(at point: CGPoint) -> CGRect? {
        guard let line = lines.first(where: { point.y >= $0.top && point.y < $0.top + $0.height }) else { return nil }
        let at = min(CTLineGetStringIndexForPosition(line.line, CGPoint(x: point.x - line.x, y: 0)), text.length - 1)
        var range = NSRange()
        for place in [at, at - 1] where place >= 0 {
            if text.attribute(.target, at: place, longestEffectiveRange: &range, in: NSRange(location: 0, length: text.length)) != nil {
                return rects(range).first { $0.midY >= line.top && $0.midY < line.top + line.height }
            }
        }
        return nil
    }

    /// The text of `range` as it is copied: a formula gives its source.
    func copied(_ range: NSRange) -> String {
        var out = ""
        text.enumerateAttribute(.copied, in: range) { value, part, _ in
            out += value as? String ?? text.attributedSubstring(from: part).string
        }
        return out.replacingOccurrences(of: "\u{200b}", with: "")
    }

    // MARK: Drawing

    /// The formulas set in the lines.
    var formulas: [Formula] {
        var out: [Formula] = []
        text.enumerateAttribute(.math, in: NSRange(location: 0, length: text.length)) { value, _, _ in if let slot = value as? MathSlot { out.append(slot.formula) } }
        return out
    }
    /// Draws the lines crossing `clip`. Gives false when a formula is still to be drawn.
    @discardableResult
    func draw(in context: CGContext, clip: CGRect = .infinite, sharp: [String: Core.Drawn] = [:], marks: () -> Void = {}) -> Bool {
        var complete = true
        text.enumerateAttribute(.wash, in: NSRange(location: 0, length: text.length)) { value, range, _ in
            guard let wash = value as? UIColor else { return }
            context.setFillColor(wash.cgColor)
            for box in Wash.boxes(rects(range, full: false), text, range) where box.intersects(clip) {
                context.addPath(CGPath(roundedRect: box, cornerWidth: min(5, box.width / 2), cornerHeight: 5, transform: nil))
                context.fillPath()
            }
        }
        marks()
        for line in lines where line.top < clip.maxY && line.top + line.height > clip.minY {
            context.saveGState()
            context.setFillColor(color.cg)
            // The page is turned, not the letters: a leaning font would lean back.
            context.translateBy(x: line.x, y: line.baseline)
            context.scaleBy(x: 1, y: -1)
            context.textMatrix = .identity
            context.textPosition = .zero
            CTLineDraw(line.line, context)
            context.restoreGState()
            text.enumerateAttribute(.math, in: line.range) { value, range, _ in
                guard let slot = value as? MathSlot else { return }
                let x = line.x + CGFloat(CTLineGetOffsetForStringIndex(line.line, range.location, nil))
                let place = CGRect(origin: CGPoint(x: x, y: line.baseline - slot.ascent), size: slot.size)
                guard let picture = sharp[slot.formula.key] ?? slot.formula.drawn else { complete = false; return }
                UIGraphicsPushContext(context)
                UIImage(cgImage: picture.image).draw(in: place)
                UIGraphicsPopContext()
            }
            for (key, y) in [(NSAttributedString.Key.struck, CGFloat(-0.3)), (.ruled, 0.14)] {
                text.enumerateAttribute(key, in: line.range) { value, range, _ in
                    guard let ink = value as? UIColor, let font = attribute(.font, range.location) else { return }
                    let em = CTFontGetSize(font as! CTFont)
                    context.setFillColor(ink.cgColor)
                    for box in rects(range) { context.fill(CGRect(x: box.minX, y: line.baseline + em * y, width: box.width, height: max(1, em * 0.06))) }
                }
            }
        }
        return complete
    }
}

/// The ground behind inline code and marked words: it has room of its own, so it
/// never lies over the space beside it.
enum Wash {
    static let kern: CGFloat = 4, reach: CGFloat = 3
    /// `range` without the backticks or equals signs that mark it.
    static func bare(_ string: NSString, _ range: NSRange) -> NSRange {
        func mark(_ at: Int) -> Bool { string.character(at: at) == 96 || string.character(at: at) == 61 }
        var from = range.location, to = NSMaxRange(range)
        guard to <= string.length else { return range }
        while from < to, mark(from) { from += 1 }
        while to > from, mark(to - 1) { to -= 1 }
        return to > from ? NSRange(location: from, length: to - from) : range
    }
    /// Moves what stands before and after `range` away from it.
    static func room(_ text: NSMutableAttributedString, _ range: NSRange, before: Bool = true, after: Bool = true) {
        let string = text.string as NSString
        guard range.length > 0 else { return }
        let own = bare(string, range)
        if after { text.addAttribute(.kern, value: kern, range: string.rangeOfComposedCharacterSequence(at: NSMaxRange(own) - 1)) }
        var last = own.location - 1
        while last >= 0, string.character(at: last) == 96 || string.character(at: last) == 61 { last -= 1 }
        if before, last >= 0, string.character(at: last) != 10, text.attribute(.math, at: last, effectiveRange: nil) == nil {
            text.addAttribute(.kern, value: kern, range: string.rangeOfComposedCharacterSequence(at: last))
        }
    }
    /// `boxes` of a washed range, a little wider than its letters.
    static func boxes(_ boxes: [CGRect], _ text: NSAttributedString, _ range: NSRange) -> [CGRect] {
        let ends = text.attribute(.kern, at: NSMaxRange(range) - 1, effectiveRange: nil) != nil
        return boxes.enumerated().map { at, box in
            CGRect(x: box.minX - reach, y: box.minY - 0.5, width: box.width - (ends && at == boxes.count - 1 ? kern : 0) + reach * 2, height: box.height + 1)
        }
    }
}
