import CoreText
import UIKit

/// One formula at one size and ink. Its picture may be dropped when memory is
/// short and is drawn again when needed; its size stays.
final class Formula {
    let tex: String
    let display: Bool
    /// Pixels for one typesetting point.
    let scale: CGFloat
    let ink: String
    let key: String
    /// Size and baseline in pixels, once drawn; nil when it cannot be typeset.
    fileprivate(set) var pixels: (width: CGFloat, height: CGFloat, baseline: CGFloat)?
    fileprivate(set) var tried = false

    fileprivate init(_ tex: String, _ display: Bool, _ scale: CGFloat, _ ink: String, _ key: String) {
        (self.tex, self.display, self.scale, self.ink, self.key) = (tex, display, scale, ink, key)
    }

    var drawn: Core.Drawn? { Formulas.picture(self) }
}

enum Formulas {
    private final class Box { let drawn: Core.Drawn; init(_ drawn: Core.Drawn) { self.drawn = drawn } }
    private static let pictures: NSCache<NSString, Box> = { let c = NSCache<NSString, Box>(); c.totalCostLimit = 48 << 20; return c }()
    private static let lock = NSLock()
    private static var known: [String: Formula] = [:]

    /// Pixels for one typesetting point: formulas are set at 18 points and shown 1.19 times the text's size.
    static func scale(_ size: CGFloat, _ display: CGFloat) -> CGFloat { size / 18 * 1.19 * display }

    static func formula(_ tex: String, display: Bool, scale: CGFloat, ink: String) -> Formula {
        let key = "\(display)|\(scale)|\(ink)|\(tex)"
        lock.lock()
        defer { lock.unlock() }
        if let made = known[key] { return made }
        if known.count > 20_000 { known.removeAll() }
        let made = Formula(tex, display, scale, ink, key)
        known[key] = made
        return made
    }

    /// Typesets those not drawn yet, sixteen to a run of the engine.
    static func prepare(_ formulas: [Formula]) {
        var seen = Set<String>()
        let missing = formulas.filter { !$0.tried && seen.insert($0.key).inserted }
        let groups = Dictionary(grouping: missing) { "\($0.scale)|\($0.ink)" }.values.flatMap { group in
            stride(from: 0, to: group.count, by: 16).map { Array(group[$0..<min($0 + 16, group.count)]) }
        }
        guard !groups.isEmpty else { return }
        DispatchQueue.concurrentPerform(iterations: groups.count) { draw(groups[$0]) }
    }

    private static func draw(_ group: [Formula]) {
        guard let first = group.first else { return }
        let out = Core.pictures("formulas", ["snippets": group.map { ["tex": $0.tex, "display": $0.display] }, "scale": first.scale, "ink": first.ink])
        for (index, formula) in group.enumerated() {
            let drawn = index < out.count ? out[index] : nil
            // One bad formula must not take its neighbours with it.
            if drawn == nil, group.count > 1 { draw([formula]); continue }
            if let drawn {
                formula.pixels = (drawn.width, drawn.height, drawn.baseline)
                pictures.setObject(Box(drawn), forKey: formula.key as NSString, cost: drawn.bytes)
            }
            formula.tried = true
        }
    }

    /// Formulas set again for a magnified page. The page's text views hold them, so
    /// they go when the row does.
    static func magnified(_ formulas: [Formula], _ zoom: CGFloat) -> [String: Core.Drawn] {
        var out: [String: Core.Drawn] = [:], seen = Set<String>()
        for group in Dictionary(grouping: formulas.filter { $0.pixels != nil && seen.insert($0.key).inserted }, by: { "\($0.scale)|\($0.ink)" }).values {
            for start in stride(from: 0, to: group.count, by: 16) {
                let some = Array(group[start..<min(start + 16, group.count)])
                let made = Core.pictures("formulas", ["snippets": some.map { ["tex": $0.tex, "display": $0.display] }, "scale": some[0].scale * zoom, "ink": some[0].ink])
                for (index, formula) in some.enumerated() where index < made.count { out[formula.key] = made[index] }
            }
        }
        return out
    }

    private static let ahead = DispatchQueue(label: "reze.formulas", qos: .userInitiated)
    private static var coming = Set<String>()
    /// Draws again, off the main thread, those dropped from memory that a scroll is about to reach.
    static func warm(_ gather: @escaping () -> [Formula]) {
        ahead.async {
            let missing = gather().filter { $0.pixels != nil && coming.insert($0.key).inserted }
            defer { coming.removeAll() }
            let gone = missing.filter { pictures.object(forKey: $0.key as NSString) == nil }
            let groups = Dictionary(grouping: gone) { "\($0.scale)|\($0.ink)" }.values.flatMap { group in
                stride(from: 0, to: group.count, by: 8).map { Array(group[$0..<min($0 + 8, group.count)]) }
            }
            if !groups.isEmpty { DispatchQueue.concurrentPerform(iterations: groups.count) { draw(groups[$0]) } }
        }
    }

    fileprivate static func picture(_ formula: Formula) -> Core.Drawn? {
        if let box = pictures.object(forKey: formula.key as NSString) { return box.drawn }
        guard formula.pixels != nil else { return nil }
        // Dropped from memory: a single formula takes about a millisecond.
        draw([formula])
        return pictures.object(forKey: formula.key as NSString)?.drawn
    }

    private static let relations = ["\\Longleftrightarrow", "\\Longrightarrow", "\\Leftrightarrow", "\\Rightarrow", "\\implies", "\\iff",
                                    "\\approx", "\\equiv", "\\simeq", "\\cong", "\\propto", "\\neq", "\\leq", "\\geq", "\\le", "\\ge", "\\ne", "=", "<", ">"]
        .map { Array($0.utf16) }

    /// A formula cut at its top-level relations. `after`: inline pieces end with
    /// theirs; display lines start with it, as equations are set. Braces,
    /// `\left…\right` and environments keep their insides whole.
    static func parts(_ tex: String, after: Bool) -> [String] {
        if tex.contains("\\begin") || tex.contains("&") { return [tex] }
        let units = Array(tex.utf16), slash = UInt16(92), open = UInt16(123), close = UInt16(125)
        func has(_ word: [UInt16], _ at: Int) -> Bool { at + word.count <= units.count && Array(units[at..<at + word.count]) == word }
        func letter(_ at: Int) -> Bool { at < units.count && (65...90 ~= units[at] || 97...122 ~= units[at]) }
        let left = Array("\\left".utf16), right = Array("\\right".utf16), arrow = Array("arrow".utf16)
        var cuts: [Int] = [], depth = 0, seen = 0, i = 0
        while i < units.count {
            let c = units[i]
            if c == slash {
                if has(left, i), !has(arrow, i + 5) { depth += 1; i += 5; continue }
                if has(right, i), !has(arrow, i + 6) { depth -= 1; i += 6; continue }
                if i + 1 < units.count, units[i + 1] == open || units[i + 1] == close { i += 2; continue }
            }
            if c == open { depth += 1 } else if c == close { depth -= 1 } else if depth == 0,
                let relation = relations.first(where: { has($0, i) && ($0.count == 1 || !letter(i + $0.count)) }) {
                if after { if i + relation.count < units.count { cuts.append(i + relation.count) } } else if seen > 0 { cuts.append(i) }
                seen += 1
                i += relation.count
                continue
            }
            i += 1
        }
        var out: [String] = [], from = 0
        for cut in cuts + [units.count] {
            let part = String(decoding: units[from..<cut], as: UTF16.self).trimmingCharacters(in: .whitespacesAndNewlines)
            if !part.isEmpty { out.append(part) }
            from = cut
        }
        return out
    }
}
