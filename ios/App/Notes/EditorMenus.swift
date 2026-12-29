import SwiftUI

/// One `/` command: `insert` takes the place of `/query`, with the caret `back` characters before its end.
struct SlashCommand {
    let id: String, name: String, icon: String, insert: String
    var back = 0
    static let all: [SlashCommand] = [
        .init(id: "h1", name: String(localized: "Heading 1"), icon: "1.square", insert: "# "),
        .init(id: "h2", name: String(localized: "Heading 2"), icon: "2.square", insert: "## "),
        .init(id: "h3", name: String(localized: "Heading 3"), icon: "3.square", insert: "### "),
        .init(id: "bullets", name: String(localized: "Bulleted list"), icon: "list.bullet", insert: "- "),
        .init(id: "numbers", name: String(localized: "Numbered list"), icon: "list.number", insert: "1. "),
        .init(id: "tasks", name: String(localized: "Task list"), icon: "checklist", insert: "- [ ] "),
        .init(id: "quote", name: String(localized: "Quote"), icon: "text.quote", insert: "> "),
        .init(id: "callout", name: String(localized: "Callout"), icon: "info.circle", insert: "> [!note]\n> "),
        .init(id: "code", name: String(localized: "Code block"), icon: "curlybraces", insert: "```\n\n```", back: 4),
        .init(id: "maths", name: String(localized: "Maths block"), icon: "function", insert: "$$\n\n$$", back: 3),
        .init(id: "table", name: String(localized: "Table"), icon: "tablecells", insert: "| Column | Column |\n| --- | --- |\n|  |  |", back: 5),
        .init(id: "diagram", name: String(localized: "Mermaid diagram"), icon: "point.3.connected.trianglepath.dotted", insert: "```mermaid\nflowchart LR\n  A --> B\n```", back: 4),
        .init(id: "divider", name: String(localized: "Divider"), icon: "minus", insert: "---\n"),
        .init(id: "wikilink", name: String(localized: "Link to a note"), icon: "link", insert: "[[]]", back: 2),
        .init(id: "picture", name: String(localized: "Picture"), icon: "photo", insert: ""),
    ]
    /// Commands whose id or name starts with (then has a word that starts with, then contains) `query`.
    static func matching(_ query: String) -> [SlashCommand] {
        let q = query.lowercased()
        if q.isEmpty { return all }
        func rank(_ command: SlashCommand) -> Int? {
            let name = command.name.lowercased()
            if command.id.hasPrefix(q) || name.hasPrefix(q) { return 0 }
            if name.split(separator: " ").contains(where: { $0.hasPrefix(q) }) { return 1 }
            return command.id.contains(q) || name.contains(q) ? 2 : nil
        }
        return (0...2).flatMap { step in all.filter { rank($0) == step } }
    }
}

struct Suggestion: Identifiable {
    enum Pick { case command(SlashCommand), note, create }
    let id: String, title: String, detail: String?, icon: String, pick: Pick
}

extension Writer {
    struct Menu { let link: Bool; let anchor: Int }

    /// `/` at a line's start or `[[` opens the menu; it follows what is typed after.
    func trigger(_ text: String, at location: Int, in all: NSString) {
        if text == "/", location == 0 || all.character(at: location - 1) == 10 { menu = Menu(link: false, anchor: location + 1) }
        if text == "[", location > 0, all.character(at: location - 1) == 91 { openLinks(at: location + 1) }
    }
    private func openLinks(at anchor: Int) {
        menu = Menu(link: true, anchor: anchor)
        let root = Library.shared.root, open = Library.shared.open.map { ($0.name, $0.url.lastPathComponent) }
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let base = root.path + "/"
            var seen = Set<String>()
            let found = (Library.notes(under: root).map { ($0.deletingPathExtension().lastPathComponent, $0.path.hasPrefix(base) ? String($0.path.dropFirst(base.count)) : $0.lastPathComponent) } + open).filter { !$0.0.isEmpty && seen.insert($0.0.lowercased()).inserted }
            DispatchQueue.main.async { self?.names = found; self?.suggest() }
        }
    }
    func suggest() {
        guard let menu else { if !suggestions.isEmpty { suggestions = [] }; return }
        guard let view, view.selectedRange.length == 0, let query = query(menu, view) else { self.menu = nil; suggestions = []; return }
        if suggestions.isEmpty { makeRoom() }
        if !menu.link { suggestions = SlashCommand.matching(query).map { Suggestion(id: "slash:\($0.id)", title: $0.name, detail: nil, icon: $0.icon, pick: .command($0)) }; return }
        let words = query.trimmingCharacters(in: .whitespaces)
        var found = names
        if !words.isEmpty {
            let scores = Core.edit("fuzzy", ["query": words, "candidates": names.map(\.0)]) as? [Any] ?? []
            found = names.indices.compactMap { at in (scores.indices.contains(at) ? scores[at] as? Int : nil).map { (names[at], $0) } }.sorted { $0.1 > $1.1 }.map(\.0)
        }
        suggestions = found.prefix(8).map { Suggestion(id: "note:\($0.1)", title: $0.0, detail: ($0.1 as NSString).deletingPathExtension == $0.0 ? nil : $0.1, icon: "doc.text", pick: .note) }
        if !words.isEmpty, !suggestions.contains(where: { $0.title.lowercased() == words.lowercased() }) {
            suggestions.append(Suggestion(id: "create", title: String(localized: "Create note “\(words)”"), detail: words, icon: "plus", pick: .create))
        }
    }
    /// Measured once, as the menu opens: the height under the line being written. The
    /// page moves up when that is too little for three rows.
    private func makeRoom() {
        guard let view, let end = view.selectedTextRange?.end else { return }
        let caret = view.caretRect(for: end)
        guard !caret.isNull, !caret.isInfinite else { return }
        let room = view.contentOffset.y + view.bounds.height - view.contentInset.bottom - caret.maxY - 14
        if room < 160 { view.setContentOffset(CGPoint(x: 0, y: view.contentOffset.y + 160 - room), animated: true) }
        // Half a row shows at the end, so that it is seen to scroll.
        listRoom = 6 + 44 * (floor((min(max(room, 160), 250) - 6) / 44 - 0.5) + 0.5)
    }
    /// What was typed after the trigger; nil closes the menu.
    private func query(_ menu: Menu, _ view: UITextView) -> String? {
        let all = view.text as NSString, caret = view.selectedRange.location
        guard menu.anchor <= caret, caret <= all.length, caret - menu.anchor <= 80 else { return nil }
        let words = all.substring(with: NSRange(location: menu.anchor, length: caret - menu.anchor))
        if menu.link { return menu.anchor >= 2 && all.substring(with: NSRange(location: menu.anchor - 2, length: 2)) == "[[" && !words.contains(where: { "\n[]".contains($0) }) ? words : nil }
        return menu.anchor >= 1 && all.character(at: menu.anchor - 1) == 47 && words.count <= 24 && !words.contains(where: \.isWhitespace) ? words : nil
    }
    func pick(_ chosen: Suggestion) {
        guard let view, let menu else { return }
        self.menu = nil
        let caret = max(view.selectedRange.location, menu.anchor), all = view.text as NSString
        switch chosen.pick {
        case .command(let command):
            let from = menu.anchor - 1
            replace(NSRange(location: from, length: caret - from), command.insert)
            view.selectedRange = NSRange(location: from + (command.insert as NSString).length - command.back, length: 0)
            if command.id == "picture" { wantsPicture = true }
            if command.id == "wikilink" { openLinks(at: view.selectedRange.location) }
        case .note, .create:
            let name = { if case .create = chosen.pick { return chosen.detail ?? "" }; return chosen.title }()
            let closed = all.length >= caret + 2 && all.substring(with: NSRange(location: caret, length: 2)) == "]]"
            replace(NSRange(location: menu.anchor, length: caret - menu.anchor), closed ? name : name + "]]")
            view.selectedRange = NSRange(location: menu.anchor + (name as NSString).length + 2, length: 0)
            if case .create = chosen.pick { Library.shared.createNote(named: name) }
        }
        suggest()
        look()
    }
}

/// The suggestions over the keyboard, best nearest the thumb's reach at the top.
struct SuggestionList: View {
    let writer: Writer
    @State private var high: CGFloat = 0
    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                ForEach(writer.suggestions) { item in
                    Button { writer.pick(item) } label: {
                        HStack(spacing: 14) {
                            Image(systemName: item.icon).foregroundStyle(AppSettings.shared.tint).frame(width: 24)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(item.title).lineLimit(1)
                                if let detail = item.detail, item.id != "create" { Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(1) }
                            }
                            Spacer(minLength: 0)
                        }.padding(.horizontal, 18).frame(minHeight: 44).contentShape(.rect)
                    }.buttonStyle(.plain)
                }
            }
            .padding(.vertical, 6).onGeometryChange(for: CGFloat.self) { $0.size.height } action: { high = $0 }
        }
        .scrollBounceBehavior(.basedOnSize).stretchy()
        .frame(maxWidth: 520).frame(height: min(high, writer.listRoom))
        .glassEffect(.regular.tint(AppSettings.shared.surface.opacity(0.72)), in: .rect(cornerRadius: 24)).clipShape(.rect(cornerRadius: 24))
        .accessibilityLabel("Suggestions")
    }
}
