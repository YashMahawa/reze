import CoreGraphics
import Foundation

/// A piece of a block's text, as the shared core splits it.
struct ReadRun: Equatable {
    var text: String
    var kind: String
    var marks: Int
    var target: String?
    var link: String?
    var tag: String?
    var anchors: [String] = []

    var bold: Bool { marks & 1 != 0 }
    var italic: Bool { marks & 2 != 0 }
    var struck: Bool { marks & 4 != 0 }
    var lowered: Bool { marks & 8 != 0 }
    var raised: Bool { marks & 16 != 0 }
    var highlighted: Bool { marks & 64 != 0 }
}

/// One block of a note: a paragraph, heading, list item, table row, code …
struct ReadBlock: Equatable {
    var kind: String
    var level = 0
    var quoteDepth = 0
    var listDepth = 0
    var runs: [ReadRun]
    var language = ""
    var callout: String?
    var tableHeader = false
    /// Where it starts in the note (UTF-16), or -1.
    var source = -1
    var calloutFold: String?
    var calloutEnd = false
    var align = "start"
    /// A `<details>` summary: whether it starts open, and how many blocks it holds.
    var details: (open: Bool, body: Int)?
    var imageSizes: [Int: (width: CGFloat?, height: CGFloat?)] = [:]
    /// Set by `foldDetails`: the section's number and whether it is open.
    var summary = -1
    var summaryOpen = false

    var plainText: String { runs.map(\.text).joined() }

    static func == (a: ReadBlock, b: ReadBlock) -> Bool {
        a.kind == b.kind && a.runs == b.runs && a.source == b.source && a.level == b.level && a.quoteDepth == b.quoteDepth
            && a.listDepth == b.listDepth && a.language == b.language && a.callout == b.callout && a.summaryOpen == b.summaryOpen
            && a.align == b.align && a.tableHeader == b.tableHeader && a.calloutFold == b.calloutFold && a.calloutEnd == b.calloutEnd
    }

    static func parse(_ markdown: String) throws -> [ReadBlock] {
        let data = try Core.call("document", ["markdown": markdown])
        return ((try JSONSerialization.jsonObject(with: data)) as? [[String: Any]] ?? []).map(ReadBlock.init(json:))
    }

    init(kind: String, runs: [ReadRun]) { self.kind = kind; self.runs = runs }

    init(json b: [String: Any]) {
        func filled(_ value: Any?) -> String? { (value as? String).flatMap { $0.isEmpty ? nil : $0 } }
        kind = b["kind"] as? String ?? ""
        level = b["level"] as? Int ?? 0
        quoteDepth = b["quoteDepth"] as? Int ?? 0
        listDepth = b["listDepth"] as? Int ?? 0
        runs = (b["runs"] as? [[String: Any]] ?? []).map {
            ReadRun(text: $0["text"] as? String ?? "", kind: $0["kind"] as? String ?? "text", marks: $0["marks"] as? Int ?? 0,
                    target: filled($0["target"]), link: filled($0["link"]), tag: filled($0["tag"]), anchors: $0["anchors"] as? [String] ?? [])
        }
        language = b["language"] as? String ?? ""
        callout = b["callout"] as? String
        tableHeader = b["tableHeader"] as? Bool ?? false
        source = b["source"] as? Int ?? -1
        calloutFold = filled(b["calloutFold"])
        calloutEnd = b["calloutEnd"] as? Bool ?? false
        align = filled(b["align"]) ?? "start"
        if let d = b["details"] as? [String: Any] { details = (d["open"] as? Bool ?? false, d["body"] as? Int ?? 0) }
        for size in b["imageSizes"] as? [[String: Any]] ?? [] {
            guard let run = size["run"] as? Int else { continue }
            imageSizes[run] = ((size["width"] as? NSNumber).map { CGFloat($0.doubleValue) }, (size["height"] as? NSNumber).map { CGFloat($0.doubleValue) })
        }
    }
}

/// What one row of the page shows: a block, a whole table, or a quote or callout.
enum ReadItem: Equatable {
    case single(ReadBlock)
    case table([ReadBlock])
    case quote([ReadBlock], callout: String?)

    var blocks: [ReadBlock] {
        switch self {
        case .single(let block): [block]
        case .table(let rows): rows
        case .quote(let blocks, _): blocks
        }
    }
    var source: Int { blocks.first?.source ?? -1 }
    var isListItem: Bool {
        if case .single(let block) = self { return block.listDepth > 0 && block.kind != "heading" }
        return false
    }
    /// A lone picture, or a fence drawn as one.
    var isPicture: Bool {
        guard case .single(let block) = self else { return false }
        if block.kind == "code" {
            let language = fenceLanguage(block.language)
            return language == "mermaid" || language == "svg" || language.hasPrefix("reze-") && !language.hasSuffix("-steps") && !language.hasSuffix("python")
        }
        return block.runs.count == 1 && block.runs[0].kind == "image"
    }

    /// Groups table rows and quoted blocks, so each draws as one box.
    static func group(_ blocks: [ReadBlock]) -> [ReadItem] {
        var items: [ReadItem] = []
        var index = 0
        while index < blocks.count {
            let block = blocks[index]
            var end = index + 1
            if block.kind == "tableRow" {
                // A heading row starts the next table, straight after this one or not.
                while end < blocks.count, blocks[end].kind == "tableRow", !blocks[end].tableHeader { end += 1 }
                items.append(.table(Array(blocks[index..<end])))
            } else if block.quoteDepth > 0 {
                // One box per callout: it ends at its last block, and a new
                // callout straight after starts its own.
                if !(block.callout != nil && block.calloutEnd) {
                    while end < blocks.count, blocks[end].quoteDepth > 0, blocks[end].callout == nil {
                        end += 1
                        if blocks[end - 1].calloutEnd { break }
                    }
                }
                items.append(.quote(Array(blocks[index..<end]), callout: block.callout))
            } else {
                items.append(.single(block))
            }
            index = end
        }
        return items
    }
}

/// A code fence's language: `reze-*` is the current family, `smd-*` the older one.
func fenceLanguage(_ opening: String) -> String {
    let word = opening.trimmingCharacters(in: .whitespaces).drop { $0 == "`" || $0 == "~" }.trimmingCharacters(in: .whitespaces)
    return String(word.prefix { $0 != " " && $0 != "{" }).lowercased().replacingOccurrences(of: "smd-", with: "reze-")
}

/// The blocks Read shows with `<details>` sections folded: a closed section's
/// body is left out. `flipped` holds the sections turned from their default.
func foldDetails(_ blocks: [ReadBlock], flipped: Set<Int>) -> [ReadBlock] {
    guard blocks.contains(where: { $0.details != nil }) else { return blocks }
    var out: [ReadBlock] = []
    var seen = 0, hidden = 0
    for (index, block) in blocks.enumerated() {
        let number = seen
        if block.details != nil { seen += 1 }
        if index < hidden { continue }
        guard let details = block.details else { out.append(block); continue }
        let open = details.open != flipped.contains(number)
        if !open { hidden = index + 1 + details.body }
        var shown = block
        shown.summary = number
        shown.summaryOpen = open
        out.append(shown)
    }
    return out
}

/// What a code block's or callout's fold is kept under, after how many the same came before it.
func foldKey(_ block: ReadBlock, _ repeats: [Int: Int]) -> String {
    let text = block.plainText
    let name = block.kind == "code"
        ? "code/\(fenceLanguage(block.language))/\(text.replacingOccurrences(of: "\\s+$", with: "", options: .regularExpression))" : "callout/\(text)"
    return "\(repeats[block.source] ?? 0)/\(name)"
}

func repeatedBlocks(_ blocks: [ReadBlock]) -> [Int: Int] {
    var seen: [String: Int] = [:], out: [Int: Int] = [:]
    for block in blocks where block.kind == "code" || block.callout != nil {
        let key = foldKey(block, [:])
        if let before = seen[key] { out[block.source] = before }
        seen[key, default: 0] += 1
    }
    return out
}

/// A list item's marker (a bullet by depth, or its number) and the block without it.
func listMarker(_ block: ReadBlock) -> (String, ReadBlock)? {
    guard let first = block.runs.first else { return nil }
    let text = first.text
    var marker: String, cut = 2
    if text.hasPrefix("• ") {
        marker = block.listDepth <= 1 ? "•" : block.listDepth == 2 ? "◦" : "▪"
    } else if text.hasPrefix("☐ ") || text.hasPrefix("☑ ") {
        marker = String(text.prefix(1))
    } else if let found = text.range(of: "^\\d+[.)]\\s+", options: .regularExpression) {
        marker = text[found].trimmingCharacters(in: .whitespaces)
        cut = text[found].count
    } else { return nil }
    var rest = block
    rest.runs[0].text = String(text.dropFirst(cut))
    return (marker, rest)
}

/// A table row's cells: GFM cells are separated by tabs in text runs.
func tableCells(_ row: ReadBlock) -> [[ReadRun]] {
    var cells: [[ReadRun]] = [[]]
    for run in row.runs {
        guard run.kind == "text", run.text.contains("\t") else { cells[cells.count - 1].append(run); continue }
        for (part, text) in run.text.components(separatedBy: "\t").enumerated() {
            if part > 0 { cells.append([]) }
            if !text.isEmpty { var piece = run; piece.text = text; cells[cells.count - 1].append(piece) }
        }
    }
    return cells
}

/// Heading sizes, and margins in em of the heading's own size.
private let headingScale: [CGFloat] = [2, 1.5, 1.17, 1, 0.83, 0.67]
private let headingAbove: [CGFloat] = [0.25, 1.75, 1.75, 1.33, 1.67, 2.33]
private let headingBelow: [CGFloat] = [0.67, 0.83, 1, 1.33, 1.67, 2.33]

enum Spacing {
    static func headingSize(_ level: Int, _ size: CGFloat) -> CGFloat { size * headingScale[min(max(level - 1, 0), 5)] }

    /// A block's outside margins, as every Reze reader lays them out.
    /// Neighbours' margins collapse to the larger.
    static func margins(_ item: ReadItem, _ size: CGFloat) -> (above: CGFloat, below: CGFloat) {
        func both(_ em: CGFloat) -> (CGFloat, CGFloat) { (size * em, size * em) }
        switch item {
        case .quote(_, let callout): return both(callout != nil ? 1.55 : 1)
        case .table: return both(1.4)
        case .single(let block):
            if block.kind == "heading" {
                let level = min(max(block.level - 1, 0), 5), own = size * headingScale[level]
                return (own * headingAbove[level], own * headingBelow[level])
            }
            if block.kind == "rule" { return both(0.5) }
            if block.kind == "code" {
                if fenceLanguage(block.language) == "reze-steps" { return both(1.45) }
                return item.isPicture ? both(0.95) : (16, 16)
            }
            if block.runs.count == 1, block.runs[0].kind == "displayMath" {
                // Display maths pads itself 10 points above and below.
                let own = max(size * 1.5 - 10, 0)
                return (own, own)
            }
            return both(block.listDepth > 0 ? 1 : 0.95)
        }
    }

    static func gap(_ previous: ReadItem?, _ item: ReadItem, _ size: CGFloat) -> CGFloat {
        guard let previous else { return 0 }
        if previous.isListItem, item.isListItem { return 0 }
        return max(margins(previous, size).below, margins(item, size).above)
    }
}

/// One front-matter field; lists show as chips.
struct NoteProperty: Equatable {
    var key: String
    var values: [String]
    var list: Bool

    /// The YAML front matter of a note as fields, or nil when it has none.
    static func read(_ markdown: String) -> [NoteProperty]? {
        guard markdown.hasPrefix("---\n") || markdown.hasPrefix("---\r\n") else { return nil }
        let lines = markdown.prefix(200_000).split(omittingEmptySubsequences: false) { $0.isNewline }.map(String.init)
        func end(_ s: String) -> String { s.replacingOccurrences(of: "\\s+$", with: "", options: .regularExpression) }
        guard let last = lines.indices.dropFirst().first(where: { ["---", "..."].contains(end(lines[$0])) }) else { return nil }
        func clean(_ value: some StringProtocol) -> String {
            var v = value.trimmingCharacters(in: .whitespaces)
            for quote in ["\"", "'"] where v.count > 1 && v.hasPrefix(quote) && v.hasSuffix(quote) { v = String(v.dropFirst().dropLast()) }
            return v.trimmingCharacters(in: .whitespaces)
        }
        var out: [NoteProperty] = []
        var index = 1
        while index < last {
            let line = end(lines[index])
            index += 1
            guard let first = line.first, !first.isWhitespace, first != "#", first != ":", let colon = line.firstIndex(of: ":") else { continue }
            let after = line[line.index(after: colon)...]
            guard after.isEmpty || after.first!.isWhitespace else { continue }
            let key = line[..<colon].trimmingCharacters(in: .whitespaces), value = after.trimmingCharacters(in: .whitespaces)
            if value.hasPrefix("["), value.hasSuffix("]") {
                out.append(.init(key: key, values: value.dropFirst().dropLast().split(separator: ",").map(clean).filter { !$0.isEmpty }, list: true))
            } else if !value.isEmpty, value != "|", value != ">" {
                out.append(.init(key: key, values: [clean(value)], list: false))
            } else {
                var items: [String] = [], nested: [String] = []
                while index < last, lines[index].first?.isWhitespace == true || lines[index].hasPrefix("- ") {
                    let inner = lines[index].trimmingCharacters(in: .whitespaces)
                    if inner.hasPrefix("- ") { items.append(clean(inner.dropFirst(2))) } else if !inner.isEmpty { nested.append(inner) }
                    index += 1
                }
                if !items.isEmpty { out.append(.init(key: key, values: items.filter { !$0.isEmpty }, list: true)) }
                else if !nested.isEmpty { out.append(.init(key: key, values: [nested.joined(separator: " ")], list: false)) }
            }
        }
        return out.isEmpty ? nil : out
    }
}
