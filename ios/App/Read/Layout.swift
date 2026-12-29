import CoreText
import UIKit

/// One row of the page: a block, table or callout with the gap above it.
struct Row {
    let item: ReadItem
    let nodes: [Node]
    let gap: CGFloat
    /// Without the gap.
    let height: CGFloat
}

/// Lays a note's blocks out. All sizes are Android's (`NativeDocumentRead.kt`),
/// so a note has the same shape on both. Runs on any thread.
struct Layout {
    let style: ReadStyle
    let width: CGFloat

    private var size: CGFloat { style.size }
    private var palette: Palette { style.palette }

    func rows(_ items: [ReadItem], after previous: ReadItem? = nil) -> [Row] {
        Formulas.prepare(style.formulas(items))
        var before = previous
        return items.map { item in
            let (nodes, height) = row(item)
            defer { before = item }
            return Row(item: item, nodes: nodes, gap: Spacing.gap(before, item, size), height: height)
        }
    }

    /// `items` one under the other, as one run of nodes from the top.
    func stack(_ items: [ReadItem], top: CGFloat = 0) -> ([Node], CGFloat) {
        var y = top, nodes: [Node] = []
        for row in rows(items) {
            y += row.gap
            nodes += row.nodes.map { $0.moved(0, y) }
            y += row.height
        }
        return (nodes, y)
    }

    func row(_ item: ReadItem) -> ([Node], CGFloat) {
        switch item {
        case .single(let block): return self.block(block)
        case .table(let rows): let table = TableNode(rows, style, width); return ([table], table.frame.height)
        case .quote(let blocks, let callout): return quote(blocks, callout)
        }
    }

    private func with(_ width: CGFloat, _ change: (inout ReadStyle) -> Void = { _ in }) -> Layout {
        var s = style
        change(&s)
        return Layout(style: s, width: max(width, 40))
    }

    // MARK: Text

    func paragraph(_ runs: [ReadRun], size: CGFloat? = nil, weight: Int = 400, leading: CGFloat? = nil, align: String = "start", at x: CGFloat = 0, _ y: CGFloat = 0) -> TextNode {
        let size = size ?? self.size
        let text = style.text(runs, size: size, weight: weight, room: width)
        let block = TextBlock(text, width: width, font: Fonts.font(style.font, size, weight: weight), lineHeight: size * (leading ?? style.lineHeight),
                              color: style.ink, align: align, gap: size * ReadStyle.formulaGap)
        return TextNode(block, at: CGPoint(x: x, y: y))
    }

    func label(_ words: String, _ size: CGFloat, weight: Int = 400, _ colour: Colour, font: String? = nil, width: CGFloat = .infinity, lineHeight: CGFloat = 0) -> TextNode {
        let font = Fonts.font(font ?? style.font, size, weight: weight)
        return TextNode(TextBlock(NSAttributedString(string: words, attributes: [.font: font, .foregroundColor: colour.ui]),
                                  width: width, font: font, lineHeight: lineHeight, color: colour))
    }

    private func block(_ block: ReadBlock) -> ([Node], CGFloat) {
        if block.summary >= 0 { return summary(block) }
        switch block.kind {
        case "rule":
            return ([BoxNode(CGRect(x: 0, y: size * 0.75, width: width, height: 1), fill: style.ink.alpha(0.72))], size * 1.5 + 1)
        case "code": return code(block)
        case "heading":
            let own = Spacing.headingSize(block.level, size)
            let text = with(width) { if let heading = palette.heading { $0.ink = heading } }
                .paragraph(block.runs, size: own, weight: block.level == 1 ? 800 : 700, leading: 1.23, align: block.align)
            guard block.level == 2 else { return ([text], text.frame.height) }
            // A second-level heading is ruled off.
            let y = text.frame.height + own * 0.36
            return ([text, BoxNode(CGRect(x: 0, y: y, width: width, height: 1), fill: palette.outlineVariant)], y + 1)
        default: return item(block)
        }
    }

    private func item(_ block: ReadBlock) -> ([Node], CGFloat) {
        let depth = min(block.listDepth, 6), step = size * 1.5
        guard depth > 0, let (marker, rest) = listMarker(block) else {
            return segments(block, x: CGFloat(depth) * step)
        }
        var x = CGFloat(depth - 1) * step
        let line = size * style.lineHeight, body = Fonts.font(style.font, size)
        let baseline = (line - CTFontGetAscent(body) - CTFontGetDescent(body)) / 2 + CTFontGetAscent(body)
        var nodes: [Node] = []
        func box(_ checked: Bool, _ words: String) {
            nodes.append(TaskNode(checked, size, baseline: CGPoint(x: x, y: baseline), accent: palette.primary, onAccent: palette.onPrimary,
                                  action: style.canTick && block.source >= 0 ? .tick(block.source) : nil, label: words))
            x += TaskNode.column(size)
        }
        func number(_ marker: String) {
            let bullet = marker.count == 1
            let font = Fonts.font(style.font, bullet ? size * 1.4 : size)
            let text = NSAttributedString(string: marker, attributes: [.font: font, .foregroundColor: style.ink.ui, .copied: marker + " "])
            let made = TextNode(TextBlock(text, width: .infinity, font: body, lineHeight: line, color: style.ink), at: CGPoint(x: x, y: 0))
            nodes.append(made)
            x += max(step, made.frame.width + size * 0.3)
        }
        var rest1 = rest, layout = self
        func ticked(_ checked: Bool) { if checked { layout = with(width) { $0.ink = palette.muted } } }
        if marker == "☐" || marker == "☑" {
            box(marker == "☑", rest.plainText)
            ticked(marker == "☑")
        } else {
            number(marker)
            // An ordered task (`1. [ ] …`): its number, then a box.
            if let head = rest.runs.first?.text, marker.count > 1, head.hasPrefix("☐ ") || head.hasPrefix("☑ ") {
                rest1.runs[0].text = String(head.dropFirst(2))
                box(head.hasPrefix("☑"), rest1.plainText)
                ticked(head.hasPrefix("☑"))
            }
        }
        let (body1, height) = layout.segments(rest1, x: x)
        // The marker stands on its first line, also where a formula makes that line taller.
        let first = (body1.first as? TextNode).flatMap { text in text.block.lines.first.map { text.frame.minY + $0.baseline } } ?? baseline
        nodes = nodes.map { $0.moved(0, first - baseline) }
        return (nodes + body1, max(height, nodes.map(\.frame.maxY).max() ?? 0))
    }

    /// Splits a paragraph at display maths and pictures, which stand on their own lines.
    private func segments(_ block: ReadBlock, x: CGFloat) -> ([Node], CGFloat) {
        let inner = with(width - x)
        var pieces: [[ReadRun]] = [], text: [ReadRun] = [], pictures: [Int: Int] = [:]
        func close() {
            if text.contains(where: { !$0.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }) { pieces.append(text) }
            text = []
        }
        for (index, run) in block.runs.enumerated() {
            if run.kind == "displayMath" || run.kind == "image" { close(); pictures[pieces.count] = index; pieces.append([run]) } else { text.append(run) }
        }
        close()
        var nodes: [Node] = [], y: CGFloat = 0
        for (index, piece) in pieces.enumerated() {
            if index > 0 { y += size * 0.6 }
            let made: ([Node], CGFloat)
            if let at = pictures[index] {
                let run = piece[0]
                if run.kind == "displayMath" { made = inner.displayMath(run.text, run.tag) }
                else { made = inner.picture(run.target ?? "", run.text, link: run.link, asked: block.imageSizes[at], align: block.align) }
            } else {
                // Text after display maths starts on its own line.
                var words = piece
                words[0].text = String(words[0].text.drop { $0.isWhitespace })
                let last = words.count - 1
                words[last].text = words[last].text.replacingOccurrences(of: "\\s+$", with: "", options: .regularExpression)
                let node = inner.paragraph(words, align: block.align)
                made = ([node], node.frame.height)
            }
            nodes += made.0.map { $0.moved(x, y) }
            y += made.1
        }
        return (nodes, y)
    }

    private func summary(_ block: ReadBlock) -> ([Node], CGFloat) {
        let heading = block.kind == "heading"
        let own = heading ? Spacing.headingSize(block.level, size) : size
        let arrow = label(block.summaryOpen ? "▾" : "▸", own, palette.primary, lineHeight: own * style.lineHeight)
        let x = max(size * 1.3, arrow.frame.width)
        let text = with(width - x).paragraph(block.runs, size: own, weight: heading ? 700 : 600, align: block.align, at: x)
        let height = text.frame.height
        return ([BoxNode(CGRect(x: 0, y: 0, width: width, height: height), [arrow, text], action: .details(block.summary), label: block.plainText)], height + size * 0.6)
    }

    // MARK: Maths

    func displayMath(_ tex: String, _ tag: String?) -> ([Node], CGFloat) {
        let scale = Formulas.scale(size, style.display)
        func made(_ tex: String) -> Formula { Formulas.formula(tex, display: true, scale: scale, ink: style.ink.hex) }
        func slot(_ f: Formula, _ p: (width: CGFloat, height: CGFloat, baseline: CGFloat)) -> MathSlot {
            MathSlot(formula: f, size: CGSize(width: p.width / style.display, height: p.height / style.display), ascent: p.baseline / style.display)
        }
        let whole = made(tex)
        Formulas.prepare([whole])
        let copy = "$$\(tex.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "\n", with: " "))$$"
        guard let pixels = whole.pixels else {
            // What cannot be typeset shows as it is written.
            let raw = label(tex, size, style.ink.alpha(0.6), font: "mono", width: width)
            return ([raw.moved(0, 10)], raw.frame.height + 20)
        }
        let room = width - (tag == nil ? 0 : size * 2.5)
        var nodes: [Node] = []
        var height: CGFloat
        // Wider than the page: the typesetter breaks it onto lines, as on every platform.
        var broken: Formula?
        if style.breakEquations, room > 40, pixels.width / style.display > room,
           let marked = Core.json("wrappedTex", ["tex": tex, "width": Double(room * style.display / scale)]) as? String {
            let made = made(marked)
            Formulas.prepare([made])
            if let size = made.pixels, size.width / style.display <= room + 2 { broken = made }
        }
        if let broken, let size = broken.pixels {
            let s = slot(broken, size)
            let text = ReadStyle.standing(s, Fonts.font(style.font, 1), [.copied: copy])
            let node = TextNode(TextBlock(text, width: room, font: Fonts.font(style.font, 1), lineHeight: s.size.height, color: style.ink, align: "center"), at: CGPoint(x: 0, y: 10))
            height = node.frame.height + 20
            nodes.append(BoxNode(CGRect(x: 0, y: 0, width: room, height: height), [node], action: .formula(tex, style), label: tex))
        } else {
            let s = slot(whole, pixels)
            let text = ReadStyle.standing(s, Fonts.font(style.font, 1), [.copied: copy])
            let node = TextNode(TextBlock(text, width: max(s.size.width, room), font: Fonts.font(style.font, 1), lineHeight: s.size.height, color: style.ink, align: "center"), at: CGPoint(x: 0, y: 10))
            height = node.frame.height + 20
            nodes.append(SidewaysNode(CGRect(x: 0, y: 0, width: room, height: height),
                                      BoxNode(CGRect(x: 0, y: 0, width: node.frame.width, height: height), [node], action: .formula(tex, style), label: tex)))
        }
        if let tag {
            let number = label(tag, size, style.ink)
            nodes.append(number.moved(width - number.frame.width, (height - number.frame.height) / 2))
        }
        return (nodes, height)
    }

    // MARK: Pictures

    typealias Asked = (width: CGFloat?, height: CGFloat?)

    func picture(_ target: String, _ alt: String, link: String? = nil, asked: Asked? = nil, align: String = "start") -> ([Node], CGFloat) {
        if let link, let id = Core.edit("youtubeThumbnail", ["target": target]) as? String { return video(id, alt, link) }
        let found = target.lowercased().hasPrefix("http") ? WebPictures.asset(target) : style.asset(target)
        guard let asset = found else { return missing(target, alt, link) }
        return drawn(.file(asset), alt, link: link, asked: asked, align: align, copied: nil)
    }

    /// A drawing sits in a box like the tables' and step cards'; a photo's box hugs it. An icon, a
    /// badge, a linked picture and the presenter's stand bare.
    func drawn(_ source: Pictures.Source, _ alt: String, link: String? = nil, asked: Asked? = nil, align: String = "start", copied: String?) -> ([Node], CGFloat) {
        let boxes = link == nil && style.sizeByLabels
        let drawing = source.isDrawing
        let fill = style.onCard ? palette.surface : palette.low
        var inside = style
        if boxes { inside.paper = fill }
        let wanted = asked.flatMap { a in a.width ?? a.height.map { $0 } }
        let body = style.sizeByLabels && asked == nil ? size : 0
        if boxes, drawing, wanted ?? 120 >= 120 {
            let room = max(width - 32, 40)
            guard let natural = Pictures.size(source, inside, width: room, body: body) else { return missing("", alt, link) }
            // An icon stands bare.
            if natural.width >= 120 && natural.height >= 60 || copied != nil {
                let shown = fitted(natural, room, asked, drawing: true)
                let node = PictureNode(CGRect(x: 16 + (room - shown.width) * (align == "end" ? 1 : 0.5), y: 18, width: shown.width, height: shown.height),
                                       source, inside, width: room, body: body, radius: 12, action: .picture(source, inside, title: alt, copied: copied), label: alt)
                let height = shown.height + 36
                return ([BoxNode(CGRect(x: 0, y: 4, width: width, height: height), fill: fill, stroke: palette.outlineVariant, radius: 16, [node])], height + 8)
            }
        }
        let photo = boxes && !drawing && wanted ?? 200 >= 200
        let room = max(width - (photo ? 16 : 0), 40)
        guard let natural = Pictures.size(source, inside, width: room, body: body) else { return missing("", alt, link) }
        let shown = fitted(natural, room, asked, drawing: drawing)
        let boxed = photo && shown.width > 24 && shown.height > 24
        let edge: CGFloat = boxed ? 8 : 0
        let x = (width - shown.width - edge * 2) * (align == "end" ? 1 : 0.5)
        let small = (wanted ?? 200) < 200
        let node = PictureNode(CGRect(x: edge, y: edge, width: shown.width, height: shown.height), source, inside, width: room, body: body,
                               radius: small ? 0 : photo ? 8 : 12, action: link.map(ReadAction.link) ?? .picture(source, inside, title: alt, copied: copied), label: alt)
        guard boxed else { return ([node.moved(x, 4)], shown.height + 8) }
        return ([BoxNode(CGRect(x: x, y: 4, width: shown.width + 16, height: shown.height + 16), fill: fill, stroke: palette.outlineVariant, radius: 16, [node])], shown.height + 24)
    }

    private func fitted(_ natural: CGSize, _ room: CGFloat, _ asked: Asked?, drawing: Bool) -> CGSize {
        guard natural.width > 0, natural.height > 0 else { return CGSize(width: 1, height: 1) }
        var scale = min(room / natural.width, 1)
        if let asked, let wide = asked.width ?? asked.height.map({ $0 * natural.width / natural.height }) {
            scale = min(room, max(wide * size / 18, 8)) / natural.width
        }
        if style.pictureMaxHeight.isFinite { scale = min(scale, style.pictureMaxHeight / natural.height) }
        return CGSize(width: natural.width * scale, height: natural.height * scale)
    }

    private func missing(_ target: String, _ alt: String, _ link: String?) -> ([Node], CGFloat) {
        if target.lowercased().hasPrefix("http") {
            // The card a web picture has until it is here, or when it cannot be.
            let host = URL(string: target)?.host() ?? target
            let height = 180 * max(size, 17) / 17
            let inner = with(width - 48)
            let title = inner.paragraph([ReadRun(text: alt.isEmpty ? host : alt, kind: "text", marks: 0)], size: size * 0.95, weight: 600, leading: 1.35, align: "center", at: 24)
            let below = with(width - 48) { $0.ink = palette.muted }.paragraph([ReadRun(text: WebPictures.failed(target) ? String(localized: "Image could not be loaded") + " · " + host : host, kind: "text", marks: 0)], size: size * 0.8, leading: 1.35, align: "center", at: 24)
            let y = (height - title.frame.height - below.frame.height) / 2 + 14
            let box = BoxNode(CGRect(x: 0, y: 4, width: width, height: height), fill: palette.high, radius: 16,
                              [SymbolNode("photo", palette.muted, 22, centre: CGPoint(x: width / 2, y: y - 22)), title.moved(0, y), below.moved(0, y + title.frame.height + 2)],
                              action: link.map(ReadAction.link), label: alt)
            return ([box], height + 8)
        }
        let words = alt.isEmpty ? (target.hasPrefix("data:") ? "" : target) : alt
        // Its description on the card the picture would have had, as on Android.
        let boxed = link == nil && style.sizeByLabels, edge: CGFloat = boxed ? 16 : 0
        let text = with(width - edge * 2) { $0.ink = style.ink.mixed(style.paper, 0.4) }.paragraph([ReadRun(text: words, kind: "text", marks: 0)], size: size * 0.9)
        guard boxed else { return ([text.moved(0, 4)], text.frame.height + 8) }
        return ([BoxNode(CGRect(x: 0, y: 4, width: width, height: text.frame.height + 32), fill: style.onCard ? palette.surface : palette.low, stroke: palette.outlineVariant, radius: 16, [text.moved(16, 16)])], text.frame.height + 40)
    }

    /// A YouTube link as a thumbnail card with a play badge.
    private func video(_ id: String, _ title: String, _ link: String) -> ([Node], CGFloat) {
        let wide = min(width, 760 * size / 16), tall = wide * 9 / 16
        var children: [Node] = []
        if AppSettings.shared.webPreviews, let asset = WebPictures.asset("https://i.ytimg.com/vi/\(id)/hqdefault.jpg") {
            // A 4:3 thumbnail loses its letterbox bars.
            children.append(PictureNode(CGRect(x: 0, y: -(wide * 0.75 - tall) / 2, width: wide, height: wide * 0.75), .file(asset), { var s = style; s.imageMode = "original"; return s }(),
                                        width: 480, body: 0, radius: 0, action: nil, label: title))
        }
        children.append(BoxNode(CGRect(x: wide / 2 - 32, y: tall / 2 - 22, width: 64, height: 44), fill: Colour(0xff0033).alpha(0.9), radius: 14,
                                [SymbolNode("play.fill", .white, 20, centre: CGPoint(x: 32, y: 22))]))
        if !title.isEmpty, title != "YouTube video" {
            let words = with(wide - 24) { $0.ink = .white }.paragraph([ReadRun(text: title, kind: "text", marks: 0)], size: size * 0.85, leading: 1.4, at: 12, 8)
            let high = words.frame.height + 16
            children.append(BoxNode(CGRect(x: 0, y: tall - high, width: wide, height: high), fill: Colour.black.alpha(0.6), [words]))
        }
        return ([BoxNode(CGRect(x: (width - wide) / 2, y: 6, width: wide, height: tall), fill: palette.highest, radius: 16, children, action: .link(link), label: title)], tall + 12)
    }

    // MARK: Code

    private func code(_ block: ReadBlock) -> ([Node], CGFloat) {
        let language = fenceLanguage(block.language), source = block.plainText
        let trimmed = source.replacingOccurrences(of: "\\n+$", with: "", options: .regularExpression)
        let copied = "```\(block.language)\n\(trimmed)\n```"
        switch language {
        case "reze-steps":
            if let deck = StepDeck(source) { let made = StepsNode(deck, style, width); return ([made], made.frame.height) }
        case "mermaid":
            return drawn(.mermaid(source), "Diagram", copied: copied)
        case "svg", "reze-tree", "reze-diagram":
            if let svg = Core.edit("diagramSvg", ["kind": language, "text": source]) as? String { return drawn(.svg(svg), "Diagram", copied: copied) }
        case "reze-chart":
            if let chart = Chart(source) { return chart.nodes(style, width) }
        default: break
        }
        let key = foldKey(block, style.repeats)
        let folded = (style.folds[key] ?? (style.onCard || !style.sizeByLabels ? 0 : 1)) == 1
        let onCard = style.onCard && palette.codeBody == palette.low
        let fill = onCard ? palette.surface : palette.codeBody, hair = (palette.codeRing ?? palette.codeLine).alpha(0.7)
        let count = trimmed.reduce(1) { $1 == "\n" ? $0 + 1 : $0 }
        let head: CGFloat = 46
        let quiet = palette.codeLabel.legible(on: fill), tint = palette.primary.legible(on: fill)
        let name = label(Self.languageName(language), 14, weight: 600, palette.codeText)
        let lines = label(count == 1 ? String(localized: "1 line") : String(localized: "\(count) lines"), 13, quiet)
        let nameX: CGFloat = 36
        var header: [Node] = [
            SymbolNode(folded ? "chevron.right" : "chevron.down", quiet, 10, centre: CGPoint(x: 20, y: head / 2), weight: .bold),
            name.moved(nameX, (head - name.frame.height) / 2),
            lines.moved(nameX + name.frame.width + 8, (head - lines.frame.height) / 2 + 0.5),
        ]
        let runs = style.canRun && language == "python", cell = runs ? style.cells[key] : nil
        if runs {
            let on = cell?.running == true, words = on ? String(localized: "Stop") : String(localized: "Run")
            let text = label(words, 14, weight: 600, tint), wide = text.frame.width + 40
            header.append(BoxNode(CGRect(x: width - 50 - wide, y: 8, width: wide, height: 30), fill: fill.mixed(palette.primary, 0.14), radius: 15,
                                  [SymbolNode(on ? "stop.fill" : "play.fill", tint, 11, centre: CGPoint(x: 18, y: 15)), text.moved(28, (30 - text.frame.height) / 2)], action: .run(key, code: trimmed), label: words))
        }
        header.append(ButtonNode(CGRect(x: width - 46, y: 1, width: 44, height: 44), "square.on.square", quiet, 12.5, label: String(localized: "Copy code"), .copy(trimmed)))
        var children: [Node] = [BoxNode(CGRect(x: 0, y: 0, width: width, height: head), header, action: .fold(key, open: folded), label: "\(language), \(count) lines")]
        var height = head
        if !folded {
            let (body, tall) = codeLines(trimmed, language, onCard ? palette.pageSyntax : palette.syntax)
            children.append(BoxNode(CGRect(x: 16, y: head - 1, width: width - 32, height: 1), fill: hair))
            children.append(SidewaysNode(CGRect(x: 16, y: head + 11, width: width - 32, height: tall), body))
            height += tall + 25
        }
        if let cell {
            let (result, under, tall) = output(cell, key, trimmed)
            children.append(BoxNode(CGRect(x: 0, y: height, width: width, height: tall), fill: under, [BoxNode(CGRect(x: 0, y: 0, width: width, height: 1), fill: hair)] + result))
            height += tall
        }
        return ([BoxNode(CGRect(x: 0, y: 0, width: width, height: height), fill: fill, stroke: hair, radius: 18, children)], height)
    }
    /// The language as people write it.
    private static func languageName(_ id: String) -> String {
        ["": "Text", "text": "Text", "txt": "Text", "python": "Python", "py": "Python", "javascript": "JavaScript", "js": "JavaScript", "jsx": "JSX", "typescript": "TypeScript", "ts": "TypeScript", "tsx": "TSX", "rust": "Rust", "swift": "Swift", "kotlin": "Kotlin",
         "java": "Java", "c": "C", "cpp": "C++", "c++": "C++", "csharp": "C#", "cs": "C#", "go": "Go", "ruby": "Ruby", "php": "PHP", "html": "HTML", "css": "CSS", "json": "JSON", "yaml": "YAML", "toml": "TOML", "xml": "XML", "sql": "SQL", "bash": "Bash", "sh": "Shell",
         "shell": "Shell", "zsh": "Zsh", "fish": "Fish", "powershell": "PowerShell", "markdown": "Markdown", "md": "Markdown", "latex": "LaTeX", "tex": "TeX", "matlab": "MATLAB", "r": "R", "julia": "Julia", "haskell": "Haskell", "lua": "Lua", "dart": "Dart", "diff": "Diff",
         "dockerfile": "Dockerfile", "makefile": "Makefile", "verilog": "Verilog", "vhdl": "VHDL", "scala": "Scala", "perl": "Perl"][id.lowercased()] ?? id
    }

    /// What a Python cell printed and drew, under its code on the same card.
    private func output(_ cell: PythonCell, _ key: String, _ code: String) -> ([Node], Colour, CGFloat) {
        let result = cell.running ? nil : cell.result, wrong = result.map { !$0.ok && $0.missing == nil } ?? false
        let fill = wrong ? palette.errorFill : palette.outputFill, words = wrong ? palette.codeText : palette.outputText
        let left: CGFloat = 16, room = width - 32
        var children: [Node] = [], y: CGFloat = 13
        func line(_ text: String, _ size: CGFloat, _ colour: Colour, weight: Int = 400) {
            let node = label(text, size, weight: weight, colour, width: room, lineHeight: size * 1.4)
            children.append(node.moved(left, y))
            y += node.frame.height + 6
        }
        func printed(_ text: String, _ colour: Colour) {
            let font = Fonts.font("mono", size * 0.84)
            let (body, tall) = pieces(NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: colour.ui]), font, size * 1.3, colour)
            children.append(SidewaysNode(CGRect(x: left, y: y, width: room, height: tall), body))
            y += tall + 6
        }
        guard let result else {
            children.append(SpinnerNode(palette.outputLabel, at: CGPoint(x: left, y: y - 1)))
            let node = label(cell.note, 14, palette.outputLabel, width: room - 30)
            children.append(node.moved(left + 30, y))
            return (children, fill, y + node.frame.height + 13)
        }
        func trimmed(_ text: String) -> String { text.replacing(/\s+$/, with: "") }
        let out = trimmed(result.stdout), err = result.missing == nil ? trimmed(result.stderr) : ""
        if !out.isEmpty { printed(out, words) }
        if !err.isEmpty { if wrong { line(String(localized: "Error"), 13, palette.errorText, weight: 500) }; printed(err, wrong ? palette.errorText : words) }
        if out.isEmpty, err.isEmpty, result.figures.isEmpty, result.missing == nil, !wrong { line(result.stopped ? String(localized: "Stopped.") : String(localized: "The cell ran without output."), 14, palette.outputLabel) }
        if let missing = result.missing {
            line(String(localized: "\(missing) isn’t installed for this Python."), 14, words)
            let busy = cell.installing != nil
            let name = label(busy ? String(localized: "Installing \(missing)…") : String(localized: "Install \(missing)"), 15, weight: 600, busy ? words : palette.onPrimary)
            let pill = BoxNode(CGRect(x: left, y: y + 2, width: name.frame.width + (busy ? 58 : 36), height: 40), fill: busy ? palette.high : palette.primary, radius: 20,
                               (busy ? [SpinnerNode(words, at: CGPoint(x: 14, y: 10))] : []) + [name.moved(busy ? 42 : 18, (40 - name.frame.height) / 2)], action: busy ? nil : .install(key, missing, code: code), label: String(localized: "Install \(missing)"))
            children.append(pill)
            y += 50
            if let failed = cell.failed { line(String(localized: "Couldn’t install \(missing)."), 14, palette.errorText); if !failed.isEmpty { printed(failed, palette.errorText) } }
        }
        // Plots lie on this card in its colours; a tap opens the viewer.
        var own = style
        own.paper = fill
        own.svgMode = "original"
        func rgb(_ c: Colour) -> [Int] { [c.r, c.g, c.b].map { Int(($0 * 255).rounded()) } }
        for figure in result.figures {
            var request: [String: Any] = ["text": figure]
            if style.plotsThemed {
                request["theme"] = ["paper": rgb(fill), "text": rgb(palette.outputText), "axis": rgb(palette.outputLabel), "line": rgb(fill.mixed(palette.outputLabel, 0.35)),
                                    "primary": rgb(palette.primary), "others": palette.syntax.enumerated().filter { $0.offset != 6 }.map { rgb($0.element) }]
            }
            let svg = Core.edit("plotSvg", request) as? String ?? figure
            guard let natural = Pictures.size(.svg(svg), own, width: room, body: 0) else { continue }
            let scale = min(1, room / natural.width), shown = CGSize(width: natural.width * scale, height: natural.height * scale)
            children.append(PictureNode(CGRect(x: left + (room - shown.width) / 2, y: y, width: shown.width, height: shown.height), .svg(svg), own, width: room, body: 0, radius: 0,
                                        action: .picture(.svg(svg), own, title: String(localized: "Plot"), copied: nil), label: String(localized: "Plot")))
            y += shown.height + 8
        }
        return (children, fill, y + 7)
    }

    /// Code in pieces of fifty lines, so a long listing is drawn only where it shows.
    private func codeLines(_ code: String, _ language: String, _ colours: [Colour]) -> (Node, CGFloat) {
        let font = Fonts.font("mono", size * 0.88)
        let text = NSMutableAttributedString(string: code, attributes: [.font: font, .foregroundColor: palette.codeText.ui])
        if code.utf16.count <= 60_000, let flat = Core.json("codeSpans", ["language": language, "code": code]) as? [Int] {
            for at in stride(from: 0, to: flat.count - 2, by: 3) where colours.indices.contains(flat[at + 2]) && flat[at + 1] <= text.length {
                let range = NSRange(location: flat[at], length: flat[at + 1] - flat[at])
                text.addAttribute(.foregroundColor, value: colours[flat[at + 2]].ui, range: range)
                if flat[at + 2] == 6 { text.addAttribute(.font, value: Fonts.font("mono", size * 0.88, italic: true), range: range) }
            }
        }
        return pieces(text, font, size * 1.4, palette.codeText)
    }
    private func pieces(_ text: NSAttributedString, _ font: CTFont, _ lineHeight: CGFloat, _ colour: Colour) -> (Node, CGFloat) {
        var children: [Node] = [], start = 0, y: CGFloat = 0, widest: CGFloat = 0
        let string = text.string as NSString
        while start < string.length {
            var end = start
            for _ in 0..<50 where end < string.length { end = NSMaxRange(string.lineRange(for: NSRange(location: end, length: 0))) }
            let node = TextNode(TextBlock(text.attributedSubstring(from: NSRange(location: start, length: end - start)), width: .infinity, font: font, lineHeight: lineHeight, color: colour), at: CGPoint(x: 0, y: y))
            children.append(node)
            y += node.frame.height
            widest = max(widest, node.frame.width)
            start = end
        }
        if y == 0 { y = lineHeight }
        return (BoxNode(CGRect(x: 0, y: 0, width: widest, height: y), children), y)
    }

    // MARK: Quotes and callouts

    private func quote(_ blocks: [ReadBlock], _ callout: String?) -> ([Node], CGFloat) {
        let kind = callout?.lowercased()
        let accent = kind.map(palette.callout) ?? palette.muted
        let fold = kind == nil ? nil : blocks.first?.calloutFold
        let key = blocks.first.map { foldKey($0, style.repeats) } ?? ""
        let open = style.folds[key].map { $0 == 1 } ?? (fold != "folded")
        var children: [Node] = [], y: CGFloat = 0
        let left: CGFloat = 20, right: CGFloat = 16
        for (index, block) in blocks.enumerated() {
            if index == 0, let kind {
                let title = String(block.plainText.prefix { $0 != "\n" })
                let name = title.trimmingCharacters(in: .whitespaces).isEmpty ? kind.prefix(1).uppercased() + kind.dropFirst() : title
                let icon = size * 1.15, room = width - left - right - icon - 8 - (fold == nil ? 0 : size * 1.3)
                let runs = title.trimmingCharacters(in: .whitespaces).isEmpty ? [ReadRun(text: name, kind: "text", marks: 0)] : cut(block.runs, title.utf16.count).0
                let words = with(room) { $0.ink = accent }.paragraph(runs, weight: 600, leading: 1.4)
                let tall = max(words.frame.height, icon)
                var head: [Node] = [SymbolNode(Palette.calloutSymbol(kind), accent, size * 0.95, centre: CGPoint(x: left + icon / 2, y: 12 + tall / 2)),
                                    words.moved(left + icon + 8, 12 + (tall - words.frame.height) / 2)]
                if fold != nil { head.append(SymbolNode(open ? "chevron.up" : "chevron.down", accent, size * 0.8, centre: CGPoint(x: width - right - size * 0.65, y: 12 + tall / 2), weight: .semibold)) }
                let high = 12 + tall + (open ? size * 0.49 : 10)
                children.append(BoxNode(CGRect(x: 0, y: 0, width: width, height: high), head, action: fold == nil ? nil : .fold(key, open: !open), label: name))
                y = high
                let rest = cut(block.runs, title.utf16.count + 1).1
                if open, !rest.isEmpty {
                    var body = block
                    body.runs = rest
                    let (nodes, height) = with(width - left - right).block(body)
                    children += nodes.map { $0.moved(left, y) }
                    y += height
                }
            } else if open {
                y += index == 0 ? 12 : Spacing.gap(.single(blocks[index - 1]), .single(block), size)
                // Each deeper level of a nested quote steps in again.
                let x = left + 20 * CGFloat(min(max(block.quoteDepth - 1, 0), 8))
                let (nodes, height) = with(width - x - right).block(block)
                children += nodes.map { $0.moved(x, y) }
                y += height
            }
        }
        if open { y += 14 + size * 0.3 }
        let wash = palette.surface.mixed(accent, kind == nil ? 0.05 : 0.08)
        let bar = BoxNode(CGRect(x: 0, y: 12, width: 4, height: max(y - 24, 8)), fill: accent.alpha(kind == nil ? 0.5 : 1), radius: 4)
        bar.corners = [.layerMaxXMinYCorner, .layerMaxXMaxYCorner]
        return ([BoxNode(CGRect(x: 0, y: 0, width: width, height: y), fill: wash, stroke: accent.alpha(kind == nil ? 0.3 : 0.36), radius: 14, [bar] + children)], y)
    }

    /// `runs` cut after `length` UTF-16 units of their text.
    private func cut(_ runs: [ReadRun], _ length: Int) -> ([ReadRun], [ReadRun]) {
        var left = length, head: [ReadRun] = [], tail: [ReadRun] = []
        for run in runs {
            let text = run.text as NSString, at = min(max(left, 0), text.length)
            left -= at
            if at > 0 { var piece = run; piece.text = text.substring(to: at); head.append(piece) }
            if at < text.length { var piece = run; piece.text = text.substring(from: at); tail.append(piece) }
        }
        return (head, tail)
    }

    // MARK: Front matter

    func properties(_ all: [NoteProperty]) -> ([Node], CGFloat) {
        let title = all.first { $0.key.lowercased() == "title" }?.values.first
        let rows = all.filter { $0.key.lowercased() != "title" }
        var children: [Node] = [], y: CGFloat = 10
        let inner = width - 28
        if let title {
            let words = with(inner) { $0.ink = palette.text }.paragraph([ReadRun(text: title, kind: "text", marks: 0)], size: size * 0.95, weight: 600, leading: 1.4, at: 14, y)
            children.append(words)
            y = words.frame.maxY
            if !rows.isEmpty { children.append(BoxNode(CGRect(x: 14, y: y + 8, width: inner, height: 1), fill: palette.outlineVariant.alpha(0.65))); y += 17 }
        }
        for row in rows {
            let key = label(row.key.localizedUppercase, 11, weight: 500, palette.muted, width: 108, lineHeight: 16)
            let start = 14 + min(max(TextBlock.measures(key.block.text).line, 52), 108) + 12, room = width - 14 - start
            children.append(key.moved(14, y + 6))
            var bottom = y + 6 + key.frame.height
            if row.list {
                var x: CGFloat = 0, top = y + 3
                for value in row.values {
                    let words = label(value, 12, weight: 500, palette.onTertiaryContainer, lineHeight: 16)
                    let wide = min(words.frame.width + 20, room)
                    if x > 0, x + wide > room { x = 0; top += 24 }
                    children.append(BoxNode(CGRect(x: start + x, y: top, width: wide, height: 20), fill: palette.tertiaryContainer, radius: 10, [words.moved(10, 2)]))
                    x += wide + 6
                }
                bottom = max(bottom, top + 20)
            } else {
                let words = with(room) { $0.ink = palette.text }.paragraph([ReadRun(text: row.values.joined(separator: ", "), kind: "text", marks: 0)], size: 14, leading: 1.43, at: start, y + 3)
                children.append(words)
                bottom = max(bottom, words.frame.maxY)
            }
            y = bottom + 3
        }
        y += 10
        return ([BoxNode(CGRect(x: 0, y: 0, width: width, height: y), fill: palette.surface, stroke: palette.outlineVariant, radius: 14, children)], y + 16)
    }
}
