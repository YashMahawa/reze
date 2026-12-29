import SwiftUI

@main
struct RezeApp: App {
    @Environment(\.scenePhase) private var phase
    init() { Core.start() }
    var body: some Scene {
        WindowGroup(for: URL.self) { $url in
            Home(asked: url)
                .tint(AppSettings.shared.tint)
                .preferredColorScheme(AppSettings.shared.scheme)
        }
        .onChange(of: phase) { _, now in
            let library = Library.shared
            // The relay's socket lives only while Reze is on screen.
            if now == .active { Agent.shared.connect(); Updates.shared.appeared(); Expiry.shared.plan() } else if now == .background { Agent.shared.pause() }
            if now == .active { library.refresh(); library.open.forEach { $0.refresh() } } else { library.open.forEach { $0.settle(); library.remember($0) } }
        }
    }
}

/// Which tab shows, and the notes open over each.
@Observable
final class Router {
    /// The window last used: each has a router of its own.
    static var shared: Router { active ?? spare }
    @ObservationIgnored private static weak var active: Router?
    private static let spare = Router()
    func use() { Router.active = self }
    enum Place: Hashable { case files, recent, settings, search }
    var tab = Place.files
    var paths: [Place: [Shown]] = [:]
    /// The note beside the sidebar on iPad.
    var beside: NoteDocument?
    var welcome = false
    var palette = false
    @ObservationIgnored var wide = false

    /// A note on a tab's stack.
    struct Shown: Hashable {
        let note: NoteDocument
        static func == (a: Shown, b: Shown) -> Bool { a.note === b.note }
        func hash(into hasher: inout Hasher) { hasher.combine(ObjectIdentifier(note)) }
    }

    /// The window became wide or narrow: the note on screen stays on screen.
    func fit(wide now: Bool) {
        guard now != wide else { return }
        let note = current
        wide = now
        guard let note else { return }
        if now { beside = note } else {
            if tab == .settings { tab = .files }
            paths[tab] = [Shown(note: note)]
        }
    }

    /// The note on screen.
    var current: NoteDocument? { wide ? beside : paths[tab]?.last?.note }

    func open(_ note: NoteDocument?) {
        guard let note else { return }
        if wide { beside = note; return }
        let tab = tab == .settings ? .files : tab
        self.tab = tab
        if paths[tab]?.last?.note !== note { paths[tab, default: []].append(Shown(note: note)) }
    }
    /// Another open note takes this one's place.
    func swap(_ note: NoteDocument) {
        if wide { beside = note } else if paths[tab]?.isEmpty == false { paths[tab]![paths[tab]!.count - 1] = Shown(note: note) }
    }
    /// The next open note, or the one before.
    func cycle(_ step: Int) {
        let open = Library.shared.open
        guard let note = current, open.count > 1, let at = open.firstIndex(where: { $0 === note }) else { return }
        swap(open[(at + step + open.count) % open.count])
    }
    /// The note on screen was closed.
    func closed() { if wide { beside = Library.shared.open.first } else if paths[tab]?.isEmpty == false { paths[tab]!.removeLast() } }
    func path(_ place: Place) -> Binding<[Shown]> { Binding { self.paths[place] ?? [] } set: { self.paths[place] = $0 } }
}

struct Home: View {
    @Environment(\.horizontalSizeClass) private var width
    @Environment(\.scenePhase) private var phase
    /// The note a new window was opened for.
    var asked: URL?
    @State private var router = Router()
    @State private var library = Library.shared
    @State private var started = false
    /// Only the first window starts where the last visit ended.
    private static var launched = false

    var body: some View {
        Group {
            if width == .regular { WideHome() } else {
                TabView(selection: $router.tab) {
                    Tab("Files", systemImage: "folder", value: .files) { stack(.files) { FilesView() } }
                    Tab("Recent", systemImage: "clock", value: .recent) { stack(.recent) { RecentView() } }
                    Tab("Settings", systemImage: "gearshape", value: .settings) { NavigationStack { SettingsView() } }
                    Tab(value: .search, role: .search) { stack(.search) { SearchView() } }
                }
                .tabBarMinimizeBehavior(.onScrollDown)
                .tabViewSearchActivation(.searchTabSelection)
            }
        }
        .sheet(isPresented: $router.welcome) { Welcome { sample in router.welcome = false; if sample { router.open(library.openNote(URL.documentsDirectory.appending(path: "Welcome.reze"))) } } }
        .sheet(isPresented: $router.palette) { CommandPalette(entries: Commands.all(router, library)) }
        .background { Group {
            Button("") { router.palette = true }.keyboardShortcut("p")
            Button("") { router.open(library.newNote(portable: false)) }.keyboardShortcut("t")
            Button("") { router.open(library.newNote(portable: false)) }.keyboardShortcut("n")
            Button("") { router.open(library.reopen()) }.keyboardShortcut("t", modifiers: [.command, .shift])
            Button("") { router.cycle(1) }.keyboardShortcut(.tab, modifiers: .control)
            Button("") { router.cycle(-1) }.keyboardShortcut(.tab, modifiers: [.control, .shift])
            ForEach(1..<10) { n in Button("") { if library.open.indices.contains(n - 1) { router.swap(library.open[n - 1]) } }.keyboardShortcut(KeyEquivalent(Character("\(n)"))) }
        }.opacity(0).accessibilityHidden(true) }
        .onChange(of: width, initial: true) { _, now in router.fit(wide: now == .regular) }
        .task {
            guard !started else { return }
            started = true
            router.use()
            if let asked { router.open(library.openNote(asked)) } else if !Self.launched { Launch.run() }
            Self.launched = true
            #if DEBUG
            if ProcessInfo.processInfo.arguments.contains("-windows") { try? "\(UIApplication.shared.connectedScenes.count) \(asked?.lastPathComponent ?? "-")\n".write(toFile: "/tmp/peek/windows", atomically: true, encoding: .utf8) }
            #endif
        }
        .onOpenURL { url in router.use(); router.open(library.openNote(url)) }
        .onDrop(of: Drops.types, isTargeted: nil) { router.use(); Drops.take($0, router); return true }
        .onReceive(NotificationCenter.default.publisher(for: UIWindow.didBecomeKeyNotification)) { _ in if phase == .active { router.use() } }
        .environment(router)
        .alert("Reze", isPresented: Binding { library.message != nil && router === Router.shared } set: { if !$0 { library.message = nil } }) { Button("OK") {} } message: { Text(library.message ?? "") }
    }

    private func stack<Root: View>(_ place: Router.Place, @ViewBuilder _ root: () -> Root) -> some View {
        NavigationStack(path: router.path(place)) {
            root().navigationDestination(for: Router.Shown.self) { NoteView(note: $0.note).id(ObjectIdentifier($0.note)).toolbar(.hidden, for: .tabBar) }
        }
    }
}

/// iPad: files at the side, the note beside them.
struct WideHome: View {
    @Environment(Router.self) private var router
    @State private var sheet: Sheet?
    @State private var column = NavigationSplitViewVisibility.automatic
    @State private var picking = false
    enum Sheet: String, Identifiable { case search, recent, settings; var id: String { rawValue } }

    var body: some View {
        NavigationSplitView(columnVisibility: $column) {
            FilesView(top: {
                Section {
                    row("Search", "magnifyingglass", .search)
                    row("Recent", "clock", .recent)
                    row("Settings", "gearshape", .settings)
                }
            })
        } detail: {
            if let note = router.beside { NoteView(note: note).id(ObjectIdentifier(note)) } else {
                ContentUnavailableView {
                    Label("No note open", systemImage: "doc.text")
                } description: { Text("Pick one from the sidebar, or start a new one.") } actions: {
                    HStack(spacing: 12) {
                        Button { router.open(Library.shared.newNote(portable: false, in: nil)) } label: { Text("New note").padding(.horizontal, 10).padding(.vertical, 4) }.buttonStyle(.glassProminent)
                        Button { picking = true } label: { Text("Open note").padding(.horizontal, 10).padding(.vertical, 4) }.buttonStyle(.glass)
                    }
                }
                .fileImporter(isPresented: $picking, allowedContentTypes: [.markdown, .rezeNote, .plainText]) { if case .success(let url) = $0 { router.open(Library.shared.openNote(url)) } }
                .onAppear { withAnimation { column = .doubleColumn } }
                .frame(maxWidth: .infinity, maxHeight: .infinity).background(AppSettings.shared.surface.ignoresSafeArea())
            }
        }
        .sheet(item: $sheet) { which in
            NavigationStack {
                Group {
                    switch which {
                    case .search: SearchView()
                    case .recent: RecentView()
                    case .settings: SettingsView()
                    }
                }
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", systemImage: "xmark") { sheet = nil } } }
            }
        }
        .onChange(of: router.beside?.id) { sheet = nil }
    }
    private func row(_ name: LocalizedStringKey, _ icon: String, _ to: Sheet) -> some View {
        Button { sheet = to } label: { Label { Text(name).foregroundStyle(.primary) } icon: { Image(systemName: icon).foregroundStyle(.tint) } }
    }
}

/// How the app starts: the last note again, or what a test asked for.
enum Launch {
    @MainActor static func run() {
        let args = ProcessInfo.processInfo.arguments, router = Router.shared, library = Library.shared
        func value(_ name: String) -> String? { args.firstIndex(of: name).flatMap { args.indices.contains($0 + 1) ? args[$0 + 1] : nil } }
        #if DEBUG
        if args.contains("-landscape") {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                for case let scene as UIWindowScene in UIApplication.shared.connectedScenes { scene.requestGeometryUpdate(.iOS(interfaceOrientations: .landscapeRight)) }
            }
        }
        if let file = value("-pair"), let made = (try? Data(contentsOf: URL(filePath: file))).flatMap({ try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }) {
            Task { @MainActor in do { if Agent.shared.pairing != nil { _ = await Agent.shared.leave() }; try await Agent.shared.pair(made); Agent.shared.sharing = true } catch { Library.shared.message = "pair: \(error)" } }
        }
        if let file = value("-link") { try? Agent.shared.pairing?.link.write(toFile: file, atomically: true, encoding: .utf8) }
        if let tab = value("-tab") { router.tab = ["recent": .recent, "settings": .settings, "search": .search][tab] ?? .files; return }
        if let id = value("-customTheme") { AppSettings.shared.customTheme = id == "none" ? "" : id }
        if args.contains("-palette") { DispatchQueue.main.asyncAfter(deadline: .now() + 1) { router.palette = true } }
        if let path = value("-note") {
            let note = library.openNote(URL(filePath: path), place: value("-at").flatMap { Int($0) })
            if let mode = value("-mode") { note?.mode = mode }
            return router.open(note)
        }
        if args.contains("-files") { return }
        if args.contains("-welcome") { router.welcome = true; return }
        #endif
        guard router.beside == nil, router.paths.values.allSatisfy(\.isEmpty) else { return }
        if library.recents.isEmpty { router.welcome = true }
        else if AppSettings.shared.startup == "restore", let last = library.recents.max(by: { $0.opened < $1.opened }), let url = Library.resolve(last.bookmark), FileManager.default.fileExists(atPath: url.path) { router.open(library.openNote(url)) }
        else if AppSettings.shared.startup == "new" { router.open(library.newNote(portable: false)) }
    }
}

extension Notification.Name { static let command = Notification.Name("reze.command") }

/// What the palette offers: commands, open notes, then the folder's.
@MainActor enum Commands {
    static func all(_ router: Router, _ library: Library) -> [CommandPalette.Entry] {
        func act(_ id: String, _ name: String, _ icon: String, _ keys: String = "") -> CommandPalette.Entry { .init(id: id, name: name, detail: keys, icon: icon) { NotificationCenter.default.post(name: .command, object: id) } }
        var out: [CommandPalette.Entry] = [
            .init(id: "new", name: String(localized: "New Markdown note"), detail: "⌘N", icon: "square.and.pencil") { router.open(library.newNote(portable: false)) },
            .init(id: "newreze", name: String(localized: "New portable note"), icon: "doc.badge.plus") { router.open(library.newNote(portable: true)) },
            .init(id: "reopen", name: String(localized: "Reopen closed note"), detail: "⇧⌘T", icon: "clock.arrow.circlepath") { router.open(library.reopen()) },
        ]
        if router.current != nil {
            out += [act("live", String(localized: "Live"), "pencil.line"), act("editor", String(localized: "Source"), "chevron.left.forwardslash.chevron.right"), act("reader", String(localized: "Read"), "book"), act("split", String(localized: "Split"), "rectangle.split.2x1"),
                    act("find", String(localized: "Find in note"), "magnifyingglass", "⌘F"), act("replace", String(localized: "Find and replace"), "arrow.2.squarepath", "⌥⌘F"), act("contents", String(localized: "Contents"), "list.bullet"),
                    act("fullscreen", String(localized: "Full screen"), "arrow.up.left.and.arrow.down.right", "⌃⌘F"), act("save", String(localized: "Save"), "square.and.arrow.down", "⌘S"), act("saveas", String(localized: "Save as"), "square.and.arrow.down.on.square", "⇧⌘S"),
                    act("export", String(localized: "Export"), "square.and.arrow.up", "⇧⌘E"), act("share", String(localized: "Share note"), "paperplane"), act("rename", String(localized: "Rename note"), "pencil"), act("repairs", String(localized: "Fix LaTeX"), "wrench.and.screwdriver"),
                    act("statistics", String(localized: "Word count and reading time"), "textformat.123"), act("close", String(localized: "Close note"), "xmark", "⌘W")]
        }
        out += library.open.map { note in .init(id: "tab:" + note.url.path, name: note.name, detail: String(localized: "Open"), icon: "doc.text.fill", note: true) { router.open(note) } }
        let base = library.root.path + "/", open = Set(library.open.map(\.url.path))
        out += Library.notes(under: library.root).filter { !open.contains($0.path) }.prefix(2000).map { url in .init(id: "note:" + url.path, name: url.deletingPathExtension().lastPathComponent, detail: String(url.path.dropFirst(base.count)), icon: "doc.text", note: true) { router.open(library.openNote(url)) } }
        return out
    }
}
