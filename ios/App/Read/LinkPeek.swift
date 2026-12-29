import SwiftUI

/// What a held link shows: the note's opening, the section it names, or a footnote.
struct LinkPeek {
    let title: String, target: String
    var words = ""
    var web = false, missing = false

    /// The opening of `markdown`, or the part `fragment` names up to the next heading as high.
    static func excerpt(_ markdown: String, _ fragment: String) -> String {
        let text = markdown.contains(";base64,") ? markdown.replacing(/;base64,[A-Za-z0-9+\/=]+/, with: ";base64,") : markdown
        var from = text.startIndex, level = 0
        func hashes(_ line: Substring) -> Int { let n = line.prefix { $0 == "#" }.count; return 1...6 ~= n && line.dropFirst(n).first == " " ? n : 0 }
        if !fragment.isEmpty {
            if let place = Core.json("anchorOffset", ["markdown": text, "fragment": fragment]) as? Int, place <= text.utf16.count {
                from = text.lineRange(for: { let at = String.Index(utf16Offset: place, in: text); return at..<at }()).lowerBound
                level = hashes(text[from...].prefix { !$0.isNewline })
            }
        } else if let front = text.prefixMatch(of: /---\r?\n(?s:.*?)\r?\n(---|\.\.\.)[ \t]*(\r?\n|$)/) { from = front.range.upperBound }
        var out: [Substring] = [], size = 0, fence = false
        for (index, line) in text[from...].split(maxSplits: 400, omittingEmptySubsequences: false, whereSeparator: \.isNewline).enumerated() {
            let bare = line.drop { $0 == " " }
            if bare.hasPrefix("```") || bare.hasPrefix("~~~") { fence.toggle() }
            if index > 0, level > 0, !fence, 1...level ~= hashes(line) { break }
            if out.isEmpty, bare.isEmpty { continue }
            out.append(line)
            size += line.count + 1
            if out.count >= 14 || size >= 900 { break }
        }
        let words = out.joined(separator: "\n").trimmingCharacters(in: .newlines)
        return words.count > 900 ? words.prefix(900) + "…" : words
    }
    /// The label and words of the footnote an `fn-…` anchor names.
    static func footnote(_ markdown: String, _ anchor: String) -> (String, String)? {
        guard anchor.hasPrefix("fn-") else { return nil }
        let hex = Array(anchor.dropFirst(3).utf8)
        guard hex.count % 2 == 0, let label = String(bytes: stride(from: 0, to: hex.count, by: 2).compactMap { UInt8(String(decoding: hex[$0...$0 + 1], as: UTF8.self), radix: 16) }, encoding: .utf8) else { return nil }
        let lines = markdown.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
        guard let at = lines.firstIndex(where: { $0.drop { $0 == " " }.hasPrefix("[^") && $0.contains("]:") && $0.components(separatedBy: "[^")[1].components(separatedBy: "]:")[0].lowercased() == label }) else { return nil }
        let first = lines[at].components(separatedBy: "]:").dropFirst().joined(separator: "]:").trimmingCharacters(in: .whitespaces)
        let rest = lines[(at + 1)...].prefix { $0.hasPrefix("    ") || $0.hasPrefix("\t") }.map { $0.trimmingCharacters(in: .whitespaces) }
        return ("[\(label)]", String(([first] + rest).joined(separator: "\n").prefix(900)))
    }
}

struct LinkPeekCard: View {
    let peek: LinkPeek, style: ReadStyle
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 3) {
                Text(peek.title).font(.headline).lineLimit(2)
                if peek.title != peek.target, !peek.target.hasPrefix("#fn-") { Text(peek.target).font(.footnote).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle) }
            }.padding(.horizontal, 20)
            if peek.missing { Text("This note isn’t in the open folder.").font(.subheadline).foregroundStyle(.secondary).padding(.horizontal, 20) }
            else if !peek.words.isEmpty { ReadPageView(text: peek.words, style: style, widthPercent: 100, still: true).mask(LinearGradient(stops: [.init(color: .black, location: 0.85), .init(color: .clear, location: 1)], startPoint: .top, endPoint: .bottom)) }
        }
        .padding(.top, 18).padding(.bottom, peek.words.isEmpty ? 18 : 0).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading).background(style.palette.low.swiftUI)
    }
}

extension ReadPage: UIContextMenuInteractionDelegate {
    func link(at point: CGPoint) -> String? { words(at: point).flatMap { $0.node.block.link(at: $0.inText(content.convert(point, to: $0))) } }

    func contextMenuInteraction(_ interaction: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint) -> UIContextMenuConfiguration? {
        guard let link = link(at: location), let peek = onPeek?(link), let style else { return nil }
        return UIContextMenuConfiguration(identifier: link as NSString) {
            let card = UIHostingController(rootView: LinkPeekCard(peek: peek, style: style))
            let lines = peek.words.reduce(0) { $0 + ($1.isNewline ? 1 : 0) } + peek.words.count / 42 + 2
            card.preferredContentSize = CGSize(width: min(self.bounds.width - 32, 440), height: peek.words.isEmpty ? (peek.missing ? 120 : 84) : min(CGFloat(lines) * 28 + 90, 420))
            card.overrideUserInterfaceStyle = style.palette.dark ? .dark : .light
            return card
        } actionProvider: { _ in
            var acts: [UIMenuElement] = []
            if !peek.missing { acts.append(UIAction(title: peek.web ? String(localized: "Open in browser") : String(localized: "Open"), image: UIImage(systemName: peek.web ? "safari" : "arrow.right.doc.on.clipboard")) { [weak self] _ in self?.onLink(link) }) }
            acts.append(UIAction(title: String(localized: "Copy link"), image: UIImage(systemName: "link")) { _ in UIPasteboard.general.string = link })
            return UIMenu(children: acts)
        }
    }
    func contextMenuInteraction(_ interaction: UIContextMenuInteraction, willPerformPreviewActionForMenuWith configuration: UIContextMenuConfiguration, animator: UIContextMenuInteractionCommitAnimating) {
        guard let link = configuration.identifier as? String else { return }
        animator.addCompletion { [weak self] in self?.onLink(link) }
    }
    func contextMenuInteraction(_ interaction: UIContextMenuInteraction, configuration: UIContextMenuConfiguration, highlightPreviewForItemWithIdentifier identifier: NSCopying) -> UITargetedPreview? {
        let point = interaction.location(in: content)
        guard let text = words(at: point) else { return nil }
        let at = text.inText(content.convert(point, to: text))
        guard let box = text.node.block.linkBox(at: at)?.offsetBy(dx: 4, dy: 4) else { return nil }
        let look = UIPreviewParameters()
        look.visiblePath = UIBezierPath(roundedRect: box.insetBy(dx: -5, dy: -3), cornerRadius: 8)
        look.backgroundColor = style?.palette.surface.ui
        return UITargetedPreview(view: text, parameters: look)
    }
}
