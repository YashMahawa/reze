import CoreText
import UIKit

extension NSAttributedString.Key {
    /// Markdown that Live leaves out of sight.
    static let hidden = NSAttributedString.Key("reze.hidden")
    /// Something drawn in place of its characters, a `LiveSlot`.
    static let slot = NSAttributedString.Key("reze.slot")
    /// How a paragraph's lines are set, a `LiveRoom`.
    static let room = NSAttributedString.Key("reze.room")
    /// The callout, quote or code card a paragraph is in, a `LiveCard`.
    static let card = NSAttributedString.Key("reze.card")
}

/// Drawn in place of its characters: a formula, a bullet, a task's box.
final class LiveSlot: NSObject {
    let key: String, width: CGFloat, ascent: CGFloat, descent: CGFloat
    /// The task it ticks.
    let task: Bool
    /// The formula it stands for, to draw it again when its pixels come.
    let formula: Formula?
    /// Draws at the left end of the baseline.
    let draw: (CGContext, CGPoint) -> Void
    init(_ key: String, width: CGFloat, ascent: CGFloat, descent: CGFloat, task: Bool = false, formula: Formula? = nil, draw: @escaping (CGContext, CGPoint) -> Void) {
        (self.key, self.width, self.ascent, self.descent, self.task, self.formula, self.draw) = ("\(key)|\(width)|\(ascent)", width, ascent, descent, task, formula, draw)
    }
    override func isEqual(_ other: Any?) -> Bool { (other as? LiveSlot)?.key == key }
    override var hash: Int { key.hashValue }
}

/// The heights of a paragraph's lines, and what stands in its place.
final class LiveRoom: NSObject {
    var line: CGFloat, ascent: CGFloat, descent: CGFloat
    var top: CGFloat = 0, bottom: CGFloat = 0
    /// The whole paragraph's height when it shows no text of its own.
    var fixed: CGFloat = -1
    /// The part of `top` above its card.
    var outside: CGFloat = 0
    /// A hairline under it.
    var rule: Colour?
    init(line: CGFloat, ascent: CGFloat, descent: CGFloat) { (self.line, self.ascent, self.descent) = (line, ascent, descent) }
    override func isEqual(_ other: Any?) -> Bool {
        guard let o = other as? LiveRoom else { return false }
        return line == o.line && ascent == o.ascent && descent == o.descent && top == o.top && bottom == o.bottom && fixed == o.fixed && outside == o.outside && rule == o.rule
    }
    override var hash: Int { Int(line * 64) ^ Int(top * 64) << 8 ^ Int(fixed * 64) << 16 }
}

final class LiveCard: NSObject {
    let number: Int
    let fill: Colour, stroke: Colour, bar: Colour?, radius: CGFloat
    /// A callout that folds: what it is remembered under, and whether it is open.
    var fold: (key: String, open: Bool)?
    let ink: Colour
    init(_ number: Int, fill: Colour, stroke: Colour, bar: Colour?, radius: CGFloat, ink: Colour) {
        (self.number, self.fill, self.stroke, self.bar, self.radius, self.ink) = (number, fill, stroke, bar, radius, ink)
    }
    override func isEqual(_ other: Any?) -> Bool {
        guard let o = other as? LiveCard else { return false }
        return number == o.number && fill == o.fill && stroke == o.stroke && bar == o.bar && radius == o.radius && fold?.key == o.fold?.key && fold?.open == o.fold?.open
    }
    override var hash: Int { number }
}

/// Lays Live's text out: hidden marks, slots, cards and Read's line heights.
final class LiveLayoutManager: NSLayoutManager, NSLayoutManagerDelegate {
    /// Find's matches, drawn under the words, and the one gone to.
    var marks: [NSRange] = []
    var mark: NSRange?
    var find = UIColor.clear, findNow = UIColor.clear
    /// Source's line numbers, left of the text.
    var numbers: UIColor?
    var foldInk = UIColor.clear
    var numberFont = UIFont.systemFont(ofSize: 11)
    var side: CGFloat = 0
    /// Where each line of the note starts, for the numbers.
    var starts: [Int] = [0]
    /// Source's lines that fold, and whether each is open.
    var folds: [Int: Bool] = [:]
    /// Grammar's findings, underlined, each with what puts it right.
    var hints: [(range: NSRange, fix: String)] = []

    override init() { super.init(); delegate = self }
    required init?(coder: NSCoder) { fatalError() }

    // MARK: Glyphs

    func layoutManager(_ manager: NSLayoutManager, shouldGenerateGlyphs glyphs: UnsafePointer<CGGlyph>, properties: UnsafePointer<NSLayoutManager.GlyphProperty>,
                       characterIndexes: UnsafePointer<Int>, font: UIFont, forGlyphRange range: NSRange) -> Int {
        guard let storage = textStorage, range.length > 0 else { return 0 }
        let first = characterIndexes[0], last = characterIndexes[range.length - 1]
        let span = NSRange(location: first, length: last - first + 1)
        let string = storage.string as NSString
        var changed: [NSLayoutManager.GlyphProperty]?
        storage.enumerateAttributes(in: span) { look, part, _ in
            guard look[.hidden] != nil || look[.slot] != nil else { return }
            var out = changed ?? Array(UnsafeBufferPointer(start: properties, count: range.length))
            var slotStart = -1
            if look[.slot] != nil {
                var whole = NSRange()
                _ = storage.attribute(.slot, at: part.location, longestEffectiveRange: &whole, in: NSRange(location: max(part.location - 4096, 0), length: min(part.location + 4096, storage.length) - max(part.location - 4096, 0)))
                slotStart = whole.location
            }
            for i in 0..<range.length where NSLocationInRange(characterIndexes[i], part) {
                let at = characterIndexes[i]
                if at == slotStart { out[i] = .controlCharacter }
                // A line starting with nothing would be taken for the end of the one above.
                else if string.character(at: at) != 10 { out[i] = at == 0 || string.character(at: at - 1) == 10 ? .controlCharacter : .null }
            }
            changed = out
        }
        guard let changed else { return 0 }
        changed.withUnsafeBufferPointer { setGlyphs(glyphs, properties: $0.baseAddress!, characterIndexes: characterIndexes, font: font, forGlyphRange: range) }
        return range.length
    }
    func layoutManager(_ manager: NSLayoutManager, shouldUse action: NSLayoutManager.ControlCharacterAction, forControlCharacterAt index: Int) -> NSLayoutManager.ControlCharacterAction {
        guard let storage = textStorage, (storage.string as NSString).character(at: index) != 10 else { return action }
        return storage.attribute(.slot, at: index, effectiveRange: nil) != nil || storage.attribute(.hidden, at: index, effectiveRange: nil) != nil ? .whitespace : action
    }
    func layoutManager(_ manager: NSLayoutManager, boundingBoxForControlGlyphAt glyph: Int, for container: NSTextContainer, proposedLineFragment: CGRect, glyphPosition: CGPoint, characterIndex: Int) -> CGRect {
        let slot = textStorage?.attribute(.slot, at: characterIndex, effectiveRange: nil) as? LiveSlot
        return CGRect(x: glyphPosition.x, y: glyphPosition.y, width: slot?.width ?? 0, height: 1)
    }

    // MARK: Lines

    func layoutManager(_ manager: NSLayoutManager, shouldSetLineFragmentRect rect: UnsafeMutablePointer<CGRect>, lineFragmentUsedRect used: UnsafeMutablePointer<CGRect>,
                       baselineOffset: UnsafeMutablePointer<CGFloat>, in container: NSTextContainer, forGlyphRange glyphs: NSRange) -> Bool {
        guard let storage = textStorage, storage.length > 0 else { return false }
        let range = characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        guard range.location < storage.length, let room = storage.attribute(.room, at: range.location, effectiveRange: nil) as? LiveRoom else { return false }
        if room.fixed >= 0 {
            rect.pointee.size.height = max(room.fixed, 0.01)
            used.pointee.size.height = rect.pointee.height
            used.pointee.origin.y = rect.pointee.minY
            baselineOffset.pointee = min(room.ascent, rect.pointee.height)
            return true
        }
        let string = storage.string as NSString
        var up = room.ascent, down = room.descent
        storage.enumerateAttribute(.slot, in: range) { value, _, _ in
            guard let slot = value as? LiveSlot else { return }
            up = max(up, slot.ascent); down = max(down, slot.descent)
        }
        let height = max(room.line, up + down)
        var base = (height - room.ascent - room.descent) / 2 + room.ascent
        base = min(max(base, up), height - down)
        let top = range.location == 0 || string.character(at: range.location - 1) == 10 ? room.top : 0
        let end = NSMaxRange(range), bottom = end >= storage.length || string.character(at: end - 1) == 10 ? room.bottom : 0
        rect.pointee.size.height = top + height + bottom
        used.pointee.origin.y = rect.pointee.minY + top
        used.pointee.size.height = height
        baselineOffset.pointee = top + base
        return true
    }

    // MARK: Drawing

    override func drawBackground(forGlyphRange glyphs: NSRange, at origin: CGPoint) {
        guard let storage = textStorage, let container = textContainers.first, let context = UIGraphicsGetCurrentContext(), storage.length > 0 else { return super.drawBackground(forGlyphRange: glyphs, at: origin) }
        let range = characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        let width = container.size.width
        var at = range.location
        while at < NSMaxRange(range) {
            var whole = NSRange()
            let card = storage.attribute(.card, at: at, longestEffectiveRange: &whole, in: NSRange(location: 0, length: storage.length)) as? LiveCard
            if let card {
                let box = cardRect(whole).offsetBy(dx: origin.x, dy: origin.y)
                let shape = UIBezierPath(roundedRect: box.insetBy(dx: 0.5, dy: 0.5), cornerRadius: card.radius)
                card.fill.ui.setFill(); shape.fill()
                card.stroke.ui.setStroke(); shape.lineWidth = 1; shape.stroke()
                if let bar = card.bar {
                    bar.ui.setFill()
                    UIBezierPath(roundedRect: CGRect(x: box.minX, y: box.minY + 12, width: 4, height: max(box.height - 24, 8)), byRoundingCorners: [.topRight, .bottomRight], cornerRadii: CGSize(width: 4, height: 4)).fill()
                }
                if let fold = card.fold, let symbol = UIImage(systemName: fold.open ? "chevron.up" : "chevron.down", withConfiguration: UIImage.SymbolConfiguration(pointSize: 12, weight: .semibold))?.withTintColor(card.ink.ui, renderingMode: .alwaysOriginal) {
                    let line = lineFragmentRect(forGlyphAt: glyphIndexForCharacter(at: whole.location), effectiveRange: nil)
                    let used = lineFragmentUsedRect(forGlyphAt: glyphIndexForCharacter(at: whole.location), effectiveRange: nil)
                    symbol.draw(at: CGPoint(x: origin.x + width - 26 - symbol.size.width / 2, y: origin.y + (used.height > 0 ? used.midY : line.midY) - symbol.size.height / 2))
                }
            }
            at = max(NSMaxRange(whole), at + 1)
        }
        storage.enumerateAttribute(.wash, in: range) { value, part, _ in
            guard let wash = value as? UIColor else { return }
            context.setFillColor(wash.cgColor)
            let part = Wash.bare(storage.string as NSString, part)
            for box in Wash.boxes(boxes(part), storage, part) { UIBezierPath(roundedRect: box.offsetBy(dx: origin.x, dy: origin.y), cornerRadius: 5).fill() }
        }
        for found in marks where NSIntersectionRange(found, range).length > 0 {
            (found == mark ? findNow : find).setFill()
            for box in boxes(found) { UIBezierPath(roundedRect: box.offsetBy(dx: origin.x, dy: origin.y), cornerRadius: 3).fill() }
        }
        storage.enumerateAttribute(.room, in: range) { value, part, _ in
            guard let room = value as? LiveRoom, let rule = room.rule else { return }
            let line = lineFragmentRect(forGlyphAt: glyphIndexForCharacter(at: NSMaxRange(part) - 1), effectiveRange: nil)
            context.setFillColor(rule.cg)
            context.fill(CGRect(x: origin.x, y: origin.y + line.maxY - 1, width: width, height: 1))
        }
        if let numbers { number(range, numbers, origin) }
        super.drawBackground(forGlyphRange: glyphs, at: origin)
    }

    override func drawGlyphs(forGlyphRange glyphs: NSRange, at origin: CGPoint) {
        super.drawGlyphs(forGlyphRange: glyphs, at: origin)
        guard let storage = textStorage, let context = UIGraphicsGetCurrentContext() else { return }
        storage.enumerateAttribute(.slot, in: characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)) { value, part, _ in
            guard let slot = value as? LiveSlot, let place = place(part.location) else { return }
            slot.draw(context, CGPoint(x: origin.x + place.x, y: origin.y + place.y))
        }
        let shown = characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        storage.enumerateAttribute(.ruled, in: shown) { value, part, _ in
            guard let rule = value as? UIColor else { return }
            context.setFillColor(rule.cgColor)
            for box in boxes(part) { context.fill(CGRect(x: origin.x + box.minX, y: origin.y + box.maxY - box.height * 0.12, width: box.width, height: 1)) }
        }
        for hint in hints where NSIntersectionRange(hint.range, shown).length > 0 && NSMaxRange(hint.range) <= storage.length && storage.attribute(.hidden, at: hint.range.location, effectiveRange: nil) == nil {
            context.setStrokeColor(UIColor.systemBlue.cgColor)
            context.setLineWidth(2)
            context.setLineCap(.round)
            context.setLineDash(phase: 0, lengths: [0.01, 4])
            for box in boxes(hint.range) {
                let y = origin.y + box.maxY + 1
                context.strokeLineSegments(between: [CGPoint(x: origin.x + box.minX + 1, y: y), CGPoint(x: origin.x + box.maxX - 1, y: y)])
            }
            context.setLineDash(phase: 0, lengths: [])
        }
    }

    /// The left end of a character's baseline.
    func place(_ index: Int) -> CGPoint? {
        guard let storage = textStorage, index < storage.length else { return nil }
        let glyph = glyphIndexForCharacter(at: index)
        guard glyph < numberOfGlyphs else { return nil }
        let line = lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil), at = location(forGlyphAt: glyph)
        return CGPoint(x: line.minX + at.x, y: line.minY + at.y)
    }
    /// The box behind each line's part of `range`, as high as its font.
    /// Where the letters of `range` stand, a box for each line. Only letters that show
    /// count: a hidden mark where the line wraps has no true place, and TextKit then
    /// measures the whole line wrong.
    private func boxes(_ range: NSRange) -> [CGRect] {
        guard let container = textContainers.first, let storage = textStorage, range.location < storage.length else { return [] }
        let font = storage.attribute(.font, at: range.location, effectiveRange: nil) as? UIFont ?? .systemFont(ofSize: 15)
        var out: [CGRect] = []
        let glyphs = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
        enumerateLineFragments(forGlyphRange: glyphs) { line, used, _, whole, _ in
            let part = NSIntersectionRange(whole, glyphs)
            guard part.length > 0 else { return }
            func shows(_ glyph: Int) -> Bool { !self.propertyForGlyph(at: glyph).contains(.null) && storage.attribute(.hidden, at: self.characterIndexForGlyph(at: glyph), effectiveRange: nil) == nil }
            func blank(_ glyph: Int) -> Bool { !self.propertyForGlyph(at: glyph).isDisjoint(with: [.elastic, .controlCharacter]) }
            var from = part.location, to = NSMaxRange(part)
            while from < to, !shows(from) || self.characterIndexForGlyph(at: from) < range.location { from += 1 }
            var after = to
            while after < NSMaxRange(whole), !shows(after) { after += 1 }
            // At the end of the line the space it wrapped at is not covered.
            let ends = after >= NSMaxRange(whole)
            while to > from, !shows(to - 1) || ends && blank(to - 1) { to -= 1; if shows(to) { after = to } }
            guard to > from else { return }
            let start = self.location(forGlyphAt: from), left = line.minX + start.x
            let right = after < NSMaxRange(whole) ? line.minX + self.location(forGlyphAt: after).x : used.maxX - container.lineFragmentPadding
            var box = CGRect(x: left, y: 0, width: right - left, height: 0)
            // Right to left, places run the other way.
            if right <= left { box = self.boundingRect(forGlyphRange: NSRange(location: from, length: to - from), in: container) }
            if box.width > 0.5 { out.append(CGRect(x: box.minX, y: line.minY + start.y - font.ascender, width: box.width, height: font.ascender - font.descender)) }
        }
        return out
    }
    func cardRect(_ range: NSRange) -> CGRect {
        guard let container = textContainers.first, range.length > 0 else { return .zero }
        let first = lineFragmentRect(forGlyphAt: glyphIndexForCharacter(at: range.location), effectiveRange: nil)
        let last = lineFragmentRect(forGlyphAt: glyphIndexForCharacter(at: NSMaxRange(range) - 1), effectiveRange: nil)
        let gap = (textStorage?.attribute(.room, at: range.location, effectiveRange: nil) as? LiveRoom)?.outside ?? 0
        return CGRect(x: 0, y: first.minY + gap, width: container.size.width, height: last.maxY - first.minY - gap)
    }

    private func number(_ range: NSRange, _ colour: UIColor, _ origin: CGPoint) {
        guard let storage = textStorage else { return }
        var low = 0, high = starts.count
        while low < high { let middle = (low + high) / 2; if starts[middle] <= range.location { low = middle + 1 } else { high = middle } }
        var line = max(low - 1, 0)
        let look: [NSAttributedString.Key: Any] = [.font: numberFont, .foregroundColor: colour]
        while line < starts.count, starts[line] <= NSMaxRange(range) {
            let start = starts[line]
            line += 1
            guard start < storage.length || start == 0 else { break }
            guard let base = start < storage.length ? place(start) : nil else { continue }
            // A folded line shows no number.
            guard (storage.attribute(.room, at: start, effectiveRange: nil) as? LiveRoom)?.fixed != 0 else { continue }
            if let open = folds[line - 1] {
                let middle = CGPoint(x: origin.x - 13, y: origin.y + base.y - numberFont.xHeight * 0.7), size: CGFloat = 4
                let arrow = UIBezierPath()
                if open { arrow.move(to: CGPoint(x: middle.x - size, y: middle.y - size / 2)); arrow.addLine(to: CGPoint(x: middle.x, y: middle.y + size / 2)); arrow.addLine(to: CGPoint(x: middle.x + size, y: middle.y - size / 2)) }
                else { arrow.move(to: CGPoint(x: middle.x - size / 2, y: middle.y - size)); arrow.addLine(to: CGPoint(x: middle.x + size / 2, y: middle.y)); arrow.addLine(to: CGPoint(x: middle.x - size / 2, y: middle.y + size)) }
                arrow.lineWidth = 1.7; arrow.lineCapStyle = .round; arrow.lineJoinStyle = .round
                (open ? colour : foldInk).setStroke()
                arrow.stroke()
            }
            let words = "\(line)" as NSString, size = words.size(withAttributes: look)
            words.draw(at: CGPoint(x: origin.x - 24 - size.width, y: origin.y + base.y - numberFont.ascender), withAttributes: look)
        }
    }
}
