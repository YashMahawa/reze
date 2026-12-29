import CoreText
import UIKit

/// What a pass over the note works from.
struct LiveLook {
    var style: ReadStyle
    /// The text column.
    var width: CGFloat
    var source = false
    /// The caret or selection while writing: its lines show their Markdown.
    var caret: NSRange?
    /// Find's current match, which shows what hides it.
    var found: NSRange?
    /// Where the lines start that Source has folded.
    var folded: [Int] = []
}

/// Something of Read's own that stands in place of its Markdown.
struct LiveBlock {
    let range: NSRange
    let nodes: [Node]
    let height: CGFloat, x: CGFloat, width: CGFloat, top: CGFloat
    let key: String
}

struct LiveBuild {
    var text: NSAttributedString
    var starts: [Int]
    var blocks: [LiveBlock]
    var formulas: [Formula] = []
    /// `<details>` sections' names, in order.
    var sections: [String] = []
    /// Source's lines that fold, each with the last line it hides, and those folded now.
    var regions: [Int: Int] = [:]
    var folded: Set<Int> = []
}

/// Turns Markdown into the text Live shows: the same characters, styled, with
/// what Read draws standing in for its source away from the caret. All sizes
/// are Read's. One is kept per open editor and used from one queue.
final class LiveBuilder {
    private var made: [String: (nodes: [Node], height: CGFloat)] = [:]
    private var parsed: (text: String, live: [String: Any], blocks: [ReadBlock], repeats: [Int: Int])?
    private var shownStyle = ""

    private struct Span { let range: NSRange; let kind: String; let a, b: Int }
    /// Traits gathered before fonts are chosen.
    private struct Look { var bold = false, italic = false, mono = false; var size: CGFloat = 0; var weight = 0; var ink: Colour?; var lit = false }

    func build(_ source: String, _ look: LiveLook) -> LiveBuild {
        look.source ? sourceText(source, look) : live(source, look)
    }

    private func lines(_ s: NSString) -> [Int] {
        var starts = [0], at = 0
        while at < s.length {
            let next = s.range(of: "\n", options: .literal, range: NSRange(location: at, length: s.length - at))
            guard next.location != NSNotFound else { break }
            at = next.location + 1
            starts.append(at)
        }
        return starts
    }
    private func read(_ source: String, blocks: Bool) -> (live: [String: Any], blocks: [ReadBlock], repeats: [Int: Int]) {
        if let parsed, parsed.text == source, !blocks || !parsed.blocks.isEmpty { return (parsed.live, parsed.blocks, parsed.repeats) }
        let live = Core.json("live", ["markdown": source]) as? [String: Any] ?? [:]
        let found = blocks ? (try? ReadBlock.parse(source)) ?? [] : []
        let repeats = repeatedBlocks(found)
        parsed = (source, live, found, repeats)
        return (live, found, repeats)
    }
    private func spans(_ live: [String: Any], _ name: String, _ length: Int) -> [Span] {
        (live[name] as? [[Any]] ?? []).compactMap { s in
            guard s.count > 2, let from = s[0] as? Int, let to = s[1] as? Int, to > from, to <= length, let kind = s[2] as? String else { return nil }
            return Span(range: NSRange(location: from, length: to - from), kind: kind, a: s.count > 3 ? s[3] as? Int ?? 0 : 0, b: s.count > 4 ? s[4] as? Int ?? 0 : 0)
        }
    }

    // MARK: Source

    private func sourceText(_ source: String, _ look: LiveLook) -> LiveBuild {
        let s = source as NSString, style = look.style, palette = style.palette, dark = palette.dark
        let starts = lines(s)
        // The Source colours every Reze draws (reze_document::syntax::source_ink).
        func ink(_ d: Int, _ l: Int) -> UIColor { Colour(dark ? d : l).ui }
        let heading = dark ? Colour(0xe06c75).ui : (palette.heading ?? palette.primary).ui
        let marker = ink(0x98c379, 0x4f7a28), link = ink(0x7d8799, 0x6a737d), code = ink(0x98c379, 0x2f6f5e), math = ink(0xc678dd, 0x7a3e9d), command = ink(0x56b6c2, 0x1f6f8b)
        func font(_ weight: Int = 400, _ italic: Bool = false) -> UIFont { Fonts.ui("mono", style.size, weight: weight, italic: italic) }
        let base = Fonts.font("mono", style.size)
        let room = LiveRoom(line: style.size * min(style.lineHeight, 1.6), ascent: CTFontGetAscent(base), descent: CTFontGetDescent(base))
        let out = NSMutableAttributedString(string: source, attributes: [.font: font(), .foregroundColor: palette.text.ui, .room: room])
        let live = read(source, blocks: false).live
        for span in spans(live, "spans", s.length) {
            switch span.kind {
            case "heading": out.addAttributes([.foregroundColor: heading, .font: font(700)], range: span.range)
            case "bold", "calloutTitle": out.addAttribute(.font, value: font(700), range: span.range)
            case "italic": out.addAttribute(.font, value: font(400, true), range: span.range)
            case "strike": out.addAttribute(.strikethroughStyle, value: 1, range: span.range)
            case "highlight": out.addAttribute(.wash, value: Colour(0xf6c945).alpha(dark ? 0.32 : 0.48).ui, range: span.range)
            case "code": out.addAttribute(.foregroundColor, value: code, range: span.range)
            case "math": out.addAttribute(.foregroundColor, value: span.a == 1 ? command : math, range: span.range)
            case "link", "properties": out.addAttribute(.foregroundColor, value: link, range: span.range)
            default: break
            }
        }
        for span in spans(live, "spans", s.length) where span.kind == "marker" { out.addAttribute(.foregroundColor, value: marker, range: span.range) }
        for fence in fences(s, starts) { tokens(fence, s, out, palette.pageSyntax) }
        // A wrapped list item hangs under its words.
        let step = ("0" as NSString).size(withAttributes: [.font: font()]).width
        for (index, start) in starts.enumerated() {
            let end = index + 1 < starts.count ? starts[index + 1] : s.length
            guard end - start > 2 else { continue }
            let head = s.substring(with: NSRange(location: start, length: min(end - start, 80)))
            guard let mark = head.range(of: "^[ \\t]*(?:[-*+]|\\d+[.)])[ \\t]+(?:\\[[ xX]\\] )?", options: .regularExpression) else { continue }
            let paragraph = NSMutableParagraphStyle()
            paragraph.headIndent = step * CGFloat(head[mark].count)
            out.addAttribute(.paragraphStyle, value: paragraph, range: NSRange(location: start, length: end - start))
        }
        var made = LiveBuild(text: out, starts: starts, blocks: [])
        guard AppSettings.shared.lineNumbers else { return made }
        made.regions = Self.regions(s, starts)
        let none = LiveRoom(line: 0, ascent: 0, descent: 0)
        none.fixed = 0
        for start in look.folded {
            guard let line = starts.firstIndex(of: start), let last = made.regions[line] else { continue }
            let from = starts[line + 1], hidden = NSRange(location: from, length: (last + 1 < starts.count ? starts[last + 1] : s.length) - from)
            // The caret, or a match gone to, opens what hides it.
            if let shown = look.found ?? look.caret, NSIntersectionRange(shown, hidden).length > 0 || shown.location >= from && shown.location < NSMaxRange(hidden) { continue }
            out.addAttributes([.hidden: true, .room: none], range: hidden)
            made.folded.insert(line)
        }
        made.text = out
        return made
    }

    /// What folds in Source: a fence down to its end, and a heading down to the next as high, less the empty lines before it.
    static func regions(_ s: NSString, _ starts: [Int]) -> [Int: Int] {
        var out: [Int: Int] = [:], open: [(line: Int, level: Int)] = [], fence: (line: Int, mark: unichar, count: Int)?, words = -1
        func close(_ level: Int) { while let last = open.last, last.level >= level { open.removeLast(); if words > last.line { out[last.line] = words } } }
        for (line, start) in starts.enumerated() {
            let end = line + 1 < starts.count ? starts[line + 1] - 1 : s.length
            var at = start
            while at < end, s.character(at: at) == 32 || s.character(at: at) == 9 { at += 1 }
            guard at < end else { continue }
            let first = s.character(at: at)
            if first == 96 || first == 126 {
                var count = at
                while count < end, s.character(at: count) == first { count += 1 }
                if let now = fence {
                    if first == now.mark, count - at >= now.count, (count..<end).allSatisfy({ s.character(at: $0) <= 32 }) { if line > now.line { out[now.line] = line }; fence = nil }
                } else if count - at >= 3 { fence = (line, first, count - at) }
            } else if fence == nil, first == 35, at == start {
                var level = at
                while level < end, s.character(at: level) == 35 { level += 1 }
                if level - at <= 6, level == end || s.character(at: level) == 32 { close(level - at); open.append((line, level - at)) }
            }
            words = line
        }
        close(1)
        return out
    }

    /// Code in the shared lexer's colours.
    private func tokens(_ fence: NSRange, _ s: NSString, _ out: NSMutableAttributedString, _ colours: [Colour], size: CGFloat? = nil) {
        guard fence.length < 60_000 else { return }
        let opening = NSMaxRange(s.lineRange(for: NSRange(location: fence.location, length: 0)))
        let closing = s.lineRange(for: NSRange(location: NSMaxRange(fence), length: 0)).location
        guard closing > opening else { return }
        let language = fenceLanguage(s.substring(with: NSRange(location: fence.location, length: opening - fence.location)).trimmingCharacters(in: .newlines))
        let body = NSRange(location: opening, length: closing - opening)
        guard let flat = Core.json("codeSpans", ["language": language, "code": s.substring(with: body)]) as? [Int] else { return }
        for at in stride(from: 0, to: flat.count - 2, by: 3) where colours.indices.contains(flat[at + 2]) && flat[at + 1] <= body.length && flat[at + 1] > flat[at] {
            out.addAttribute(.foregroundColor, value: colours[flat[at + 2]].ui, range: NSRange(location: opening + flat[at], length: flat[at + 1] - flat[at]))
        }
    }

    /// Fenced blocks, fences included and without the last line break.
    private func fences(_ s: NSString, _ starts: [Int]) -> [NSRange] {
        guard s.contains("```") || s.contains("~~~") else { return [] }
        var out: [NSRange] = [], open = -1, mark = ""
        for (index, start) in starts.enumerated() {
            let end = index + 1 < starts.count ? starts[index + 1] - 1 : s.length
            var at = start
            while at < end, [32, 9, 62].contains(s.character(at: at)) { at += 1 }
            guard end - at >= 3 else { continue }
            let head = s.substring(with: NSRange(location: at, length: 3))
            guard head == "```" || head == "~~~" else { continue }
            if open < 0 { open = start; mark = head } else if head == mark { out.append(NSRange(location: open, length: end - open)); open = -1 }
        }
        return out
    }
    /// Outermost `<details>` … `</details>` at the margin, outside code.
    private func details(_ s: NSString, _ starts: [Int], _ fences: [NSRange]) -> [NSRange] {
        guard s.contains("<details") else { return [] }
        var out: [NSRange] = [], open = -1, depth = 0
        for (index, start) in starts.enumerated() {
            let end = index + 1 < starts.count ? starts[index + 1] - 1 : s.length
            if fences.contains(where: { NSLocationInRange(start, $0) }) { continue }
            let line = s.substring(with: NSRange(location: start, length: end - start))
            if depth == 0, !line.hasPrefix("<details") { continue }
            depth += line.components(separatedBy: "<details").count - line.components(separatedBy: "</details>").count
            if open < 0 { open = start }
            if depth <= 0 { out.append(NSRange(location: open, length: end - open)); open = -1; depth = 0 }
        }
        return out
    }

    // MARK: Live

    private func live(_ source: String, _ look: LiveLook) -> LiveBuild {
        let s = source as NSString, length = s.length
        var style = look.style
        let palette = style.palette, size = style.size
        let starts = lines(s), count = starts.count
        let (live, blocks, repeats) = read(source, blocks: true)
        style.repeats = repeats

        func line(_ at: Int) -> Int {
            var low = 0, high = count
            while low < high { let middle = (low + high) / 2; if starts[middle] <= at { low = middle + 1 } else { high = middle } }
            return max(low - 1, 0)
        }
        func end(_ line: Int) -> Int { line + 1 < count ? starts[line + 1] - 1 : length }
        func words(_ line: Int) -> String { s.substring(with: NSRange(location: starts[line], length: end(line) - starts[line])) }
        func blank(_ line: Int) -> Bool {
            for at in starts[line]..<max(end(line), starts[line]) where ![32, 9, 13, 62].contains(s.character(at: at)) { return false }
            return true
        }

        // Lines the caret, or the match gone to, is on.
        var openLines: [ClosedRange<Int>] = []
        for range in [look.caret, look.found].compactMap({ $0 }) where NSMaxRange(range) <= length { openLines.append(line(range.location)...line(NSMaxRange(range))) }
        func onCaret(_ lines: ClosedRange<Int>) -> Bool { openLines.contains { $0.overlaps(lines) } }
        func touched(_ range: NSRange) -> Bool {
            [look.caret, look.found].contains { r in r.map { $0.location <= NSMaxRange(range) && NSMaxRange($0) >= range.location } ?? false }
        }

        let body = Fonts.font(style.font, size)
        let ascent = CTFontGetAscent(body), descent = CTFontGetDescent(body)
        let rooms = (0..<count).map { _ in LiveRoom(line: size * style.lineHeight, ascent: ascent, descent: descent) }
        struct Indent { var first: CGFloat = 0, rest: CGFloat = 0, tail: CGFloat = 0 }
        var indents = [Indent](repeating: Indent(), count: count)
        var inks = [Colour?](repeating: nil, count: count)
        var cards: [Int: LiveCard] = [:]
        var folded = [Bool](repeating: false, count: count), covered = folded
        let out = NSMutableAttributedString(string: source, attributes: [.foregroundColor: palette.text.ui])
        func mono(_ line: Int) {
            let font = Fonts.font("mono", size * 0.88)
            rooms[line].line = size * 1.4; rooms[line].ascent = CTFontGetAscent(font); rooms[line].descent = CTFontGetDescent(font)
        }

        let styles = spans(live, "spans", length), decorations = spans(live, "decorations", length)
        let elements = live["elements"] as? [[Any]] ?? []

        // MARK: Callouts and quotes

        var number = 0
        var quoted: [(lines: ClosedRange<Int>, callout: String?)] = []
        for band in decorations.filter({ $0.kind == "callout" || $0.kind == "quoteCard" }).sorted(by: { $0.range.location < $1.range.location }) {
            let lines = line(band.range.location)...line(max(NSMaxRange(band.range) - 1, band.range.location))
            let quiet = band.kind == "quoteCard"
            if let last = quoted.last, lines.lowerBound <= last.lines.upperBound + 1, (last.callout == nil) == quiet, quiet || !words(lines.lowerBound).contains("[!") {
                quoted[quoted.count - 1].lines = last.lines.lowerBound...max(last.lines.upperBound, lines.upperBound)
            } else {
                var kind: String?
                if !quiet, let mark = words(lines.lowerBound).firstMatch(of: /\[!([^\]]+)\]/) { kind = String(mark.1).lowercased() }
                quoted.append((lines, quiet ? nil : kind ?? "note"))
            }
        }
        let hang = 20 + size * 1.15 + 8
        for (lines, callout) in quoted {
            let accent = callout.map(palette.callout) ?? palette.muted
            let card = LiveCard(number, fill: palette.surface.mixed(accent, callout == nil ? 0.05 : 0.08), stroke: accent.alpha(callout == nil ? 0.3 : 0.36), bar: accent.alpha(callout == nil ? 0.5 : 1), radius: 14, ink: accent)
            number += 1
            var open = true
            if callout != nil, let block = blocks.first(where: { $0.callout != nil && $0.source >= 0 && lines.contains(line($0.source)) }), let fold = block.calloutFold {
                let key = foldKey(block, repeats)
                open = style.folds[key].map { $0 == 1 } ?? (fold != "folded")
                if onCaret(lines) { open = true }
                card.fold = (key, open)
            }
            for at in lines {
                cards[at] = card
                let depth = words(at).prefix { " \t>".contains($0) }.filter { $0 == ">" }.count
                let x = 20 + 20 * CGFloat(min(max(depth - 1, 0), 8))
                indents[at] = Indent(first: x, rest: x, tail: -16)
                if !open, at > lines.lowerBound { folded[at] = true }
            }
            let first = lines.lowerBound
            rooms[first].top += 12
            if callout != nil {
                inks[first] = accent
                rooms[first].line = size * 1.4
                rooms[first].bottom += open ? size * 0.49 : 10
                indents[first].rest = hang
                if card.fold != nil { indents[first].tail -= size * 1.3 }
            }
            if open { rooms[lines.upperBound].bottom += 14 + size * 0.3 }
        }

        // MARK: What Read draws whole

        let fenced = fences(s, starts)
        var whole: [(lines: ClosedRange<Int>, kind: String)] = []
        func add(_ range: NSRange, _ kind: String) {
            guard range.length > 0, NSMaxRange(range) <= length else { return }
            let lines = line(range.location)...line(max(NSMaxRange(range) - 1, range.location))
            guard !whole.contains(where: { $0.lines.overlaps(lines) }) else { return }
            whole.append((lines, kind))
        }
        if let front = styles.first(where: { $0.kind == "properties" }), NoteProperty.read(source) != nil { add(front.range, "properties") }
        for range in details(s, starts, fenced) { add(range, "details") }
        for range in fenced { add(range, "fence") }
        /// Whether an element has its lines to itself.
        func alone(_ range: NSRange) -> Bool {
            let first = starts[line(range.location)], last = end(line(max(NSMaxRange(range) - 1, range.location)))
            let before = s.substring(with: NSRange(location: first, length: range.location - first)).trimmingCharacters(in: CharacterSet(charactersIn: " \t>"))
            let after = s.substring(with: NSRange(location: NSMaxRange(range), length: max(last - NSMaxRange(range), 0))).trimmingCharacters(in: .whitespaces)
            return before.isEmpty && (after.isEmpty || after.hasPrefix("{") && after.hasSuffix("}")) || before == "[" && after.firstMatch(of: /^\]\([^)]*\)$/) != nil
        }
        var inline: [(range: NSRange, element: [Any])] = []
        for element in elements {
            guard element.count > 2, let from = element[0] as? Int, let to = element[1] as? Int, to > from, to <= length, let kind = element[2] as? String else { continue }
            let range = NSRange(location: from, length: to - from)
            if fenced.contains(where: { NSIntersectionRange($0, range).length > 0 }) { continue }
            switch kind {
            case "table": add(range, "table")
            case "formula" where element.count > 4 && element[4] as? Bool == true && alone(range): add(range, "math")
            case "image" where alone(range): add(range, "image")
            case "formula", "image": inline.append((range, element))
            case "diagram", "steps": add(range, "image")
            default: break
            }
        }
        for rule in decorations where rule.kind == "rule" { add(rule.range, "rule") }
        whole.sort { $0.lines.lowerBound < $1.lines.lowerBound }

        // Every section's name, so a tap on one turns the same fold as in Read.
        var seen: [String: Int] = [:]
        let sections = blocks.filter { $0.details != nil }.map { block -> String in
            seen[block.plainText, default: 0] += 1
            return "details/\(seen[block.plainText]!)/\(block.plainText)"
        }
        var section = 0

        let styleKey = "\(style.size)|\(style.lineHeight)|\(style.font)|\(style.palette.hashKey)|\(style.imageMode)|\(style.svgMode)|\(style.display)|\(style.breakEquations)|\(Int(style.pictureMaxHeight.isFinite ? style.pictureMaxHeight : 0))|\(WebPictures.turn)"
        if styleKey != shownStyle { shownStyle = styleKey; made = [:] }
        var used: [String: (nodes: [Node], height: CGFloat)] = [:]
        var shown: [LiveBlock] = []
        var heads = [Int: Int]() // The first line of the block a line is in.
        for (lines, kind) in whole {
            for at in lines { heads[at] = lines.lowerBound; covered[at] = true }
            let from = starts[lines.lowerBound], to = end(lines.upperBound)
            let text = s.substring(with: NSRange(location: from, length: to - from))
            let mine = section
            if kind == "details" { section += text.components(separatedBy: "<details").count - 1 }
            if folded[lines.lowerBound] { continue }
            let inset = indents[lines.lowerBound]
            if onCaret(lines) {
                // Being written: its Markdown, code in its card.
                var card: LiveCard?
                if kind == "fence", cards[lines.lowerBound] == nil {
                    card = LiveCard(number, fill: palette.codeBody, stroke: palette.codeRing ?? palette.codeLine, bar: nil, radius: 16, ink: palette.codeLabel)
                    number += 1
                }
                for at in lines where kind != "image" && kind != "rule" {
                    mono(at)
                    if let card { cards[at] = card; indents[at] = Indent(first: 14, rest: 14, tail: -14) }
                }
                if card != nil { rooms[lines.lowerBound].top += 10; rooms[lines.upperBound].bottom += 10 }
                if kind != "image", kind != "rule" {
                    out.addAttribute(NSAttributedString.Key("mono"), value: true, range: NSRange(location: from, length: to - from))
                    if kind == "fence" { tokens(NSRange(location: from, length: to - from), s, out, palette.syntax) }
                }
                continue
            }
            let width = max(look.width - inset.first + inset.tail, 40)
            var own = style
            own.repeats = [:]
            let inner = inset.first > 0 ? text.replacing(/(?m)^[ \t]{0,3}(?:>[ \t]?)+/, with: "") : text
            var key = "\(Int(width * 8))|\(inner)"
            var items: [ReadItem] = []
            var known: (nodes: [Node], height: CGFloat)?
            if kind == "fence" || kind == "details" {
                // Its folds are the note's, whatever came before it.
                var parsed = (try? ReadBlock.parse(inner)) ?? []
                if kind == "fence", let block = parsed.first(where: { $0.kind == "code" }) {
                    let before = blocks.first { $0.kind == "code" && $0.source >= 0 && lines.contains(line($0.source)) }.flatMap { repeats[$0.source] } ?? 0
                    own.repeats[block.source] = before
                    let name = foldKey(block, own.repeats)
                    key += "|\(before)|\(style.folds[name] ?? -1)|\(StepDeck(block.plainText).flatMap { style.folds[$0.key] } ?? -1)"
                } else {
                    for index in parsed.indices where parsed[index].source >= 0 { parsed[index].source += from }
                    let flipped = Set((0..<sections.count).filter { style.folds[sections[$0]] == 1 }.map { $0 - mine })
                    key += "|\(from)|\(flipped.sorted())|\(style.folds.hashValue)"
                    for block in parsed { if let n = repeats[block.source] { own.repeats[block.source] = n } }
                    parsed = foldDetails(parsed, flipped: flipped)
                    for index in parsed.indices where parsed[index].summary >= 0 { parsed[index].summary += mine }
                }
                known = made[key]
                if known == nil { items = ReadItem.group(parsed) }
            } else {
                known = made[key]
                if known == nil, kind != "properties" { items = ReadItem.group((try? ReadBlock.parse(inner)) ?? []) }
            }
            if known == nil {
                let layout = Layout(style: own, width: width)
                if kind == "properties" {
                    let (nodes, height) = layout.properties(NoteProperty.read(source) ?? [])
                    known = (nodes, height)
                } else { known = layout.stack(items) }
            }
            used[key] = known
            rooms[lines.lowerBound].fixed = known!.height
            for at in lines where at > lines.lowerBound { rooms[at].fixed = 0 }
            out.addAttribute(.hidden, value: true, range: NSRange(location: from, length: to - from))
            shown.append(LiveBlock(range: NSRange(location: from, length: to - from), nodes: known!.nodes, height: known!.height, x: inset.first, width: width, top: 0, key: key))
        }
        made = used

        // MARK: Gaps, as Read's

        /// `gap` between two blocks: on the first blank line above, or over the block itself.
        func apart(_ at: Int, _ gap: CGFloat) {
            var first = at
            while first > 0, blank(first - 1), (cards[first - 1] == nil) == (cards[at] == nil) || cards[first - 1] == nil, !covered[first - 1] { first -= 1 }
            guard first < at else { rooms[at].top += gap; if cards[at] != nil, cards[at] != (at > 0 ? cards[at - 1] : nil) { rooms[at].outside = gap }; return }
            for gone in first..<at {
                let least = onCaret(gone...gone) ? size * (gap > 0 ? 1.2 : 1.4) : 0
                rooms[gone].fixed = max(gone == first ? gap : gap > 0 ? size * 0.8 : 0, least)
            }
        }
        let items = ReadItem.group(blocks)
        var before: ReadItem?, last = -1
        for item in items {
            guard item.source >= 0 else { continue }
            var at = line(item.source)
            at = heads[at] ?? at
            if case .quote = item, let card = quoted.first(where: { $0.lines.contains(at) }) { at = card.lines.lowerBound }
            if at > last {
                if before != nil { apart(at, Spacing.gap(before, item, size)) }
                else if at > 0, let front = whole.first, front.kind == "properties" { apart(at, max(max(1.65 * max(13, 0.86 * size), Spacing.margins(item, size).above) - 16, 0)) }
                last = at
            }
            before = item
            if case .quote(let inner, _) = item {
                for (index, block) in inner.enumerated() where index > 0 && block.source >= 0 {
                    var place = line(block.source)
                    place = heads[place] ?? place
                    if place > last { apart(place, Spacing.gap(.single(inner[index - 1]), .single(block), size)); last = place }
                }
            }
        }

        // MARK: Lists

        let step = size * 1.5
        var hiddenMarks = IndexSet()
        func hide(_ range: NSRange) { if range.length > 0 { out.addAttribute(.hidden, value: true, range: range); hiddenMarks.insert(integersIn: range.location..<NSMaxRange(range)) } }
        func slot(_ slot: LiveSlot, _ range: NSRange) { if range.length > 0 { out.addAttribute(.slot, value: slot, range: range); hiddenMarks.insert(integersIn: range.location..<NSMaxRange(range)) } }
        for item in styles where item.kind == "list" {
            let at = line(item.range.location)
            guard !covered[at], !folded[at] else { continue }
            let from = starts[at], text = words(at)
            guard let mark = text.firstMatch(of: /^([ \t>]*)([-*+]|\d+[.)])([ \t]+)(\[[ xX]\][ \t])?/) else { continue }
            let depth = CGFloat(min(max(item.a, 1), 6)), base = indents[at].first, x = base + (depth - 1) * step
            let lead = mark.1.utf16.count, sign = String(mark.2), ordered = sign.count > 1, task = mark.4 != nil
            let checked = task && !mark.4!.contains("[ ]")
            var total = NSRange(location: from + lead, length: mark.0.utf16.count - lead)
            let written = look.caret.map { $0.location < NSMaxRange(total) && NSMaxRange($0) >= from } ?? false
            var width: CGFloat = 0
            var parts: [(CGFloat, (CGContext, CGPoint) -> Void)] = []
            if ordered || !task {
                let label = ordered ? sign : depth <= 1 ? "•" : depth == 2 ? "◦" : "▪"
                let font = Fonts.font(style.font, ordered ? size : size * 1.4)
                let drawn = CTLineCreateWithAttributedString(NSAttributedString(string: label, attributes: [.font: font, .foregroundColor: palette.text.ui]))
                let wide = CGFloat(CTLineGetTypographicBounds(drawn, nil, nil, nil))
                parts.append((0, { context, place in
                    context.saveGState()
                    context.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
                    context.textPosition = place
                    CTLineDraw(drawn, context)
                    context.restoreGState()
                }))
                width += max(step, wide + size * 0.3)
            }
            if task {
                let box = width
                let node = TaskNode(checked, size, baseline: .zero, accent: palette.primary, onAccent: palette.onPrimary, action: nil, label: "")
                parts.append((box, { context, place in
                    context.saveGState()
                    context.translateBy(x: place.x + node.frame.minX, y: place.y + node.frame.minY)
                    TaskView.paint(node, CGRect(origin: .zero, size: node.frame.size))
                    context.restoreGState()
                }))
                width += TaskNode.column(size)
                if checked { inks[at] = palette.muted }
            }
            indents[at].first = x
            indents[at].rest = x + width
            if !written {
                if total.length == 0 { total.length = 1 }
                hide(NSRange(location: from, length: lead))
                let key = "list|\(sign)|\(Int(depth))|\(task)|\(checked)|\(size)|\(palette.hashKey)"
                slot(LiveSlot(key, width: width, ascent: 0, descent: 0, task: task) { context, place in for (dx, draw) in parts { draw(context, CGPoint(x: place.x + dx, y: place.y)) } }, total)
            }
            // Lines the item goes on over stand under its words.
            var next = at + 1
            while next < count, !blank(next), !covered[next], styles.first(where: { $0.kind == "list" && line($0.range.location) == next }) == nil, words(next).first.map({ $0 == " " || $0 == "\t" }) ?? false {
                indents[next].first = x + width; indents[next].rest = x + width
                if !onCaret(next...next) { hide(NSRange(location: starts[next], length: words(next).prefix { $0 == " " || $0 == "\t" }.count)) }
                next += 1
            }
        }

        // MARK: Words

        let bold = NSAttributedString.Key("bold"), italic = NSAttributedString.Key("italic"), isMono = NSAttributedString.Key("mono"), sized = NSAttributedString.Key("size"), heavy = NSAttributedString.Key("weight"), scale = NSAttributedString.Key("scale")
        for at in 0..<count where inks[at] != nil { out.addAttribute(.foregroundColor, value: inks[at]!.ui, range: NSRange(location: starts[at], length: end(at) - starts[at])) }
        var headings: [Int: CGFloat] = [:]
        let math = Colour(palette.dark ? 0xc678dd : 0x7a3e9d).ui
        for item in styles {
            let at = line(item.range.location)
            if covered[at], !onCaret(at...at) { continue }
            let codeLines = covered[at] && heads[at].map { h in whole.contains { $0.lines.lowerBound == h && $0.kind != "image" && $0.kind != "rule" } } ?? false
            if codeLines { continue }
            switch item.kind {
            case "heading":
                let own = Spacing.headingSize(item.a, size)
                let lines = at...line(max(NSMaxRange(item.range) - 1, item.range.location))
                for l in lines {
                    headings[l] = own
                    let font = Fonts.font(style.font, own, weight: item.a == 1 ? 800 : 700)
                    rooms[l].line = own * 1.23; rooms[l].ascent = CTFontGetAscent(font); rooms[l].descent = CTFontGetDescent(font)
                    let range = NSRange(location: starts[l], length: end(l) - starts[l])
                    out.addAttributes([sized: own, heavy: item.a == 1 ? 800 : 700], range: range)
                    if let colour = palette.heading { out.addAttribute(.foregroundColor, value: colour.ui, range: range) }
                }
                if item.a == 2, cards[at] == nil { rooms[lines.upperBound].bottom += own * 0.36 + 1; rooms[lines.upperBound].rule = palette.outlineVariant }
            case "bold": out.addAttribute(bold, value: true, range: item.range)
            case "italic": out.addAttribute(italic, value: true, range: item.range)
            case "strike": out.addAttribute(.strikethroughStyle, value: 1, range: item.range)
            case "highlight": out.addAttribute(.wash, value: Colour(0xf6c945).alpha(palette.dark ? 0.32 : 0.48).ui, range: item.range); Wash.room(out, item.range)
            case "code":
                let linked = item.range.length > 0 && out.attribute(.target, at: item.range.location, effectiveRange: nil) != nil
                out.addAttributes([isMono: true, .wash: palette.codeBg.ui, .foregroundColor: (linked ? palette.link : palette.codeText).ui], range: item.range)
                Wash.room(out, item.range)
            case "math": out.addAttributes([isMono: true, scale: 0.88, .foregroundColor: math], range: item.range)
            case "link": out.addAttributes([.foregroundColor: palette.link.ui, .ruled: palette.link.ui.withAlphaComponent(0.7), .target: true], range: item.range)
            case "calloutTitle": out.addAttribute(heavy, value: 600, range: item.range)
            default: break
            }
        }

        // MARK: Marks

        let inlineKinds: Set<String> = ["bold", "italic", "strike", "highlight", "code", "math", "link"]
        let nearCaret = styles.filter { inlineKinds.contains($0.kind) && onCaret(line($0.range.location)...line(NSMaxRange($0.range))) }
        func revealed(_ item: Span) -> Bool {
            guard onCaret(line(item.range.location)...line(NSMaxRange(item.range))) else { return false }
            var reach = item.range, owned = false
            for style in nearCaret where style.range.location <= NSMaxRange(item.range) && NSMaxRange(style.range) >= item.range.location { owned = true; reach = NSUnionRange(reach, style.range) }
            if owned { return touched(reach) }
            let mark = s.character(at: item.range.location)
            if mark == 62 { return look.caret.map { $0.location < NSMaxRange(item.range) && NSMaxRange($0) >= item.range.location } ?? false }
            return true
        }
        let faint = palette.muted.alpha(0.8).ui
        var iconEnd = 0
        for item in styles.filter({ $0.kind == "marker" }).sorted(by: { $0.range.location < $1.range.location }) {
            let at = line(item.range.location)
            if covered[at] || item.range.location < iconEnd || hiddenMarks.contains(item.range.location) { continue }
            if cards[at]?.bar != nil, at == 0 || cards[at - 1] != cards[at], s.substring(with: item.range).contains("[!"), let accent = inks[at] {
                if revealed(item) { out.addAttribute(.foregroundColor, value: faint, range: item.range); continue }
                let text = words(at) as NSString
                let mark = text.range(of: "\\[![^\\]]+\\][-+]?[ \\t]*", options: .regularExpression)
                guard mark.location != NSNotFound else { continue }
                let kind = text.substring(with: mark).prefix { $0 != "]" }.dropFirst(2).lowercased()
                let titled = NSMaxRange(mark) < text.length
                let name = kind.prefix(1).uppercased() + kind.dropFirst()
                let words = CTLineCreateWithAttributedString(NSAttributedString(string: titled ? "" : name, attributes: [.font: Fonts.font(style.font, size, weight: 600), .foregroundColor: accent.ui]))
                let icon = UIImage(systemName: Palette.calloutSymbol(kind), withConfiguration: UIImage.SymbolConfiguration(pointSize: size * 0.95, weight: .medium))?.withTintColor(accent.ui, renderingMode: .alwaysOriginal)
                let side = size * 1.15, high = (ascent - descent) / 2
                let range = NSRange(location: starts[at] + mark.location, length: mark.length)
                slot(LiveSlot("icon|\(kind)|\(titled)|\(size)|\(accent.hex)", width: side + 8 + (titled ? 0 : CGFloat(CTLineGetTypographicBounds(words, nil, nil, nil))), ascent: 0, descent: 0) { context, place in
                    if let icon { icon.draw(at: CGPoint(x: place.x + (side - icon.size.width) / 2, y: place.y - high - icon.size.height / 2)) }
                    context.saveGState()
                    // The page is turned, not the letters: a leaning font would lean back.
                    context.translateBy(x: place.x + side + 8, y: place.y)
                    context.scaleBy(x: 1, y: -1)
                    context.textMatrix = .identity
                    context.textPosition = .zero
                    CTLineDraw(words, context)
                    context.restoreGState()
                }, range)
                iconEnd = NSMaxRange(range)
            } else if revealed(item) { out.addAttribute(.foregroundColor, value: faint, range: item.range) } else { hide(item.range) }
        }
        // `[^1]` reads as `[1]`.
        if s.contains("[^") {
            for match in source.matches(of: /\[\^[^\]\s]+\](:)?/) {
                let range = NSRange(match.range, in: source), at = line(range.location)
                if covered[at] || touched(range) { continue }
                hide(NSRange(location: range.location + 1, length: 1))
                if match.1 != nil, range.location == starts[at] { hide(NSRange(location: NSMaxRange(range) - 1, length: 1)) }
            }
        }

        // MARK: Formulas and pictures in the text

        var formulas: [Formula] = [], waiting: [(NSRange, Formula, CGFloat, Int)] = []
        for (range, element) in inline {
            let at = line(range.location)
            if covered[at] || folded[at] || touched(range) { continue }
            if element[2] as? String == "formula", let tex = element[3] as? String {
                let own = headings[at] ?? size
                let ink = (headings[at] != nil ? palette.heading : inks[at]) ?? palette.text
                let display = element[4] as? Bool ?? false, scale = Formulas.scale(own, style.display)
                // A long one breaks onto lines where Read's does: each part stands over its own source.
                let inside = display ? NSRange(location: NSNotFound, length: 0) : (s.substring(with: range) as NSString).range(of: tex)
                let parts = inside.location == NSNotFound ? [] : Formulas.pieces(tex, scale: scale, ink: ink.hex)
                if parts.count > 1 {
                    var from = range.location
                    for (index, part) in parts.enumerated() {
                        let to = index == parts.count - 1 ? NSMaxRange(range) : range.location + inside.location + part.end
                        let formula = Formulas.formula(part.tex, display: false, scale: scale, ink: ink.hex)
                        formulas.append(formula)
                        waiting.append((NSRange(location: from, length: to - from), formula, own, at))
                        from = to
                    }
                    continue
                }
                let formula = Formulas.formula(tex, display: display, scale: scale, ink: ink.hex)
                formulas.append(formula)
                waiting.append((range, formula, own, at))
            } else if let target = element[3] as? String {
                let width = max(look.width - indents[at].rest + indents[at].tail, 40)
                let (nodes, _) = Layout(style: { var s = style; s.sizeByLabels = false; return s }(), width: width).picture(target, element.count > 4 ? element[4] as? String ?? "" : "")
                guard let node = nodes.first as? PictureNode else { continue }
                let box = node.frame.size, key = Pictures.key(node.source, node.style, width: node.width, body: node.body)
                slot(LiveSlot("picture|\(key)", width: box.width, ascent: box.height * 0.8, descent: box.height * 0.2) { _, place in
                    let frame = CGRect(x: place.x, y: place.y - box.height * 0.8, width: box.width, height: box.height)
                    if let ready = Pictures.cached(key) ?? Pictures.load(node.source, node.style, width: node.width, body: node.body) { UIImage(cgImage: ready.image).draw(in: frame) }
                }, range)
            }
        }
        Formulas.prepare(formulas)
        for (range, formula, own, at) in waiting {
            guard let pixels = formula.pixels else { continue }
            let room = max(look.width - indents[at].rest + indents[at].tail, 40)
            let k = min(1, room / (pixels.width / style.display))
            let box = CGSize(width: pixels.width / style.display * k, height: pixels.height / style.display * k), up = pixels.baseline / style.display * k
            // A tall formula sets every line of its paragraph, as in Read.
            let above = up - 0.34 * own, below = box.height - up + 0.34 * own
            rooms[at].line = max(rooms[at].line, 2 * (max(above, below) + 0.08 * own) + 0.12 * own)
            slot(LiveSlot("math|\(formula.tex)|\(own)|\(formula.ink)|\(style.display)", width: box.width, ascent: up, descent: box.height - up, formula: formula) { _, place in
                if let picture = formula.drawn {
                    // On whole pixels: sharp, and copied rather than resampled.
                    let snap = { (at: CGFloat) in (at * style.display).rounded() / style.display }
                    UIImage(cgImage: picture.image).draw(in: CGRect(x: snap(place.x), y: snap(place.y - up), width: box.width, height: box.height))
                }
            }, range)
        }

        // MARK: Fonts and paragraphs

        for at in 0..<count where rooms[at].fixed >= 0 && !folded[at] { rooms[at].fixed += rooms[at].top + rooms[at].bottom }
        let all = NSRange(location: 0, length: length)
        out.enumerateAttributes(in: all) { look, range, _ in
            let own = look[sized] as? CGFloat ?? size, code = look[isMono] != nil
            let weight = max(look[heavy] as? Int ?? 400, look[bold] != nil ? 700 : 400)
            // In running text code is as large as the words, as in Read.
            let block = covered[line(range.location)]
            let points = code ? own * (block ? 0.88 : look[scale] as? CGFloat ?? 1) : own
            out.addAttribute(.font, value: Fonts.ui(code ? "mono" : style.font, points, weight: weight, italic: look[italic] != nil), range: range)
        }
        for key in [bold, italic, isMono, sized, heavy, scale] { out.removeAttribute(key, range: all) }
        for at in 0..<count {
            let range = NSRange(location: starts[at], length: (at + 1 < count ? starts[at + 1] : length) - starts[at])
            guard range.length > 0 else { continue }
            if folded[at] { rooms[at].fixed = 0; out.addAttribute(.hidden, value: true, range: range) }
            out.addAttribute(.room, value: rooms[at], range: range)
            if let card = cards[at], !folded[at] { out.addAttribute(.card, value: card, range: range) }
            let i = indents[at]
            if i.first != 0 || i.rest != 0 || i.tail != 0 {
                let paragraph = NSMutableParagraphStyle()
                paragraph.firstLineHeadIndent = i.first; paragraph.headIndent = i.rest; paragraph.tailIndent = i.tail
                out.addAttribute(.paragraphStyle, value: paragraph, range: range)
            }
        }
        let placed = shown.map { LiveBlock(range: $0.range, nodes: $0.nodes, height: $0.height, x: $0.x, width: $0.width, top: rooms[line($0.range.location)].top, key: $0.key) }
        return LiveBuild(text: out, starts: starts, blocks: placed, formulas: formulas, sections: sections)
    }
}
