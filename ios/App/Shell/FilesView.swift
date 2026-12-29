import SwiftUI
import UniformTypeIdentifiers

/// The open folder as a list: folders unfold in place.
struct FilesView<Top: View>: View {
    @Environment(Router.self) private var router
    @Environment(\.openWindow) private var openWindow
    @Environment(\.supportsMultipleWindows) private var windows
    @ViewBuilder var top: () -> Top
    @State private var library = Library.shared
    @State private var picking: Picking?
    @State private var renaming: Entry?
    @State private var folderIn: URL?
    @State private var naming = false
    @State private var name = ""
    enum Picking { case note, folder }

    var body: some View {
        List {
            top()
            Section {
                ForEach(library.rows, id: \.entry.id) { row in line(row.entry, row.depth) }
            }
        }
        .listStyle(.plain).themedList(sidebar: router.wide)
        .overlay {
            if library.rows.isEmpty { ContentUnavailableView { Label("No notes here", systemImage: "folder") } description: { Text("Make a note with +, or open a folder.") } }
        }
        .navigationTitle(library.title)
        .refreshable { library.refresh() }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu("More", systemImage: "ellipsis") {
                    if !library.expanded.isEmpty { Button("Collapse all folders", systemImage: "arrow.down.right.and.arrow.up.left") { withAnimation { library.expanded = [] } } }
                    if !library.isHome { Button("Close folder", systemImage: "xmark") { withAnimation { library.closeFolder() } } }
                    Button("Refresh", systemImage: "arrow.clockwise") { library.refresh() }
                }.tint(.primary)
            }
            ToolbarSpacer(.fixed, placement: .topBarTrailing)
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    making(nil)
                    Divider()
                    Button("Open note", systemImage: "doc.text") { picking = .note }
                    Button("Open folder", systemImage: "folder") { picking = .folder }
                } label: {
                    Image(systemName: "plus").font(.system(size: 18, weight: .semibold)).foregroundStyle(AppSettings.shared.onTint).frame(width: 44, height: 44)
                        .glassEffect(.regular.tint(AppSettings.shared.tint).interactive(), in: .circle).accessibilityLabel("New")
                }
            }.sharedBackgroundVisibility(.hidden)
        }
        .fileImporter(isPresented: Binding { picking != nil } set: { if !$0 { picking = nil } }, allowedContentTypes: picking == .folder ? [.folder] : [.markdown, .rezeNote, .plainText]) { [picking] result in
            guard case .success(let url) = result else { return }
            if picking == .folder { withAnimation { library.openFolder(url) } } else { router.open(library.openNote(url)) }
        }
        .alert("New subfolder", isPresented: $naming) {
            TextField("Name", text: $name).autocorrectionDisabled()
            Button("Cancel", role: .cancel) {}
            Button("Create") { if !name.isEmpty { library.newFolder(name, in: folderIn) } }
        }
        .alert("Rename", isPresented: Binding { renaming != nil } set: { if !$0 { renaming = nil } }, presenting: renaming) { entry in
            TextField("Name", text: $name).autocorrectionDisabled()
            Button("Cancel", role: .cancel) {}
            Button("Rename") { withAnimation { library.rename(entry.url, to: name) } }
        }
    }

    @ViewBuilder private func making(_ folder: URL?) -> some View {
        Button("New Markdown note", systemImage: "square.and.pencil") { router.open(library.newNote(portable: false, in: folder)) }
        Button("New portable note", systemImage: "doc.richtext") { router.open(library.newNote(portable: true, in: folder)) }
        Button("New subfolder", systemImage: "folder.badge.plus") { folderIn = folder; name = ""; naming = true }
    }

    private func line(_ entry: Entry, _ depth: Int) -> some View {
        Button {
            if entry.folder { withAnimation(.snappy) { library.toggle(entry) } } else { router.open(library.openNote(entry.url)) }
        } label: {
            HStack(spacing: 14) {
                Image(systemName: entry.folder ? "folder.fill" : "doc.text").foregroundStyle(.tint).frame(width: 24)
                if entry.folder { Text(entry.name).foregroundStyle(.primary).lineLimit(2) } else { NoteLine(name: entry.name, about: entry.changed.map(NoteLine.when)) }
                Spacer(minLength: 8)
                if entry.folder {
                    Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                        .rotationEffect(.degrees(library.expanded.contains(entry.id) ? 90 : 0))
                }
            }
            .padding(.leading, CGFloat(depth) * 26)
            .contentShape(.rect)
        }
        .listRowSeparator(.visible).listRowBackground(Color.clear)
        .accessibilityHint(entry.folder ? (library.expanded.contains(entry.id) ? Text("Expanded") : Text("Collapsed")) : Text(""))
        .contextMenu {
            if entry.folder { making(entry.url); Divider() } else {
                ShareLink(item: entry.url)
                if windows { Button("Open in new window", systemImage: "macwindow.badge.plus") { openWindow(value: entry.url) } }
            }
            Button("Rename", systemImage: "pencil") { name = entry.folder ? entry.name : entry.url.deletingPathExtension().lastPathComponent; renaming = entry }
        }
    }
}
extension FilesView where Top == EmptyView { init() { self.init(top: { EmptyView() }) } }

/// A note in a list: its name as its title, and when it was last touched.
struct NoteLine: View {
    let name: String, about: String?
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: (name as NSString).deletingPathExtension).font(.body.weight(.medium)).foregroundStyle(.primary).lineLimit(2)
            if let about { Text(verbatim: about + (portable ? " · " + String(localized: "Portable note") : "")).font(.subheadline).foregroundStyle(.secondary).lineLimit(1) }
        }.padding(.vertical, 3).accessibilityElement(children: .combine)
    }
    private var portable: Bool { name.lowercased().hasSuffix(".reze") }
    /// The time today, the day this week, the date before that.
    static func when(_ date: Date) -> String {
        let calendar = Calendar.current
        if calendar.isDateInToday(date) { return date.formatted(date: .omitted, time: .shortened) }
        if let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: date), to: .now).day, (1..<7).contains(days) {
            return days == 1 ? String(localized: "Yesterday") : date.formatted(.dateTime.weekday(.wide))
        }
        return date.formatted(date: .abbreviated, time: .omitted)
    }
}

/// Notes opened before, pinned ones first.
struct RecentView: View {
    @Environment(Router.self) private var router
    @State private var library = Library.shared
    @State private var clearing = false

    var body: some View {
        let pinned = library.recents.filter(\.pinned), rest = library.recents.filter { !$0.pinned }
        List {
            if !pinned.isEmpty { Section("Pinned") { ForEach(pinned) { line($0) } }.headerProminence(.increased) }
            if !rest.isEmpty { Section("Recent notes") { ForEach(rest) { line($0) } }.headerProminence(.increased) }
        }
        .listStyle(.plain).themedList()
        .overlay { if library.recents.isEmpty { ContentUnavailableView("No recent notes", systemImage: "clock") } }
        .navigationTitle("Recent")
        .toolbar {
            if !library.recents.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu("Clear") {
                        if !rest.isEmpty { Button("Clear unpinned") { withAnimation { library.clearRecents(all: false) } } }
                        Button("Clear all", role: .destructive) { withAnimation { library.clearRecents(all: true) } }
                    }
                }
            }
        }
    }
    private func line(_ note: RecentNote) -> some View {
        Button { router.open(library.openRecent(note)) } label: {
            HStack(spacing: 14) {
                Image(systemName: note.pinned ? "pin.fill" : "doc.text").foregroundStyle(.tint).frame(width: 24)
                NoteLine(name: note.name, about: NoteLine.when(note.opened) + (note.folder == "Documents" ? "" : " · " + note.folder))
                Spacer(minLength: 0)
            }.contentShape(.rect)
        }
        .listRowBackground(Color.clear)
        .swipeActions(edge: .trailing) {
            Button("Remove", systemImage: "xmark", role: .destructive) { withAnimation { library.forget(note) } }
            Button(note.pinned ? "Unpin" : "Pin", systemImage: note.pinned ? "pin.slash" : "pin") { withAnimation { library.pin(note) } }.tint(.orange)
        }
        .contextMenu {
            Button(note.pinned ? "Unpin" : "Pin", systemImage: note.pinned ? "pin.slash" : "pin") { withAnimation { library.pin(note) } }
            Button("Remove from Recent", systemImage: "xmark", role: .destructive) { withAnimation { library.forget(note) } }
        }
    }
}

/// Words across every note in the open folder.
struct SearchView: View {
    @Environment(Router.self) private var router
    struct Match: Identifiable { let id: Int; let line: Int; let place: Int; let words: AttributedString }
    struct Found: Identifiable { let url: URL; let matches: [Match]; let more: Bool; var id: String { url.path } }

    @State private var library = Library.shared
    @State private var query = ""
    @State private var matchCase = false
    @State private var drawings = false
    @State private var found: [Found] = []
    @State private var searched = ""
    @State private var focused = true

    var body: some View {
        List {
            ForEach(found) { note in
                Section {
                    ForEach(note.matches) { match in
                        Button { router.open(library.openNote(note.url, place: match.place)) } label: {
                            HStack(alignment: .firstTextBaseline, spacing: 12) {
                                Text("\(match.line)").monospacedDigit().foregroundStyle(.secondary).frame(minWidth: 24, alignment: .trailing)
                                Text(match.words).foregroundStyle(.primary).lineLimit(3)
                                Spacer(minLength: 0)
                            }.font(.subheadline).contentShape(.rect)
                        }.listRowSeparator(.hidden).listRowBackground(Color.clear)
                    }
                } header: {
                    HStack(spacing: 12) {
                        Image(systemName: "doc.text").foregroundStyle(.tint)
                        Text(note.url.lastPathComponent).foregroundStyle(.primary)
                        Spacer()
                        Text(note.more ? "\(note.matches.count)+" : "\(note.matches.count)").foregroundStyle(.secondary).fontWeight(.regular)
                    }.font(.headline)
                }
            }
        }
        .listStyle(.plain).themedList()
        .overlay {
            if found.isEmpty {
                if searched.isEmpty { ContentUnavailableView("Search your notes", systemImage: "magnifyingglass", description: Text(library.title)) }
                else { ContentUnavailableView.search(text: searched) }
            }
        }
        .navigationTitle("Search")
        .navigationSubtitle(found.isEmpty ? "" : String(localized: "\(found.reduce(0) { $0 + $1.matches.count }) matches in \(found.count) files"))
        .searchable(text: $query, prompt: "Search across notes")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu("Filter", systemImage: "line.3.horizontal.decrease") {
                    Toggle("Match case", isOn: $matchCase)
                    Toggle("Diagrams", isOn: $drawings)
                }
            }
        }
        .task(id: "\(query)|\(matchCase)|\(drawings)|\(library.root.path)") {
            let words = query.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !words.isEmpty else { found = []; searched = ""; return }
            try? await Task.sleep(for: .milliseconds(180))
            guard !Task.isCancelled else { return }
            let root = library.root, matchCase = matchCase, drawings = drawings
            let open = Dictionary(library.open.map { ($0.url.path, $0.text) }) { a, _ in a }
            let result = await Task.detached(priority: .userInitiated) { Self.search(words, root, open, matchCase, drawings) }.value
            guard !Task.isCancelled else { return }
            found = result
            searched = words
        }
    }

    nonisolated private static func search(_ words: String, _ root: URL, _ open: [String: String], _ matchCase: Bool, _ drawings: Bool) -> [Found] {
        let notes = Library.notes(under: root).sorted { $0.path.localizedStandardCompare($1.path) == .orderedAscending }
        var out = [Found?](repeating: nil, count: notes.count)
        let lock = NSLock()
        DispatchQueue.concurrentPerform(iterations: notes.count) { index in
            let url = notes[index]
            var text = open[url.path]
            if text == nil, let data = try? Data(contentsOf: url, options: .mappedIfSafe) {
                text = ["md", "markdown", "mdown"].contains(url.pathExtension.lowercased()) ? String(data: data, encoding: .utf8)
                    : Core.json("noteText", ["extension": url.pathExtension], blob: data) as? String
            }
            guard let text, let reply = Core.json("search", ["markdown": text, "query": words, "case": matchCase, "drawings": drawings, "limit": 50]) as? [String: Any],
                  let hits = reply["matches"] as? [[Any]], !hits.isEmpty else { return }
            let matches = hits.enumerated().compactMap { at, hit -> Match? in
                guard hit.count == 7, let line = hit[0] as? Int, let place = hit[2] as? Int, let snippet = hit[4] as? String, let from = hit[5] as? Int, let to = hit[6] as? Int else { return nil }
                let whole = snippet as NSString
                guard from <= to, to <= whole.length else { return nil }
                var middle = AttributedString(whole.substring(with: NSRange(location: from, length: to - from)))
                middle.inlinePresentationIntent = .stronglyEmphasized
                middle.foregroundColor = .accentColor
                middle.backgroundColor = Color.accentColor.opacity(0.16)
                return Match(id: at, line: line, place: place, words: AttributedString(whole.substring(to: from)) + middle + AttributedString(whole.substring(from: to)))
            }
            lock.lock()
            out[index] = Found(url: url, matches: matches, more: reply["more"] as? Bool ?? false)
            lock.unlock()
        }
        return out.compactMap { $0 }
    }
}
